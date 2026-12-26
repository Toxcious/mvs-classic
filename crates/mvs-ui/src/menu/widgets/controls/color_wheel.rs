//! (the port's own) The colour wheel and brightness bar of a UI_ColorPicker's dropdown: their widgets, the colour as
//! hue, saturation and brightness, and their drawing. What the player does with them is the picker's
//! (color_picker.rs).

use std::sync::Arc;

use mvs_view::skins::custom_colour;

use super::{ist, wd};
use crate::bundle::Rgba;
use crate::element::MeshVertex;
use crate::menu::controller::Cx;
use crate::menu::list_look::{add, plain};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::palette_entry;
use crate::slate::{HAlign, Margin, Painted, Tree, VAlign, Vis, WidgetId};

/// The room the two take at the left of the dropdown.
pub const PANEL: [f64; 2] = [232.0, 284.0];
/// The wheel's box and the bar's in the panel (x, y, width, height).
const WHEEL_BOX: [f64; 4] = [14.0, 14.0, 208.0, 208.0];
const BAR_BOX: [f64; 4] = [14.0, 234.0, 208.0, 36.0];
/// The colours' own radius in the wheel's box: the rim and the marker need the rest.
const RADIUS: f64 = 94.0;
/// The bar's colours in its box: from each side, and their height.
const BAR_SIDE: f64 = 10.0;
const BAR_HEIGHT: f64 = 20.0;
const RIM: f64 = 3.0;
/// The bar's low end: a colour stays visible as an outline.
pub const MIN_BRIGHTNESS: f64 = 0.2;

const SECTORS: usize = 60;
const RINGS: usize = 8;
const WHITE: Rgba = [1.0; 4];
const DARK: Rgba = [0.004, 0.005, 0.012, 1.0];

/// A colour as the wheel and the bar show it: the hue in turns, the saturation and the brightness 0..1, of sRGB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

impl Hsv {
    fn srgb(self) -> [f64; 3] {
        let k = self.h.rem_euclid(1.0) * 6.0;
        [5.0, 3.0, 1.0].map(|n| {
            let q = (n + k) % 6.0;
            self.v * (1.0 - self.s * q.min(4.0 - q).clamp(0.0, 1.0))
        })
    }

    /// The colour binding it is saved as (`mvs_view::skins::custom_colour`).
    pub fn row(self) -> String {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0..=255")]
        let [r, g, b] = self.srgb().map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    fn linear(self) -> Rgba {
        let [r, g, b] = self.srgb().map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
        [r, g, b, 1.0]
    }

    /// From a linear colour.
    pub fn of(c: Rgba) -> Hsv {
        let [r, g, b] = [c[0], c[1], c[2]].map(|x| {
            let x = x.clamp(0.0, 1.0);
            if x <= 0.003_130_8 { x * 12.92 } else { x.powf(1.0 / 2.4) * 1.055 - 0.055 }
        });
        let v = r.max(g).max(b);
        let d = v - r.min(g).min(b);
        if d <= 0.0 {
            return Hsv { h: 0.0, s: 0.0, v };
        }
        let h = if v == r {
            (g - b) / d
        } else if v == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        Hsv { h: (h / 6.0).rem_euclid(1.0), s: d / v, v }
    }

    /// Its place on the wheel, the wheel's radius 1: red at the right, y down.
    fn place(self) -> [f64; 2] {
        let a = self.h * std::f64::consts::TAU;
        [self.s * a.cos(), self.s * a.sin()]
    }

    /// The colour at `at` on the wheel; a place outside it is its rim's. The middle keeps the hue. A colour darker
    /// than the bar goes takes the bar's low end.
    pub fn placed(self, at: [f64; 2]) -> Hsv {
        let s = at[0].hypot(at[1]);
        let h = if s > 1e-6 { (at[1].atan2(at[0]) / std::f64::consts::TAU).rem_euclid(1.0) } else { self.h };
        Hsv { h, s: s.min(1.0), v: self.v.max(MIN_BRIGHTNESS) }
    }

    pub fn moved(self, by: [f64; 2]) -> Hsv {
        let [x, y] = self.place();
        self.placed([x + by[0], y + by[1]])
    }

    /// Its place on the bar, 0..1.
    fn along(self) -> f64 {
        ((self.v - MIN_BRIGHTNESS) / (1.0 - MIN_BRIGHTNESS)).clamp(0.0, 1.0)
    }

    pub fn brightened(self, by: f64) -> Hsv {
        self.at_brightness(self.along() + by)
    }

    fn at_brightness(self, along: f64) -> Hsv {
        Hsv { v: MIN_BRIGHTNESS + (1.0 - MIN_BRIGHTNESS) * along.clamp(0.0, 1.0), ..self }
    }
}

/// The part the player moves something in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Wheel,
    Bar,
}

/// What a face was last drawn from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    at: [f64; 6],
    size: [f64; 2],
    colour: Hsv,
    focused: bool,
    held: bool,
}

/// The widgets.
#[derive(Debug)]
pub struct ColorWheel {
    /// Each part's picture and the interactor over it.
    faces: [WidgetId; 2],
    pub interactors: [WidgetId; 2],
    looks: [Option<Look>; 2],
}

impl ColorWheel {
    /// Made in `parent`, an Overlay, at its left.
    pub fn make(cx: &mut Cx<'_>, parent: WidgetId) -> ColorWheel {
        let room = plain(cx, "SizeBox", "ColorWheelRoom");
        {
            let x = wd(cx, room);
            x.w_override = PANEL[0];
            x.h_override = PANEL[1];
            x.h_align = HAlign::Left;
            x.v_align = VAlign::Top;
            x.vis = Vis::SelfHitTestInvisible;
        }
        add(cx, parent, room);
        let canvas = plain(cx, "CanvasPanel", "ColorWheelCanvas");
        wd(cx, canvas).vis = Vis::SelfHitTestInvisible;
        add(cx, room, canvas);
        let mut part = |face: &str, at: [f64; 4]| {
            let f = plain(cx, "Image", face);
            wd(cx, f).mesh = Some(Arc::default());
            let i = MenuView::create(cx, "UI_Interactor");
            if let Some(s) = ist(cx, i) {
                s.rate_limit = 0.0;
                s.rate_limited = false;
            }
            for w in [f, i] {
                let x = wd(cx, w);
                x.anchors = [0.0; 4];
                x.align = [0.0; 2];
                x.offsets = Margin { l: at[0], t: at[1], r: at[2], b: at[3] };
                x.auto_size = false;
                add(cx, canvas, w);
            }
            (f, i)
        };
        let (wheel, wheel_hit) = part("ColorWheel", WHEEL_BOX);
        let (bar, bar_hit) = part("BrightnessBar", BAR_BOX);
        ColorWheel { faces: [wheel, bar], interactors: [wheel_hit, bar_hit], looks: [None; 2] }
    }

    pub fn interactor(&self, part: Part) -> WidgetId {
        self.interactors[part as usize]
    }

    /// The colour the pointer picks in `part`.
    pub fn pointed(&self, tree: &Tree, part: Part, mouse: [f64; 2], colour: Hsv) -> Option<Hsv> {
        let p = tree.painted(self.faces[part as usize])?;
        let m = p.transform;
        let det = m[0] * m[3] - m[1] * m[2];
        if det == 0.0 {
            return None;
        }
        let [dx, dy] = [mouse[0] - m[4], mouse[1] - m[5]];
        let at = [(m[3] * dx - m[2] * dy) / det, (m[0] * dy - m[1] * dx) / det];
        Some(match part {
            Part::Wheel => colour.placed([0, 1].map(|k| (at[k] - p.size[k] / 2.0) / RADIUS)),
            Part::Bar => colour.at_brightness((at[0] - BAR_SIDE) / (p.size[0] - 2.0 * BAR_SIDE)),
        })
    }

    /// Both faces drawn again where something they show changed.
    pub fn draw(&mut self, cx: &mut Cx<'_>, colour: Hsv, held: Option<Part>) {
        for part in [Part::Wheel, Part::Bar] {
            let k = part as usize;
            let Some(p) = cx.view.tree().painted(self.faces[k]) else { continue };
            let focused = ist(cx, self.interactors[k]).is_some_and(|s| s.is_focused);
            let look = Look { at: p.transform, size: p.size, colour, focused, held: held == Some(part) };
            if self.looks[k] == Some(look) {
                continue;
            }
            self.looks[k] = Some(look);
            let rim = if focused { WHITE } else { palette_entry(cx, 7) };
            let mut d = Drawing::new(p);
            match part {
                Part::Wheel => d.wheel(look, rim),
                Part::Bar => d.bar(look, rim),
            }
            wd(cx, self.faces[k]).mesh = Some(Arc::new(d.quads));
        }
    }
}

/// Quads in a widget's own units, put where it was painted.
struct Drawing {
    at: Painted,
    /// A pixel in the widget's units: the width of a soft edge.
    px: f64,
    quads: Vec<[MeshVertex; 4]>,
}

impl Drawing {
    fn new(at: Painted) -> Drawing {
        let scale = at.transform[0].hypot(at.transform[1]);
        Drawing { at, px: if scale > 0.0 { 1.0 / scale } else { 1.0 }, quads: Vec::new() }
    }

    fn quad(&mut self, corners: [([f64; 2], Rgba); 4]) {
        let m = self.at.transform;
        self.quads.push(corners.map(|([x, y], color)| MeshVertex {
            pos: [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]],
            uv: [0.0; 2],
            color,
        }));
    }

    /// A band round `c` from radius `r0` to `r1`, stretched sideways by `wide` on each side.
    fn band(&mut self, c: [f64; 2], [r0, r1]: [f64; 2], [c0, c1]: [Rgba; 2], wide: f64) {
        let n = 40;
        let at = |k: usize, r: f64| {
            let a = (k as f64 + 0.5) / n as f64 * std::f64::consts::TAU;
            [c[0] + r * a.cos() + wide.copysign(a.cos()), c[1] + r * a.sin()]
        };
        for k in 0..n {
            self.quad([(at(k, r0), c0), (at(k + 1, r0), c0), (at(k, r1), c1), (at(k + 1, r1), c1)]);
        }
    }

    /// A band with soft edges.
    fn ring(&mut self, c: [f64; 2], [r0, r1]: [f64; 2], color: Rgba, wide: f64) {
        let clear = [color[0], color[1], color[2], 0.0];
        let px = self.px;
        if r0 > 0.0 {
            self.band(c, [r0 - px, r0], [clear, color], wide);
        }
        self.band(c, [r0, r1], [color; 2], wide);
        self.band(c, [r1, r1 + px], [color, clear], wide);
    }

    /// The marker: the colour in a white ring with a dark one round it, larger while it is held.
    fn marker(&mut self, c: [f64; 2], colour: Hsv, held: bool) {
        let r = if held { 11.0 } else { 8.0 };
        self.ring(c, [0.0, r + 4.0], DARK, 0.0);
        self.ring(c, [0.0, r + 2.5], WHITE, 0.0);
        self.ring(c, [0.0, r], colour.linear(), 0.0);
    }

    fn wheel(&mut self, look: Look, rim: Rgba) {
        let c = look.size.map(|x| x / 2.0);
        self.ring(c, [0.0, RADIUS + RIM], rim, 0.0);
        let corner = |ring: usize, sector: usize| {
            let colour = Hsv {
                h: sector as f64 / SECTORS as f64,
                s: ring as f64 / RINGS as f64,
                v: look.colour.v.max(MIN_BRIGHTNESS),
            };
            let [x, y] = colour.place();
            ([c[0] + RADIUS * x, c[1] + RADIUS * y], colour.linear())
        };
        for r in 0..RINGS {
            for s in 0..SECTORS {
                self.quad([corner(r, s), corner(r, s + 1), corner(r + 1, s), corner(r + 1, s + 1)]);
            }
        }
        let [x, y] = look.colour.place();
        self.marker([c[0] + RADIUS * x, c[1] + RADIUS * y], look.colour, look.held);
    }

    fn bar(&mut self, look: Look, rim: Rgba) {
        let [w, h] = look.size;
        let (x0, x1) = (BAR_SIDE, w - BAR_SIDE);
        let (y0, y1) = ((h - BAR_HEIGHT) / 2.0, (h + BAR_HEIGHT) / 2.0);
        let mut rect = |[l, t, r, b]: [f64; 4], a: Rgba, z: Rgba| {
            self.quad([([l, t], a), ([r, t], z), ([l, b], a), ([r, b], z)]);
        };
        rect([x0 - RIM, y0 - RIM, x1 + RIM, y1 + RIM], rim, rim);
        rect([x0, y0, x1, y1], look.colour.at_brightness(0.0).linear(), look.colour.at_brightness(1.0).linear());
        self.marker([x0 + (x1 - x0) * look.colour.along(), h / 2.0], look.colour, look.held);
    }
}

/// The colour a binding shows on the wheel: a row's UI colour or the player's own.
pub fn of_binding(cx: &Cx<'_>, row: &str) -> Option<Hsv> {
    cx.view.palette().get(row).copied().or_else(|| custom_colour(row)).map(Hsv::of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_and_its_saved_name_are_the_same_colour() {
        for row in ["#FF0000", "#00FF00", "#0000FF", "#2FD84A", "#D84A2F", "#4A2FD8", "#808080", "#FFFFFF", "#333333"] {
            let hsv = Hsv::of(custom_colour(row).unwrap());
            assert_eq!(hsv.row(), row);
            let again = hsv.placed(hsv.place());
            assert_eq!(again.row(), row, "at its own place on the wheel");
        }
    }

    #[test]
    fn the_wheel_stops_at_its_rim_and_the_bar_at_its_ends() {
        let red = Hsv { h: 0.0, s: 1.0, v: 1.0 };
        assert_eq!(red.moved([3.0, 0.0]), red);
        // the middle keeps the hue to go on from
        let green = Hsv { h: 1.0 / 3.0, s: 1.0, v: 1.0 };
        let [x, y] = green.place();
        let grey = green.moved([-x, -y]);
        assert!(grey.s < 1e-6 && (grey.h - green.h).abs() < 1e-6, "{grey:?}");
        assert_eq!(red.brightened(-5.0).v, MIN_BRIGHTNESS);
        assert_eq!(red.brightened(5.0).v, 1.0);
        // no black outline from the wheel
        assert_eq!(Hsv::default().moved([0.5, 0.0]).v, MIN_BRIGHTNESS);
    }
}
