//! The rail and the label share the painted centre of the edge they touch. Flip only the stack,
//! so letters stay upright and bars still fill left to right with the HUD at the bottom.

use super::{Cue, Cues, Tone, words};
use crate::bundle::Rgba;
use crate::element::ElementList;
use crate::hud::{PlayerNumbers, Scoreboard, gauntlet, replay_bar::BarStyle};
use crate::text::{FontInfo, Fonts};

const PIP: &str = "/Game/Panda_Main/UI/In-Game/Images/ui_hud_scorepip_white.ui_hud_scorepip_white";
const INK: Rgba = [0.005, 0.010, 0.029, 0.94];
const TRACK: Rgba = [0.062, 0.093, 0.16, 1.0];

impl Tone {
    fn color(self) -> Rgba {
        match self {
            Self::Gold => [1.0, 0.64, 0.035, 1.0],
            Self::Ice => [0.15, 0.74, 1.0, 1.0],
            Self::Mint => [0.12, 1.0, 0.42, 1.0],
            Self::Red => [1.0, 0.12, 0.085, 1.0],
            Self::White => [1.0; 4],
            Self::Dim => [0.5, 0.62, 0.71, 1.0],
        }
    }
}

impl Cue {
    fn height(self) -> f64 {
        match self {
            Self::Bar(..) => 12.0,
            Self::Pips(..) | Self::Tricks(_) => 15.0,
            _ => 21.0,
        }
    }
}

impl Cues {
    /// Keep a wide wheel card clear of the innermost columns in a crowded match.
    pub(in crate::hud) fn clearance(&self, board: &Scoreboard, span: [f64; 2], clock: f64, bottom: bool) -> f64 {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.rows[0].is_some())
            .filter_map(|(i, s)| {
                let ([x, y, w, h], _) = board.portrait_strip(i)?;
                if x + w <= span[0] || x >= span[1] {
                    return None;
                }
                let height = s.rows.iter().flatten().map(|c| c.height()).sum::<f64>();
                let gap = if bottom { clock - y } else { y + h - clock };
                Some(gap + (height + 3.0) * w / 54.0)
            })
            .fold(0.0, f64::max)
    }

    pub(in crate::hud) fn draw(
        &self,
        board: &Scoreboard,
        names: &PlayerNumbers,
        bottom: bool,
        ghosts: &[bool],
        fonts: &mut Fonts,
        out: &mut ElementList,
    ) {
        let (clock, label) = board.text_styles();
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.rows[0].is_none() || ghosts.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(([x, y, width, height], alpha)) = board.portrait_strip(i) else { continue };
            if width < 1.0 || alpha <= 0.0 {
                continue;
            }
            let unit = width / 54.0;
            let mut edge = if bottom { y } else { y + height };
            let mut row = Row {
                out,
                fonts,
                layer: 0,
                style: BarStyle {
                    typeface: label.typeface.clone().or_else(|| clock.typeface.clone()).unwrap_or_default(),
                    outline: unit,
                    outline_color: clock.outline_color,
                    ..BarStyle::default()
                },
                x: x + width * 0.5,
                y: edge,
                unit,
                alpha,
            };
            for &cue in slot.rows.iter().flatten() {
                let h = cue.height();
                let delta = if bottom { -h } else { h } * unit;
                row.y = edge + delta * 0.5;
                row.layer = i32::try_from(row.out.elements.len()).unwrap_or(i32::MAX - 2);
                row.rect(-27.0, -h * 0.5, 54.0, h, INK);
                row.draw(cue, names);
                edge += delta;
            }
        }
    }
}

struct Row<'a> {
    out: &'a mut ElementList,
    fonts: &'a mut Fonts,
    layer: i32,
    style: BarStyle,
    x: f64,
    y: f64,
    unit: f64,
    alpha: f64,
}

impl Row<'_> {
    fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, mut color: Rgba) {
        color[3] *= self.alpha;
        let u = self.unit;
        gauntlet::rect(self.out, self.layer, [self.x + x * u, self.y + y * u, width * u, height * u], color);
    }

    fn dot(&mut self, x: f64, y: f64, r: f64, mut color: Rgba) {
        color[3] *= self.alpha;
        let u = self.unit;
        let area = [self.x + (x - r) * u, self.y + (y - r) * u, 2.0 * r * u, 2.0 * r * u];
        gauntlet::picture(self.out, self.layer, area, PIP, color);
    }

    fn label(&mut self, x: f64, y: f64, width: f64, text: &str, tone: Tone) {
        let mut color = tone.color();
        color[3] *= self.alpha;
        let u = self.unit;
        let info =
            FontInfo { typeface: self.style.typeface.clone(), size: 11.0 * u, outline: u, ..FontInfo::default() };
        let size = info.size * (width * u / self.fonts.measure(&info, text, 1.0).width.max(1.0)).min(1.0);
        gauntlet::text(
            self.out,
            self.fonts,
            self.layer + 1,
            &self.style,
            [self.x + x * u, self.y + y * u],
            0.5,
            size,
            text,
            color,
        );
    }

    fn rail(&mut self, x: f64, y: f64, width: f64, segments: i32, fill: f64, tone: Tone) {
        let gap = if segments == 1 { 0.0 } else { 1.8 };
        let step = (width + gap) / f64::from(segments);
        let h = if y > 0.0 { 2.5 } else { 5.4 };
        for k in 0..segments {
            let at = x + step * f64::from(k);
            self.rect(at, y - h * 0.5, step - gap, h, TRACK);
            let fraction = (fill * f64::from(segments) - f64::from(k)).clamp(0.0, 1.0);
            if fraction > 0.0 {
                self.rect(at, y - h * 0.5, (step - gap) * fraction, h, tone.color());
            }
        }
    }

    fn pips(&mut self, mask: i32, tone: Tone) {
        for k in 0..3 {
            let x = f64::from(k - 1) * 13.0;
            if mask & (1 << k) != 0 {
                self.dot(x, 0.0, 4.4, tone.color());
            } else {
                self.dot(x, 0.0, 3.0, Tone::White.color());
                self.dot(x, 0.0, 1.75, INK);
            }
        }
    }

    fn die(&mut self, face: i32, landed: bool) {
        let good = face >= 4;
        let tone = if !landed {
            Tone::White
        } else if good {
            Tone::Mint
        } else {
            Tone::Red
        };
        let x = if landed { -16.0 } else { 0.0 };
        let color = tone.color();
        if face % 2 == 1 {
            self.dot(x, 0.0, 1.9, color);
        }
        for sign in [-1.0, 1.0] {
            if face >= 2 {
                self.dot(x + sign * 5.0, -sign * 5.0, 1.8, color);
            }
            if face >= 4 {
                self.dot(x + sign * 5.0, sign * 5.0, 1.8, color);
            }
            if face == 6 {
                self.dot(x + sign * 5.0, 0.0, 1.8, color);
            }
        }
        if landed {
            self.label(8.0, 0.0, 28.0, if good { words::PORTRAIT_HEAL } else { words::PORTRAIT_HURT }, tone);
        }
    }

    fn draw(&mut self, cue: Cue, names: &PlayerNumbers) {
        match cue {
            Cue::Text(tone, text) => self.label(0.0, 0.0, 46.0, text, tone),
            Cue::Bar(tone, fill, segmented) => {
                self.rail(-21.0, 0.0, 42.0, if segmented { 4 } else { 1 }, f64::from(fill), tone)
            }
            Cue::Label(tone, text, fill) => {
                self.label(0.0, -2.0, 45.0, text, tone);
                self.rail(-21.0, 6.0, 42.0, 1, f64::from(fill), Tone::Red);
            }
            Cue::Target(player, fill) => {
                self.label(0.0, -2.0, 45.0, &words::portrait_target(names, player), Tone::White);
                self.rail(-21.0, 6.0, 42.0, 1, f64::from(fill), Tone::Red);
            }
            Cue::Pips(tone, count) => self.pips((1 << count) - 1, tone),
            Cue::Tricks(mask) => self.pips(mask, Tone::Gold),
            Cue::Fuse(left) => {
                let tone = if left <= 60 {
                    Tone::Red
                } else if left <= 120 {
                    Tone::Gold
                } else {
                    Tone::White
                };
                self.rail(-23.0, 0.0, 33.0, 5, f64::from(left) / 300.0, tone);
                self.label(18.0, 0.0, 12.0, &((left + 59) / 60).to_string(), tone);
            }
            Cue::Die(face, landed) => self.die(face, landed),
            Cue::Due(amount, urgent) => {
                self.label(-11.0, 0.0, 23.0, words::PORTRAIT_DUE, Tone::White);
                self.label(13.0, 0.0, 20.0, &amount.ceil().to_string(), if urgent { Tone::Red } else { Tone::Gold });
            }
        }
    }
}
