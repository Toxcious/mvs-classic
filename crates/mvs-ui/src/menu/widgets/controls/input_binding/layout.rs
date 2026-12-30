//! The Controls table. Keep the two original buttons and their input labels under each device.
use super::{
    BIND_SLOTS, BIND_TINT_GP, CLEAR, Cx, HAlign, HOVER_BACKING, Margin, Rgba, VAlign, Vis, WidgetId, find, json, wd,
};
use crate::menu::custom_text::controls as words;
use crate::slate::{StretchDir, resolve};

const TITLE: f64 = 241.;
const KEY: f64 = 176.;
const INK: Rgba = [0.007, 0.012, 0.051, 1.];
const GOLD: Rgba = [1., 0.61, 0.024, 1.];
const WHITE: Rgba = [0.91, 0.97, 1., 1.];

fn node(cx: &mut Cx<'_>, parent: WidgetId, kind: &str, name: &str) -> WidgetId {
    let bundle = cx.view.bundle.clone();
    let t = cx.view.tree_mut();
    let w = t.create_plain(&bundle, kind, name);
    t.widget_mut(w).vis = Vis::HitTestInvisible;
    t.add(parent, w);
    w
}

fn label(cx: &mut Cx<'_>, parent: WidgetId, name: &str, text: &str, size: f64, color: Rgba) -> WidgetId {
    let id = node(cx, parent, "TextBlock", name);
    let w = wd(cx, id);
    w.typeface = Some("NormsCond-ExtraBoldItalic".into());
    w.font_size = size;
    w.text = text.into();
    w.color = color;
    w.upper = true;
    w.h_align = HAlign::Center;
    w.v_align = VAlign::Center;
    id
}

fn image(cx: &mut Cx<'_>, parent: WidgetId, size: [f64; 2], color: Rgba) -> WidgetId {
    let id = node(cx, parent, "Image", "BindingPlate");
    let w = wd(cx, id);
    w.color = color;
    w.brush_w = size[0];
    w.brush_h = size[1];
    w.h_align = HAlign::Center;
    w.v_align = VAlign::Center;
    id
}

fn icon(cx: &mut Cx<'_>, parent: WidgetId, size: f64, color: Rgba, name: &str) {
    let path = resolve(&cx.view.bundle, name);
    cx.view.load_texture(&path);
    let id = image(cx, parent, [size; 2], color);
    wd(cx, id).tex = Some(path);
}

// Deviation: UI_InputBindingSet leaves its columns unlabelled and aligns the slots to the right of each title.
pub(super) fn headings(cx: &mut Cx<'_>) {
    let presets = find(cx, "HorizontalBox_0");
    wd(cx, presets).pad = Margin { l: 30., b: 40., ..Margin::default() };
    let title = find(cx, "TextBlock_61");
    let t = wd(cx, title);
    t.fill = TITLE;
    t.pad = Margin::default();
    t.opacity = 0.9;
    t.font_size = 23.;
    for name in ["Btn_Default", "Btn_Legacy"] {
        let button = find(cx, name);
        let w = wd(cx, button);
        w.fill = KEY;
        w.h_align = HAlign::Center;
        w.pad = Margin::default();
        cx.view.tree_mut().set_prop(button, "OverrideSize", json!({"X": 246, "Y": 70}));
    }
    let container = find(cx, "BindingsContainer");
    let row = node(cx, container, "HorizontalBox", "BindingHeadings");
    wd(cx, row).pad = Margin { l: 30., t: 10., b: 12., ..Margin::default() };
    for (name, title, fill) in [
        ("ActionHeading", words::ACTION, TITLE),
        ("PrimaryHeading", words::PRIMARY, KEY),
        ("AlternateHeading", words::ALTERNATE, KEY),
    ] {
        let id = label(cx, row, name, title, 20., [0.37, 0.49, 0.65, 1.]);
        let w = wd(cx, id);
        w.fill = fill;
        w.letter_spacing = 35.;
        if name == "ActionHeading" {
            w.h_align = HAlign::Left;
        }
    }
    let rule = image(cx, container, [0., 3.], [0.1, 0.14, 0.23, 1.]);
    wd(cx, rule).h_align = HAlign::Fill;
}

pub(super) fn row(cx: &mut Cx<'_>) {
    let cells = find(cx, "HorizontalBox_4");
    wd(cx, cells).pad.r = 0.;
    let title = find(cx, "ActionTitle");
    let action = node(cx, cells, "VerticalBox", "BindingAction");
    wd(cx, action).fill = TITLE;
    wd(cx, action).v_align = VAlign::Center;
    let fit = node(cx, action, "ScaleBox", "FitAction");
    wd(cx, fit).stretch_dir = StretchDir::DownOnly;
    wd(cx, title).h_align = HAlign::Left;
    cx.view.tree_mut().add(fit, title);
    let keys = find(cx, "KeyContainer");
    wd(cx, keys).fill = 2. * KEY;
    wd(cx, keys).h_align = HAlign::Fill;
    cx.view.tree_mut().add(cells, keys);

    // Empty labels have no size in the imported tree. Keep the plus inside the existing hit target.
    for (_, button, _, cell) in BIND_SLOTS {
        let slot = find(cx, cell);
        wd(cx, slot).pad = Margin::default();
        wd(cx, slot).h_align = HAlign::Fill;
        let b = find(cx, button);
        wd(cx, b).h_align = HAlign::Center;
        cx.view.tree_mut().set_prop(b, "OverrideSize", json!({"X": 226, "Y": 76}));
        let empty = node(cx, slot, "Overlay", "EmptyBinding");
        wd(cx, empty).h_align = HAlign::Center;
        wd(cx, empty).v_align = VAlign::Center;
        image(cx, empty, [172., 60.], [0.044, 0.08, 0.13, 1.]);
        image(cx, empty, [166., 54.], [0.01, 0.015, 0.035, 1.]);
        icon(cx, empty, 36., BIND_TINT_GP, "ui_icons_plus");
    }
    let overlay = find(cx, "Overlay_0");
    let edge = image(cx, overlay, [9., 0.], GOLD);
    let w = wd(cx, edge);
    w.name = "BindingEdge".into();
    w.h_align = HAlign::Left;
    w.v_align = VAlign::Fill;
    w.vis = Vis::Collapsed;
}

pub(super) fn emphasis(cx: &mut Cx<'_>, focused: bool, listening: bool) {
    let title = find(cx, "ActionTitle");
    let t = wd(cx, title);
    t.opacity = if focused || listening { 1. } else { 0.88 };
    t.font_size = if listening { 34. } else { 23. };
    let edge = find(cx, "BindingEdge");
    wd(cx, edge).vis = if listening { Vis::HitTestInvisible } else { Vis::Collapsed };
    let backing = find(cx, "HoverBacking");
    let b = wd(cx, backing);
    b.brush_h = if listening { 176. } else { 120. };
    b.color = if listening {
        [0.031, 0.046, 0.175, 1.]
    } else if focused {
        HOVER_BACKING
    } else {
        CLEAR
    };
}

pub(super) fn listen(cx: &mut Cx<'_>, cell: &str, keyboard: bool, guest_pad: bool) {
    let action = find(cx, "BindingAction");
    let cancel = node(cx, action, "HorizontalBox", "CancelBinding");
    wd(cx, cancel).pad.t = 8.;
    wd(cx, cancel).h_align = HAlign::Left;
    wd(cx, cancel).vis = Vis::Visible;
    if guest_pad {
        label(cx, cancel, "StickCancel", words::STICK_CANCEL, 19., WHITE);
    } else {
        let cap = node(cx, cancel, "Overlay", "EscapeCap");
        image(cx, cap, [55., 34.], WHITE);
        let key = cx.view.text.key_names().name("Escape");
        let text = label(cx, cap, "EscapeKey", &key, 17., INK);
        wd(cx, text).upper = false;
        let cancel_label = cx.view.game_text("C03C53674EB021AA0C59289480324884").to_owned();
        let text = label(cx, cancel, "CancelLabel", &cancel_label, 19., WHITE);
        wd(cx, text).pad.l = 12.;
    }
    let slot = find(cx, cell);
    let prompt = node(cx, slot, "Overlay", "BindingPrompt");
    wd(cx, prompt).h_align = HAlign::Center;
    wd(cx, prompt).v_align = VAlign::Center;
    for (y, color) in [(6., INK), (0., GOLD)] {
        let bg = image(cx, prompt, [234., 120.], color);
        let tr = &mut wd(cx, bg).transform;
        tr.translation[1] = y;
        tr.shear[0] = -7.;
    }
    let content = node(cx, prompt, "VerticalBox", "BindingInstructions");
    wd(cx, content).v_align = VAlign::Center;
    let (device, caption) =
        if keyboard { ("ui_icons_keyboard", words::PRESS_KEY) } else { ("ui_icons_controller", words::PRESS_BUTTON) };
    icon(cx, content, 54., INK, device);
    label(cx, content, "BindingCaption", caption, 21., INK);
}

pub(super) fn stop(cx: &mut Cx<'_>) {
    for name in ["BindingPrompt", "CancelBinding"] {
        let id = find(cx, name);
        cx.view.tree_mut().destroy(id);
    }
}
