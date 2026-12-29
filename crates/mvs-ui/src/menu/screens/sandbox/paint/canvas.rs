//! Lab Tools paint operations on the same Slate list as the match HUD.

mod shapes;

use super::{Bundle, ElementList, Fonts, Rect};
use crate::bundle::Rgba;
use crate::element::{BlurEl, BoxEl, DrawEffects, Element, MaterialEl, MeshEl, MeshVertex, PaintGeometry, TextEl};
pub(super) use crate::menu::screens::stage_select::tree::{FACE, FACE_NAME, alpha, col, pt};
use crate::text::FontInfo;

pub(super) const BOLD: &str = "Norms-Bold";
pub(super) const MEDIUM: &str = "NormsCond-Medium";
pub(super) const PAPER: u32 = 0xeffdf9;
pub(super) const SUN: u32 = 0xffda29;
pub(super) const MINT: u32 = 0xa2ffef;
pub(super) const CYAN: u32 = 0x71c2ca;
pub(super) const INK: u32 = 0x121831;
pub(super) const ITEM: u32 = 0x293b56;
pub(super) const LINE: u32 = 0x3b4860;

pub(super) fn inset([x, y, w, h]: Rect, amount: f64) -> Rect {
    [x + amount, y + amount, w - 2. * amount, h - 2. * amount]
}

pub(super) struct Frame {
    scale: f64,
    origin: [f64; 2],
}

impl Frame {
    pub fn new(size: [f32; 2]) -> Self {
        let [w, h] = size.map(f64::from);
        let scale = (w / 1600.).min(h / 900.).max(1. / 1600.);
        Self { scale, origin: [w / 2. - 800. * scale, h / 2. - 450. * scale] }
    }

    pub fn local(&self, [x, y]: [f32; 2]) -> [f64; 2] {
        [(f64::from(x) - self.origin[0]) / self.scale, (f64::from(y) - self.origin[1]) / self.scale]
    }

    fn pos(&self, x: f64, y: f64) -> [f64; 2] {
        [self.origin[0] + x * self.scale, self.origin[1] + y * self.scale]
    }

    fn geometry(&self, [x, y, w, h]: Rect) -> PaintGeometry {
        let [left, top] = self.pos(x, y);
        PaintGeometry { size: [w * self.scale, h * self.scale], transform: [1., 0., 0., 1., left, top] }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Prompt {
    Primary,
    Stage,
}

pub(super) struct Canvas<'a> {
    pub bundle: &'a Bundle,
    pub pad: bool,
    pub sony: bool,
    frame: Frame,
    fonts: &'a mut Fonts,
    list: &'a mut ElementList,
    layer: i32,
    clip: Option<Rect>,
}

impl<'a> Canvas<'a> {
    pub fn new(
        size: [f32; 2],
        bundle: &'a Bundle,
        fonts: &'a mut Fonts,
        list: &'a mut ElementList,
        pad: bool,
        sony: bool,
    ) -> Self {
        let layer = list.elements.iter().map(|p| p.layer).max().unwrap_or_default().saturating_add(1);
        Self { bundle, pad, frame: Frame::new(size), fonts, list, layer, clip: None, sony }
    }

    pub fn viewport(&self) -> Rect {
        let [x, y] = self.frame.local([0., 0.]);
        [x, y, 1600. - 2. * x, 900. - 2. * y]
    }

    pub fn clip(&mut self, r: Option<Rect>) {
        self.clip = r.map(|[x, y, w, h]| {
            let [l, t] = self.frame.pos(x, y);
            let [r, b] = self.frame.pos(x + w, y + h);
            [l, t, r, b]
        });
    }

    fn push(&mut self, e: Element) {
        self.list.push(self.layer, self.clip, DrawEffects::NONE, e);
    }

    pub fn backdrop(&mut self) {
        let geometry = self.frame.geometry(self.viewport());
        self.push(Element::Blur(BlurEl { geometry, strength: 7. }));
        self.fill(self.viewport(), alpha(col(0x04091f), 0.79));
    }

    pub fn fill(&mut self, r: Rect, tint: Rgba) {
        self.push(Element::Box(BoxEl { geometry: self.frame.geometry(r), tint, ..Default::default() }));
    }

    pub fn rect(&mut self, r: Rect, color: u32) {
        self.fill(r, col(color));
    }

    pub fn frame(&mut self, [x, y, w, h]: Rect, d: f64, color: u32) {
        for r in [[x, y, w, d], [x, y + h - d, w, d], [x, y + d, d, h - 2. * d], [x + w - d, y + d, d, h - 2. * d]] {
            self.rect(r, color);
        }
    }

    pub fn focus(&mut self, r: Rect) {
        self.frame(inset(r, -4.), 3., 0xecfff6);
    }

    pub fn package_portrait(&mut self, r: Rect, key: &str) -> bool {
        #[cfg(feature = "custom-fighters")]
        if mvs_data::is_package_key(key) || self.list.lab_portraits.contains_key(key) {
            let g = self.frame.geometry(r);
            self.push(crate::lab_body::portrait(&g, key, 1., self.list.lab_portraits.get(key), true));
            return true;
        }
        #[cfg(not(feature = "custom-fighters"))]
        let _ = (r, key);
        false
    }

    pub fn local(&self, p: [f32; 2]) -> [f64; 2] {
        self.frame.local(p)
    }

    pub fn picture(&self, name: &str) -> Option<&str> {
        let name = if self.sony {
            match name {
                "XB-Icon-A" => "PS-Icon-X",
                "XB-Icon-LB" => "PS-Icon-L1",
                "XB-Icon-RB" => "PS-Icon-R1",
                "XB-Icon-B" => "PS-Icon-CIRCLE",
                "XB-Icon-X" => "PS-Icon-SQUARE",
                "XB-Icon-Y" => "PS-Icon-TRIANGLE",
                "XB-Icon-LT" => "PS-Icon-L2",
                "XB-Icon-RT" => "PS-Icon-R2",
                "XB-Icon-LEFT-STICK-BUTTON" => "PS-Icon-L3",
                "XB-Icon-RIGHT-STICK-BUTTON" => "PS-Icon-R3",
                "XB-Icon-LEFT-STICK" => "PS-Icon-LEFT-STICK",
                "XB-Icon-DPAD-UP" => "PS_DualSense_Icon_DPad_Up",
                "XB-Icon-DPAD-DOWN" => "PS_DualSense_Icon_DPad_Down",
                "XB-Icon-DPAD-LEFT" => "PS_DualSense_Icon_DPad_Left",
                "XB-Icon-DPAD-RIGHT" => "PS_DualSense_Icon_DPad_Right",
                "XB-Icon-VIEW" => "PS_Dualsense_Icon_Touchpad",
                "XB-Icon-MENU" => "PS_DualSense_Icon_Options",
                _ => name,
            }
        } else {
            name
        };
        self.bundle
            .textures
            .get(name)
            .map(|t| t.entry())
            .filter(|s| !s.is_empty())
            .or_else(|| self.bundle.result_art.get(name).map(String::as_str))
    }

    /// Rotate all parts of an icon about one pivot, including the pad's separate arrow and base.
    pub(super) fn turned_icon(&mut self, r: Rect, turns: u8, paint: impl FnOnce(&mut Self)) {
        let start = self.list.elements.len();
        paint(self);
        if turns == 0 {
            return;
        }
        let [x, y, w, h] = r;
        let [cx, cy] = self.frame.pos(x + w * 0.5, y + h * 0.5);
        for p in &mut self.list.elements[start..] {
            if let Element::Box(el) = &mut p.element {
                for _ in 0..turns {
                    let [a, b, c, d, u, v] = el.geometry.transform;
                    el.geometry.transform = [-b, a, -d, c, cx - (v - cy), cy + (u - cx)];
                }
            }
        }
    }

    pub fn icon(&mut self, r: Rect, name: &str, color: u32) {
        self.image(r, name, col(color), [0., 0., 1., 1.]);
    }

    pub fn image(&mut self, r: Rect, name: &str, tint: Rgba, uv: Rect) {
        if let Some(texture) = self.picture(name).map(str::to_owned) {
            self.push(Element::Box(BoxEl {
                geometry: self.frame.geometry(r),
                texture: Some(texture),
                tint,
                uv,
                ..Default::default()
            }));
        }
    }

    /// The results portraits end partway down the legs. Feather the cut edge
    /// into the middle of the ring, keeping the portrait opaque over its far rim.
    pub fn ghost_image(&mut self, area: Rect, name: &str, tint: Rgba) {
        if !name.starts_with("FullPortrait_") {
            self.symbol(area, name, tint);
            return;
        }
        let Some(texture) = self.picture(name).map(str::to_owned) else { return };
        let [x, y, w, h] = area;
        let edge = 1. - (8. / h).min(0.13);
        let row = |v, opacity| {
            [0., 1.].map(|u| MeshVertex {
                pos: self.frame.pos(x + w * u, y + 3. + h * v),
                uv: [u, v],
                color: [1., 1., 1., opacity],
            })
        };
        let [a, b] = row(0., 1.);
        let [c, d] = row(edge, 1.);
        let [e, f] = row(1., 0.);
        self.push(Element::Mesh(MeshEl {
            texture: Some(texture),
            tint,
            quads: vec![[a, b, c, d], [c, d, e, f]].into(),
            #[cfg(feature = "custom-fighters")]
            lab_atlas: None,
        }));
    }

    /// The imported rocket points diagonally up and right. Rotate about
    /// its center for Bugs' vertical shot.
    pub(super) fn up_rocket(&mut self, r: Rect, tint: Rgba) {
        let Some(texture) = self.picture("UI_AbilityIcons_Bugs_Rocket").map(str::to_owned) else { return };
        let mut geometry = self.frame.geometry(r);
        let [w, h] = geometry.size;
        let [_, _, _, _, x, y] = geometry.transform;
        let (s, c) = (-40_f64).to_radians().sin_cos();
        geometry.transform = [c, s, -s, c, x + (w - c * w + s * h) * 0.5, y + (h - s * w - c * h) * 0.5];
        self.push(Element::Box(BoxEl {
            geometry,
            texture: Some(texture),
            tint,
            uv: [0., 0., 1., 1.],
            ..Default::default()
        }));
    }

    /// UI_IGv3_State SetParams, with a full gauge for the effect selector.
    pub fn state_icon(&mut self, r: Rect, state: &str) -> bool {
        self.tinted_state_icon(r, state, [1.; 4])
    }

    pub(super) fn tinted_state_icon(&mut self, r: Rect, state: &str, tint: Rgba) -> bool {
        let Some(path) = self.bundle.material_path(&format!("MI_State_{state}")) else { return false };
        let mut material = crate::slate::Mid::of(path);
        material.set_vector("FillColor", [1.; 4]);
        material.set_vector("BackgroundColor", [1., 1., 1., 0.6]);
        material.set_scalar("Percentage", 1.);
        self.push(Element::Material(MaterialEl {
            geometry: self.frame.geometry(r),
            material,
            tint,
            image: [70.; 2],
            ..Default::default()
        }));
        true
    }

    pub fn vertex(&self, x: f64, y: f64, color: Rgba) -> MeshVertex {
        MeshVertex { pos: self.frame.pos(x, y), color, ..Default::default() }
    }

    pub fn mesh(&mut self, quads: Vec<[MeshVertex; 4]>) {
        if !quads.is_empty() {
            self.push(Element::Mesh(MeshEl { tint: [1.; 4], quads: quads.into(), ..Default::default() }));
        }
    }

    pub fn gradient(&mut self, [x, y, w, h]: Rect, [tl, tr, bl, br]: [Rgba; 4]) {
        self.mesh(vec![[
            self.vertex(x, y, tl),
            self.vertex(x + w, y, tr),
            self.vertex(x, y + h, bl),
            self.vertex(x + w, y + h, br),
        ]]);
    }

    pub fn slant(&mut self, [x, y, w, h]: Rect, dx: f64, color: u32) {
        self.quad([[x + dx, y], [x + w + dx, y], [x - dx, y + h], [x + w - dx, y + h]], col(color));
    }

    /// The dots all share one mesh and draw call. Fade the card texture behind type.
    pub fn dots(
        &mut self,
        [x, y, w, h]: Rect,
        pitch: f64,
        right: impl Fn(f64) -> f64,
        opacity: impl Fn(f64, f64) -> f64,
    ) {
        // A fractional dot pitch alternates light and dark columns at 720p.
        let pixels = (pitch * self.frame.scale).round().max(1.);
        let pitch = pixels / self.frame.scale;
        let r = (pixels * 0.44).round().max(1.) / (2. * self.frame.scale);
        let mut quads = Vec::with_capacity((w * h / (pitch * pitch)) as usize);
        let tint = col(0x080b2b);
        let mut dy = pitch / 2.;
        while dy + r <= h {
            let mut dx = pitch / 2.;
            let stop = right(dy).min(w) - r;
            while dx < stop {
                let color = alpha(tint, opacity(dx / w, dy / h));
                let (u, v) = (x + dx, y + dy);
                quads.push(
                    [[u - r, v - r], [u + r, v - r], [u - r, v + r], [u + r, v + r]]
                        .map(|[a, b]| self.vertex(a, b, color)),
                );
                dx += pitch;
            }
            dy += pitch;
        }
        self.mesh(quads);
    }

    fn font(&self, face: &str, size: f64) -> FontInfo {
        FontInfo { typeface: face.into(), size: pt(size * self.frame.scale).round().max(1.), ..Default::default() }
    }

    pub fn width(&mut self, size: f64, text: &str) -> f64 {
        self.fonts.measure(&self.font(FACE, size), text, 1.).width / self.frame.scale
    }

    /// Center the visible digits. The italic face has unequal side bearings and
    /// the line box includes room below the baseline that numbers never use.
    pub fn marker_number(&mut self, x: f64, y: f64, number: usize) {
        let digits = number.to_string();
        let run = self.fonts.shape(&self.font(FACE, 17.), &digits, 1.);
        let Some([l, t, r, b]) = run
            .glyphs
            .iter()
            .map(|g| {
                let entry = self.fonts.glyph(g.atlas);
                let x = g.x + f64::from(entry.offset[0]);
                let y = g.y - f64::from(entry.offset[1]);
                [x, y, x + f64::from(entry.rect[2]), y + f64::from(entry.rect[3])]
            })
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
        else {
            return;
        };
        let w = (19. + 8. * (digits.len() - 1) as f64).max((r - l) / self.frame.scale + 8.);
        let plate = [x - w / 2., y - 10., w, 20.];
        self.slant(inset(plate, -1.6), 1.8, INK);
        self.slant(plate, 1.6, SUN);
        let [cx, cy] = self.frame.pos(x, y);
        let geometry = PaintGeometry {
            size: [r - l, b - t],
            transform: [1., 0., 0., 1., (cx - (l + r) / 2.).round(), (cy - (t + b) / 2.).round()],
        };
        self.push(Element::Text(TextEl { geometry, run, color: col(INK), ..Default::default() }));
    }

    /// A free-standing caption over the stage, with the same stroke and drop as the replay clock.
    pub fn stage_caption(&mut self, [x, y, w, h]: Rect, size: f64, title: &str, color: u32) {
        let scale = self.frame.scale;
        let mut info = self.font(FACE, size);
        info.outline = (2.5 * scale).round().max(1.);
        let m = self.fonts.measure(&info, title, 1.);
        let fit = (w * scale / m.width.max(1.)).min(1.);
        let [center, mid] = self.frame.pos(x + w / 2., y + h / 2.);
        let left = center - m.width * fit / 2.;
        let geometry = PaintGeometry {
            size: [m.width, m.height],
            transform: [fit, 0., 0., 1., (left - m.fill_x).round(), (mid - m.height / 2.).round()],
        };
        let run = self.fonts.shape(&info, title, 1.);
        let label = TextEl { geometry, run, color: col(color), outline_color: col(INK), material: None };
        let mut shadow = label.clone();
        shadow.geometry.transform[5] += (2. * scale).round();
        shadow.color = col(INK);
        self.push(Element::Text(shadow));
        self.push(Element::Text(label));
    }

    /// A single line. Fit long fighter and preset names inside the control they belong to.
    pub fn text(&mut self, [x, y, w, h]: Rect, text: &str, face: &str, size: f64, color: u32, align: f64) {
        let info = self.font(face, size);
        let max = w * self.frame.scale;
        if max <= 0. || text.is_empty() {
            return;
        }
        let mut line: String = text.chars().take(180).map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
        let mut m = self.fonts.measure(&info, &line, 1.);
        if m.width > max * 1.35 {
            let chars: Vec<_> = line.chars().collect();
            let (mut lo, mut hi) = (0, chars.len());
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let candidate: String = chars[..mid].iter().chain([&'…']).collect();
                if self.fonts.measure(&info, &candidate, 1.).width <= max * 1.15 { lo = mid } else { hi = mid - 1 }
            }
            line = chars[..lo].iter().chain([&'…']).collect();
            m = self.fonts.measure(&info, &line, 1.);
        }
        let [left, mid] = self.frame.pos(x, y + h / 2.);
        let fit = (max / m.width.max(1.)).min(1.);
        let left = (left + align * (max - m.width * fit) - m.fill_x).round();
        let geometry = PaintGeometry {
            size: [m.width, m.height],
            transform: [fit, 0., 0., 1., left, (mid - m.height / 2.).round()],
        };
        let run = self.fonts.shape(&info, &line, 1.);
        self.push(Element::Text(TextEl { geometry, run, color: col(color), ..Default::default() }));
    }

    pub fn label(&mut self, r: Rect, text: &str, size: f64, color: u32, align: f64) {
        self.text(r, &text.to_uppercase(), FACE, size, color, align);
    }

    /// Keep a long custom fighter name readable by wrapping the complete sentence.
    pub fn summary(&mut self, r: Rect, parts: &[String; 4]) {
        let [mut x, y, w, h] = r;
        let runs = std::array::from_fn::<_, 4, _>(|i| {
            let (face, color) = if i % 2 == 0 { (BOLD, PAPER) } else { (MEDIUM, 0xc7dce5) };
            let info = self.font(face, 19.);
            let width = self.fonts.measure(&info, &parts[i], 1.).width / self.frame.scale;
            (width, face, color)
        });
        if runs.iter().map(|run| run.0).sum::<f64>() > w {
            return self.note(r, &parts.concat(), 19., 0.);
        }
        for (part, (width, face, color)) in parts.iter().zip(runs) {
            self.text([x, y, width, h], part, face, 19., color, 0.);
            x += width;
        }
    }

    pub fn note(&mut self, [x, y, w, h]: Rect, message: &str, size: f64, align: f64) {
        let info = self.font(MEDIUM, size);
        let max = w * self.frame.scale;
        let mut lines = vec![String::new()];
        for word in message.split_whitespace().take(100) {
            let n = lines.len() - 1;
            let next = if lines[n].is_empty() { word.to_owned() } else { format!("{} {word}", lines[n]) };
            if n + 1 < (h / (size * 1.15)).floor() as usize && self.fonts.measure(&info, &next, 1.).width > max {
                lines.push(word.to_owned());
            } else {
                lines[n] = next;
            }
        }
        let pitch = size * 1.2;
        let mut top = y + (h - lines.len() as f64 * pitch) * 0.5;
        for line in lines {
            self.text([x, top, w, pitch], &line, MEDIUM, size, 0xc7dce5, align);
            top += pitch;
        }
    }

    pub fn stage_icon(&mut self, [x, y, w, h]: Rect, name: &str, color: u32) {
        for i in 0..8 {
            let (s, c) = (std::f64::consts::FRAC_PI_4 * f64::from(i)).sin_cos();
            self.icon([x + 2. * c, y + 2. * s, w, h], name, INK);
        }
        self.icon([x, y, w, h], name, color);
    }

    /// The face button letters are transparent in the imported glyphs.
    pub fn stage_button(&mut self, r: Rect, name: &str) {
        let [x, y, w, h] = r;
        let (cx, cy) = (x + w / 2., y + h / 2.);
        let radius = w / 2. + 2.;
        self.disc(cx, cy, radius, INK);
        self.icon(r, name, 0xffffff);
    }

    pub fn keycap(&mut self, r: Rect, key: &str, primary: bool) {
        if primary {
            let [x, y, w, h] = r;
            self.rect([x, y + 2., w, h], 0xd16000);
        } else {
            self.rect(inset(r, -2.), INK);
        }
        self.rect(r, PAPER);
        self.text(r, key, FACE, 18., if primary { 0xd16000 } else { INK }, 0.5);
    }

    pub fn prompt(&mut self, [x, y, w, h]: Rect, label: &str, key: &str, pad: Option<&str>, size: f64, style: Prompt) {
        let primary = style == Prompt::Primary;
        let (key, pad) = match pad.filter(|name| self.pad && !name.is_empty()) {
            Some(icon) if self.picture(icon).is_some() => (key, Some(icon)),
            Some(icon) => (super::words::button_name(icon, self.sony), None),
            None => (key, None),
        };
        let cap = if pad.is_some() { (size * 1.2).round() } else { (self.width(18., key) + 16.).clamp(28., 80.) };
        let label = label.to_uppercase();
        let width = (self.width(size, &label) + cap + 10.).min(w - 8.);
        let start = x + (w - width) / 2.;
        let mid = y + h / 2.;
        if let Some(name) = pad {
            let r = [start, mid - cap / 2., cap, cap];
            if !primary {
                self.stage_button(r, name);
            } else {
                self.icon(r, name, 0xffffff);
            }
        } else {
            self.keycap([start, mid - 13., cap, 26.], key, primary);
        }
        let area = [start + cap + 9., y, width - cap - 9., h];
        if !primary {
            self.stage_caption(area, size, &label, PAPER);
            return;
        }
        self.label([area[0], y + 2., area[2], h], &label, size, 0xc75b00, 0.);
        if let Some((head, count)) = label.split_once(" ×") {
            let count = format!("×{count}");
            let n = self.width(size, &count);
            self.text([area[0], y, area[2] - n - 6., h], head, FACE, size, PAPER, 0.);
            self.text([area[0] + area[2] - n, y, n, h], &count, FACE, size, SUN, 0.);
        } else {
            self.text(area, &label, FACE, size, PAPER, 0.);
        }
    }
}
