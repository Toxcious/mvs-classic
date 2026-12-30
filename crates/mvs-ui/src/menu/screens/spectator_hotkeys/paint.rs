//! Draw the live spectator controls over the match using the scoreboard's portrait brushes and the menu's inputs.

mod panels;
mod symbols;

use super::LABEL_KEY;
use super::placement::{Layout, Rect, hit};
use crate::bindings::PAD_BUTTONS;
use crate::bundle::{Bundle, Rgba};
use crate::element::{BoxEl, DrawEffects, Element, ElementList, MaterialEl, PaintGeometry, TextEl};
use crate::menu::custom_text::watch as words;
use crate::menu::screens::stage_select::tree::{FACE, col, pt};
use crate::slate::Mid;
use crate::spectator::stats::WatchPlayer;
use crate::spectator::{Action, Camera, Controls, Panel};
use crate::text::{FontInfo, Fonts, GameText};

const PAPER: u32 = 0xf1fffe;
const WHITE: u32 = 0xfffefa;
const INK: u32 = 0x0c1327;
const MINT: u32 = 0x9bfff2;
const GOLD: u32 = 0xffda25;
const PALE: u32 = 0xc6e4ff;

pub struct WatchFrame<'a> {
    pub controls: &'a Controls,
    pub players: &'a [WatchPlayer],
    pub size: [u32; 2],
    /// The scoreboard occupies the bottom of the screen.
    pub bottom: bool,
    pub menu: &'a Bundle,
    pub text: &'a GameText,
    pub leaving: bool,
}

pub fn draw(frame: &WatchFrame<'_>, fonts: &mut Fonts, list: &mut ElementList) {
    let c = frame.controls;
    if c.is_hidden() && !frame.leaving {
        return;
    }
    let layout = Layout::new(c, frame.players, frame.size, frame.bottom);
    let hover = c
        .pointer
        .filter(|_| !c.pad && !c.keyboard_navigation)
        .and_then(|at| hit(c, frame.players, frame.size, frame.bottom, at));
    let layer = list.elements.iter().map(|p| p.layer).max().unwrap_or_default().saturating_add(1);
    let mut p = Paint {
        fonts,
        list,
        layout,
        layer,
        hover,
        menu: frame.menu,
        alpha: if frame.leaving { 1. } else { f64::from(c.alpha) },
    };
    if frame.leaving {
        let x = p.layout.center;
        let y = if frame.bottom { p.layout.row + 15. } else { p.layout.row - 15. };
        p.fill([x - 134., y - 22., 268., 45.], col(INK), 0.91, -0.13);
        p.fill([x - 137., y + 20., 268., 3.], col(GOLD), 1., -0.13);
        p.symbol(Symbol::Eye, x - 90., y, 26., WHITE, false);
        p.label([x - 64., y, 180.], words::LEAVING, 22., WHITE, 0.);
        return;
    }
    let exit = frame
        .menu
        .texts
        .get(LABEL_KEY)
        .map(String::as_str)
        .or_else(|| frame.text.get("", LABEL_KEY))
        .unwrap_or_default();
    p.portrait_hover(frame.players, c);
    p.dock(c, frame.players, exit);
    if c.camera == Camera::Free && c.panel.is_none() {
        p.flight(c.pad, frame.bottom);
    }
    p.panels(c, frame.players);
}

struct Paint<'a> {
    fonts: &'a mut Fonts,
    list: &'a mut ElementList,
    menu: &'a Bundle,
    layout: Layout,
    layer: i32,
    alpha: f64,
    hover: Option<Action>,
}

#[derive(Clone, Copy)]
enum Type {
    Prompt,
    Label,
    Detail,
}

impl Paint<'_> {
    fn push(&mut self, e: Element) {
        self.list.push(self.layer, None, DrawEffects::NONE, e);
    }

    fn geometry(&self, [x, y, w, h]: Rect, slant: f64) -> PaintGeometry {
        let s = self.layout.scale;
        PaintGeometry { size: [w * s, h * s], transform: [1., 0., slant, 1., (x - slant * h / 2.) * s, y * s] }
    }

    fn tint(&self, color: u32) -> Rgba {
        let mut tint = col(color);
        tint[3] = self.alpha;
        tint
    }

    fn fill(&mut self, r: Rect, mut tint: Rgba, opacity: f64, slant: f64) {
        tint[3] *= self.alpha * opacity;
        self.push(Element::Box(BoxEl { geometry: self.geometry(r, slant), tint, ..Default::default() }));
    }

    fn rect(&mut self, r: Rect, color: u32, opacity: f64) {
        self.fill(r, col(color), opacity, 0.);
    }

    fn font(&self, size: f64, kind: Type) -> FontInfo {
        let face = if matches!(kind, Type::Detail) { "NormsCond-Medium" } else { FACE };
        let outline = if matches!(kind, Type::Prompt) { (self.layout.scale * 2.3).round().max(1.) } else { 0. };
        FontInfo {
            typeface: face.into(),
            size: pt(size * self.layout.scale).round().max(1.),
            outline,
            ..Default::default()
        }
    }

    fn width(&mut self, text: &str, size: f64) -> f64 {
        self.fonts.measure(&self.font(size, Type::Label), text, 1.).width / self.layout.scale
    }

    /// The three coordinates are left, vertical centre and available width. Fit long player names to one line.
    fn text(&mut self, [x, y, w]: [f64; 3], text: &str, size: f64, color: u32, align: f64, kind: Type) {
        if text.is_empty() || w <= 0. {
            return;
        }
        let s = self.layout.scale;
        let font = self.font(size, kind);
        let mut m = self.fonts.measure(&font, text, 1.);
        let max = w * s;
        let mut short;
        let mut caption = text;
        if m.width > 1.3 * max {
            short = text.chars().take(32).collect::<String>();
            while !short.is_empty() {
                short.pop();
                short.push('…');
                m = self.fonts.measure(&font, &short, 1.);
                if m.width <= 1.14 * max || short.len() == '…'.len_utf8() {
                    break;
                }
                short.pop();
            }
            caption = &short;
        }
        let fit = (max / m.width.max(1.)).min(1.);
        let left = x * s + (max - m.width * fit) * align - m.fill_x;
        let geometry = PaintGeometry {
            size: [m.width, m.height],
            transform: [fit, 0., 0., 1., left.round(), (y * s - m.height / 2.).round()],
        };
        let run = self.fonts.shape(&font, caption, 1.);
        let label = TextEl { geometry, run, color: self.tint(color), outline_color: self.tint(INK), material: None };
        if font.outline > 0. {
            let mut shadow = label.clone();
            shadow.geometry.transform[5] += (2.5 * s).round();
            shadow.color = self.tint(INK);
            shadow.color[3] *= 0.8;
            shadow.outline_color = shadow.color;
            self.push(Element::Text(shadow));
        }
        self.push(Element::Text(label));
    }

    fn label(&mut self, place: [f64; 3], text: &str, size: f64, color: u32, align: f64) {
        self.text(place, text, size, color, align, Type::Label);
    }

    fn key(&mut self, x: f64, y: f64, name: &str, width: f64, active: bool, outline: bool) {
        let l = x - width / 2.;
        if outline {
            self.rect([l - 2., y - 14., width + 4., 31.], INK, 0.92);
        }
        let color = if active { GOLD } else { PAPER };
        self.rect([l + 1., y - 12., width - 2., 25.], color, 1.);
        self.rect([l, y - 11., width, 23.], color, 1.);
        self.label([l + 2., y, width - 4.], name, 18., INK, 0.5);
    }

    fn pad(&mut self, x: f64, y: f64, i: usize, side: f64) {
        let style = crate::controllers::active_style();
        let key = crate::menu::manager::menu_button(PAD_BUTTONS[i], crate::controllers::swapped());
        if let Some(path) = crate::prompts::icon(self.menu, style, key) {
            self.push(Element::Box(BoxEl {
                geometry: self.geometry([x - side / 2., y - side / 2., side, side], 0.),
                texture: Some(path.to_owned()),
                tint: self.tint(WHITE),
                uv: [0., 0., 1., 1.],
                ..Default::default()
            }));
        } else if let Some(text) = crate::prompts::label(style, key) {
            self.key(x, y, text, side, false, true);
        }
    }

    fn portrait(&mut self, x: f64, y: f64, h: f64, p: &WatchPlayer, right: bool) {
        let slant = if right { -0.11 } else { 0.11 };
        self.fill([x - h * 0.42, y - h / 2., h * 0.84, h], col(0x45628a), 1., slant);
        if let Some(path) = p.portrait.as_deref() {
            let geometry = self.geometry([x - h / 2., y - h / 2., h, h], 0.);
            #[cfg(not(feature = "custom-fighters"))]
            let custom: Option<Element> = None;
            #[cfg(feature = "custom-fighters")]
            let custom = (mvs_data::is_package_key(path) || self.list.lab_portraits.contains_key(path)).then(|| {
                crate::lab_body::portrait(&geometry, path, self.alpha, self.list.lab_portraits.get(path), true)
            });
            self.push(custom.unwrap_or_else(|| {
                Element::Material(MaterialEl {
                    geometry,
                    material: Mid::of(path),
                    tint: self.tint(WHITE),
                    ..Default::default()
                })
            }));
        }
        self.fill([x - h * 0.42 + slant * h * 0.44, y + h * 0.375, h * 0.84, h * 0.125], p.color, 1., slant);
    }

    fn portrait_hover(&mut self, players: &[WatchPlayer], c: &Controls) {
        if let Some(Action::Camera(Camera::Follow(slot))) = self.hover
            && let Some(r) = players.iter().find(|p| p.slot == slot).and_then(|p| p.rect)
            && let Some([px, py]) = c.pointer
            && (r[0]..=r[0] + r[2]).contains(&px)
            && (r[1]..=r[1] + r[3]).contains(&py)
        {
            let [x, y, w, h] = r.map(|v| v / self.layout.scale);
            for edge in [[x, y, w, 2.], [x, y + h - 2., w, 2.], [x, y, 2., h], [x + w - 2., y, 2., h]] {
                self.rect(edge, GOLD, 0.9);
            }
        }
    }

    fn dock(&mut self, c: &Controls, players: &[WatchPlayer], exit: &str) {
        let y = self.layout.row;
        let free = c.camera == Camera::Free;
        for (action, [left, _, w, _]) in self.layout.dock() {
            let active = self.hover == Some(action) || c.panel.is_some_and(|p| Action::Panel(p) == action);
            let (key, pad, label) = match action {
                Action::Panel(Panel::Stats) => (if free { "F1" } else { "S" }, 0, words::STATS),
                Action::Panel(Panel::Display) => (if free { "F2" } else { "D" }, 9, words::DISPLAY),
                Action::Previous => ("Q", 4, ""),
                Action::Next => ("E", 5, ""),
                Action::Hide => (words::TAB, 3, words::HIDE),
                Action::Exit => ("V", 2, exit),
                Action::Panel(Panel::Cameras) => {
                    self.current(c.camera, players, active);
                    continue;
                }
                _ => continue,
            };
            let width = if c.pad {
                35.
            } else if key.len() > 1 {
                36.
            } else {
                25.
            };
            let room = w - width - 14.;
            let text = if label.is_empty() { 0. } else { 8. + self.width(label, 24.).min(room) };
            let x = left + (w - text) / 2.;
            if c.pad {
                self.pad(x, y, pad, if matches!(pad, 4 | 5) { 40. } else { width });
            } else {
                self.key(x, y, key, width, active, true);
            }
            let color = if active { GOLD } else { WHITE };
            self.text([x + width / 2. + 8., y, room], label, 24., color, 0., Type::Prompt);
        }
    }

    /// One line on the stage side of the dock. Stick movement is separate from the stick click.
    fn flight(&mut self, pad: bool, bottom: bool) {
        let y = self.layout.row + if bottom { 41. } else { -41. };
        let size = 20.;
        let mut total = 0.;
        let mut bindings = words::FLIGHT.map(|(key, label)| (key, None, label));
        if pad {
            bindings[0].0 = words::STICKS[0];
            bindings[1].0 = words::STICKS[1];
            bindings[2].1 = Some(7);
            bindings[3].1 = Some(6);
            bindings[4].1 = Some(10);
        }
        let groups = bindings.map(|(key, button, label)| {
            let cap = if button.is_some() { 31. } else { self.width(key, size) };
            let width = self.width(label, size);
            (key, button, cap, label, width)
        });
        let groups = if pad { &groups[..5] } else { &groups[..] };
        for &(_, _, cap, _, width) in groups {
            total += cap + 7. + width + 26.;
        }
        let mut x = self.layout.center - (total - 26.) / 2.;
        for &(key, button, cap, label, width) in groups {
            if let Some(i) = button {
                self.pad(x + cap / 2., y, i, cap);
            } else {
                self.text([x, y, cap], key, size, MINT, 0., Type::Prompt);
            }
            x += cap + 7.;
            self.text([x, y, width], label, size, WHITE, 0., Type::Prompt);
            x += width + 26.;
        }
    }

    fn current(&mut self, camera: Camera, players: &[WatchPlayer], active: bool) {
        let center = self.layout.center;
        let y = self.layout.row;
        let color = if active { GOLD } else { MINT };
        let player = if let Camera::Follow(slot) = camera { players.iter().find(|p| p.slot == slot) } else { None };
        let number = if let Camera::Follow(slot) = camera { Some(words::number(slot)) } else { None };
        let text = number.as_deref().unwrap_or_else(|| words::camera(camera, false));
        let width = self.width(text, 23.).min(66.);
        let icon = if player.is_some() { 28. } else { 22. };
        // Centre the icon and the measured label together, leaving Q and E equidistant from the screen centre.
        let left = center - (icon + 7. + width) / 2.;
        let x = left + icon / 2.;
        if let Some(player) = player {
            self.portrait(x, y, icon, player, false);
        } else {
            self.symbol(Symbol::Shot(camera), x, y, icon, color, true);
        }
        self.text([left + icon + 7., y, width], text, 23., color, 0., Type::Prompt);
    }
}

#[derive(Clone, Copy)]
enum Symbol {
    Shot(Camera),
    Stats,
    Display,
    Close,
    Check,
    Eye,
}
