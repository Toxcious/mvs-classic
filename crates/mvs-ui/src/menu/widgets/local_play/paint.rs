//! The shared Local Play board in 1920 x 1080 menu coordinates.
//! Visible buttons and their pointer targets come from the same rectangles.
mod decor;
pub(super) mod editor;
mod perks;
use super::beta_text;
use super::lobby::{Action, Board, Seat};
use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text::local as words;
use crate::menu::screens::lab_selectors::best_rows;
use crate::menu::screens::stage_select::tree::{FACE, FACE_NAME, alpha, col, panel, picture, pt, text};
use crate::menu::weather::RAMP;
use crate::menu::widgets::controls::wd;
use crate::slate::{HAlign, Margin, StretchDir, VAlign, Vis, WidgetId};

const WHITE: Rgba = [1.; 4];
const NAVY: u32 = 0x0b1434;
const MINT: u32 = 0x76ece3;
const GOLD: u32 = 0xffbd30;
const PICTURES: &str = "localPlay:cards";
type Rect = [f64; 4];

/// Shared by layout, the hardware-pixel cursor mesh and mouse hit testing.
/// The backdrop fills the window. The board keeps its aspect ratio.
#[derive(Clone, Copy)]
pub(crate) struct LobbyLayout {
    scale: f64,
    origin: [f64; 2],
}

impl LobbyLayout {
    pub(crate) fn new([w, h]: [f64; 2]) -> Self {
        let scale = (w.max(1.) / 1920.).min(h.max(1.) / 1080.);
        Self { scale, origin: [(w - 1920. * scale) * 0.5, (h - 1080. * scale) * 0.5] }
    }

    pub(crate) fn pointer(self, [x, y]: [f64; 2]) -> [f64; 2] {
        [(x - self.origin[0]) / self.scale, (y - self.origin[1]) / self.scale]
    }

    fn point(self, [x, y]: [f64; 2]) -> [f64; 2] {
        [self.origin[0] + x * self.scale, self.origin[1] + y * self.scale]
    }

    fn backdrop(self) -> Rect {
        let [x, y] = self.pointer([0.; 2]);
        [x, y, 1920. - 2. * x, 1080. - 2. * y]
    }
}

fn contains([x, y, w, h]: Rect, [u, v]: [f64; 2]) -> bool {
    (x..x + w).contains(&u) && (y..y + h).contains(&v)
}

fn player_color(n: usize) -> Rgba {
    col([0x30c6ff, 0xff75c5, GOLD, 0x9dfa6a][n % 4])
}

fn tag(seat: &Seat) -> (String, Rgba) {
    if let Some(i) = seat.human {
        (words::player(i), player_color(i))
    } else if seat.cpu {
        (words::CPU.into(), col(MINT))
    } else {
        (words::VACANT.into(), col(0x99accc))
    }
}

// Reserve a paint order as soon as a primitive appears. A given position
// can alternate between art and a label as players enter and leave.
#[derive(Debug, Default)]
struct Layer {
    window: Option<WidgetId>,
    image: Option<WidgetId>,
    label: Option<(WidgetId, WidgetId)>,
}

#[derive(Debug, Default)]
pub(super) struct Paint {
    root: Option<WidgetId>,
    panel: Option<WidgetId>,
    editor: Option<(usize, i32)>,
    banner: Option<decor::Banner>,
    layers: Vec<Layer>,
    used: usize,
    targets: Vec<(Rect, Action)>,
    held: Vec<String>,
    textures: Vec<String>,
}

fn option_rect(count: usize, i: usize, k: i32) -> Rect {
    let pitch = 1816. / count.max(2) as f64;
    [74. + pitch * i as f64, 627. + 68. * f64::from(k), pitch - 45., 60.]
}

impl Paint {
    pub(super) fn option_center(&self, count: usize, i: usize, k: i32) -> Option<[f64; 2]> {
        let [x, y, w, h] = option_rect(count, i, k);
        (i < count).then_some([x + w / 2., y + h / 2.])
    }
    /// Use the same coordinates for the dialog and its native controls.
    pub(super) fn edit(&mut self, cx: &mut Cx<'_>, slot: WidgetId, id: usize, step: i32) {
        self.editor = Some((id, step));
        let root = *self.panel.get_or_insert_with(|| {
            let layer = panel(cx, "CanvasPanel", "LocalEditor");
            let w = wd(cx, layer);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
            w.transform.pivot = [0.; 2];
            let parent = cx.w;
            cx.view.tree_mut().add(parent, layer);
            layer
        });
        wd(cx, root).vis = Vis::SelfHitTestInvisible;
        cx.view.tree_mut().add(root, slot);
        let w = wd(cx, slot);
        w.vis = Vis::SelfHitTestInvisible;
        w.anchors = [0.; 4];
        w.align = [0.; 2];
        w.auto_size = false;
        let [l, t, r, b] = editor::body(step);
        w.offsets = Margin { l, t, r, b };
    }

    pub(super) fn close_editor(&mut self, cx: &mut Cx<'_>) {
        self.editor = None;
        if let Some(w) = self.panel {
            wd(cx, w).vis = Vis::Collapsed;
        }
    }

    pub(super) fn hit(&self, pos: [f64; 2]) -> Option<Action> {
        self.targets.iter().rev().find(|(r, _)| contains(*r, pos)).map(|(_, a)| *a)
    }
    pub(super) fn show(&self, cx: &mut Cx<'_>, visible: bool) {
        if let Some(root) = self.root {
            wd(cx, root).vis = if visible { Vis::Visible } else { Vis::Collapsed };
        }
    }
    pub(super) fn release(&self, cx: &mut Cx<'_>) {
        cx.view.release_pictures(PICTURES);
    }

    pub(super) fn draw(&mut self, cx: &mut Cx<'_>, board: &Board) {
        let root = *self.root.get_or_insert_with(|| {
            // A sibling of the imported page, outside its ScaleBox. The modal
            // itself is arranged over the viewport, just like the input surface.
            let parent = cx.w;
            let root = panel(cx, "CanvasPanel", "LocalRoster");
            let w = wd(cx, root);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
            w.transform.pivot = [0.; 2];
            // Catch ordinary hover here so widgets under the custom pointers cannot show tooltips.
            w.vis = Vis::Visible;
            cx.view.tree_mut().add(parent, root);
            root
        });
        // Convert the design coordinates before Slate measures text. A render
        // transform here would enlarge glyphs already rasterized at the menu DPI.
        let layout = LobbyLayout::new(cx.view.viewport_size());
        self.used = 0;
        self.targets.clear();
        self.textures.clear();
        let mut frame = Frame { cx, board, root, paint: self, layout };
        frame.header();
        frame.roster();
        for (i, seat) in board.seats.iter().enumerate() {
            frame.card(i, seat);
        }
        frame.footer();
        if let Some(i) = board.options {
            frame.options(i);
        }
        if let Some(picker) = &board.picker {
            frame.perk_picker(picker);
        } else if let Some((id, step)) = frame.paint.editor {
            if let Some(layer) = frame.paint.panel {
                let t = &mut wd(frame.cx, layer).transform;
                t.scale = [layout.scale; 2];
                t.translation = layout.origin;
            }
            frame.editor(id, step);
        } else {
            for (i, p) in board.pointers.iter().enumerate() {
                if let Some(pos) = p {
                    frame.pointer(i, *pos);
                }
            }
        }
        for l in &self.layers[self.used..] {
            if let Some(w) = l.image {
                wd(cx, w).vis = Vis::Collapsed;
            }
            if let Some((w, _)) = l.label {
                wd(cx, w).vis = Vis::Collapsed;
            }
        }
        if self.held != self.textures {
            cx.view.hold_pictures(PICTURES, self.textures.iter().map(String::as_str));
            std::mem::swap(&mut self.held, &mut self.textures);
        }
    }
}

struct Frame<'a, 'b> {
    layout: LobbyLayout,
    cx: &'a mut Cx<'b>,
    board: &'a Board,
    root: WidgetId,
    paint: &'a mut Paint,
}

impl Frame<'_, '_> {
    fn layer(&mut self) -> usize {
        let i = self.paint.used;
        self.paint.used += 1;
        if i == self.paint.layers.len() {
            self.paint.layers.push(Layer::default());
        }
        i
    }
    fn place(&mut self, id: WidgetId, [l, t, r, b]: Rect) {
        let w = wd(self.cx, id);
        w.vis = Vis::HitTestInvisible;
        w.anchors = [0.; 4];
        w.align = [0.; 2];
        w.auto_size = false;
        let [l, t] = self.layout.point([l, t]);
        w.offsets = Margin { l, t, r: r * self.layout.scale, b: b * self.layout.scale };
    }
    fn image(&mut self, rect: Rect, tex: Option<&str>, color: Rgba) -> WidgetId {
        let i = self.layer();
        let l = &mut self.paint.layers[i];
        if let Some((label, _)) = l.label {
            wd(self.cx, label).vis = Vis::Collapsed;
        }
        let id = *l.image.get_or_insert_with(|| {
            let w = picture(self.cx, "LobbyArt", None, [1.; 2], WHITE);
            let at = l
                .label
                .and_then(|(id, _)| self.cx.view.tree().widget(self.root).children.iter().position(|&x| x == id));
            self.cx.view.tree_mut().insert(self.root, w, at);
            w
        });
        let window = l.window;
        if let Some(win) = window {
            self.place(win, rect);
            wd(self.cx, win).clip = false;
        }
        self.place(id, rect);
        let w = wd(self.cx, id);
        if window.is_some() {
            w.offsets.l = 0.;
            w.offsets.t = 0.;
        }
        w.transform = Default::default();
        w.mesh = None;
        w.color = color;
        if w.tex.as_deref() != tex {
            w.tex = tex.map(str::to_owned);
            w.mid = None;
        }
        w.brush_w = rect[2] * self.layout.scale;
        w.brush_h = rect[3] * self.layout.scale;
        id
    }
    fn plate(&mut self, r: Rect, c: Rgba) {
        let w = self.image(r, None, c);
        wd(self.cx, w).transform.shear = [-8., 0.];
    }
    fn label(&mut self, r: Rect, s: &str, size: f64, c: Rgba) {
        let i = self.layer();
        let l = &mut self.paint.layers[i];
        if let Some(w) = l.image {
            wd(self.cx, w).vis = Vis::Collapsed;
        }
        let (room, id) = *l.label.get_or_insert_with(|| {
            let room = panel(self.cx, "ScaleBox", "LobbyFit");
            wd(self.cx, room).stretch_dir = StretchDir::DownOnly;
            let at = l
                .window
                .or(l.image)
                .and_then(|id| self.cx.view.tree().widget(self.root).children.iter().position(|&x| x == id));
            self.cx.view.tree_mut().insert(self.root, room, at);
            let id = text(self.cx, "LobbyLabel", "", FACE, size, 0., WHITE);
            let w = wd(self.cx, id);
            w.h_align = HAlign::Center;
            w.v_align = VAlign::Center;
            self.cx.view.tree_mut().add(room, id);
            (room, id)
        });
        self.place(room, r);
        let w = wd(self.cx, id);
        let face = if size >= 36. { FACE_NAME } else { FACE };
        if w.typeface.as_deref() != Some(face) {
            w.typeface = Some(face.into());
        }
        w.upper = true;
        w.snap_glyphs = true;
        w.wrap_at = 0.;
        let px = if size >= 36. {
            size * 0.80
        } else if size >= 24. {
            size * 0.86
        } else {
            size * 0.94
        };
        w.font_size = pt(px * self.layout.scale);
        w.color = c;
        // Shadow extents participate in text measurement. Keep them fixed on hover.
        w.shadow_offset = [0., self.layout.scale];
        w.shadow_color = [0., 0., 0., if c == col(NAVY) { 0. } else { 0.55 }];
        w.justify = crate::slate::Justify::Center;
        if w.text != s {
            s.clone_into(&mut w.text);
        }
    }
    fn target(&mut self, r: Rect, a: Action) -> bool {
        self.paint.targets.push((r, a));
        self.board.pointers.iter().flatten().any(|&p| contains(r, p))
    }
    fn button(&mut self, r: Rect, s: &str, a: Action) {
        let hot = self.target(r, a);
        self.secondary(r, hot, true);
        self.label(r, s, 26., WHITE);
    }
    /// One of the beta's own lines (`beta_text`).
    fn beta(&self, key: &str) -> String {
        self.cx.view.game_text(key).to_owned()
    }
    fn header(&mut self) {
        let p = &self.cx.prefs.local_play;
        let (mode, rules) = beta_text::settings(self.cx.view, p);
        let cap = p.seat_cap();
        let n = self.board.seats.iter().filter(|s| s.human.is_some() || s.cpu).count();
        self.backdrop(&mode);
        let hot = self.target([675., 23., 1183., 68.], Action::Settings);
        self.label([790., 23., 700., 68.], &rules, 30., WHITE);
        let settings = [1510., 29., 348., 56.];
        self.secondary(settings, hot, true);
        let pad = self.cx.view.manager.last_interaction_type[0] == 0;
        let title = self.beta(beta_text::SETTINGS);
        self.prompt(settings, if pad { "View" } else { "Tab" }, pad, &title, 180., WHITE);
        self.label([56., 483., 94., 60.], &words::count(n, cap), 28., WHITE);
        for j in 0..cap {
            self.plate([164. + j as f64 * 18., 502., 13., 22.], if j < n { col(MINT) } else { col(0x415572) });
        }
        let mut start = 180. + cap as f64 * 18.;
        // A guest can join even when every visible card is taken. CPUs use cards but no player pointers.
        if n < cap && self.board.pointers.contains(&None) {
            self.image([start, 492., 42., 42.], Some("ui_icons_controller"), col(MINT));
            let join = self.beta(beta_text::JOIN);
            self.label([start + 48., 483., 322., 60.], &join, 29., WHITE);
            start += 388.;
        }
        let end = if n < cap { 1500. } else { 1860. };
        let status = self.board.status.as_str();
        let line = alpha(col(0x97cfff), 0.35);
        if status.is_empty() || status == crate::menu::custom_text::local_lobby::ADD {
            self.image([start, 513., end - start, 2.], None, line);
        } else {
            self.label([start, 483., end - start, 60.], status, 29., col(GOLD));
        }
        if n < cap {
            self.button([1530., 484., 156., 58.], words::ADD_CPU, Action::AddCpu);
        }
        if self.board.seats.len() < cap {
            self.button([1697., 484., 156., 58.], words::ADD_SLOT, Action::AddSlot);
        }
    }

    fn roster(&mut self) {
        let n = self.cx.view.local_roster().len();
        let (rows, scale) = best_rows(n + 1, 2, [1800., 356.], [130., 178.]);
        let cols = (n + 1).div_ceil(rows);
        let step = 1800. / cols as f64;
        let height = 356. / rows as f64;
        for i in 0..=n {
            let x = 66. + (i % cols) as f64 * step;
            let y = 120. + (i / cols) as f64 * height;
            let w = step - 11.;
            let r = [x, y, w, height - 13.];
            let blocked = self.board.editing_bot.is_some() && i >= self.cx.view.roster().len() && i < n;
            let hot = self.target([x - 5., y - 6., step, height], Action::Fighter(i));
            let mut selected = None;
            for seat in &self.board.seats {
                if seat.locked && seat.fighter == Some(i) {
                    selected = Some(tag(seat).1);
                    break;
                }
            }
            self.plate([x - 4., y - 4., w + 8., height - 5.], if hot { WHITE } else { selected.unwrap_or([0.; 4]) });
            let base = self
                .cx
                .view
                .local_roster()
                .get(i)
                .map(|e| crate::menu::widgets::common::rgba(&e.background_color))
                .filter(|c| c[3] > 0. && c[..3].iter().sum::<f64>() > 0.04)
                .unwrap_or(col(0x3977a1));
            self.plate(r, col(0x182744));
            self.plate(r, alpha(base, if hot { 0.95 } else { 0.58 }));
            let shade = self.image(r, Some(RAMP), alpha(col(0x0a163c), 0.85));
            wd(self.cx, shade).transform.shear = [-8., 0.];
            self.plate([x + 11., y, w, 2.], alpha(WHITE, 0.27));
            if let Some(entry) = self.cx.view.local_roster().get(i) {
                let tex = entry.portrait.clone();
                let c = if !blocked && entry.fighter.is_some() { WHITE } else { [0.3, 0.3, 0.3, 1.] };
                let name = entry.unpictured().then(|| entry.display_name.clone());
                let id = self.image(r, Some(&tex), c);
                wd(self.cx, id).transform.shear = [-8., 0.];
                // Without a picture of their own, these fighters look alike.
                if let Some(name) = name {
                    self.label([x + 0.08 * w, y + 0.62 * r[3], 0.84 * w, 0.34 * r[3]], &name, 22., c);
                }
            } else {
                self.label(r, "?", 124. * scale, col(0xbed0f9));
            }
            let mut k = 0;
            for seat in &self.board.seats {
                if seat.locked && seat.fighter == Some(i) {
                    let (name, color) = tag(seat);
                    let badge = [
                        x + (7. + f64::from(k % 2) * 58. - f64::from(k / 2) * 4.) * scale,
                        y + f64::from(k / 2) * 33. * scale,
                        56. * scale,
                        32. * scale,
                    ];
                    self.plate(badge, color);
                    self.label(badge, &name, 22. * scale, col(NAVY));
                    k += 1;
                }
            }
        }
    }

    fn card_rect(&self, i: usize) -> Rect {
        let pitch = 1816. / self.board.seats.len().max(2) as f64;
        [58. + pitch * i as f64, 562., pitch - 13., 396.]
    }
    /// Keep the full half-row as the hit area, even on the widest cards.
    fn pair(&mut self, [x, y, w, h]: Rect, left: Action, right: Action, ink: Rgba) {
        let (span, size) = match left {
            Action::Team(..) => (w, if w < 115. { 8. } else { 10. }),
            Action::Difficulty(..) => (w.min(220.), 13.),
            _ => (w, if w < 300. { 12. } else { 16. }),
        };
        let pixels = LobbyLayout::new(self.cx.view.viewport_pixels());
        let mut arrows = Vec::with_capacity(12);
        // Soften the diagonal edges by about one screen pixel at any menu scale.
        let edge = (0.65 / (size * pixels.scale)).min(0.20);
        for (dir, action) in [(-1., left), (1., right)] {
            let hot = self.target([x + (dir + 1.) * w / 4., y, w / 2., h], action);
            let cx = x + w / 2. + dir * (span / 2. - size * 1.36);
            let cy = y + h / 2.;
            // Flat-cut chevrons lean with the menu lettering. Only the ink changes on hover.
            let color = if hot { if ink == WHITE { col(GOLD) } else { WHITE } } else { alpha(ink, 0.86) };
            let v = |u: f64, t: f64, color| crate::element::MeshVertex {
                pos: pixels.point([cx + size * (dir * u - 0.14 * t), cy + size * t]),
                uv: [0.; 2],
                color,
            };
            let clear = alpha(color, 0.);
            let stops = [(-edge, clear), (edge, color), (0.43 - edge, color), (0.43 + edge, clear)];
            for end in [-0.66, 0.66] {
                for &[(a, ca), (b, cb)] in stops.array_windows() {
                    arrows.push([v(a - 0.49, end, ca), v(b - 0.49, end, cb), v(a + 0.06, 0., ca), v(b + 0.06, 0., cb)]);
                }
            }
        }
        let id = self.image([x, y, w, h], None, WHITE);
        wd(self.cx, id).mesh = Some(std::sync::Arc::new(arrows));
    }
    fn card(&mut self, i: usize, seat: &Seat) {
        let rect = self.card_rect(i);
        let [x, y, w, h] = rect;
        let vacant = seat.human.is_none() && !seat.cpu;
        let teams = self.cx.prefs.local_play.team_style == 1;
        let (name, marker) = tag(seat);
        let team = if vacant {
            col(0x374464)
        } else if self.cx.prefs.local_play.team_style == 2 {
            marker
        } else {
            col([0x009aff, 0xe83258, 0x04bf85, 0x9953f9][usize::from(seat.team) % 4])
        };
        self.shadow(rect);
        if self.board.editing_bot == Some(i) {
            self.image([x - 5., y - 5., w + 10., h + 10.], None, col(GOLD));
        }
        self.surface(rect, col(0x192f51), col(0x081329));
        let body = [x, y + 52., w, 208.];
        self.card_art(seat, [x, y, w, 260.], team);
        let shade = self.image([x, y, w, 110.], Some(RAMP), col(0x030a20));
        wd(self.cx, shade).transform.angle = 180.;
        if vacant {
            let (cx, cy) = (x + w / 2., y + 156.);
            self.plate([cx - 42., cy - 40., 84., 80.], alpha(col(0x07132d), 0.64));
            self.image([cx - 28., cy - 28., 56., 56.], Some("ui_icons_plus"), col(MINT));
            self.button([x + w * 0.16, y + 286., w * 0.68, 57.], words::ADD_CPU, Action::Kind(i));
        } else {
            let hot = self.target(body, Action::Portrait(i));
            self.image(body, None, alpha(WHITE, if hot { 0.16 } else { 0. }));
            let entry = seat.fighter.and_then(|k| self.cx.view.local_roster().get(k));
            let title = entry.map_or_else(|| words::PICK.to_owned(), |c| c.display_name.clone());
            let picture = seat
                .skin
                .as_ref()
                .map(|s| &s.icon)
                .filter(|s| !s.is_empty())
                .or_else(|| entry.map(|e| &e.portrait))
                .cloned();
            if let Some(tex) = picture {
                let size = w.min(205.);
                let left = x + (w - size) * 0.5;
                let top = y + 260. - size;
                self.image([left + 5., top + 4., size - 5., size - 4.], Some(&tex), alpha(col(0x02091d), 0.54));
                self.image([left, top, size, size], Some(&tex), if seat.locked { WHITE } else { alpha(WHITE, 0.86) });
                self.paint.textures.push(tex);
            } else {
                self.label(body, "?", 125., alpha(WHITE, 0.55));
            }
            self.surface([x, y + 260., w, 69.], team, alpha(col(0x0a1a39), 0.26));
            self.image([x, y + 327., w, 2.], None, alpha(WHITE, 0.24));
            if seat.locked {
                self.pair([x, y + 260., w, 69.], Action::Skin(i, -1), Action::Skin(i, 1), WHITE);
            }
            let inset = if w < 300. { 33. } else { 44. };
            self.label(
                [x + inset, y + 260., w - 2. * inset, 69.],
                &title,
                40.,
                if seat.locked { WHITE } else { col(GOLD) },
            );
            if seat.cpu {
                let level = beta_text::difficulty(self.cx.view, i32::from(seat.difficulty)).to_owned();
                let r = [x, y + 329., w, 62.];
                self.pair(r, Action::Difficulty(i, -1), Action::Difficulty(i, 1), col(GOLD));
                self.label([x + 32., r[1], w - 64., r[3]], &level, 27., col(GOLD));
            } else {
                self.perks(i, seat);
            }
        }
        let badge = [x + 9., y + 6., (w * 0.26).min(78.), 40.];
        let hot = self.target(badge, Action::Kind(i));
        self.plate(badge, if hot { WHITE } else { marker });
        self.label(badge, &name, 25., col(NAVY));
        let after = x + badge[2] + 17.;
        let remove_width = (w * 0.16).min(44.);
        let right = x + w - if seat.human.is_none() { remove_width } else { 0. };
        if seat.human.is_none() {
            let del = [right, y, remove_width, 52.];
            let hot = self.target(del, Action::Remove(i));
            self.label(del, "X", 24., if hot { col(GOLD) } else { WHITE });
        }
        let team_width = if teams && !vacant { (right - after).min(96.) } else { 0. };
        if team_width > 0. {
            let r = [right - team_width, y, team_width, 52.];
            let ink = col([0x54caff, 0xff7086, 0x55efba, 0xca9aff][usize::from(seat.team) % 4]);
            self.pair(r, Action::Team(i, -1), Action::Team(i, 1), ink);
            let shield = [r[0] + team_width / 2. - 18., y + 8., 36., 32.];
            self.image(shield, None, ink);
            let tip = self.image([shield[0] + 8., y + 24., 20., 20.], None, ink);
            wd(self.cx, tip).transform.angle = 45.;
            self.label(shield, &words::team(seat.team), 25., col(NAVY));
        }
        if seat.human.is_some() {
            let width = right - team_width - after;
            let r = [after, y, width, 52.];
            let hot = self.target(r, Action::Options(i));
            let ink = if hot || self.board.options == Some(i) { col(MINT) } else { WHITE };
            let cx = after + 22.;
            for (j, offset) in [-5., 5., -5.].into_iter().enumerate() {
                let cy = y + 17. + j as f64 * 9.;
                self.image([cx - 12., cy - 1.5, 24., 3.], None, ink);
                self.image([cx + offset - 3., cy - 3.5, 6., 7.], None, ink);
            }
            if !seat.name.is_empty() && width >= 106. {
                self.label([after + 42., y, width - 48., 52.], &seat.name, 24., ink);
            }
        }
    }
    fn perks(&mut self, i: usize, seat: &Seat) {
        let [x, y, w, _] = self.card_rect(i);
        let row = [x, y + 329., w, 62.];
        let hot = seat.locked && self.target(row, Action::Perks(i));
        self.image(row, None, alpha(WHITE, if hot { 0.14 } else { 0. }));
        let gap = (w / 4.5).min(54.);
        for (k, slug) in seat.perks.iter().enumerate() {
            let icon = if slug.is_empty() {
                None
            } else {
                crate::menu::widgets::perks::perk_slug(self.cx.view, slug).and_then(|p| p.icon.clone())
            };
            let center = x + w * 0.5 + (k as f64 - 1.5) * gap;
            let size = gap * 0.51;
            let id = self.image(
                [center - size / 2., y + 360. - size / 2., size, size],
                None,
                col(if icon.is_none() {
                    0x344873
                } else if k == 0 {
                    GOLD
                } else {
                    MINT
                }),
            );
            wd(self.cx, id).transform.angle = 45.;
            if let Some(t) = icon {
                self.image([center - size / 2., y + 360. - size / 2., size, size], Some(&t), WHITE);
                self.paint.textures.push(t);
            }
        }
    }

    // Center the hint and label as one unit. Their click target remains the full button.
    fn prompt(&mut self, [x, y, w, h]: Rect, key: &str, pad: bool, label: &str, text_width: f64, ink: Rgba) {
        // Reserve identical space for each keyboard and controller pair on device changes.
        let width = if key.contains('/') {
            84.
        } else if matches!(key, "Esc" | "B" | "Tab" | "View") {
            52.
        } else {
            36.
        };
        let left = x + (w - width - 6. - text_width) / 2.;
        self.glyph([left, y + h / 2. - 18., width, 36.], key, pad, ink);
        self.label([left + width + 6., y, text_width, h], label, 26., ink);
    }

    fn glyph(&mut self, r: Rect, key: &str, pad: bool, cap: Rgba) {
        let [x, y, w, h] = r;
        let buttons: &[usize] = match key {
            "A" => &[0],
            "B" => &[1],
            "X" => &[2],
            "Y" => &[3],
            "LB / RB" => &[4, 5],
            "LT / RT" => &[6, 7],
            "View" => &[8],
            "Start" => &[9],
            _ => &[],
        };
        let owner = self.board.picker.as_ref().map_or(0, |p| p.owner);
        let (style, swap) = if matches!(key, "Start" | "View") || self.board.picker.is_some() {
            (crate::controllers::player_style(owner), crate::controllers::player_swapped(owner))
        } else {
            (crate::controllers::active_style(), crate::controllers::swapped())
        };
        let physical = |b: usize| crate::menu::manager::menu_button(crate::bindings::PAD_BUTTONS[b], swap);
        if pad
            && !buttons.is_empty()
            && buttons.iter().all(|&b| crate::prompts::icon(&self.cx.view.bundle, style, physical(b)).is_some())
        {
            let size = h.min(w / buttons.len() as f64) * 0.83;
            for (j, &b) in buttons.iter().enumerate() {
                let icon = crate::prompts::icon(&self.cx.view.bundle, style, physical(b)).unwrap().to_owned();
                self.image(
                    [x + (w - size * buttons.len() as f64) / 2. + size * j as f64, y + (h - size) / 2., size, size],
                    Some(&icon),
                    WHITE,
                );
                self.paint.textures.push(icon);
            }
            // A keycap and its label occupy two layers. Reserve both for a single
            // pad icon too, so switching devices never reassigns the next label.
            if buttons.len() == 1 {
                let i = self.layer();
                let layer = &self.paint.layers[i];
                if let Some(w) = layer.image {
                    wd(self.cx, w).vis = Vis::Collapsed;
                }
                if let Some((w, _)) = layer.label {
                    wd(self.cx, w).vis = Vis::Collapsed;
                }
            }
        } else {
            let labels;
            let key = if pad && !buttons.is_empty() {
                labels = buttons
                    .iter()
                    .filter_map(|&b| crate::prompts::label(style, physical(b)))
                    .collect::<Vec<_>>()
                    .join(" / ");
                labels.as_str()
            } else {
                key
            };
            let width = (14. + 11. * key.len() as f64).min(w - 4.);
            let height = 30_f64.min(h - 4.);
            self.image([x + (w - width) / 2., y + (h - height) / 2., width, height], None, cap);
            self.label(r, key, 19., col(NAVY));
        }
    }

    fn footer(&mut self) {
        let pad = self.cx.view.local_pad;
        let keys =
            if pad { ["B", "A", "X", "Y", "LB / RB", "LT / RT"] } else { ["Esc", "V", "X", "Y", "Q / E", "R / T"] };
        let places = [36., 221., 392., 585., 820., 1050., 1294.];
        let actions = [
            Some(Action::Back),
            None,
            Some(Action::OwnPerks),
            Some(Action::OwnOptions),
            Some(Action::OwnSkin),
            Some(Action::OwnTeam),
        ];
        // Let the shared shortcut strip explain icons without repeating labels on every card.
        let mut highlighted = [false; 6];
        if self.board.options.is_none() && self.board.picker.is_none() {
            for &pos in self.board.pointers.iter().flatten() {
                match self.paint.hit(pos) {
                    Some(Action::Perks(_)) => highlighted[2] = true,
                    Some(Action::Options(_)) => highlighted[3] = true,
                    Some(Action::Skin(..)) => highlighted[4] = true,
                    Some(Action::Team(..)) => highlighted[5] = true,
                    _ => {}
                }
            }
        }
        let labels = [
            self.beta(beta_text::BACK),
            words::CONFIRM.to_owned(),
            self.beta(beta_text::PERKS),
            words::OPTIONS.to_owned(),
            self.beta(beta_text::SKIN),
            self.beta(beta_text::TEAM),
        ];
        for (i, action) in actions.into_iter().enumerate() {
            if i == 5 && self.cx.prefs.local_play.team_style != 1 {
                break;
            }
            let x = places[i];
            let room = places[i + 1] - x - 16.;
            let width = [64., 56., 76., 104., 60., 68.][i];
            let hot = action.is_some_and(|a| self.target([x, 974., room, 90.], a)) || highlighted[i];
            let ink = if hot { col(MINT) } else { WHITE };
            self.prompt([x, 974., room, 90.], keys[i], pad, &labels[i], width, ink);
        }
        let start = [1335., 981., 526., 76.];
        let hot = self.target(start, Action::Start);
        self.primary([1335., 988., 526., 62.], hot, self.board.status.is_empty());
        let host_pad = self.cx.view.manager.last_interaction_type[0] == 0;
        self.glyph([1478., 1001., 36., 36.], if host_pad { "Start" } else { "G" }, host_pad, WHITE);
        self.label([1518., 988., 180., 62.], words::START, 32., WHITE);
        self.label([1782., 988., 65., 62.], &words::player(0), 23., WHITE);
    }

    fn options(&mut self, i: usize) {
        let [x, y, w, _] = self.card_rect(i);
        self.image([x, y + 52., w, 222.], None, col(0x2d4376));
        let labels = [self.beta(beta_text::CONTROLS), words::COSMETICS.to_owned(), self.beta(beta_text::NAME)];
        for (k, a) in [Action::Controls(i), Action::Cosmetics(i), Action::Name(i)].into_iter().enumerate() {
            let r = option_rect(self.board.seats.len(), i, k as i32);
            if k == 0 || self.board.seats[i].locked {
                self.button(r, &labels[k], a);
            } else {
                self.secondary(r, false, false);
                self.label(r, &labels[k], 26., col(0x8997af));
            }
        }
    }

    fn pointer(&mut self, i: usize, [x, y]: [f64; 2]) {
        let c = player_color(i);
        // Keep the tip on the precise hit point, even when the nameplate must flip at a screen edge.
        let dx = if x > 1810. { -1. } else { 1. };
        let dy = if y > 1000. { -1. } else { 1. };
        let badge = [x + if dx > 0. { 21. } else { -69. }, y + if dy > 0. { 24. } else { -53. }, 48., 29.];
        self.plate(badge, c);
        self.label(badge, &words::player(i), 25., col(NAVY));
        // The menu's mesh vertices are in pixels. Draw the same arrow at three
        // sizes for an outline legible over dark and light portraits alike.
        let pixels = LobbyLayout::new(self.cx.view.viewport_pixels());
        let arrow = self.image([x, y, 1., 1.], None, WHITE);
        let mut quads = Vec::with_capacity(9);
        for (offset, scale, color) in [(0., 1., col(NAVY)), (3., 0.83, c), (7., 0.59, WHITE)] {
            let v = |u: f64, t: f64| crate::element::MeshVertex {
                pos: pixels.point([x + dx * 0.78 * (offset + u * scale), y + dy * 0.78 * (offset + t * scale)]),
                uv: [0.; 2],
                color,
            };
            quads.push([v(0., 0.), v(42., 24.), v(20., 23.), v(27., 27.)]);
            quads.push([v(0., 0.), v(27., 27.), v(10., 46.), v(18., 31.)]);
            quads.push([v(16., 28.), v(26., 23.), v(28., 49.), v(38., 44.)]);
        }
        wd(self.cx, arrow).mesh = Some(std::sync::Arc::new(quads));
    }
}
