//! Controller Setup. A selected device stays selected by instance ID when the order changes.
//! The app owns discovery and capture. The panel only reads its snapshot and sends commands.
mod diagram;

use super::{ButtonSecondary, Cx, Handler, InputCapture, Margin, MenuView, Vis, WidgetId, json, set_focused, wd};
use crate::controllers::{self, Command, Device, Style};
use crate::menu::custom_text::controller as words;
use crate::menu::widgets::controls::interactor::set_interactable;
use crate::slate::{HAlign, StretchDir, VAlign};
use crate::text::Justify;

pub(super) const ID: &str = "controller_setup";
pub(super) const PAGE: &str = "PanelControllerSetup";
pub(super) const FIRST: u32 = 100;
const WHITE: crate::bundle::Rgba = [0.87, 0.97, 0.92, 1.0];
const AQUA: crate::bundle::Rgba = [0.18, 0.59, 0.58, 1.0];
const RULE: crate::bundle::Rgba = [0.031, 0.049, 0.084, 1.0];
const GOLD: crate::bundle::Rgba = [1.0, 0.58, 0.021, 1.0];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Action {
    Previous,
    Next,
    Test,
    Rumble,
    Icons,
    Slot,
    Enable,
    Faces,
    Map,
    Reset,
    Advance,
    Cancel,
}

use Action::*;

type Rect = [f64; 4];

fn place(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId, [l, t, r, b]: Rect) {
    let w = wd(cx, child);
    w.anchors = [0.0; 4];
    w.align = [0.0; 2];
    w.offsets = Margin { l, t, r, b };
    w.auto_size = false;
    cx.view.tree_mut().add(parent, child);
}

fn node(cx: &mut Cx<'_>, kind: &str, name: &str) -> WidgetId {
    let b = cx.view.bundle.clone();
    let w = cx.view.tree_mut().create_plain(&b, kind, name);
    wd(cx, w).vis = Vis::SelfHitTestInvisible;
    w
}

fn block(cx: &mut Cx<'_>, root: WidgetId, rect: Rect, color: crate::bundle::Rgba) -> WidgetId {
    let w = node(cx, "Image", "PadPlate");
    let x = wd(cx, w);
    x.color = color;
    x.brush_tint = [1.0; 4];
    x.vis = Vis::HitTestInvisible;
    place(cx, root, w, rect);
    w
}

/// Shrink text only when needed. Device names and some driver messages vary in length.
fn text(cx: &mut Cx<'_>, root: WidgetId, name: &str, rect: Rect, size: f64, center: bool) -> WidgetId {
    let fit = node(cx, "ScaleBox", "PadFit");
    wd(cx, fit).stretch_dir = StretchDir::DownOnly;
    place(cx, root, fit, rect);
    let w = node(cx, "TextBlock", name);
    let x = wd(cx, w);
    x.typeface = Some("NormsCond-ExtraBoldItalic".into());
    x.font_size = size * 0.75;
    x.upper = true;
    x.color = WHITE;
    x.letter_spacing = -15.0;
    x.h_align = if center { HAlign::Center } else { HAlign::Left };
    x.justify = if center { Justify::Center } else { Justify::Left };
    x.v_align = VAlign::Center;
    x.vis = Vis::HitTestInvisible;
    cx.view.tree_mut().add(fit, w);
    w
}

fn visible(cx: &mut Cx<'_>, w: WidgetId, show: bool) {
    wd(cx, w).vis = if show { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
}

/// The value and right chevron share one navigable target. The left chevron is mouse-only.
#[derive(Debug)]
struct Choice {
    reverse: WidgetId,
    arrows: [WidgetId; 2],
    focus: WidgetId,
}

const REVERSE: u32 = 32;

impl Choice {
    fn make(cx: &mut Cx<'_>, rows: WidgetId, y: f64, action: Action, label: &str, id: u32) -> Self {
        block(cx, rows, [0., y + 60., 700., 2.], RULE);
        let focus = block(cx, rows, [0., y, 700., 60.], [0.029, 0.049, 0.078, 1.]);
        let line = text(cx, rows, "PadLabel", [20., y, 360., 60.], 25., false);
        wd(cx, line).text = label.into();
        wd(cx, line).color = [0.56, 0.61, 0.63, 1.];
        let arrows = [(422., "ui_icons_arrowsingle_l"), (670., "ui_icons_arrowsingle")].map(|(x, name)| {
            let path = crate::slate::resolve(&cx.view.bundle, name);
            cx.view.load_texture(&path);
            let arrow = block(cx, rows, [x - 14., y + 16., 28., 28.], AQUA);
            wd(cx, arrow).name = format!("Pad{action:?}Arrow");
            wd(cx, arrow).tex = Some(path);
            arrow
        });
        let spot = node(cx, "Overlay", &format!("PadReverse{action:?}"));
        place(cx, rows, spot, [390., y, 64., 60.]);
        let reverse = MenuView::create(cx, "UI_Interactor");
        wd(cx, reverse).h_align = HAlign::Fill;
        wd(cx, reverse).v_align = VAlign::Fill;
        cx.view.tree_mut().add(spot, reverse);
        if let Some(state) = cx.view.manager.interactor_mut(reverse) {
            state.navigable = false;
            state.on_click.add(Handler { owner: cx.w, id: id + REVERSE });
        }
        Self { reverse, arrows, focus }
    }

    fn refresh(&self, cx: &mut Cx<'_>, forward: WidgetId, usable: bool) {
        if cx.view.manager.interactor(self.reverse).is_some_and(|s| s.is_enabled() != usable) {
            set_interactable(cx, self.reverse, usable);
        }
        let mut focused = false;
        for (i, arrow) in [self.reverse, forward].into_iter().zip(self.arrows) {
            let state = cx.view.manager.interactor(i);
            focused |= state.is_some_and(|s| s.is_focused || s.hovered);
            wd(cx, arrow).color = if state.is_some_and(|s| s.hovered) { WHITE } else { AQUA };
            wd(cx, arrow).opacity = if usable { 1. } else { 0.35 };
        }
        wd(cx, self.focus).opacity = if focused && usable { 1. } else { 0. };
    }
}

#[derive(Debug)]
pub(super) struct Setup {
    showing: bool,
    capture: bool,
    exit_start: Option<f64>,
    held: Option<String>,
    selected: Option<u32>,
    confirm: Option<Action>,
    name: WidgetId,
    subtitle: WidgetId,
    status: WidgetId,
    live: WidgetId,
    diagram: diagram::Diagram,
    rows: WidgetId,
    wizard: WidgetId,
    progress: WidgetId,
    step: WidgetId,
    prompt: WidgetId,
    help: WidgetId,
    choices: Vec<(Action, Choice)>,
    buttons: Vec<(Action, WidgetId)>,
}

impl Setup {
    pub(super) fn make(cx: &mut Cx<'_>, switcher: WidgetId) -> Self {
        let fit = node(cx, "ScaleBox", PAGE);
        let root = node(cx, "CanvasPanel", "PadCanvas");
        wd(cx, fit).stretch_dir = StretchDir::DownOnly;
        wd(cx, root).h_align = HAlign::Center;
        wd(cx, root).v_align = VAlign::Center;
        // The Settings switcher leaves room for a scroll bar on the right and the angled edge on the left.
        // Centre the diagram and all its hit boxes together in the spare space on this page.
        wd(cx, root).transform.scale = [1.45; 2];
        cx.view.tree_mut().add(fit, root);
        let name = text(cx, root, "PadName", [82., 0., 536., 53.], 40., true);
        let subtitle = text(cx, root, "PadKind", [86., 51., 528., 32.], 24., true);
        wd(cx, subtitle).color = AQUA;
        block(cx, root, [0., 100., 700., 2.], RULE);
        let live = text(cx, root, "PadLive", [0., 457., 700., 34.], 23., true);
        let diagram = diagram::Diagram::make(cx, root);
        let status = text(cx, root, "PadStatus", [0., 824., 700., 38.], 22., true);
        wd(cx, status).color = GOLD;
        let rows = node(cx, "CanvasPanel", "PadRows");
        place(cx, root, rows, [0., 462., 700., 352.]);
        let mut choices = Vec::new();
        let wizard = node(cx, "CanvasPanel", "PadWizard");
        place(cx, root, wizard, [0., 462., 700., 352.]);
        block(cx, wizard, [0., 39., 700., 7.], RULE);
        let progress = block(cx, wizard, [0., 39., 0., 7.], AQUA);
        let step = text(cx, wizard, "PadStep", [0., 74., 700., 42.], 27., true);
        wd(cx, step).color = AQUA;
        let prompt = text(cx, wizard, "PadPrompt", [0., 120., 700., 64.], 39., true);
        let help = text(cx, wizard, "PadHint", [0., 193., 700., 42.], 22., true);
        let mut buttons = Vec::new();
        for (action, parent, rect, label) in [
            (Previous, root, [0., 9., 68., 65.], words::PREVIOUS),
            (Next, root, [632., 9., 68., 65.], words::NEXT),
            (Test, root, [0., 388., 340., 56.], words::TEST),
            (Rumble, root, [360., 388., 340., 56.], words::RUMBLE),
            (Icons, rows, [454., 0., 246., 60.], words::LABELS),
            (Slot, rows, [454., 62., 246., 60.], words::SLOT),
            (Enable, rows, [454., 124., 246., 60.], words::USE),
            (Faces, rows, [454., 186., 246., 60.], words::FACES),
            (Map, rows, [0., 276., 340., 56.], words::MAP),
            (Reset, rows, [360., 276., 340., 56.], words::RESET),
            (Advance, wizard, [0., 256., 340., 56.], words::SKIP),
            (Cancel, wizard, [360., 256., 340., 56.], words::CANCEL),
        ] {
            let handler = Handler { owner: cx.w, id: FIRST + buttons.len() as u32 };
            let tag = format!("Pad{action:?}");
            if matches!(action, Icons | Slot | Enable | Faces) {
                choices.push((action, Choice::make(cx, rows, rect[1], action, label, handler.id)));
                // Only the row paints focus. Keep the extra click area over the right arrow
                // out of the label's centred layout between the chevrons.
                let value = node(cx, "CanvasPanel", &tag);
                place(cx, parent, value, rect);
                text(cx, value, "label", [0., 0., 184., 60.], 26., true);
                let forward = MenuView::create(cx, "UI_Interactor");
                place(cx, value, forward, [0., 0., rect[2], rect[3]]);
                if let Some(state) = cx.view.manager.interactor_mut(forward) {
                    state.on_click.add(handler);
                }
                buttons.push((action, value));
                continue;
            }
            let b = MenuView::create(cx, "UI_ButtonSecondary");
            let t = cx.view.tree_mut();
            t.widget_mut(b).name.clone_from(&tag);
            t.set_prop(b, "tag", json!(tag));
            t.set_prop(b, "buttonLabel", json!({"CultureInvariantString": label}));
            t.set_prop(b, "FontSize", json!(20));
            t.set_prop(b, "LabelPadding", json!({"Left": 8, "Right": 8, "Top": 2, "Bottom": 2}));
            place(cx, parent, b, rect);
            cx.visit::<ButtonSecondary, _>(b, |button, _| button.on_click.add(handler));
            buttons.push((action, b));
        }
        MenuView::add_child(cx, switcher, fit, None);
        Self {
            showing: false,
            capture: false,
            exit_start: None,
            held: None,
            selected: None,
            confirm: None,
            name,
            subtitle,
            status,
            live,
            diagram,
            rows,
            wizard,
            progress,
            step,
            prompt,
            help,
            choices,
            buttons,
        }
    }

    pub(super) fn open(&mut self, cx: &mut Cx<'_>) {
        if !self.showing {
            self.showing = true;
            controllers::send(Command::Show(true));
            self.tick(cx);
        }
    }

    pub(super) fn close(&mut self) {
        if self.showing {
            self.showing = false;
            self.capture = false;
            self.exit_start = None;
            self.held = None;
            self.confirm = None;
            controllers::send(Command::Show(false));
        }
    }

    pub(super) fn interactors(&self, cx: &Cx<'_>) -> Vec<WidgetId> {
        self.buttons
            .iter()
            .map(|&(_, w)| ButtonSecondary::interactor(cx, w))
            .chain(self.choices.iter().map(|(_, c)| c.reverse))
            .collect()
    }

    pub(super) fn focus_first(&self, cx: &mut Cx<'_>) {
        if let Some((_, w)) = self.buttons.iter().find(|(a, _)| *a == Icons) {
            let i = ButtonSecondary::interactor(cx, *w);
            set_focused(cx, i, false);
        }
    }

    pub(super) fn tick(&mut self, cx: &mut Cx<'_>) {
        if !self.showing {
            return;
        }
        let panel = controllers::panel();
        let wanted = panel.wizard.as_ref().map(|w| w.id).or(self.selected);
        let index = panel.devices.iter().position(|d| Some(d.id) == wanted).unwrap_or_default();
        let device = panel.devices.get(index);
        let id = device.map(|d| d.id);
        if id != self.selected {
            self.selected = id;
            self.confirm = None;
            if panel.testing {
                controllers::send(Command::Test(false));
            }
        }
        let mapping = panel.wizard.is_some();
        let capturing = mapping || panel.testing;
        if capturing && !self.capture {
            cx.view.set_user_focus(cx.w);
        }
        self.capture = capturing;
        if !capturing {
            self.held = None;
        }
        let connected = device.is_some();
        visible(cx, self.rows, connected && !capturing);
        visible(cx, self.wizard, capturing);
        let target = panel.wizard.as_ref().filter(|w| !w.ready).map(|w| w.step);
        self.diagram.refresh(cx, device, target);
        // Testing reserves all pad buttons, including cancel. A chord leaves the test without a keyboard.
        let mut held = 0.0;
        if panel.testing && device.is_some_and(|d| d.buttons & 0x300 == 0x300) {
            let now = cx.view.now();
            held = (now - *self.exit_start.get_or_insert(now)).clamp(0.0, 1.0);
            if held >= 1.0 {
                controllers::send(Command::Test(false));
                self.exit_start = None;
            }
        } else {
            self.exit_start = None;
        }
        wd(cx, self.live).text = if !connected || !capturing {
            ""
        } else if target.is_some() {
            words::TARGET
        } else if device.is_some_and(|d| !d.mapped) {
            words::NEEDS_MAP
        } else if panel.testing {
            words::ACTIVE
        } else {
            words::INPUTS
        }
        .into();
        wd(cx, self.live).color = if panel.testing { GOLD } else { WHITE };
        wd(cx, self.name).text = device.map_or_else(|| words::EMPTY.into(), |d| d.name.replace(['\n', '\r'], " "));
        wd(cx, self.subtitle).text = device.map_or_else(
            || words::CONNECT.into(),
            |d| format!("{} / {}     {}     {}", index + 1, panel.devices.len(), d.detected.label(), slot_label(d)),
        );
        if let Some(w) = &panel.wizard {
            let count = (w.step + 1).min(w.total);
            wd(cx, self.progress).offsets.r = 700. * count as f64 / w.total.max(1) as f64;
            wd(cx, self.step).text = format!("{count} / {}", w.total);
            wd(cx, self.prompt).text = if w.ready { words::REVIEW.into() } else { w.prompt.clone() };
            wd(cx, self.help).text = if w.ready {
                words::MAP_REVIEW
            } else if w.armed {
                words::MAP_HINT
            } else {
                words::RELEASE_FIRST
            }
            .into();
            wd(cx, self.help).color = if !w.armed && !w.ready { GOLD } else { WHITE };
        }
        if panel.testing
            && let Some(d) = device
        {
            let [back, start] = diagram::exit_labels(d);
            wd(cx, self.progress).offsets.r = 700. * held;
            wd(cx, self.step).text.clear();
            wd(cx, self.prompt).text = words::PRESS.into();
            wd(cx, self.help).color = WHITE;
            wd(cx, self.help).text = words::test_exit(back, start);
        }
        let status = match self.confirm {
            Some(Reset) => words::RESET_WARNING,
            Some(Enable) => words::DISABLE_WARNING,
            _ if target.is_some() => words::SHARED,
            _ if !panel.status.is_empty() => &panel.status,
            _ if !mapping && device.is_some_and(|d| !d.mapped) => words::UNMAPPED,
            _ => "",
        };
        wd(cx, self.status).text = status.into();
        let mapped = device.is_some_and(|d| d.mapped);
        for &(action, button) in &self.buttons {
            let show = match action {
                Previous | Next => panel.devices.len() > 1 && !capturing,
                Test => !mapping && (connected || panel.testing),
                Rumble => !mapping && connected,
                Advance | Cancel => mapping,
                _ => !capturing && connected,
            };
            visible(cx, button, show);
            if !show {
                continue;
            }
            let usable = match action {
                Enable => mapped,
                Faces => device.is_some_and(|d| !d.custom),
                Test => mapped || panel.testing,
                Slot | Rumble => mapped && device.is_some_and(|d| d.enabled),
                _ => true,
            };
            let i = ButtonSecondary::interactor(cx, button);
            if cx.view.manager.interactor(i).is_some_and(|s| s.is_enabled() != usable) {
                set_interactable(cx, i, usable);
            }
            if let Some((_, choice)) = self.choices.iter().find(|(a, _)| *a == action) {
                choice.refresh(cx, i, usable);
                let value = cx.view.tree().find_in(button, "label");
                wd(cx, value).opacity = if usable { 1. } else { 0.55 };
            }
            if let Some(d) = device {
                let label = match action {
                    Icons => d.style.label(),
                    Slot => &slot_label(d),
                    Enable if !d.mapped => words::NEEDS_MAP,
                    Enable if self.confirm == Some(Enable) => words::CONFIRM_DISABLE,
                    Enable if d.enabled => words::ENABLED,
                    Enable => words::DISABLED,
                    Faces if d.custom => words::CUSTOM,
                    Faces if panel.by_position => words::POSITION,
                    Faces => words::LETTERS,
                    Test if panel.testing => words::STOP,
                    Test => words::TEST,
                    Reset if self.confirm == Some(Reset) => words::CONFIRM_RESET,
                    Reset => words::RESET,
                    Advance if panel.wizard.as_ref().is_some_and(|w| w.ready) => words::ACCEPT,
                    Advance => words::SKIP,
                    _ => continue,
                };
                let l = cx.view.tree().find_in(button, "label");
                if cx.view.tree().widget(l).text != label {
                    wd(cx, l).text = label.into();
                }
            }
        }
    }

    pub(super) fn clicked(&mut self, index: u32) {
        if !self.showing {
            return;
        }
        let reverse = index >= REVERSE;
        let Some(&(action, _)) = self.buttons.get((index % REVERSE) as usize) else {
            return;
        };
        let panel = controllers::panel();
        if let Some(w) = &panel.wizard {
            match action {
                Advance => controllers::send(if w.ready { Command::Accept } else { Command::Skip }),
                Cancel => controllers::send(Command::Cancel),
                _ => (),
            }
            return;
        }
        if panel.testing && action == Test {
            controllers::send(Command::Test(false));
            return;
        }
        if panel.testing && action != Rumble {
            return;
        }
        let Some(index) = panel.devices.iter().position(|d| Some(d.id) == self.selected) else {
            return;
        };
        let d = &panel.devices[index];
        let id = d.id;
        if !d.mapped && matches!(action, Enable | Test | Rumble | Slot) {
            return;
        }
        let confirmed = self.confirm.take() == Some(action);
        let cycle = |i: usize, n: usize| (i + if reverse { n - 1 } else { 1 }) % n;
        let cmd = match action {
            Previous | Next => {
                let len = panel.devices.len();
                let next = if action == Next { (index + 1) % len } else { (index + len - 1) % len };
                self.selected = Some(panel.devices[next].id);
                return;
            }
            Icons => Command::Style(id, Style::ALL[cycle(d.style as usize, Style::ALL.len())]),
            Slot => Command::Assign(id, d.slot.map_or(if reverse { 3 } else { 0 }, |i| cycle(i, 4))),
            Faces if d.custom => return,
            Faces => Command::ByPosition(!panel.by_position),
            Reset | Enable if !confirmed && (action == Reset || d.enabled) => {
                self.confirm = Some(action);
                return;
            }
            Enable => Command::Enabled(id, !d.enabled),
            Reset => Command::Reset(id),
            Test => Command::Test(true),
            Rumble => Command::Rumble(id),
            Map => Command::Map(id),
            Advance | Cancel => return,
        };
        controllers::send(cmd);
    }
}

fn slot_label(d: &Device) -> String {
    if !d.enabled { words::DISABLED.into() } else { d.slot.map_or_else(|| words::UNASSIGNED.into(), words::slot) }
}

impl InputCapture for Setup {
    fn is_listening(&self) -> bool {
        self.capture
    }

    fn on_preview_key_down(&mut self, _cx: &mut Cx<'_>, key: &str) -> bool {
        // Ignore keyboard repeats so holding Space doesn't skip multiple steps.
        if self.held.as_deref() == Some(key) {
            return true;
        }
        let panel = controllers::panel();
        let cmd = match key {
            "Escape" if panel.testing => Command::Test(false),
            "Escape" => Command::Cancel,
            "Enter" if panel.wizard.as_ref().is_some_and(|w| w.ready) => Command::Accept,
            "SpaceBar" if panel.wizard.as_ref().is_some_and(|w| !w.ready) => Command::Skip,
            _ => return true,
        };
        self.held = Some(key.into());
        controllers::send(cmd);
        true
    }

    fn on_key_up(&mut self, _cx: &mut Cx<'_>, key: &str) {
        if self.held.as_deref() == Some(key) {
            self.held = None;
        }
    }

    fn process_mouse_event(&mut self, _cx: &mut Cx<'_>, _key: &str) -> bool {
        false
    }
}
