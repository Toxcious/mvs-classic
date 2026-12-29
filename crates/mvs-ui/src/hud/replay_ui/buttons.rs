//! The last input chooses the keycaps or the imported controller glyphs. A paired
//! direction uses opposite halves of the two pressed D-pad pictures.

use super::{INK, PAPER, PadNames, Paint, Rgba};
use crate::bindings::PAD_BUTTONS;
use crate::element::{BoxEl, Element};

pub(in crate::hud) enum Prompts {
    Lab,
    Match,
}

#[derive(Clone, Copy)]
pub(in crate::hud) enum Button<'a> {
    Key(&'a str),
    Pad(usize),
    Left,
    Right,
    Up,
    Down,
    Horizontal,
    Vertical,
    DimLeft,
    DimRight,
    DimPad(usize),
}

impl Button<'_> {
    fn dim(self) -> bool {
        matches!(self, Self::DimPad(_) | Self::DimLeft | Self::DimRight)
    }

    fn direction(self) -> Option<usize> {
        match self {
            Self::Up => Some(12),
            Self::Down => Some(13),
            Self::Left | Self::DimLeft => Some(14),
            Self::Right | Self::DimRight => Some(15),
            _ => None,
        }
    }

    fn pad(self, pad: Option<PadNames>) -> Option<usize> {
        match self {
            Self::Pad(i) | Self::DimPad(i) => Some(i),
            _ if pad.is_some() => self.direction(),
            _ => None,
        }
    }
}

fn opacity(mut color: Rgba, a: f64) -> Rgba {
    color[3] *= a;
    color
}

impl Paint<'_> {
    fn pad_image(&self, index: usize) -> Option<String> {
        if self.pad == Some(PadNames::PlayStation) {
            let name = match index {
                0 => "PS-Icon-X",
                1 => "PS-Icon-CIRCLE",
                2 => "PS-Icon-SQUARE",
                3 => "PS-Icon-TRIANGLE",
                4 => "PS-Icon-L1",
                5 => "PS-Icon-R1",
                6 => "PS-Icon-L2",
                7 => "PS-Icon-R2",
                10 => "PS-Icon-L3",
                11 => "PS-Icon-R3",
                12 => "PS_DualSense_Icon_DPad_Up",
                13 => "PS_DualSense_Icon_DPad_Down",
                14 => "PS_DualSense_Icon_DPad_Left",
                15 => "PS_DualSense_Icon_DPad_Right",
                _ => return None,
            };
            return Some(format!("/Game/Panda_Main/UI/Prototype/Images/InputIcons/PlayStation/{name}.{name}"));
        }
        self.menu.input_icon(PAD_BUTTONS[index]).map(str::to_owned)
    }

    fn glyph(&mut self, index: usize, x: f64, y: f64, size: f64, uv: [f64; 4], alpha: f64) {
        let Some(texture) = self.pad_image(index) else { return };
        let [l, t, r, b] = uv;
        let geometry = self.geometry(x + size * l, y + size * (t - 0.5), size * (r - l), size * (b - t));
        self.push(Element::Box(BoxEl {
            geometry,
            texture: Some(texture),
            tint: [1., 1., 1., alpha],
            uv,
            ..Default::default()
        }));
    }

    fn button_width(&mut self, size: f64, button: Button<'_>) -> f64 {
        let k = size / 23.;
        if let Some(i) = button.pad(self.pad) {
            return if matches!(i, 4 | 5) { 40. } else { 32. * k.max(0.94) };
        }
        match button {
            Button::Key(key) => (self.width(size - 5., key) + 12.).max(27. * k),
            Button::Horizontal | Button::Vertical if self.pad.is_some() => 32.,
            Button::Horizontal | Button::Vertical => 58. * k,
            _ => 27. * k,
        }
    }

    fn keycap(&mut self, x: f64, y: f64, size: f64, button: Button<'_>, alpha: f64) {
        let w = self.button_width(size, button);
        let h = size + 1.;
        let left = x + w / 2.;
        let top = y - h / 2. - 1.;
        let edge =
            |dy, inset, color| [self.vertex(x + inset, top + dy, color), self.vertex(x + w - inset, top + dy, color)];
        let face = opacity(PAPER, alpha);
        let bevel = opacity([0.43, 0.58, 0.62, 1.], alpha);
        let band = |from, to, color| {
            let (y0, inset0) = from;
            let (y1, inset1) = to;
            let [a, b] = edge(y0, inset0, color);
            let [c, d] = edge(y1, inset1, color);
            [a, b, c, d]
        };
        self.mesh(vec![
            band((h - 2., 0.), (h + 2., 2.), bevel),
            band((0., 2.), (2., 0.), face),
            band((2., 0.), (h - 2., 0.), face),
            band((h - 2., 0.), (h, 2.), face),
        ]);
        let ink = opacity(INK, alpha);
        if let Button::Key(text) = button {
            self.label(left, y - 1., 0.5, size - 5., text, ink);
        } else if let Some(i) = button.direction() {
            let d = if i % 2 == 0 { -1. } else { 1. };
            let at = |u, v| if i < 14 { [left + v, y - 1. + d * u] } else { [left + d * u, y - 1. + v] };
            self.triangle([at(-4., -6.), at(6., 0.), at(-4., 6.)], ink);
        }
    }

    fn button(&mut self, x: f64, y: f64, size: f64, button: Button<'_>, alpha: f64) {
        let width = self.button_width(size, button);
        if let Some(i) = button.pad(self.pad) {
            self.glyph(i, x, y, width, [0., 0., 1., 1.], alpha);
        } else if matches!(button, Button::Horizontal | Button::Vertical) {
            let horizontal = matches!(button, Button::Horizontal);
            if self.pad.is_some() {
                let (i, u, v) = if horizontal { (14, 0.5, 1.) } else { (12, 1., 0.5) };
                self.glyph(i, x, y, width, [0., 0., u, v], alpha);
                self.glyph(i + 1, x, y, width, [1. - u, 1. - v, 1., 1.], alpha);
            } else {
                let [a, b] = if horizontal { [Button::Left, Button::Right] } else { [Button::Up, Button::Down] };
                self.keycap(x, y, size, a, alpha);
                self.keycap(x + 31. * size / 23., y, size, b, alpha);
            }
        } else {
            self.keycap(x, y, size, button, alpha);
        }
    }

    fn caption_gap(size: f64) -> f64 {
        if size >= 23. { 9. } else { 6. }
    }

    pub fn hint_width(&mut self, size: f64, button: Button<'_>, text: &str) -> f64 {
        let width = self.button_width(size, button);
        if text.is_empty() { width } else { width + Self::caption_gap(size) + self.width(size, text) }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hint(&mut self, x: f64, y: f64, align: f64, size: f64, button: Button<'_>, text: &str, color: Rgba) {
        let x = x - align * self.hint_width(size, button, text);
        let alpha = if button.dim() { 0.45 } else { 1. };
        self.button(x, y, size, button, alpha);
        if !text.is_empty() {
            let left = x + self.button_width(size, button) + Self::caption_gap(size);
            self.label(left, y, 0., size, text, opacity(color, alpha));
        }
    }

    // Reserve room for Resume before centring the separators so Pause and Replay leave
    // the skip controls in place. At small sizes, keep the dividers clear of the type.
    pub fn commands(&mut self, left: f64, right: f64, y: f64, groups: [&[(Button<'_>, &str)]; 3], prompts: Prompts) {
        let span = right - left;
        let (mut size, mut gaps, primary): (f64, [f64; 3], f64) = match prompts {
            Prompts::Lab => (21., [21., 21., 0.], 0.),
            Prompts::Match => (23., [0., 42., 32.], 124.),
        };
        let (extra, between) = loop {
            let [a, b, c] = groups.map(|g| g.iter().map(|&(button, t)| self.hint_width(size, button, t)).sum::<f64>());
            let pad = (primary - a).max(0.);
            let space = groups.iter().zip(gaps).map(|(g, gap)| (g.len() - 1) as f64 * gap).sum::<f64>();
            let between = (span - pad - a - b - c - space) / 2.;
            if between >= 36. || size <= 14. {
                break (pad, between);
            }
            if gaps[1] > 12. {
                gaps = gaps.map(|v| (v - 3.).max(0.));
            } else {
                size -= 1.;
            }
        };
        let mut x = left;
        for (i, group) in groups.into_iter().enumerate() {
            if i > 0 {
                self.rect(x + between / 2. - 1., y - 15., 2., 30., [0.105, 0.17, 0.28, 0.55]);
                x += between;
            }
            let color = if i == 1 { [0.50, 0.91, 0.87, 1.] } else { PAPER };
            for (j, &(button, text)) in group.iter().enumerate() {
                if j > 0 {
                    x += gaps[i];
                }
                self.hint(x, y, 0., size, button, text, color);
                x += self.hint_width(size, button, text);
            }
            if i == 0 {
                x += extra;
            }
        }
    }
}
