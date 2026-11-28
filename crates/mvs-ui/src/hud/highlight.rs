//! (the port's own) What the match's end shows over the re-run of a highlight: the KO cam's corner tag, its skip
//! hint and the play of the match's card. The beta has no replay of a match, so no widget of the build holds them:
//! they are drawn here over the HUD in the slanted banner style of the build's podium name tag. Pure draws: the
//! caller passes the seconds since the piece started for its ease-in; nothing is kept between frames.

use super::custom_text::{KO_CAM, PLAY_OF_THE_MATCH, PLAY_RING_OUT, SLOW_MOTION, ko_cam_skip, play_combo};
use crate::bundle::Rgba;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

/// Seconds a piece takes to ease in.
const EASE_IN: f64 = 0.35;
/// The banners' slant: the run of a box's left edge over its rise (about 14 degrees, the top leaning right).
const SLANT: f64 = 0.25;

// (tints are linear: sRGB #E3353F, #14172A, #FFD23F)
const RED: Rgba = [0.768, 0.036, 0.05, 1.0];
const NAVY: Rgba = [0.007, 0.009, 0.023, 1.0];
const GOLD: Rgba = [1.0, 0.644, 0.05, 1.0];
const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

/// What the play of the match's card shows: the player's name over its pieces (the fighter's name, the combo's
/// damage, a ring-out), in the colour of the player's team.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayCard {
    pub name: String,
    pub pieces: Vec<String>,
    pub color: Rgba,
}

impl PlayCard {
    /// The card of `name`'s play with `fighter` (its display name): the combo's `damage` and whether it rang its
    /// victim out, when the play is known.
    pub fn new(name: String, fighter: &str, combo: Option<(f64, bool)>, color: Rgba) -> PlayCard {
        let mut pieces = vec![fighter.to_uppercase()];
        if let Some((damage, ring_out)) = combo {
            pieces.push(play_combo(damage));
            if ring_out {
                pieces.push(PLAY_RING_OUT.to_owned());
            }
        }
        PlayCard { name, pieces, color }
    }
}

/// A 0 to 1 ease-out of `t` seconds into the piece.
fn ease(t: f64) -> f64 {
    let x = (t / EASE_IN).clamp(0.0, 1.0);
    1.0 - (1.0 - x) * (1.0 - x)
}

/// A 0 to 1 ease-out with a small overshoot (the badge's pop).
fn pop(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let x = (t / EASE_IN).min(1.0) - 1.0;
    1.0 + 2.7 * x * x * x + 1.7 * x * x
}

/// One u is a pixel of a 1280 x 720 screen.
fn unit(size: [u32; 2]) -> f64 {
    (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0)
}

fn with_alpha(c: Rgba, a: f64) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

fn push_box(list: &mut ElementList, layer: i32, size: [f64; 2], transform: [f64; 6], tint: Rgba) {
    let geometry = PaintGeometry { size, transform };
    let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// A box `r` (x, y, w, h: its top edge) slanted: the bottom edge moved left by SLANT of its height.
fn slanted(list: &mut ElementList, layer: i32, r: [f64; 4], tint: Rgba) {
    push_box(list, layer, [r[2], r[3]], [1.0, 0.0, -SLANT, 1.0, r[0], r[1]], tint);
}

/// A square of `side` turned 45 degrees about `c`.
fn diamond(list: &mut ElementList, layer: i32, c: [f64; 2], side: f64, tint: Rgba) {
    let k = std::f64::consts::FRAC_1_SQRT_2;
    push_box(list, layer, [side, side], [k, k, -k, k, c[0], c[1] - side * k], tint);
}

fn font(size: f64) -> FontInfo {
    FontInfo { size, ..FontInfo::default() }
}

/// Text of `info` with its left edge at `at[0]`, centred on `at[1]`; its width.
fn text_at(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    info: &FontInfo,
    at: [f64; 2],
    s: &str,
    color: Rgba,
) -> f64 {
    let m = fonts.measure(info, s, 1.0);
    let run = fonts.shape(info, s, 1.0);
    let geometry =
        PaintGeometry { size: [m.width, m.height], transform: [1.0, 0.0, 0.0, 1.0, at[0], at[1] - m.height / 2.0] };
    let el = TextEl { geometry, run, color, outline_color: [0.0, 0.0, 0.0, 0.0], material: None };
    list.push(layer, None, DrawEffects::NONE, Element::Text(el));
    m.width
}

/// The "KO CAM" tag in the screen's upper left corner on `layer` (its text on the next): a red slanted tag with a
/// white mark, and while `slow` the "SLOW MOTION" chip beside it; `t` is the seconds since the re-run started: the
/// tag slides in from the left edge.
pub fn draw_ko_cam_tag(size: [u32; 2], layer: i32, t: f64, slow: bool, fonts: &mut Fonts, list: &mut ElementList) {
    let (u, e) = (unit(size), ease(t));
    let label = font(22.0 * u);
    let lw = fonts.measure(&label, KO_CAM, 1.0).width;
    let (w, h) = (lw + 46.0 * u, 36.0 * u);
    let x = 34.0 * u - (1.0 - e) * (w + 60.0 * u);
    let y = 28.0 * u;
    slanted(list, layer, [x, y, w, h], RED);
    diamond(list, layer + 1, [x + 14.0 * u, y + h / 2.0], 8.0 * u, WHITE);
    text_at(list, fonts, layer + 1, &label, [x + 26.0 * u, y + h / 2.0], KO_CAM, WHITE);
    if slow {
        let chip = font(13.0 * u);
        let cw = fonts.measure(&chip, SLOW_MOTION, 1.0).width + 20.0 * u;
        let (cx, cy, ch) = (x + w + 6.0 * u, y + 7.0 * u, 22.0 * u);
        slanted(list, layer, [cx, cy, cw, ch], NAVY);
        text_at(list, fonts, layer + 1, &chip, [cx + 8.0 * u, cy + ch / 2.0], SLOW_MOTION, GOLD);
    }
}

/// The skip hint in the screen's lower right corner on `layer` (its text on the next); `button` is the name of the
/// device's button (None: "any button"); `t` is the seconds since the re-run started: the hint fades in.
pub fn draw_skip_hint(
    size: [u32; 2],
    layer: i32,
    t: f64,
    button: Option<&str>,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let (u, e) = (unit(size), ease(t));
    let line = ko_cam_skip(button);
    let info = font(15.0 * u);
    let w = fonts.measure(&info, &line, 1.0).width + 28.0 * u;
    let h = 28.0 * u;
    let x = f64::from(size[0]) - 30.0 * u - w;
    let y = f64::from(size[1]) - 30.0 * u - h;
    slanted(list, layer, [x, y, w, h], [NAVY[0], NAVY[1], NAVY[2], 0.8 * e]);
    text_at(list, fonts, layer + 1, &info, [x + 12.0 * u, y + h / 2.0], &line, with_alpha(WHITE, 0.9 * e));
}

/// The play of the match's card on `layer` (its text on the next, the badge on the one after): a gold label strip
/// over a banner of the team's colour that holds the name and the card's pieces, a diamond badge at its end; `t` is
/// the seconds since the card started: the banner slides in from the left edge, the badge pops in after it.
pub fn draw_play_card(size: [u32; 2], layer: i32, t: f64, card: &PlayCard, fonts: &mut Fonts, list: &mut ElementList) {
    let (u, e) = (unit(size), ease(t));
    let (label, name, line) = (font(15.0 * u), font(38.0 * u), font(15.0 * u));
    let gap = 22.0 * u;
    let lw = fonts.measure(&label, PLAY_OF_THE_MATCH, 1.0).width;
    let nw = fonts.measure(&name, &card.name, 1.0).width;
    let pw: f64 = card.pieces.iter().map(|p| fonts.measure(&line, p, 1.0).width).sum::<f64>()
        + gap * card.pieces.len().saturating_sub(1) as f64;
    // (the banner starts past the left edge, so its slant leaves no gap there)
    let left = 56.0 * u;
    let w = (nw.max(pw) + left + 88.0 * u).max(lw + left + 40.0 * u);
    let (sh, bh, rule) = (26.0 * u, 76.0 * u, 4.0 * u);
    let bottom = f64::from(size[1]) - 104.0 * u;
    let by = bottom - rule - bh;
    let sy = by - sh;
    let x0 = -24.0 * u - (1.0 - e) * (w + 80.0 * u);
    slanted(list, layer, [x0, sy, lw + left + 36.0 * u, sh], GOLD);
    text_at(list, fonts, layer + 1, &label, [x0 + left - 6.0 * u, sy + sh / 2.0], PLAY_OF_THE_MATCH, NAVY);
    slanted(list, layer, [x0 - sh * SLANT, by, w, bh], card.color);
    slanted(list, layer, [x0 - (sh + bh) * SLANT, by + bh, w, rule], NAVY);
    let tx = x0 + left - (sh + 4.0 * u) * SLANT;
    text_at(list, fonts, layer + 1, &name, [tx, by + 30.0 * u], &card.name, WHITE);
    let mut px = tx - 2.0 * u;
    let py = by + bh - 16.0 * u;
    for (i, p) in card.pieces.iter().enumerate() {
        if i > 0 {
            diamond(list, layer + 1, [px + gap / 2.0, py], 6.0 * u, GOLD);
            px += gap;
        }
        px += text_at(list, fonts, layer + 1, &line, [px, py], p, with_alpha(WHITE, 0.88));
    }
    // (the badge: a red diamond rimmed gold, a gold gem in it, on the banner's right end)
    let b = pop(t - 0.25);
    if b > 0.0 {
        let c = [x0 + w - 18.0 * u - (sh + bh / 2.0) * SLANT, by + bh / 2.0];
        diamond(list, layer + 2, c, 60.0 * u * b, GOLD);
        diamond(list, layer + 2, c, 52.0 * u * b, RED);
        diamond(list, layer + 2, c, 20.0 * u * b, GOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ease_runs_from_zero_to_one() {
        assert_eq!(ease(-1.0), 0.0);
        assert!(ease(0.1) > 0.0 && ease(0.1) < 1.0);
        assert_eq!(ease(5.0), 1.0);
    }

    #[test]
    fn the_pop_overshoots_then_settles() {
        assert_eq!(pop(-1.0), 0.0);
        assert!((0..35).map(|i| pop(f64::from(i) / 100.0)).any(|v| v > 1.0));
        assert!((pop(5.0) - 1.0).abs() < 1e-9);
    }
}
