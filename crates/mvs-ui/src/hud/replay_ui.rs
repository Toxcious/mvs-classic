//! The Lab and saved replays share the same scale, type, prompts and playback strip.
//! Positions are in a 1600 x 900 frame. A wider screen gains room on the sides.
mod buttons;
pub(super) use buttons::{Button, Prompts};

use super::lab_review::PadNames;
use crate::bundle::{Bundle, Rgba};
use crate::element::{BoxEl, DrawEffects, Element, ElementList, MeshEl, MeshVertex, PaintGeometry, TextEl};
use crate::text::{FontInfo, Fonts};

pub(super) const INK: Rgba = [0.004, 0.007, 0.021, 1.];
pub(super) const PAPER: Rgba = [0.905, 1., 0.956, 1.];
pub(super) const ICE: Rgba = [0.381, 1., 0.871, 1.];
pub(super) const GOLD: Rgba = [1., 0.738, 0.021, 1.];
pub(super) const TRACK: Rgba = [0.053, 0.107, 0.191, 1.];

pub(super) fn unit([w, h]: [u32; 2]) -> f64 {
    (f64::from(w) / 1600.).min(f64::from(h) / 900.).max(1. / 1600.)
}

pub(super) struct Paint<'a> {
    pub w: f64,
    pub h: f64,
    scale: f64,
    layer: i32,
    menu: &'a Bundle,
    fonts: &'a mut Fonts,
    list: &'a mut ElementList,
    pad: Option<PadNames>,
}

impl<'a> Paint<'a> {
    pub fn new(
        size: [u32; 2],
        layer: i32,
        menu: &'a Bundle,
        fonts: &'a mut Fonts,
        list: &'a mut ElementList,
        pad: Option<PadNames>,
    ) -> Self {
        let scale = unit(size);
        let [w, h] = size.map(|n| f64::from(n) / scale);
        Self { w, h, scale, layer, menu, fonts, list, pad }
    }

    fn push(&mut self, element: Element) {
        self.list.push(self.layer, None, DrawEffects::NONE, element);
    }

    fn geometry(&self, x: f64, y: f64, w: f64, h: f64) -> PaintGeometry {
        let s = self.scale;
        PaintGeometry { size: [w * s, h * s], transform: [1., 0., 0., 1., x * s, y * s] }
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: Rgba) {
        if w > 0. && h > 0. {
            self.push(Element::Box(BoxEl { geometry: self.geometry(x, y, w, h), tint: color, ..Default::default() }));
        }
    }

    pub fn strip(&mut self, x: f64, y: f64, w: f64, h: f64, color: Rgba) {
        let mut geometry = self.geometry(x + 0.08 * h, y, w, h);
        geometry.transform[2] = -0.16;
        self.push(Element::Box(BoxEl { geometry, tint: color, ..Default::default() }));
    }

    pub fn icon(&mut self, x: f64, y: f64, size: f64, name: &str, tint: Rgba) {
        if let Some(t) = self.menu.textures.get(name) {
            let geometry = self.geometry(x - size / 2., y - size / 2., size, size);
            self.push(Element::Box(BoxEl {
                geometry,
                texture: Some(t.entry().to_owned()),
                tint,
                uv: [0., 0., 1., 1.],
                ..Default::default()
            }));
        }
    }

    fn font(&self, size: f64, clock: bool) -> FontInfo {
        let face = if clock { "Norms-ExtraBoldItalic" } else { "Title" };
        // Slate's point size is integral. Measure the same strike we paint.
        FontInfo { typeface: face.into(), size: (size * self.scale * 0.75).round().max(1.), ..Default::default() }
    }

    pub fn width(&mut self, size: f64, text: &str) -> f64 {
        self.fonts.measure(&self.font(size, false), text, 1.).width / self.scale
    }

    pub fn number_width(&mut self, size: f64, text: &str) -> f64 {
        self.fonts.measure(&self.font(size, true), text, 1.).width / self.scale
    }

    pub fn label(&mut self, x: f64, y: f64, align: f64, size: f64, text: &str, color: Rgba) {
        self.outlined(x, y, align, size, text, color, 0., false);
    }

    pub fn number(&mut self, x: f64, y: f64, align: f64, size: f64, text: &str, color: Rgba) {
        self.outlined(x, y, align, size, text, color, 0., true);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn outlined(
        &mut self,
        x: f64,
        y: f64,
        align: f64,
        size: f64,
        text: &str,
        color: Rgba,
        outline: f64,
        clock: bool,
    ) {
        let s = self.scale;
        let mut info = self.font(size, clock);
        info.outline = (outline * s).round();
        let m = self.fonts.measure(&info, text, 1.);
        let geometry = PaintGeometry {
            size: [m.width, m.height],
            transform: [1., 0., 0., 1., (x * s - align * m.width - m.fill_x).round(), (y * s - m.height / 2.).round()],
        };
        let run = self.fonts.shape(&info, text, 1.);
        let label = TextEl { geometry, run, color, outline_color: INK, material: None };
        if outline > 0. {
            let mut shadow = label.clone();
            shadow.geometry.transform[5] += (2. * s).round();
            shadow.color = INK;
            self.push(Element::Text(shadow));
        }
        self.push(Element::Text(label));
    }

    fn vertex(&self, x: f64, y: f64, color: Rgba) -> MeshVertex {
        MeshVertex { pos: [x * self.scale, y * self.scale], color, ..Default::default() }
    }

    fn mesh(&mut self, quads: Vec<[MeshVertex; 4]>) {
        self.push(Element::Mesh(MeshEl { tint: [1.; 4], quads: quads.into(), ..Default::default() }));
    }

    fn triangle(&mut self, [a, b, c]: [[f64; 2]; 3], color: Rgba) {
        self.mesh(vec![[a, b, c, c].map(|[x, y]| self.vertex(x, y, color))]);
    }

    pub fn wings(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let stops = [(0., 0.), (0.12, 0.6), (0.33, 0.86), (0.5, 0.98), (0.67, 0.86), (0.88, 0.6), (1., 0.)];
        let at = |(u, a), dy| self.vertex(x + (u - 0.5) * w, y + dy, [0.007, 0.01, 0.026, a]);
        self.mesh(stops.windows(2).map(|p| [at(p[0], 0.), at(p[1], 0.), at(p[0], h), at(p[1], h)]).collect());
    }

    pub fn backdrop(&mut self, height: f64) {
        let top = self.h - height;
        let night = |a| [0.0034, 0.0097, 0.0296, a];
        let stops = if height >= 250. {
            [(0., night(0.)), (0.15, night(0.5)), (0.3, night(1.)), (0.56, [0.004, 0.011, 0.032, 1.])]
        } else {
            [(0., night(0.)), (0.14, night(0.21)), (0.33, night(0.76)), (0.42, night(1.))]
        };
        let mut quads = Vec::with_capacity(2400);
        let edge = |(v, c)| [self.vertex(0., top + v * height, c), self.vertex(self.w, top + v * height, c)];
        let [mut left, mut right] = edge(stops[0]);
        for stop in stops[1..].iter().copied().chain([(1., [0.0065, 0.0194, 0.053, 1.])]) {
            let [l, r] = edge(stop);
            quads.push([left, right, l, r]);
            [left, right] = [l, r];
        }
        // A single mesh for both halftone edges. The dots fade before they reach the type.
        for col in 0..44 {
            let dx = 4. + f64::from(col) * 8.;
            let color = [0.007, 0.25, 0.67, 0.16 * (1. - dx / 352.)];
            for x in [dx, self.w - dx] {
                let mut y = self.h - 4.;
                while y > top + 0.18 * height {
                    quads.push(
                        [[x - 1.9, y], [x, y - 1.9], [x, y + 1.9], [x + 1.9, y]].map(|[u, v]| self.vertex(u, v, color)),
                    );
                    y -= 8.;
                }
            }
        }
        self.mesh(quads);
    }

    pub fn diamond(&mut self, x: f64, y: f64, color: Rgba) {
        self.mesh(
            [(12., color), (10.5, INK), (7.7, color)]
                .map(|(r, c)| [[x - r, y], [x, y - r], [x, y + r], [x + r, y]].map(|[u, v]| self.vertex(u, v, c)))
                .into(),
        );
    }

    pub fn dot(&mut self, x: f64, y: f64) {
        use std::f64::consts::TAU;
        let mut quads = Vec::with_capacity(32);
        for (r, color) in [(8., [1., 0.68, 0.72, 1.]), (5., [1., 0.053, 0.087, 1.])] {
            let point = |i| {
                let angle = f64::from(i) * TAU / 16.;
                self.vertex(x + r * angle.cos(), y + r * angle.sin(), color)
            };
            let mid = self.vertex(x, y, color);
            for i in 0..16 {
                let end = point(i + 1);
                quads.push([mid, point(i), end, end]);
            }
        }
        self.mesh(quads);
    }

    pub fn status(&mut self, x: f64, y: f64, paused: bool, text: &str, rate: &str, size: f64) {
        let w = size - 8.;
        if paused {
            let bar = (w / 3.).round();
            for dx in [0., w - bar] {
                self.rect(x + dx, y - w * 0.6, bar, w * 1.2, ICE);
            }
        } else {
            self.triangle([[x, y - w * 0.65], [x + w, y], [x, y + w * 0.65]], ICE);
        }
        let start = x + w + 10.;
        self.label(start, y, 0., size, text, ICE);
        let tag = start + 11. + self.width(size, text);
        self.rate(tag, y, rate);
    }

    pub fn rate(&mut self, x: f64, y: f64, text: &str) {
        let w = self.width(23., text) + 16.;
        self.strip(x, y - 15., w, 30., [0.36, 0.8, 0.96, 0.18]);
        self.label(x + w / 2., y, 0.5, 23., text, [1.; 4]);
    }

    fn pin(&mut self, x: f64, y: f64, height: f64, bottom: f64, width: f64, color: Rgba) {
        let top = y - height / 2.;
        self.rect(x - 4.5, top - 2., 9., height + 4., INK);
        self.rect(x - 2.5, top, 5., height, color);
        self.triangle([[x - 8., bottom - 1.], [x + 8., bottom - 1.], [x, bottom + 7.]], color);
        self.strip(x - width / 2., bottom - 33., width, 33., color);
    }

    pub fn time_marker(&mut self, x: f64, y: f64, text: &str, held: bool) {
        let (size, color) = if held { (21., GOLD) } else { (24., [1.; 4]) };
        let width = (self.number_width(size, text) + 20.).max(80.);
        self.pin(x, y, 30., y - 15., width, color);
        self.number(x, y - 31.5, 0.5, size, text, INK);
    }

    pub fn frame_marker(&mut self, x: f64, y: f64, label: &str, frame: &str) {
        let width = self.width(20., label) + 9. + self.number_width(25., frame);
        self.pin(x, y, 34., y - 17., width + 32., [1.; 4]);
        self.label(x - width / 2., y - 33.5, 0., 20., label, INK);
        self.number(x + width / 2., y - 34., 1., 25., frame, INK);
    }

    pub fn stripes(&mut self, from: f64, to: f64, y: f64, h: f64) {
        let slant = h * 0.58;
        let mut x = from.min(to);
        let mut quads = Vec::new();
        let color = [GOLD[0], GOLD[1], GOLD[2], 0.3];
        while x + slant + 4. <= from.max(to) {
            quads.push(
                [[x + slant, y], [x + slant + 4., y], [x, y + h], [x + 4., y + h]]
                    .map(|[u, v]| self.vertex(u, v, color)),
            );
            x += 9.;
        }
        if !quads.is_empty() {
            self.mesh(quads);
        }
    }

    pub fn warning(&mut self, x: f64, y: f64, text: &str) {
        let w = self.width(20., text) + 60.;
        self.strip(x - w, y - 19., w, 38., INK);
        self.icon(x - w + 23., y, 24., "ui_icons_warning", GOLD);
        self.label(x - 15., y, 1., 20., text, GOLD);
    }
}
