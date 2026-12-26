//! UI_ColorButton and UI_ColorPicker: the Interface page's colour
//! rows. A colour is a CentralPalette row, named by the row's name. (the port's own) Or it is the player's own, from
//! the wheel and the brightness bar beside the swatches (color_wheel.rs).

use std::any::Any;

use mvs_view::skins::{bound_colour, custom_colour};

use super::buttons::{CLEAR, HOVER_BACKING, WHITE};
use super::color_wheel::{self, ColorWheel, Hsv, Part};
use super::interactor::{batch_set_context, set_focused};
use super::tooltip::tooltip_params;
use super::{bind, find, focus_frame, ist, quad_color, wd};
use crate::bundle::Rgba;
use crate::menu::controller::{Controller, Cx, Event, Handler, InputCapture};
use crate::menu::list_look::{add, block};
use crate::menu::manager::{MenuKey, menu_key};
use crate::menu::scroll::{ScrollDestination, scroll_into_view};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::text;
use crate::slate::{HAlign, Margin, Vis, WidgetId};

// ---------- UI_ColorButton ----------

const B_CLICK: u32 = 1;
const B_FOCUS: u32 = 2;
const B_UNFOCUS: u32 = 3;

/// A swatch of a colour picker's grid. Its Palette Entry is a CentralPalette row.
#[derive(Debug, Default)]
pub struct ColorButton {
    pub on_click_with_source: Event<WidgetId>,
    pub on_click: Event<()>,
    pub palette_entry: String,
}

impl ColorButton {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(ColorButton::default())
    }

    pub fn interactor(cx: &Cx<'_>, w: WidgetId) -> WidgetId {
        cx.view.tree().find_in(w, "UI_Interactor")
    }

    /// The row's UI colour (magenta for a row the palette lacks).
    fn colour(&self, cx: &Cx<'_>) -> Rgba {
        cx.view.palette().get(&self.palette_entry).copied().unwrap_or([1.0, 0.0, 1.0, 1.0])
    }

    /// Init: the Palette Entry and the swatch's colour.
    pub fn init(&mut self, cx: &mut Cx<'_>, row: &str) {
        self.palette_entry = row.to_string();
        let c = self.colour(cx);
        let q = find(cx, "WBP_Quadrilateral");
        quad_color(cx, q, c);
    }

    fn focus_anim(&self, cx: &mut Cx<'_>, play: &str, stop: &str) {
        let c = self.colour(cx);
        let q = find(cx, "WBP_Quadrilateral");
        quad_color(cx, q, c);
        let me = cx.w;
        if cx.view.is_animation_playing(me, stop) {
            cx.view.stop_animation(me, stop);
        }
        cx.view.play(me, play, false, 1.0);
    }
}

impl Controller for ColorButton {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let i = Self::interactor(cx, cx.w);
        // OnClick @207 -> @10: OnClickWithSource(self), then OnClick
        bind(cx, i, |s| &mut s.on_click, B_CLICK);
        // OnFocus @212 / OnUnfocus @380: the colour again, and the focus animation (the other one stopped)
        bind(cx, i, |s| &mut s.on_focus, B_FOCUS);
        bind(cx, i, |s| &mut s.on_unfocus, B_UNFOCUS);
    }

    /// PreConstruct @54: the focus wobble SelfHitTestInvisible, Hidden with Hide Wobble.
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let hide = super::prop_bool(cx, "Hide Wobble");
        let w = find(cx, "UI_FocusedCommon");
        wd(cx, w).vis = if hide { Vis::Hidden } else { Vis::SelfHitTestInvisible };
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        let (fc, i) = (find(cx, "UI_FocusedCommon"), Self::interactor(cx, cx.w));
        focus_frame(cx, fc, i);
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, _arg: &dyn Any) {
        match id {
            B_CLICK => {
                let me = cx.w;
                cx.emit(self, |c: &ColorButton| &c.on_click_with_source, &me);
                cx.emit(self, |c: &ColorButton| &c.on_click, &());
            }
            B_FOCUS => self.focus_anim(cx, "OnFocus", "OnUnfocus"),
            B_UNFOCUS => self.focus_anim(cx, "OnUnfocus", "OnFocus"),
            _ => {}
        }
    }
}

// ---------- UI_ColorPicker ----------

const P_CLICK: u32 = 1;
const P_FOCUS: u32 = 2;
const P_UNFOCUS: u32 = 3;
const P_INTERACTOR_FOCUSED: u32 = 4;
const P_SWATCH: u32 = 5;
const P_WHEEL: u32 = 6;
const P_BAR: u32 = 7;
const P_BAR_FOCUS: u32 = 8;
const P_BAR_UNFOCUS: u32 = 9;

/// How far a key's press moves the wheel's marker (the wheel's radius 1) or the bar's (its length 1), how long a held
/// key waits before it goes on, and how fast it and the full stick go then (per second).
const KEY_STEP: f64 = 0.02;
const KEY_WAIT: f64 = 0.25;
const KEY_SPEED: f64 = 0.8;
const STICK_SPEED: f64 = 1.2;

/// How far the dropdown reaches below its row.
const BELOW: f64 = color_wheel::PANEL[1] - 28.0;

/// The player moves a marker: with the mouse's button down, or with the keys or the stick of player `.0` after a
/// press on the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Mouse(Part),
    Keys(Part, usize),
}

impl Hold {
    fn part(self) -> Part {
        match self {
            Hold::Mouse(p) | Hold::Keys(p, _) => p,
        }
    }
}

/// A row with its label and the current colour; a click opens the grid of swatches in place (menuContainer, below
/// the row). The grid's swatches are made by Populate Colors, five to a row. A swatch's click selects its colour,
/// collapses the grid and broadcasts OnClosed and OnColorSelected; the row keeps its open look (Open stays true) until
/// the next click on it or a focus outside it.
#[derive(Debug, Default)]
pub struct ColorPicker {
    /// The CentralPalette row picked.
    pub on_color_selected: Event<String>,
    pub on_closed: Event<()>,
    open: bool,
    color_buttons: Vec<WidgetId>,
    /// Each swatch's Palette Entry, beside `color_buttons`: a swatch's click reaches the picker while the swatch's own
    /// controller dispatches it, so the picker cannot read the swatch then.
    color_rows: Vec<String>,
    color_interactors: Vec<WidgetId>,
    /// Selected Palette Entry (a CentralPalette row name; '' = the class default, no row).
    pub selected: String,
    /// (the port's own) The wheel and the bar, the colour they show, what the player holds of them, and the colour
    /// and the entry a cancel goes back to, from the first change on.
    wheel: Option<ColorWheel>,
    /// The page under the open dropdown's row: it takes the pointer from the rows there.
    side: Option<WidgetId>,
    colour: Hsv,
    hold: Option<Hold>,
    before: Option<(Hsv, String)>,
    bar_focused: bool,
    /// The directions held (left, right, up, down) and for how long.
    held: [Option<f64>; 4],
    /// The page scrolls to show the opened dropdown whole, once it is laid out.
    reveal: bool,
}

impl ColorPicker {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(ColorPicker::default())
    }

    fn main_interactor(cx: &Cx<'_>) -> WidgetId {
        find(cx, "mainInteractor")
    }

    pub fn interactors(&self, cx: &Cx<'_>) -> Vec<WidgetId> {
        let mut list = vec![Self::main_interactor(cx)];
        list.extend(&self.color_interactors);
        list.extend(self.wheel.iter().flat_map(|w| w.interactors));
        list
    }

    /// UpdateContext @916.
    pub fn update_context(&self, cx: &mut Cx<'_>, ctx: &str) {
        let list = self.interactors(cx);
        batch_set_context(cx, &list, ctx);
    }

    /// ToggleOpen(Open) @1109: opens when the argument is false, else closes and broadcasts OnClosed.
    pub fn toggle_open(&mut self, cx: &mut Cx<'_>, is_open: bool) {
        let label = find(cx, "Label");
        let fill = find(cx, "QuadFill");
        let arrow = find(cx, "arrow");
        let backing = find(cx, "HoverBacking");
        let border = find(cx, "CurrentColorQuad_Border");
        if !is_open {
            self.show_menu(cx, true);
            let l = wd(cx, label);
            l.opacity = 1.0;
            l.font_size = 20.0;
            wd(cx, backing).color = HOVER_BACKING;
            self.reveal = true;
            self.focus_selected_color(cx);
            wd(cx, border).vis = Vis::SelfHitTestInvisible;
            wd(cx, fill).opacity = 1.0;
            wd(cx, arrow).transform.scale = [1.0, -1.0];
            self.open = true;
            return;
        }
        self.show_menu(cx, false);
        let l = wd(cx, label);
        l.opacity = 0.65;
        l.font_size = 18.0;
        wd(cx, backing).color = CLEAR;
        wd(cx, border).vis = Vis::Hidden;
        wd(cx, fill).opacity = 0.4;
        wd(cx, arrow).transform.scale = [1.0, 1.0];
        self.open = false;
        cx.emit(self, |c: &ColorPicker| &c.on_closed, &());
    }

    /// menuContainer shown over the page or collapsed.
    fn show_menu(&mut self, cx: &mut Cx<'_>, on: bool) {
        let menu = find(cx, "menuContainer");
        wd(cx, menu).vis = if on { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        if let Some(side) = self.side {
            wd(cx, side).vis = if on { Vis::Visible } else { Vis::Collapsed };
        }
        if !on {
            self.release();
        }
        Self::raise(cx, on);
    }

    /// Slate paints by layer id, and the grid (a CanvasPanel child, MaxLayerId + 1) sits deeper than the later rows
    /// of the page's ScrollBox, so it draws and hit-tests over them.
    // Deviation: the port's paint is in sibling order: the open picker's row is raised over its ScrollBox siblings.
    fn raise(cx: &mut Cx<'_>, on: bool) {
        let mut w = cx.w;
        while let Some(parent) = cx.view.tree().widget(w).parent {
            wd(cx, w).paint_order = i32::from(on);
            if cx.view.tree().widget(parent).kind == "ScrollBox" {
                break;
            }
            w = parent;
        }
    }

    /// ButtonClicked @1855.
    fn button_clicked(&mut self, cx: &mut Cx<'_>, b: WidgetId) {
        let Some(row) = self.color_buttons.iter().position(|&x| x == b).map(|k| self.color_rows[k].clone()) else {
            return;
        };
        self.set_selected_palette_entry(cx, &row);
        self.show_menu(cx, false);
        cx.emit(self, |c: &ColorPicker| &c.on_closed, &());
        cx.emit(self, |c: &ColorPicker| &c.on_color_selected, &row);
    }

    fn focus_visuals(cx: &mut Cx<'_>, on: bool) {
        let fill = find(cx, "QuadFill");
        wd(cx, fill).opacity = if on { 1.0 } else { 0.4 };
        let label = find(cx, "Label");
        let l = wd(cx, label);
        l.opacity = if on { 1.0 } else { 0.65 };
        l.font_size = if on { 20.0 } else { 18.0 };
        let b = find(cx, "HoverBacking");
        wd(cx, b).color = if on { HOVER_BACKING } else { CLEAR };
        // @2252
        let arrow = find(cx, "arrow");
        let a = wd(cx, arrow);
        a.color = WHITE;
        a.transform.scale = [1.0, 1.0];
    }

    /// FocusSelectedColor (@3003 -> @572): the swatch of the selected row takes the focus; (the port's own) the wheel for
    /// a colour of the player's own.
    fn focus_selected_color(&self, cx: &mut Cx<'_>) {
        for (&b, row) in self.color_buttons.iter().zip(&self.color_rows) {
            if *row == self.selected {
                let i = ColorButton::interactor(cx, b);
                set_focused(cx, i, false);
                return;
            }
        }
        if let Some(w) = &self.wheel {
            set_focused(cx, w.interactor(Part::Wheel), false);
        }
    }

    /// Populate Colors: a UI_ColorButton per entry, its click bound, added to menuGrid at (Row, Column), five columns.
    pub fn populate_colors(&mut self, cx: &mut Cx<'_>, entries: &[String]) {
        let grid = find(cx, "menuGrid");
        for b in std::mem::take(&mut self.color_buttons) {
            MenuView::discard(cx, b);
        }
        self.color_rows.clear();
        self.color_interactors.clear();
        let me = cx.w;
        for (n, e) in entries.iter().enumerate() {
            let w = MenuView::create(cx, "UI_ColorButton");
            cx.visit::<ColorButton, _>(w, |b, cx| {
                b.on_click_with_source.add(Handler { owner: me, id: P_SWATCH });
                b.init(cx, e);
            });
            self.color_buttons.push(w);
            self.color_rows.push(e.clone());
            let x = wd(cx, w);
            x.row = (n / 5) as i32;
            x.col = (n % 5) as i32;
            MenuView::add_child(cx, grid, w, None);
            let i = ColorButton::interactor(cx, w);
            self.color_interactors.push(i);
        }
        self.add_wheel(cx);
    }

    /// (the port's own) The wheel and the bar at the swatches' left, in a dropdown made wider to the left. The room
    /// left of it under the row is the dropdown's too: the rows there take no hover, which would close it.
    fn add_wheel(&mut self, cx: &mut Cx<'_>) {
        if self.wheel.is_none() {
            let [room, menu, grid] = ["SizeBox_3", "Overlay_2", "menuGrid"].map(|n| find(cx, n));
            wd(cx, room).w_override += color_wheel::PANEL[0];
            wd(cx, grid).h_align = HAlign::Right;
            let w = ColorWheel::make(cx, menu);
            let side = block(cx, "DropdownSide", CLEAR);
            let x = wd(cx, side);
            x.vis = Vis::Collapsed;
            x.anchors = [0.0, 1.0, 1.0, 1.0];
            x.offsets = Margin { l: 0.0, t: 0.0, r: 0.0, b: BELOW };
            x.paint_order = -1;
            let canvas = find(cx, "CanvasPanel_0");
            add(cx, canvas, side);
            self.side = Some(side);
            bind(cx, w.interactor(Part::Wheel), |s| &mut s.on_click, P_WHEEL);
            bind(cx, w.interactor(Part::Bar), |s| &mut s.on_click, P_BAR);
            bind(cx, w.interactor(Part::Bar), |s| &mut s.on_focus, P_BAR_FOCUS);
            bind(cx, w.interactor(Part::Bar), |s| &mut s.on_unfocus, P_BAR_UNFOCUS);
            self.wheel = Some(w);
        }
        let Some(w) = &self.wheel else { return };
        let [wheel, bar] = w.interactors;
        let main = Self::main_interactor(cx);
        let first = |row: usize| self.color_interactors.get(row * 5).copied();
        for row in 0..self.color_interactors.len().div_ceil(5) {
            if let Some(s) = first(row).and_then(|i| ist(cx, i)) {
                s.manual_left = Some(wheel);
            }
        }
        if let Some(s) = ist(cx, wheel) {
            s.manual_up = Some(main);
            s.manual_down = Some(bar);
            s.manual_right = first(1).or(first(0));
        }
        if let Some(s) = ist(cx, bar) {
            s.manual_up = Some(wheel);
        }
    }

    /// What the player held is let go, the colour kept.
    fn release(&mut self) {
        self.hold = None;
        self.before = None;
        self.held = [None; 4];
    }

    /// A colour from the wheel or the bar: shown, and told as a swatch's pick; the dropdown stays open.
    fn pick(&mut self, cx: &mut Cx<'_>, colour: Hsv) {
        if colour == self.colour {
            return;
        }
        if self.before.is_none() {
            self.before = Some((self.colour, self.selected.clone()));
        }
        self.colour = colour;
        self.tell(cx, &colour.row());
    }

    fn tell(&mut self, cx: &mut Cx<'_>, row: &str) {
        if self.selected != row {
            self.set_selected_palette_entry(cx, row);
            cx.emit(self, |c: &ColorPicker| &c.on_color_selected, &row.to_string());
        }
    }

    /// The colour from before the player moved anything; false when nothing was moved.
    fn cancel(&mut self, cx: &mut Cx<'_>) -> bool {
        let before = self.before.take();
        self.release();
        let Some((colour, row)) = before else { return false };
        self.colour = colour;
        self.tell(cx, &row);
        true
    }

    /// A press on the wheel or the bar: the mouse drags the marker from there, a key or a pad's button takes hold of it.
    fn take_hold(&mut self, cx: &mut Cx<'_>, part: Part, player: i32) {
        self.release();
        self.hold = Some(if cx.view.left_down() {
            Hold::Mouse(part)
        } else {
            Hold::Keys(part, usize::try_from(player).unwrap_or(0).min(3))
        });
        cx.view.set_user_focus(cx.w);
        self.follow_mouse(cx);
    }

    fn follow_mouse(&mut self, cx: &mut Cx<'_>) {
        if let (Some(Hold::Mouse(part)), Some(w), Some(mouse)) = (self.hold, &self.wheel, cx.view.mouse)
            && let Some(c) = w.pointed(cx.view.tree(), part, mouse, self.colour)
        {
            self.pick(cx, c);
        }
    }

    /// The marker moved by the keys or the stick.
    fn nudge(&mut self, cx: &mut Cx<'_>, part: Part, by: [f64; 2]) {
        if by != [0.0; 2] {
            let c = match part {
                Part::Wheel => self.colour.moved(by),
                Part::Bar => self.colour.brightened(by[0]),
            };
            self.pick(cx, c);
        }
    }

    /// The part the direction keys move the marker of: the held one, or the bar while it is focused.
    fn keyed(&self) -> Option<Part> {
        match self.hold {
            Some(Hold::Mouse(_)) => None,
            Some(Hold::Keys(part, _)) => Some(part),
            None => self.bar_focused.then_some(Part::Bar),
        }
    }

    /// The held keys and the stick for a frame.
    fn move_held(&mut self, cx: &mut Cx<'_>, dt: f64) {
        let Some(part) = self.keyed() else { return };
        let mut by = [0.0; 2];
        for (k, h) in self.held.iter_mut().enumerate() {
            if let Some(t) = h {
                *t += dt;
                if *t > KEY_WAIT {
                    by[k / 2] += if k % 2 == 0 { -1.0 } else { 1.0 } * KEY_SPEED * dt;
                }
            }
        }
        if let Some(Hold::Keys(_, p)) = self.hold {
            let m = &cx.view.manager;
            by[0] += m.move_x[p] * STICK_SPEED * dt;
            by[1] += m.move_y[p] * STICK_SPEED * dt;
        }
        self.nudge(cx, part, by);
    }

    /// The page scrolled as far as shows the whole dropdown.
    fn show_whole(&mut self, cx: &mut Cx<'_>) {
        let menu = find(cx, "SizeBox_3");
        // (closed, it has no height: the frame it opens in has not laid it out)
        if cx.view.tree().arranged(menu)[3] <= 0.0 {
            return;
        }
        self.reveal = false;
        let main = Self::main_interactor(cx);
        if let Some(sb) = ist(cx, main).and_then(|s| s.scroll_box) {
            scroll_into_view(cx.view.tree_mut(), sb, menu, true, ScrollDestination::IntoView, 0.0);
        }
    }

    /// SetSelectedPaletteEntry: the current colour quad takes the row's UI colour (or the player's own).
    fn set_selected_palette_entry(&mut self, cx: &mut Cx<'_>, row: &str) {
        self.selected = row.to_string();
        if self.colour.row() != row {
            self.colour = color_wheel::of_binding(cx, row).unwrap_or_default();
        }
        if let Some(c) = bound_colour(cx.view.palette(), row) {
            let q = find(cx, "CurrentColorQuad");
            quad_color(cx, q, c);
        }
    }

    /// SetSelectedColorByColorID: the palette choice of that row, when there is one; (the
    /// port's own) or the player's own colour.
    pub fn set_selected_color_by_color_id(&mut self, cx: &mut Cx<'_>, row: &str) {
        if cx.view.palette_choices().iter().any(|r| r == row) || custom_colour(row).is_some() {
            self.set_selected_palette_entry(cx, row);
        }
    }
}

impl Controller for ColorPicker {
    /// OnInitialized @704: the focus visuals' interactor, the manager's OnInteractorFocused, the label.
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let i = Self::main_interactor(cx);
        let fc = find(cx, "UI_FocusedCommon");
        focus_frame(cx, fc, i);
        let me = cx.w;
        cx.view.manager.on_interactor_focused.add(Handler { owner: me, id: P_INTERACTOR_FOCUSED });
        self.pre_construct(cx);
        // OnClick @680: ToggleOpen(Open)
        bind(cx, i, |s| &mut s.on_click, P_CLICK);
        bind(cx, i, |s| &mut s.on_focus, P_FOCUS);
        bind(cx, i, |s| &mut s.on_unfocus, P_UNFOCUS);
    }

    /// PreConstruct @634.
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let t = text(cx.view.tree().props(cx.w).get("LabelText"));
        let l = find(cx, "Label");
        wd(cx, l).text = t;
    }

    /// Construct @2624: a Tooltip is the row's tip.
    fn construct(&mut self, cx: &mut Cx<'_>) {
        let tip = text(cx.view.tree().props(cx.w).get("Tooltip"));
        if !tip.is_empty() {
            let i = Self::main_interactor(cx);
            if let Some(s) = ist(cx, i) {
                s.tooltip_params = tooltip_params(&tip, true, 850.0, -25.0, 12);
            }
        }
    }

    /// Destruct @905 (the port lets go of the manager's binding).
    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.manager.on_interactor_focused.remove(Handler { owner: me, id: P_INTERACTOR_FOCUSED });
        self.release();
        self.bar_focused = false;
    }

    fn tick(&mut self, cx: &mut Cx<'_>, dt: f64) {
        let menu = find(cx, "menuContainer");
        if self.wheel.is_none() || !cx.view.tree().widget(menu).shown() {
            return;
        }
        if self.reveal {
            self.show_whole(cx);
        }
        self.follow_mouse(cx);
        if matches!(self.hold, Some(Hold::Mouse(_))) && !cx.view.left_down() {
            self.release();
        }
        self.move_held(cx, dt);
        let (colour, held) = (self.colour, self.hold.map(Hold::part));
        if let Some(w) = &mut self.wheel {
            w.draw(cx, colour, held);
        }
    }

    fn as_input_capture(&mut self) -> Option<&mut dyn InputCapture> {
        Some(self)
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            P_CLICK => {
                let open = self.open;
                self.toggle_open(cx, open);
            }
            // mainInteractor OnFocus @2008 / OnUnfocus @2375: nothing while open
            P_FOCUS | P_UNFOCUS if !self.open => {
                let on = id == P_FOCUS;
                let b = find(cx, "CurrentColorQuad_Border");
                wd(cx, b).vis = if on { Vis::SelfHitTestInvisible } else { Vis::Hidden };
                Self::focus_visuals(cx, on);
            }
            // OnInteractorFocused @995: a focus outside the row and its swatches closes it
            P_INTERACTOR_FOCUSED => {
                if let Some(&i) = arg.downcast_ref::<WidgetId>()
                    && !self.interactors(cx).contains(&i)
                {
                    self.toggle_open(cx, true);
                }
            }
            P_SWATCH => {
                if let Some(&b) = arg.downcast_ref::<WidgetId>() {
                    self.button_clicked(cx, b);
                }
            }
            P_WHEEL | P_BAR => {
                let player = arg.downcast_ref::<i32>().copied().unwrap_or(0);
                self.take_hold(cx, if id == P_WHEEL { Part::Wheel } else { Part::Bar }, player);
            }
            P_BAR_FOCUS => {
                self.bar_focused = true;
                cx.view.set_user_focus(cx.w);
            }
            P_BAR_UNFOCUS => {
                self.bar_focused = false;
                self.release();
            }
            _ => {}
        }
    }
}

/// (the port's own) The wheel and the bar: what is held has every input until it is let go; the focused bar alone has
/// left and right, and a cancel after them.
impl InputCapture for ColorPicker {
    fn is_listening(&self) -> bool {
        self.hold.is_some() || self.bar_focused
    }

    fn holds_pointer(&self) -> bool {
        self.hold.is_some()
    }

    fn on_preview_key_down(&mut self, cx: &mut Cx<'_>, key: &str) -> bool {
        let holds = self.hold.is_some();
        // (a held key's repeats: the marker already moves by itself, and the press that took hold is no second one)
        let repeat = cx.view.key_repeat;
        let k = match menu_key(key) {
            Some(MenuKey::Cancel) => return self.cancel(cx) || holds,
            Some(MenuKey::Submit) => {
                if matches!(self.hold, Some(Hold::Keys(..))) && !repeat {
                    self.release();
                }
                return holds;
            }
            Some(MenuKey::Left) => 0,
            Some(MenuKey::Right) => 1,
            Some(MenuKey::Up) => 2,
            Some(MenuKey::Down) => 3,
            None => return holds,
        };
        let Some(part) = self.keyed() else { return holds };
        if part == Part::Bar && k >= 2 {
            return holds;
        }
        if !repeat {
            self.held[k] = Some(0.0);
            let step = if k % 2 == 0 { -KEY_STEP } else { KEY_STEP };
            self.nudge(cx, part, if k < 2 { [step, 0.0] } else { [0.0, step] });
        }
        true
    }

    fn on_key_up(&mut self, _cx: &mut Cx<'_>, key: &str) {
        match menu_key(key) {
            Some(MenuKey::Left) => self.held[0] = None,
            Some(MenuKey::Right) => self.held[1] = None,
            Some(MenuKey::Up) => self.held[2] = None,
            Some(MenuKey::Down) => self.held[3] = None,
            _ => {}
        }
    }

    /// A press while the keys hold the marker lets it go; the right button cancels.
    fn process_mouse_event(&mut self, cx: &mut Cx<'_>, key: &str) -> bool {
        if self.hold.is_none() {
            return false;
        }
        match key {
            "RightMouseButton" => {
                self.cancel(cx);
            }
            "LeftMouseButton" => self.release(),
            _ => {}
        }
        true
    }
}
