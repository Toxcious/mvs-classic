//! Room Settings shares the custom lobby's header, backdrop and global navigation.
//! Reuse interactors across page changes to preserve focus.
#[path = "scope.rs"]
pub(super) mod scope;
use super::super::controls::{bind, quad_wobble};
use super::*;
use crate::menu::{
    list_look::{add, block, fit, label, plain, sized},
    screens::stage_select::tree::{FACE, col, pt},
    view::MenuView,
};
use crate::slate::{HAlign, Margin, VAlign};
type Rect = [f64; 4];
const W: f64 = 1920.;
const H: f64 = 1080.;
const WHITE: u32 = 0xf5ffff;
const MUTED: u32 = 0xb3c6ea;
const YELLOW: u32 = 0xffdf2d;
// The lobby's VerticalBox_101 starts 300 Slate units down, with 200 units at the right.
const LEFT: f64 = 595.;
const RIGHT: f64 = W - 150.;
const TOP: f64 = 287.;
const VIEW_H: f64 = 682.;
const ROW: f64 = 67.;
const STRIDE: f64 = ROW + 13.;
const HEADING: f64 = 67.;
const BUTTON: u32 = 0x202d44;
const OFF: u32 = 0x516585;
const DARK: u32 = 0x13192f;
const CYAN: u32 = 0x77c7ca;
const SLANT: f64 = -14.;
const SCALE: f64 = 1440. / H;

fn extra_width(cx: &Cx<'_>) -> f64 {
    let [w, h] = cx.view.viewport_size();
    if h > 0. { (H * w / h - W).max(0.) } else { 0. }
}

fn extra_height(cx: &Cx<'_>) -> f64 {
    let [w, h] = cx.view.viewport_size();
    if w > 0. { (W * h / w - H).max(0.) } else { 0. }
}

fn width(cx: &Cx<'_>) -> f64 {
    RIGHT - LEFT + extra_width(cx) - 8.
}

#[derive(Debug)]
struct Hit {
    root: WidgetId,
    hit: WidgetId,
    action: Action,
}
#[derive(Debug)]
pub(super) struct Board {
    pub(super) picker: scope::Picker,
    opened: f64,
    surface: WidgetId,
    frame: WidgetId,
    fixed: Pane,
    body: Pane,
    pub(super) scroll: WidgetId,
    content: WidgetId,
    mod_keys: Vec<ModKey>,
}
const BODY: u32 = H_ROW + 16;
#[derive(Debug)]
struct Pane {
    base: u32,
    background: WidgetId,
    focus: WidgetId,
    highlight: WidgetId,
    wobbler: WidgetId,
    art: WidgetId,
    targets: WidgetId,
    hits: Vec<Hit>,
    used: usize,
}
fn box_at(cx: &mut Cx<'_>, parent: WidgetId, [x, y, w, h]: Rect) -> WidgetId {
    let root = sized(cx, "RoomSlot", w * SCALE, h * SCALE);
    let r = wd(cx, root);
    r.h_align = HAlign::Left;
    r.v_align = VAlign::Top;
    r.pad.l = x * SCALE;
    r.pad.t = y * SCALE;
    add(cx, parent, root);
    root
}
fn layer(cx: &mut Cx<'_>, parent: WidgetId) -> WidgetId {
    let id = plain(cx, "Overlay", "RoomLayer");
    wd(cx, id).vis = Vis::SelfHitTestInvisible;
    add(cx, parent, id);
    id
}
impl Board {
    pub(super) fn new(cx: &mut Cx<'_>) -> Self {
        let overlay = find(cx, "Overlay_0");
        // The modal owns keyboard focus, but the lobby still owns the header and sidebar.
        // Only the board's controls should intercept pointer events above them.
        let mut parent = Some(overlay);
        while let Some(w) = parent {
            wd(cx, w).vis = Vis::SelfHitTestInvisible;
            parent = wd(cx, w).parent;
        }
        for child in cx.view.tree().widget(overlay).children.clone() {
            let widget = wd(cx, child);
            widget.vis = match widget.name.as_str() {
                "UI_CapturePlayersFocus" | "contextInteractor" => Vis::HitTestInvisible,
                _ => Vis::Collapsed,
            };
        }
        let outer = sized(cx, "RoomBoard", f64::NAN, f64::NAN);
        wd(cx, outer).vis = Vis::SelfHitTestInvisible;
        add(cx, overlay, outer);
        let surface = layer(cx, outer);
        let fixed = Pane::new(cx, surface, H_ROW);
        let frame = box_at(cx, surface, [LEFT, TOP, 1., 1.]);
        wd(cx, frame).vis = Vis::SelfHitTestInvisible;
        let scroll = plain(cx, "ScrollBox", "SettingsScroll");
        wd(cx, scroll).vis = Vis::Visible;
        add(cx, frame, scroll);
        let content = sized(cx, "SettingsRows", f64::NAN, VIEW_H * SCALE);
        wd(cx, content).vis = Vis::SelfHitTestInvisible;
        add(cx, scroll, content);
        let rows = layer(cx, content);
        let body = Pane::new(cx, rows, BODY);
        let picker = scope::Picker::new(cx, surface);
        cx.view.manager.register_scrollbox(scroll);
        cx.view.manager.on_scroll.add(Handler { owner: cx.w, id: H_SCROLL });
        let board =
            Self { picker, opened: cx.now(), surface, frame, fixed, body, scroll, content, mod_keys: Vec::new() };
        board.tick(cx);
        board
    }
    /// Ease the content in while the lobby's own backdrop and navigation stay still.
    /// On resize, widen the two columns and use any extra height for scrolling.
    pub(super) fn tick(&self, cx: &mut Cx<'_>) -> bool {
        let focused = cx.view.manager.get_currently_focused(0);
        self.fixed.update_focus(cx, focused);
        self.body.update_focus(cx, focused);
        self.picker.update_focus(cx, focused);
        let t = (1. - (cx.now() - self.opened) / 0.15).clamp(0., 1.);
        let surface = wd(cx, self.surface);
        surface.opacity = 1. - t * t;
        surface.transform.translation[0] = 12. * SCALE * t * t;
        let w = (width(cx) + 52.) * SCALE;
        let h = (VIEW_H + extra_height(cx)) * SCALE;
        let frame = wd(cx, self.frame);
        let resized = (frame.w_override - w).abs() > 0.01 || (frame.h_override - h).abs() > 0.01;
        if resized {
            frame.w_override = w;
            frame.h_override = h;
        }
        resized
    }
    pub(super) fn first(&self) -> Option<WidgetId> {
        self.fixed.hits.first().map(|h| h.hit)
    }
    pub(super) fn event(&self, id: u32) -> Option<Action> {
        let pane = if id >= scope::BASE {
            &self.picker.pane
        } else if id < BODY {
            &self.fixed
        } else {
            &self.body
        };
        pane.hits[..pane.used].get((id - pane.base) as usize).map(|h| h.action)
    }
    pub(super) fn paint(&mut self, cx: &mut Cx<'_>, model: &Model<'_>, ctx: &str) {
        // The relay can move a mod between groups. Keep D-pad focus on the same
        // mod and switch, while letting the mouse follow the current hit test.
        let focus = cx.view.manager.get_currently_focused(0);
        let follow =
            self.body.hits[..self.body.used].iter().find(|h| Some(h.hit) == focus).and_then(|h| match h.action {
                Action::Mod(index, on) if !cx.view.manager.cursor_mode[0] => {
                    let key = self.mod_keys.get(index)?;
                    model.mods.iter().position(|row| row.key == *key).map(|pos| (pos, on))
                }
                _ => None,
            });
        self.mod_keys.clear();
        if model.tab == Tab::Mods {
            self.mod_keys.extend(model.mods.iter().map(|row| row.key.clone()));
        }
        self.fixed.clear(cx);
        self.body.clear(cx);
        self.fixed.chrome(cx, model);
        let (height, offset) = self.body.rows(cx, model);
        let view_h = VIEW_H + extra_height(cx);
        wd(cx, self.content).h_override = height.max(view_h) * SCALE;
        if model.reveal.is_some() {
            crate::menu::scroll::set_scroll_offset(cx.view.tree_mut(), self.scroll, offset * SCALE);
        }
        self.fixed.finish(cx, ctx, None);
        self.body.finish(cx, ctx, Some(self.scroll));
        self.picker.paint(cx, model, ctx, &self.fixed, &self.body);
        if let Some((index, on)) = follow
            && let Some(h) = self.body.hits[..self.body.used]
                .iter()
                .find(|h| matches!(h.action,Action::Mod(i,b) if i==index && b==on))
            && Some(h.hit) != focus
        {
            crate::menu::manager::Manager::set_focused(cx, h.hit);
        }
    }
}
impl Pane {
    fn update_focus(&self, cx: &mut Cx<'_>, focused: Option<WidgetId>) {
        let control = self.hits[..self.used].iter().find(|h| Some(h.hit) == focused);
        wd(cx, self.focus).vis = if control.is_some() { Vis::HitTestInvisible } else { Vis::Hidden };
        let visible = wd(cx, self.wobbler).vis != Vis::Hidden;
        if control.is_some() != visible {
            quad_wobble(cx, self.wobbler, !visible);
            wd(cx, self.wobbler).vis = if visible { Vis::Hidden } else { Vis::HitTestInvisible };
        }
        if let Some(h) = control {
            let face = wd(cx, h.root);
            let (pad, shear, w, height) = (face.pad, face.transform.shear, face.w_override, face.h_override);
            let frame = wd(cx, self.focus);
            frame.pad = pad;
            frame.transform.shear = shear;
            frame.w_override = w;
            frame.h_override = height;
            // The lobby highlight extends beyond its slot. Keep it inside the gap between switches.
            let (x, y) = if height <= 42. * SCALE { (6., 6.) } else { (2., 4.5) };
            wd(cx, self.highlight).pad = Margin { l: x * SCALE, r: x * SCALE, t: y * SCALE, b: y * SCALE };
        }
    }

    fn new(cx: &mut Cx<'_>, surface: WidgetId, base: u32) -> Self {
        let background = layer(cx, surface);
        wd(cx, background).vis = Vis::HitTestInvisible;
        // Draw the same moving backing as the lobby drops underneath the controls.
        let focus_slot = box_at(cx, surface, [0., 0., 1., 1.]);
        let backing = layer(cx, focus_slot);
        // Keep a narrow rim even when the moving corners pull inside the control.
        let rim = block(cx, "FocusRim", col(0xe4ffeb));
        let pad = -2. * SCALE;
        wd(cx, rim).pad = Margin { l: pad, t: pad, r: pad, b: pad };
        add(cx, backing, rim);
        let focus = MenuView::create(cx, "UI_FocusedCommon");
        add(cx, backing, focus);
        let wobbler = cx.view.tree().find_in(focus, "Wobbler");
        let art = layer(cx, surface);
        wd(cx, art).vis = Vis::HitTestInvisible;
        let targets = layer(cx, surface);
        Self { base, background, focus: focus_slot, highlight: focus, wobbler, art, targets, hits: vec![], used: 0 }
    }
    fn target(&mut self, cx: &mut Cx<'_>, area: Rect, action: Action) {
        let i = self.used;
        self.used += 1;
        if i == self.hits.len() {
            let root = box_at(cx, self.targets, area);
            wd(cx, root).vis = Vis::SelfHitTestInvisible;
            let stack = layer(cx, root);
            let hit = MenuView::create(cx, "UI_Interactor");
            wd(cx, hit).h_align = HAlign::Fill;
            wd(cx, hit).v_align = VAlign::Fill;
            add(cx, stack, hit);
            let b = self.base + u32::try_from(i).expect("settings control");
            bind(cx, hit, |s| &mut s.on_click, b);
            self.hits.push(Hit { root, hit, action });
        }
        let h = &mut self.hits[i];
        h.action = action;
        let [x, y, w, height] = area;
        let r = wd(cx, h.root);
        r.vis = Vis::SelfHitTestInvisible;
        r.transform.shear[0] = if matches!(action, Action::Tab(_)) { SLANT } else { 0. };
        r.pad = Margin { l: x * SCALE, t: y * SCALE, ..Default::default() };
        r.w_override = w * SCALE;
        r.h_override = height * SCALE;
        interactor::set_interactable(cx, h.hit, true);
    }
    fn picture(&self, cx: &mut Cx<'_>, area: Rect, name: &str, color: u32, opacity: f64) {
        let slot = box_at(cx, self.art, area);
        let id = crate::menu::screens::stage_select::tree::picture(
            cx,
            "RoomPicture",
            Some(name),
            [area[2] * SCALE, area[3] * SCALE],
            col(color),
        );
        wd(cx, id).opacity = opacity;
        add(cx, slot, id);
    }
    fn fill(&self, cx: &mut Cx<'_>, area: Rect, color: u32) -> WidgetId {
        Self::paint_fill(cx, self.art, area, color)
    }
    fn paint_fill(cx: &mut Cx<'_>, layer: WidgetId, area: Rect, color: u32) -> WidgetId {
        let slot = box_at(cx, layer, area);
        let id = block(cx, "RoomFill", col(color));
        add(cx, slot, id);
        id
    }
    fn line(&self, cx: &mut Cx<'_>, area: Rect, s: &str, size: f64, color: u32, center: bool) {
        let slot = box_at(cx, self.art, area);
        let t = label(cx, "RoomText", FACE, pt(size * SCALE), col(color));
        wd(cx, t).text = s.into();
        let fit = fit(cx, t);
        if center {
            wd(cx, t).h_align = HAlign::Center;
            wd(cx, fit).h_align = HAlign::Center;
        }
        wd(cx, fit).v_align = VAlign::Center;
        add(cx, slot, fit);
    }
    fn button(&mut self, cx: &mut Cx<'_>, area: Rect, s: &str, color: u32, action: Action) {
        let [x, y, w, h] = area;
        let border = color == BUTTON;
        self.fill(cx, area, if border { CYAN } else { color });
        if border {
            self.fill(cx, [x + 2., y + 2., w - 4., h - 4.], color);
        }
        self.line(
            cx,
            [x + 6., y, w - 12., h],
            &s.to_uppercase(),
            if matches!(s, "<" | ">") {
                28.
            } else if h > 50. {
                23.
            } else {
                20.
            },
            if color == YELLOW { DARK } else { WHITE },
            true,
        );
        self.target(cx, area, action);
    }

    fn clear(&mut self, cx: &mut Cx<'_>) {
        for layer in [self.background, self.art] {
            for old in cx.view.tree().widget(layer).children.clone() {
                MenuView::discard(cx, old);
            }
        }
        self.used = 0;
    }
    fn chrome(&mut self, cx: &mut Cx<'_>, model: &Model<'_>) {
        let v = model.view;
        let tab = model.tab;
        let end = RIGHT + extra_width(cx);
        let bottom = H + extra_height(cx);
        self.fill(cx, [555., 225., 2., bottom - 262.], 0x3c4454);
        for (i, t) in Tab::ALL.into_iter().enumerate() {
            if t == Tab::Mods && model.mods.is_empty() {
                continue;
            }
            let on = t == tab;
            let y = 225. + i as f64 * 75. - if on { 2. } else { 0. };
            let color = if on { DARK } else { WHITE };
            let x = 132.;
            let w = if on { 380. } else { 361. };
            let layers: &[(f64, u32)] = if on { &[(60., 0xf29a19), (57., YELLOW)] } else { &[(56., 0x24304c)] };
            for &(height, fill) in layers {
                let face = self.fill(cx, [x, y, w, height], fill);
                wd(cx, face).transform.shear = [SLANT, 0.];
                if !on {
                    // Let the pale focus backing brighten the inactive tab on hover.
                    wd(cx, face).opacity = 0.94;
                }
            }
            if on {
                for j in 0..3 {
                    let slash = self.fill(cx, [x + w - 35. + j as f64 * 10., y, 6., 57.], 0xf8c71f);
                    wd(cx, slash).transform.shear = [SLANT, 0.];
                }
            }
            self.picture(cx, [x + 31., y + 15., 28., 28.], t.icon(), color, 1.);
            self.line(cx, [x + 79., y, 238., 57.], &t.name().to_uppercase(), 25., color, false);
            if t == Tab::Mods {
                self.fill(cx, [391., y + 14., 37., 29.], 0x1b2451);
                self.line(cx, [391., y + 14., 37., 29.], &model.mods.len().to_string(), 19., WHITE, true);
            }
            self.target(cx, [x, y, w, if on { 60. } else { 56. }], Action::Tab(t));
        }
        self.line(cx, [LEFT, 216., 600., 65.], &tab.name().to_uppercase(), 41., WHITE, false);
        self.fill(cx, [LEFT, TOP - 2., end - LEFT, 2.], 0x404858);
        self.fill(cx, [LEFT, bottom - 106., end - LEFT, 2.], 0x3b4352);
        let y = bottom - 91.;
        if !v.leader {
            let (x, y) = if tab == Tab::Fighters { (LEFT, y) } else { (end - 186., 221.) };
            self.fill(cx, [x, y, 186., 48.], 0x10162c);
            self.line(cx, [x, y, 186., 48.], words::VIEW, 21., CYAN, true);
        } else if !matches!(tab, Tab::Overview | Tab::Mods) {
            let reset = if tab == Tab::Fighters { model.picker.reset_label() } else { words::RESET.to_string() };
            self.button(cx, [LEFT, y, 300., 53.], &reset, BUTTON, Action::Reset);
        }
        if !model.note.is_empty() {
            self.line(cx, [LEFT + 310., y, end - LEFT - 630., 53.], model.note, 21., MUTED, true);
        }
        self.button(
            cx,
            [end - 310., y, 310., 53.],
            if v.leader { words::DONE } else { words::BACK },
            0xff8807,
            Action::Done,
        );
    }
    fn heading(&self, cx: &mut Cx<'_>, y: f64, name: &str) {
        let accent = self.fill(cx, [2., y + 26., 7., 22.], 0x93eee7);
        wd(cx, accent).transform.shear = [-14., 0.];
        let title = name.to_uppercase();
        let line = (title.chars().count() as f64 * 12. + 18.).min(940.);
        self.line(cx, [21., y + 12., line, 49.], &title, 24., 0x93eee7, false);
        let remaining = width(cx) - line - 31.;
        self.fill(cx, [line + 31., y + 37., remaining, 2.], 0x365364);
    }
    fn rows(&mut self, cx: &mut Cx<'_>, model: &Model<'_>) -> (f64, f64) {
        if model.tab == Tab::Mods {
            return (self.mods(cx, model), 0.);
        }
        let total = width(cx);
        let col = (total + 28.) / 2.;
        let mut y = 0.;
        let mut right = false;
        let mut section = None;
        let mut offset = 0.;
        if model.tab == Tab::Overview {
            self.heading(cx, y, Tab::Match.name());
            for (i, value) in model.summary.iter().enumerate() {
                let unit = (total + 12.) / model.summary.len() as f64;
                let x = unit * i as f64;
                let label = if i == 1 && model.view.options.stocks { text::STOCKS } else { words::LABELS[i] };
                self.fill(cx, [x, HEADING, unit - 12., 96.], 0x202a41);
                self.fill(cx, [x, HEADING, 4., 96.], 0x465670);
                self.line(cx, [x + 20., 80., unit - 48., 26.], label, 19., MUTED, false);
                self.line(cx, [x + 20., 105., unit - 48., 42.], value, 29., WHITE, false);
            }
            y = HEADING + 96.;
            if model.view.online {
                self.heading(cx, y, words::ACCESS);
                for (i, item) in model.items.iter().filter(|a| a.tab == Tab::Overview).enumerate() {
                    self.item(cx, model, item, col * i as f64, y + HEADING);
                }
                y += HEADING + ROW;
            }
            self.heading(cx, y, &words::count(model.items.iter().filter(|a| a.tab != Tab::Overview).count()));
            y += HEADING;
        }
        for (i, item) in model.items.iter().enumerate() {
            if item.tab == Tab::Overview {
                continue;
            }
            if model.tab != Tab::Overview && item.section != section {
                if right {
                    y += STRIDE;
                    right = false;
                }
                if section.is_some() {
                    y -= STRIDE - ROW;
                }
                section = item.section;
                if let Some(title) = section {
                    self.heading(cx, y, title);
                    y += HEADING;
                }
            }
            if model.reveal == Some(i) && i > 0 {
                offset = (y - HEADING).max(0.);
            }
            self.item(cx, model, item, if right { col } else { 0. }, y);
            if right {
                y += STRIDE;
            }
            right = !right;
        }
        if right {
            y += STRIDE;
        }
        (y, offset)
    }
    fn mods(&mut self, cx: &mut Cx<'_>, m: &Model<'_>) -> f64 {
        let mut y = 0.;
        let mut index = 0;
        let total = width(cx);
        let bonus = total - 1167.;
        for group in m.mods.chunk_by(|a, b| a.group == b.group) {
            self.heading(cx, y, &format!("{}   {}", group[0].group, group.len()));
            y += HEADING;
            for row in group {
                Self::paint_fill(cx, self.background, [0., y, total, ROW], 0x202a41);
                self.fill(cx, [0., y, 4., ROW], 0x465670);
                self.line(cx, [21., y, 300. + bonus / 2., ROW], &row.name, 23., WHITE, false);
                self.line(cx, [333. + bonus / 2., y, 160., ROW], &row.kind, 20., MUTED, false);
                self.line(cx, [510. + bonus / 2., y, 194., ROW], &row.status, 22., WHITE, false);
                self.line(cx, [720. + bonus / 2., y, 244. + bonus / 2., ROW], &row.players, 22., WHITE, false);
                if m.view.leader {
                    self.switch(cx, total - 15., y, row.enabled, Action::Mod(index, false), Action::Mod(index, true));
                } else {
                    self.line(
                        cx,
                        [total - 182., y, 167., ROW],
                        if row.enabled { text::ON } else { text::OFF },
                        22.,
                        WHITE,
                        true,
                    );
                }
                index += 1;
                y += STRIDE;
            }
        }
        y
    }
    fn switch(&mut self, cx: &mut Cx<'_>, right: f64, y: f64, on: bool, off_action: Action, on_action: Action) {
        for (i, (s, a)) in [(text::OFF, off_action), (text::ON, on_action)].into_iter().enumerate() {
            self.button(
                cx,
                [right - 167. + 88. * i as f64, y + 13., 79., 41.],
                s,
                if on != (i == 1) {
                    BUTTON
                } else if on {
                    YELLOW
                } else {
                    OFF
                },
                a,
            );
        }
    }
    fn finish(&mut self, cx: &mut Cx<'_>, ctx: &str, scroll: Option<WidgetId>) {
        for h in self.hits.iter().skip(self.used) {
            wd(cx, h.root).vis = Vis::Collapsed;
            interactor::set_interactable(cx, h.hit, false);
        }
        let hits: Vec<_> = self.hits[..self.used].iter().map(|h| h.hit).collect();
        batch_set_context(cx, &hits, ctx);
        if let Some(sb) = scroll {
            interactor::batch_set_scroll_box(cx, &hits, sb);
        }
    }

    fn item(&mut self, cx: &mut Cx<'_>, m: &Model<'_>, item: &Item, x: f64, y: f64) {
        let overview = m.tab == Tab::Overview && item.tab != Tab::Overview;
        let w = (width(cx) - 28.) / 2.;
        let rect = [x, y, w, ROW];
        let right = x + w - 15.;
        let changed = item.current != item.standard && item.tab != Tab::Overview;
        let layer = if !overview && matches!(item.action, Action::Set(_)) { self.background } else { self.art };
        Self::paint_fill(cx, layer, rect, if changed { 0x293756 } else { 0x202a41 });
        self.fill(cx, [x, y, 4., ROW], if changed { YELLOW } else { 0x465670 });
        let value = if changed { YELLOW } else { WHITE };
        let buttons = m.view.leader && !overview && !item.binary && matches!(item.action, Action::Set(_));
        self.line(cx, [x + 23., y, w - if buttons { 268. } else { 220. }, ROW], &item.label, 23., WHITE, false);
        if overview {
            self.target(cx, rect, Action::Inspect(item.tab, item.index, item.scope));
            self.line(cx, [right - 158., y, 128., ROW], &item.current, 22., value, true);
            self.line(cx, [right - 25., y, 25., ROW], ">", 24., value, true);
        } else if !m.view.leader {
            self.line(cx, [right - 168., y, 168., ROW], &item.current, 22., value, true);
        } else {
            match item.action {
                Action::Set(_) if item.binary => {
                    self.switch(cx, right, y, item.current == text::ON, item.prev, item.action)
                }
                Action::Set(_) => {
                    self.button(cx, [right - 220., y + 13., 47., 41.], "<", BUTTON, item.prev);
                    self.line(cx, [right - 170., y, 120., ROW], &item.current, 23., value, true);
                    self.button(cx, [right - 47., y + 13., 47., 41.], ">", BUTTON, item.action);
                }
                _ => {
                    self.line(cx, [right - 154., y, 154., ROW], &item.current, 21., value, true);
                    self.target(cx, rect, item.action);
                }
            }
        }
    }
}
