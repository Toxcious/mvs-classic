//! (the port's own) The stage select screen's widgets, made in code on the screen's root canvas: the night under the
//! live stage and the shades over it, the top bar with the time and weather rows, the stage's name block with its
//! layout tiles, the strip of cards and the hints with a rotation's Select All and Start buttons.
//! Where each sits and how it moves is `motion.rs`'s, each frame.

use mvs_protocol::weather::{SkyPick, TimePick};

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text as words;
use crate::menu::view::MenuView;
use crate::menu::weather::{RAMP, sky_icon, time_icon};
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

/// The screen's colours (sRGB, as hex).
pub const NIGHT: u32 = 0x101f40;
pub const CYAN: u32 = 0x7fd6dc;
pub const ORANGE: u32 = 0xff8a00;
pub const KEY_CAP: u32 = 0xf1f4ff;
pub const KEY_TEXT: u32 = 0x12152a;
pub const RANDOM_TOP: u32 = 0x204b8b;
pub const RANDOM_BOTTOM: u32 = 0x102957;
pub const WHITE: u32 = 0xffffff;

/// The faces: the beta's own (the screen draws in the game's element list, which has only the game's fonts).
pub const FACE: &str = "NormsCond-ExtraBoldItalic";
pub const FACE_NAME: &str = "Norms-ExtraBoldItalic";
pub const FACE_KEY: &str = "Norms-ExtraBold";

/// One em of the design (24 pixels of its 1080 lines), in Slate units: the menus' DPI scale makes the window 1440
/// units tall at 720 to 1440 lines, so the screen keeps its proportions to the height at every size.
pub const EM: f64 = 32.0;
/// The hints' em (the design's 0.98% of a 16:9 width).
pub const HINT: f64 = 0.94 * EM;
/// The stage's name at its two sizes, a short name and a long one (the build's face runs wider than the design's).
pub const NAME: f64 = 4.0 * EM;
pub const NAME_LONG: f64 = 2.95 * EM;
/// A design size in pixels to a font size (UE's points: 96 DPI, 4/3 pixels a point).
pub const fn pt(px: f64) -> f64 {
    px * 0.75
}

/// An sRGB colour as the widgets' linear one.
pub fn col(hex: u32) -> Rgba {
    let c = |shift: u32| {
        let v = f64::from((hex >> shift) & 255) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    [c(16), c(8), c(0), 1.0]
}

/// `c` with alpha `a`.
pub fn alpha(c: Rgba, a: f64) -> Rgba {
    [c[0], c[1], c[2], a]
}

/// A key's glyph: a light cap with the key's name on a keyboard, the pad's own button picture on a pad.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub root: WidgetId,
    cap: WidgetId,
    text: WidgetId,
    pad: WidgetId,
    /// The keyboard key (a key name: `Escape`, `Q`) and the pad's key.
    pub key: &'static str,
    pub pad_key: &'static str,
}

/// A part of the weather pick: its row on the top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Time,
    Sky,
}

/// A time or weather icon of the top bar.
#[derive(Clone, Debug)]
pub struct WeatherCell {
    pub part: Part,
    /// The pick's index in its part's `ALL` (`TimePick::ALL`, `SkyPick::ALL`).
    pub k: usize,
    /// The cell's box (collapsed where the row does not show it: the Weather row's Default on a map with no sky of
    /// its own).
    pub root: WidgetId,
    pub icon: WidgetId,

    pub interactor: WidgetId,
}

/// A layout's tile under the stage's name: its picture in a frame, its name under it and a check on the one chosen.
#[derive(Clone, Debug)]
pub struct Tab {
    pub root: WidgetId,
    pub text: WidgetId,
    /// The frame round the picture: orange on the layout on show.
    pub frame: WidgetId,
    pub picture: WidgetId,
    /// The check in the picture's corner: the layout on show (one pick) or a picked layout (a rotation).
    pub tick: WidgetId,
    pub lock: WidgetId,
    pub interactor: WidgetId,
}

/// A layout tile's picture size.
pub const TILE: [f64; 2] = [6.35 * EM, 3.56 * EM];

/// The ends of a long strip. Only the arrows with more cards in their direction take clicks.
#[derive(Clone, Debug)]
pub(super) struct Arrow {
    pub root: WidgetId,
    pub background: WidgetId,
    pub icon: WidgetId,
    pub interactor: WidgetId,
}

#[derive(Clone, Debug)]
pub(super) struct StripControls {
    pub viewport: WidgetId,
    pub arrows: [Arrow; 2],
    pub bar: WidgetId,
    pub thumb: WidgetId,
    pub track: WidgetId,
}

/// A card of the strip, placed inside its clipped viewport each frame.
#[derive(Clone, Debug)]
pub struct CardParts {
    pub outline: WidgetId,
    pub clip: WidgetId,
    pub picture: WidgetId,
    /// The Random card's dice face (None on a place's card).
    pub face: Option<WidgetId>,
    pub badge: WidgetId,

    pub interactor: WidgetId,
    /// The picture's size (its texture's), for the cover fit.
    pub tex_size: [f64; 2],
}

#[derive(Clone, Debug)]
pub(super) struct Search {
    pub input: WidgetId,
    pub hint: WidgetId,
    pub toggle: WidgetId,
    pub label: WidgetId,
    pub count: WidgetId,
}

/// Keep the usual header intact. The library controls sit just under it and
/// appear only for a list which includes downloaded stages.
pub(super) fn search(cx: &mut Cx<'_>, root: WidgetId, glyphs: &mut Vec<Glyph>) -> Search {
    let row = panel(cx, "HorizontalBox", "StageLibrary");
    on_canvas(cx, row, [0.0, 0.0], [0.0, 0.5], [2.8 * EM, 5.2 * EM]);
    cx.view.tree_mut().widget_mut(row).paint_order = 3;
    let spot = panel(cx, "SizeBox", "StageSearchSize");
    {
        let w = cx.view.tree_mut().widget_mut(spot);
        w.w_override = 14.5 * EM;
        w.h_override = 1.8 * EM;
        w.v_align = VAlign::Center;
    }
    let field = panel(cx, "Overlay", "StageSearch");
    let input = MenuView::create(cx, "UI_TextInput");
    {
        let w = cx.view.tree_mut().widget_mut(input);
        w.h_align = HAlign::Fill;
        w.v_align = VAlign::Fill;
    }
    let t = cx.view.tree_mut();
    t.set_prop(input, "CharacterLimit", serde_json::Value::from(48));
    t.set_prop(input, "bReleaseFocusOnEnterCommit", serde_json::Value::Bool(true));
    let tb = t.find_in(input, "TextBox");
    t.widget_mut(tb).brush_color = col(NIGHT);
    if let Some(text) = t.widget(tb).children.first().copied() {
        t.widget_mut(text).color = col(WHITE);
    }
    add(cx, field, input);
    let hint = text(cx, "StageHint", words::STAGE_SEARCH, FACE, 0.88 * EM, 0.04, col(CYAN));
    cx.view.tree_mut().widget_mut(hint).pad.l = 0.5 * EM;
    add(cx, field, hint);
    add(cx, spot, field);
    add(cx, row, spot);
    let (toggle, label) = button(cx, row, ("X", "Gamepad_FaceButton_Left"), words::STAGE_DOWNLOADS, false, glyphs);
    let count = text(cx, "PickedCount", "", FACE, 0.86 * EM, 0.05, col(CYAN));
    add(cx, row, count);
    add(cx, root, row);
    Search { input, hint, toggle, label, count }
}

/// Every widget the screen moves.
#[derive(Clone, Debug)]
pub struct Ui {
    pub base: WidgetId,
    pub shade_top: WidgetId,
    pub shade_bottom: WidgetId,
    pub shade_low: WidgetId,
    pub dots: [WidgetId; 2],
    pub shuffle: WidgetId,
    pub wash: WidgetId,
    pub shade_left: WidgetId,
    pub top: WidgetId,
    pub back: WidgetId,
    pub footer_back: WidgetId,
    pub pick: WidgetId,
    pub rules_bar: WidgetId,
    pub rules: WidgetId,
    pub weather_row: WidgetId,
    pub time_name: WidgetId,
    pub sky_name: WidgetId,
    pub steps: [WidgetId; 4],
    /// The Time row's icons, then the Weather row's.
    pub cells: Vec<WeatherCell>,
    pub info: WidgetId,
    pub number: WidgetId,
    pub number_of: WidgetId,
    /// A custom map's mark after the number, shown while one is in focus.
    pub custom_mark: WidgetId,
    pub name: WidgetId,
    pub meta: WidgetId,
    pub tabs_row: WidgetId,
    pub tabs: Vec<Tab>,
    pub(super) strip: StripControls,
    pub cards: Vec<CardParts>,
    pub hints: WidgetId,
    pub hint_right: WidgetId,
    /// A rotation's Select All button (Clear All once every stage is picked) and its word.
    pub select_all: WidgetId,
    pub select_all_text: WidgetId,
    /// The Start button of a rotation a match starts from.
    pub start: WidgetId,
    pub glyphs: Vec<Glyph>,
    /// The layout key's glyph, dimmer on a stage of one layout.
    pub layout_hint: WidgetId,
    /// The Rave's reveal banner (shown and faded by `motion.rs`).
    pub banner: WidgetId,
}

fn plain(cx: &mut Cx<'_>, kind: &str, name: &str) -> WidgetId {
    let b = cx.view.bundle.clone();
    let w = cx.view.tree_mut().create_plain(&b, kind, name);
    cx.view.tree_mut().widget_mut(w).vis = Vis::SelfHitTestInvisible;
    w
}

fn add(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId) {
    cx.view.tree_mut().add(parent, child);
}

/// A text in the screen's face at a design size (pixels), upper case.
pub fn text(cx: &mut Cx<'_>, name: &str, s: &str, face: &str, px: f64, spacing_em: f64, color: Rgba) -> WidgetId {
    let w = plain(cx, "TextBlock", name);
    let x = cx.view.tree_mut().widget_mut(w);
    x.text = s.to_string();
    x.typeface = Some(face.to_string());
    x.font_size = pt(px);
    x.letter_spacing = spacing_em * 1000.0;
    x.color = color;
    x.upper = true;
    x.vis = Vis::HitTestInvisible;
    x.shadow_color = [0.0, 0.0, 0.0, 0.55];
    x.shadow_offset = [0.0, 2.0];
    x.h_align = HAlign::Left;
    x.v_align = VAlign::Center;
    w
}

/// A flat box (an Image with no picture) of `size`, tinted.
pub fn flat(cx: &mut Cx<'_>, name: &str, size: [f64; 2], tint: Rgba) -> WidgetId {
    picture(cx, name, None, size, tint)
}

/// An Image of picture `tex` at `size`, tinted.
pub fn picture(cx: &mut Cx<'_>, name: &str, tex: Option<&str>, size: [f64; 2], tint: Rgba) -> WidgetId {
    let w = plain(cx, "Image", name);
    let x = cx.view.tree_mut().widget_mut(w);
    x.tex = tex.map(str::to_string);
    x.brush_w = size[0];
    x.brush_h = size[1];
    x.brush_tint = [1.0; 4];
    x.color = tint;
    x.vis = Vis::HitTestInvisible;
    x.h_align = HAlign::Left;
    x.v_align = VAlign::Top;
    w
}

/// A box of `kind` (HorizontalBox, VerticalBox, Overlay, SizeBox, CanvasPanel).
pub fn panel(cx: &mut Cx<'_>, kind: &str, name: &str) -> WidgetId {
    let w = plain(cx, kind, name);
    let x = cx.view.tree_mut().widget_mut(w);
    x.h_align = HAlign::Left;
    x.v_align = VAlign::Center;
    w
}

/// A child of the root canvas at a point anchor, sized by its content.
fn on_canvas(cx: &mut Cx<'_>, w: WidgetId, anchor: [f64; 2], align: [f64; 2], at: [f64; 2]) {
    let x = cx.view.tree_mut().widget_mut(w);
    x.anchors = [anchor[0], anchor[1], anchor[0], anchor[1]];
    x.align = align;
    x.offsets = Margin { l: at[0], t: at[1], r: 0.0, b: 0.0 };
    x.auto_size = true;
}

/// A child of the root canvas placed by hand (`motion.rs` writes its offsets).
fn placed(cx: &mut Cx<'_>, w: WidgetId) {
    let x = cx.view.tree_mut().widget_mut(w);
    x.anchors = [0.0; 4];
    x.align = [0.0; 2];
    x.offsets = Margin::default();
    x.auto_size = false;
}

/// A clickable spot over `parent` (an Overlay): a UI_Interactor filling it. `navigable`: the keys' navigation
/// reaches it (the cards); the others take clicks only.
pub fn interactor(cx: &mut Cx<'_>, parent: WidgetId, navigable: bool) -> WidgetId {
    let i = MenuView::create(cx, "UI_Interactor");
    {
        let x = cx.view.tree_mut().widget_mut(i);
        x.h_align = HAlign::Fill;
        x.v_align = VAlign::Fill;
    }
    if let Some(s) = cx.view.manager.interactor_mut(i) {
        s.navigable = navigable;
        s.rate_limit = 0.0;
        s.rate_limited = false;
    }
    add(cx, parent, i);
    i
}

fn strip_controls(cx: &mut Cx<'_>, root: WidgetId) -> StripControls {
    let viewport = panel(cx, "CanvasPanel", "StageStrip");
    placed(cx, viewport);
    let w = cx.view.tree_mut().widget_mut(viewport);
    w.clip = true;
    w.paint_order = 2;
    // Keep the wheel working in the gaps between cards.
    w.vis = Vis::Visible;
    add(cx, root, viewport);

    let arrows = [("PreviousStages", "ui_icons_arrowsingle_l"), ("NextStages", "ui_icons_arrowsingle")].map(
        |(name, texture)| {
            let spot = panel(cx, "Overlay", name);
            placed(cx, spot);
            cx.view.tree_mut().widget_mut(spot).paint_order = 2;
            let background = flat(cx, "ArrowBacking", [1.0; 2], col(RANDOM_TOP));
            let w = cx.view.tree_mut().widget_mut(background);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
            add(cx, spot, background);
            let tex = crate::slate::resolve(&cx.view.bundle, texture);
            cx.view.load_texture(&tex);
            let icon = picture(cx, "Arrow", Some(&tex), [1.65 * EM; 2], col(CYAN));
            let w = cx.view.tree_mut().widget_mut(icon);
            w.h_align = HAlign::Center;
            w.v_align = VAlign::Center;
            add(cx, spot, icon);
            let interactor = interactor(cx, spot, false);
            add(cx, root, spot);
            Arrow { root: spot, background, icon, interactor }
        },
    );

    let bar = panel(cx, "Overlay", "StageScrollBar");
    placed(cx, bar);
    cx.view.tree_mut().widget_mut(bar).paint_order = 2;
    let line = flat(cx, "Track", [1.0, 0.16 * EM], alpha(col(WHITE), 0.22));
    let w = cx.view.tree_mut().widget_mut(line);
    w.h_align = HAlign::Fill;
    w.v_align = VAlign::Center;
    add(cx, bar, line);
    let thumb = flat(cx, "Thumb", [EM, 0.24 * EM], col(CYAN));
    cx.view.tree_mut().widget_mut(thumb).v_align = VAlign::Center;
    add(cx, bar, thumb);
    let track = interactor(cx, bar, false);
    add(cx, root, bar);
    StripControls { viewport, arrows, bar, thumb, track }
}

/// A key's glyph sized to the em `em` of the text it stands in.
fn glyph(cx: &mut Cx<'_>, key: &'static str, pad_key: &'static str, em: f64) -> Glyph {
    let root = panel(cx, "SizeBox", "Glyph");
    {
        let x = cx.view.tree_mut().widget_mut(root);
        x.min_w = 1.55 * em;
        x.h_override = 1.55 * em;
    }
    let o = panel(cx, "Overlay", "GlyphOverlay");
    add(cx, root, o);
    let cap = flat(cx, "GlyphCap", [1.0, 1.0], col(KEY_CAP));
    {
        let x = cx.view.tree_mut().widget_mut(cap);
        x.h_align = HAlign::Fill;
        x.v_align = VAlign::Fill;
    }
    add(cx, o, cap);
    let t = text(cx, "GlyphText", "", FACE_KEY, 0.78 * em, 0.0, col(KEY_TEXT));
    {
        let x = cx.view.tree_mut().widget_mut(t);
        x.shadow_color = [0.0; 4];
        x.h_align = HAlign::Center;
        x.pad = Margin { l: 0.4 * em, t: 0.0, r: 0.4 * em, b: 0.0 };
        x.upper = false;
    }
    add(cx, o, t);
    let pad = picture(cx, "GlyphPad", None, [1.55 * em, 1.55 * em], col(WHITE));
    {
        let x = cx.view.tree_mut().widget_mut(pad);
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
        x.vis = Vis::Collapsed;
    }
    add(cx, o, pad);
    Glyph { root, cap, text: t, pad, key, pad_key }
}

/// The glyphs drawn for the device in use: the pad's pictures when `pad`, else the keyboard's caps.
pub fn show_glyphs(cx: &mut Cx<'_>, glyphs: &[Glyph], pad: bool) {
    for g in glyphs {
        let key = crate::menu::manager::menu_button(g.pad_key, crate::controllers::swapped());
        let icon = cx.view.input_icon(key).map(str::to_owned);
        let on_pad = pad && icon.is_some();
        if pad && let Some(path) = &icon {
            cx.view.load_texture(path);
        }
        let name = if pad {
            crate::prompts::label(crate::controllers::active_style(), key).unwrap_or_default().to_owned()
        } else {
            short_key(&cx.view.text.key_names().name(g.key))
        };
        let t = cx.view.tree_mut();
        t.widget_mut(g.cap).vis = if on_pad { Vis::Collapsed } else { Vis::HitTestInvisible };
        let x = t.widget_mut(g.text);
        x.text = name;
        x.vis = if on_pad { Vis::Collapsed } else { Vis::HitTestInvisible };
        let p = t.widget_mut(g.pad);
        p.tex = icon;
        p.vis = if on_pad { Vis::HitTestInvisible } else { Vis::Collapsed };
    }
}

/// A key's name as short as a cap holds it ("Escape" as "Esc").
fn short_key(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "escape" => "Esc".into(),
        "space bar" | "spacebar" => "Space".into(),
        _ => name.to_string(),
    }
}

/// A hint of the bottom row: its glyphs and a word.
fn hint(
    cx: &mut Cx<'_>,
    row: WidgetId,
    keys: &[(&'static str, &'static str)],
    word: &str,
    glyphs: &mut Vec<Glyph>,
) -> (WidgetId, WidgetId) {
    let h = panel(cx, "HorizontalBox", "Hint");
    cx.view.tree_mut().widget_mut(h).pad = Margin { l: 0.0, t: 0.0, r: 1.6 * HINT, b: 0.0 };
    for (k, (key, pad)) in keys.iter().enumerate() {
        let g = glyph(cx, key, pad, HINT);
        cx.view.tree_mut().widget_mut(g.root).pad =
            Margin { l: if k == 0 { 0.0 } else { 0.6 * HINT }, ..Margin::default() };
        add(cx, h, g.root);
        glyphs.push(g);
    }
    let t = text(cx, "HintText", word, FACE, HINT, 0.12, col(WHITE));
    cx.view.tree_mut().widget_mut(t).pad = Margin { l: 0.6 * HINT, ..Margin::default() };
    add(cx, h, t);
    add(cx, row, h);
    (h, t)
}

/// A check badge (an orange corner with a tick of two strokes) at the top right of an Overlay, `scale` of a card's.
fn check(cx: &mut Cx<'_>, name: &str, scale: f64) -> WidgetId {
    let k = scale * EM;
    let badge = panel(cx, "Overlay", name);
    {
        let x = cx.view.tree_mut().widget_mut(badge);
        x.h_align = HAlign::Right;
        x.v_align = VAlign::Top;
        x.vis = Vis::Collapsed;
    }
    let corner = flat(cx, "CheckCorner", [1.5 * k, 1.15 * k], col(ORANGE));
    add(cx, badge, corner);
    let short = flat(cx, "CheckShort", [0.42 * k, 0.15 * k], col(WHITE));
    let long = flat(cx, "CheckLong", [0.78 * k, 0.15 * k], col(WHITE));
    {
        let t = cx.view.tree_mut();
        let s = t.widget_mut(short);
        s.pad = Margin { l: 0.42 * k, t: 0.58 * k, ..Margin::default() };
        s.transform.angle = 45.0;
        let l = t.widget_mut(long);
        l.pad = Margin { l: 0.62 * k, t: 0.48 * k, ..Margin::default() };
        l.transform.angle = -52.0;
    }
    add(cx, badge, short);
    add(cx, badge, long);
    badge
}

/// A button of the bottom row: a slanted box (orange when `main`) with its key's glyph and its word, clicked through
/// its interactor. The interactor and the word.
fn button(
    cx: &mut Cx<'_>,
    row: WidgetId,
    key: (&'static str, &'static str),
    word: &str,
    main: bool,
    glyphs: &mut Vec<Glyph>,
) -> (WidgetId, WidgetId) {
    let spot = panel(cx, "Overlay", "ButtonSpot");
    cx.view.tree_mut().widget_mut(spot).pad = Margin { r: 1.2 * HINT, ..Margin::default() };
    let fill = if main { col(ORANGE) } else { alpha(col(WHITE), 0.0) };
    let back = flat(cx, "ButtonBack", [1.0, 1.0], fill);
    {
        let x = cx.view.tree_mut().widget_mut(back);
        x.h_align = HAlign::Fill;
        x.v_align = VAlign::Fill;
        x.transform.shear = [-12.0, 0.0];
    }
    add(cx, spot, back);
    let inner = panel(cx, "HorizontalBox", "ButtonRow");
    cx.view.tree_mut().widget_mut(inner).pad = Margin { l: 0.8 * HINT, t: 0.45 * HINT, r: -0.6 * HINT, b: 0.45 * HINT };
    add(cx, spot, inner);
    let (_, t) = hint(cx, inner, &[key], word, glyphs);
    {
        let x = cx.view.tree_mut().widget_mut(t);
        x.color = col(WHITE);
        x.font_size = pt(1.1 * HINT);
    }
    let i = interactor(cx, spot, false);
    add(cx, row, spot);
    (i, t)
}

/// A clickable key on either side of the current time or sky.
fn step_key(cx: &mut Cx<'_>, row: WidgetId, key: (&'static str, &'static str), glyphs: &mut Vec<Glyph>) -> WidgetId {
    let spot = panel(cx, "Overlay", "StepKey");
    let g = glyph(cx, key.0, key.1, EM);
    add(cx, spot, g.root);
    glyphs.push(g);
    let i = interactor(cx, spot, false);
    add(cx, row, spot);
    i
}

fn pick_row(
    cx: &mut Cx<'_>,
    rows: WidgetId,
    part: Part,
    prev: (&'static str, &'static str),
    next: (&'static str, &'static str),
    cells: &mut Vec<WeatherCell>,
    glyphs: &mut Vec<Glyph>,
) -> (WidgetId, WidgetId, WidgetId) {
    let row = panel(cx, "HorizontalBox", "WeatherRow");
    if part == Part::Sky {
        cx.view.tree_mut().widget_mut(row).pad.l = 2.4 * EM;
    }
    let left = step_key(cx, row, prev, glyphs);
    let icons: Vec<&str> = match part {
        Part::Time => TimePick::ALL.iter().map(|&p| time_icon(p)).collect(),
        Part::Sky => SkyPick::ALL.iter().map(|&p| sky_icon(p)).collect(),
    };
    for (k, tex) in icons.into_iter().enumerate() {
        let cell = panel(cx, "SizeBox", "WeatherCell");
        {
            let x = cx.view.tree_mut().widget_mut(cell);
            x.w_override = 2.65 * EM;
            x.h_override = 2.0 * EM;
        }
        let o = panel(cx, "Overlay", "WeatherCellOverlay");
        cx.view.tree_mut().widget_mut(o).h_align = HAlign::Fill;
        add(cx, cell, o);
        let ic = picture(cx, "WeatherIcon", Some(tex), [1.42 * EM, 1.42 * EM], col(WHITE));
        {
            let x = cx.view.tree_mut().widget_mut(ic);
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
        }
        add(cx, o, ic);
        let i = interactor(cx, o, false);
        add(cx, row, cell);
        cells.push(WeatherCell { part, k, root: cell, icon: ic, interactor: i });
    }
    let name = text(cx, "WeatherName", "", FACE, 1.06 * EM, 0.045, col(WHITE));
    cx.view.tree_mut().widget_mut(name).min_text_w = 5.55 * EM;
    add(cx, row, name);
    let right = step_key(cx, row, next, glyphs);
    add(cx, rows, row);
    (name, left, right)
}

/// The screen's widgets on its root `root` for `cards` cards (the Random card first) of the textures `textures`
/// and a place of at most `tabs` layouts; `multi`: the picks tick (Toggle and Select All show); `accept`: the
/// word of the button that gives the picks back (Start, Confirm), shown with one.
pub fn build(
    cx: &mut Cx<'_>,
    root: WidgetId,
    textures: &[(String, [f64; 2])],
    tabs: usize,
    multi: bool,
    accept: Option<&str>,
) -> Ui {
    let mut glyphs = Vec::new();
    // the backdrop: the night (under the live stage until it is drawn), then the shades over it
    let base = flat(cx, "Night", [1.0, 1.0], col(NIGHT));
    {
        let x = cx.view.tree_mut().widget_mut(base);
        x.anchors = [0.0, 0.0, 1.0, 1.0];
        x.offsets = Margin::default();
    }
    add(cx, root, base);
    let shade = |cx: &mut Cx<'_>, name: &str| {
        let w = picture(cx, name, Some(RAMP), [1.0, 1.0], col(NIGHT));
        placed(cx, w);
        add(cx, root, w);
        w
    };
    let wash = shade(cx, "RandomWash");
    let shuffle = picture(cx, "Shuffle", Some(time_icon(TimePick::Random)), [14.0 * EM; 2], alpha(col(WHITE), 0.12));
    on_canvas(cx, shuffle, [0.5, 0.45], [0.5; 2], [0.0; 2]);
    add(cx, root, shuffle);
    let dots = ["HeaderDots", "FooterDots"].map(|name| {
        let w = picture(cx, name, Some("halftone_jagged"), [1.0; 2], col(NIGHT));
        placed(cx, w);
        add(cx, root, w);
        w
    });
    let shade_top = shade(cx, "ShadeTop");
    let shade_bottom = shade(cx, "ShadeBottom");
    let shade_low = shade(cx, "ShadeLow");
    let shade_left = shade(cx, "ShadeLeft");

    // the top bar: back, the title, a slanted bar and the rules
    let top = panel(cx, "HorizontalBox", "TopBar");
    on_canvas(cx, top, [0.0, 0.0], [0.0, 0.5], [2.8 * EM, 2.7 * EM]);
    let back = glyph(cx, "Escape", "Gamepad_FaceButton_Right", EM);
    let back_spot = panel(cx, "Overlay", "BackSpot");
    let heading = panel(cx, "HorizontalBox", "Heading");
    add(cx, heading, back.root);
    glyphs.push(back);
    let title = text(cx, "Title", words::STAGE_SELECT, FACE, 1.5 * EM, 0.09, col(WHITE));
    cx.view.tree_mut().widget_mut(title).pad.l = EM;
    add(cx, heading, title);
    add(cx, back_spot, heading);
    let back = interactor(cx, back_spot, false);
    add(cx, top, back_spot);
    let rules_bar = flat(cx, "RulesBar", [0.16 * EM, 1.4 * EM], col(WHITE));
    {
        let x = cx.view.tree_mut().widget_mut(rules_bar);
        x.v_align = VAlign::Center;
        x.pad = Margin { l: EM, t: 0.0, r: EM, b: 0.0 };
        x.transform.shear = [-12.0, 0.0];
    }
    add(cx, top, rules_bar);
    let rules = text(cx, "Rules", "", FACE, 1.12 * EM, 0.06, col(WHITE));
    add(cx, top, rules);
    add(cx, root, top);

    let weather_row = panel(cx, "HorizontalBox", "WeatherRows");
    on_canvas(cx, weather_row, [1.0, 0.0], [1.0, 0.5], [-2.8 * EM, 2.7 * EM]);
    let mut cells = Vec::new();
    let (time_name, prev_time, next_time) = pick_row(
        cx,
        weather_row,
        Part::Time,
        ("Q", "Gamepad_LeftShoulder"),
        ("E", "Gamepad_RightShoulder"),
        &mut cells,
        &mut glyphs,
    );
    let (sky_name, prev_sky, next_sky) = pick_row(
        cx,
        weather_row,
        Part::Sky,
        ("H", "Gamepad_LeftTrigger"),
        ("J", "Gamepad_RightTrigger"),
        &mut cells,
        &mut glyphs,
    );
    add(cx, root, weather_row);

    // the Rave's reveal banner: its two lines centred under the top bar and the pick rows, on a slanted dark band
    let banner = panel(cx, "Overlay", "RaveBanner");
    on_canvas(cx, banner, [0.5, 0.0], [0.5, 0.0], [0.0, 7.0 * EM]);
    {
        let x = cx.view.tree_mut().widget_mut(banner);
        x.vis = Vis::Collapsed;
    }
    let band = flat(cx, "RaveBannerBand", [1.0, 1.0], alpha(col(NIGHT), 0.72));
    {
        let x = cx.view.tree_mut().widget_mut(band);
        x.h_align = HAlign::Fill;
        x.v_align = VAlign::Fill;
        x.transform.shear = [-12.0, 0.0];
    }
    add(cx, banner, band);
    let lines = panel(cx, "VerticalBox", "RaveBannerLines");
    {
        let x = cx.view.tree_mut().widget_mut(lines);
        x.h_align = HAlign::Center;
        x.pad = Margin { l: 2.0 * EM, t: 0.5 * EM, r: 2.0 * EM, b: 0.6 * EM };
    }
    let title = text(cx, "RaveBannerTitle", words::RAVE_FOUND, FACE, 1.5 * EM, 0.09, col(ORANGE));
    cx.view.tree_mut().widget_mut(title).h_align = HAlign::Center;
    add(cx, lines, title);
    let line = text(cx, "RaveBannerLine", words::RAVE_FOUND_LINE, FACE, 0.86 * EM, 0.12, alpha(col(WHITE), 0.9));
    cx.view.tree_mut().widget_mut(line).h_align = HAlign::Center;
    add(cx, lines, line);
    add(cx, banner, lines);
    add(cx, root, banner);

    // the stage's block: its number, name and layouts
    let info = panel(cx, "VerticalBox", "StageInfo");
    on_canvas(cx, info, [0.0, 1.0], [0.0, 1.0], [3.0 * EM, -10.65 * EM]);
    cx.view.tree_mut().widget_mut(info).transform.pivot = [0.0, 1.0];
    let number_row = panel(cx, "HorizontalBox", "NumberRow");
    let dash = flat(cx, "NumberDash", [1.6 * EM, 0.22 * EM], col(ORANGE));
    {
        let x = cx.view.tree_mut().widget_mut(dash);
        x.v_align = VAlign::Center;
        x.pad = Margin { r: 0.7 * EM, ..Margin::default() };
        x.transform.shear = [-30.0, 0.0];
    }
    add(cx, number_row, dash);
    let number = text(cx, "Number", "", FACE, 1.05 * EM, 0.06, col(WHITE));
    add(cx, number_row, number);
    let number_of = text(cx, "NumberOf", "", FACE, 1.05 * EM, 0.06, col(WHITE));
    cx.view.tree_mut().widget_mut(number_of).pad = Margin { l: 0.5 * EM, ..Margin::default() };
    add(cx, number_row, number_of);
    // a custom map's mark, small and dim beside the number
    let custom_mark = text(cx, "CustomMark", words::CUSTOM_TAG, FACE, 0.7 * EM, 0.2, alpha(col(WHITE), 0.5));
    {
        let x = cx.view.tree_mut().widget_mut(custom_mark);
        x.pad = Margin { l: 1.1 * EM, ..Margin::default() };
        x.v_align = VAlign::Center;
        x.vis = Vis::Collapsed;
    }
    add(cx, number_row, custom_mark);
    add(cx, info, number_row);
    let name = text(cx, "StageName", "", FACE_NAME, NAME, 0.0, col(WHITE));
    {
        let x = cx.view.tree_mut().widget_mut(name);
        x.shadow_color = [0.0, 0.0, 0.0, 0.6];
        x.shadow_offset = [0.0, 4.0];
        x.pad = Margin { l: -0.04 * EM, t: 0.0, r: 0.0, b: -0.2 * EM };
        x.line_height = 0.95;
    }
    // A package can use a longer title than any name in the build. Keep the
    // complete name readable within the 4:3 safe area, even on a narrow view.
    let title = panel(cx, "SizeBox", "StageNameWidth");
    cx.view.tree_mut().widget_mut(title).max_w = 52.0 * EM;
    let fit = crate::menu::list_look::fit(cx, name);
    add(cx, title, fit);
    add(cx, info, title);
    // the Random card's line and a place's layout tiles share one slot, the tiles' row holding its height while
    // hidden, so the name above stays put from card to card
    let below = panel(cx, "Overlay", "StageBelow");
    let meta = text(cx, "StageMeta", "", FACE, 1.05 * EM, 0.12, alpha(col(WHITE), 0.85));
    cx.view.tree_mut().widget_mut(meta).v_align = VAlign::Top;
    add(cx, below, meta);
    let tabs_row = panel(cx, "HorizontalBox", "Layouts");
    {
        let x = cx.view.tree_mut().widget_mut(tabs_row);
        x.pad = Margin { t: 0.6 * EM, ..Margin::default() };
        x.v_align = VAlign::Top;
    }
    let layout_key = glyph(cx, "Tab", "Gamepad_FaceButton_Top", EM);
    let layout_hint = layout_key.root;
    {
        let x = cx.view.tree_mut().widget_mut(layout_key.root);
        x.pad = Margin { r: 1.0 * EM, b: 1.3 * EM, ..Margin::default() };
        x.v_align = VAlign::Center;
    }
    add(cx, tabs_row, layout_key.root);
    glyphs.push(layout_key);
    let mut tab_list = Vec::new();
    for _ in 0..tabs {
        // a tile: the frame, the picture inset in it, the check in its corner, the click spot; the name under it
        let spot = panel(cx, "Overlay", "LayoutSpot");
        let column = panel(cx, "VerticalBox", "Layout");
        add(cx, spot, column);
        cx.view.tree_mut().widget_mut(spot).pad = Margin { r: 0.9 * EM, ..Margin::default() };
        let size = panel(cx, "SizeBox", "LayoutTile");
        {
            let x = cx.view.tree_mut().widget_mut(size);
            x.w_override = TILE[0];
            x.h_override = TILE[1];
        }
        add(cx, column, size);
        let o = panel(cx, "Overlay", "LayoutTileOverlay");
        {
            let x = cx.view.tree_mut().widget_mut(o);
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Fill;
        }
        add(cx, size, o);
        let frame = flat(cx, "LayoutFrame", [1.0, 1.0], alpha(col(WHITE), 0.3));
        {
            let x = cx.view.tree_mut().widget_mut(frame);
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Fill;
        }
        add(cx, o, frame);
        let p = picture(cx, "LayoutPicture", None, [1.0, 1.0], col(WHITE));
        {
            let x = cx.view.tree_mut().widget_mut(p);
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Fill;
            x.pad = Margin { l: 0.14 * EM, t: 0.14 * EM, r: 0.14 * EM, b: 0.14 * EM };
        }
        add(cx, o, p);
        let tick = check(cx, "LayoutCheck", 0.75);
        add(cx, o, tick);
        let lock = panel(cx, "Overlay", "LayoutLock");
        {
            let x = cx.view.tree_mut().widget_mut(lock);
            x.h_align = HAlign::Right;
            x.v_align = VAlign::Top;
            x.pad = Margin { t: 0.2 * EM, r: 0.2 * EM, ..Margin::default() };
        }
        for (width, height, top, color) in
            [(0.48, 0.55, 0.0, WHITE), (0.24, 0.38, 0.12, NIGHT), (0.72, 0.5, 0.39, WHITE), (0.12, 0.23, 0.52, NIGHT)]
        {
            let piece = flat(cx, "LockPart", [width * EM, height * EM], col(color));
            let x = cx.view.tree_mut().widget_mut(piece);
            x.h_align = HAlign::Center;
            x.pad.t = top * EM;
            add(cx, lock, piece);
        }
        add(cx, o, lock);
        let i = interactor(cx, spot, false);
        let label = panel(cx, "Overlay", "LayoutLabel");
        let bg = flat(cx, "LabelBack", [TILE[0], 1.38 * EM], col(NIGHT));
        add(cx, label, bg);
        let t = text(cx, "LayoutText", "", FACE, 0.84 * EM, 0.035, col(WHITE));
        cx.view.tree_mut().widget_mut(t).h_align = HAlign::Center;
        add(cx, label, t);
        add(cx, column, label);
        add(cx, tabs_row, spot);
        tab_list.push(Tab { root: spot, text: t, frame, picture: p, tick, lock, interactor: i });
    }
    add(cx, below, tabs_row);
    add(cx, info, below);
    add(cx, root, info);

    // the strip: each card's outline, its picture and its pick badge
    let strip = strip_controls(cx, root);
    let mut cards = Vec::new();
    for (k, (tex, size)) in textures.iter().enumerate() {
        let random = k == 0;
        let outline = flat(cx, "CardOutline", [1.0, 1.0], col(WHITE));
        placed(cx, outline);
        add(cx, strip.viewport, outline);
        let clip = panel(cx, "Overlay", "Card");
        placed(cx, clip);
        {
            let x = cx.view.tree_mut().widget_mut(clip);
            x.clip = true;
            x.vis = Vis::SelfHitTestInvisible;
        }
        let (picture_w, face) = if random {
            let under = flat(cx, "RandomBottom", [1.0, 1.0], col(RANDOM_BOTTOM));
            {
                let x = cx.view.tree_mut().widget_mut(under);
                x.h_align = HAlign::Fill;
                x.v_align = VAlign::Fill;
            }
            add(cx, clip, under);
            let over = picture(cx, "RandomTop", Some(RAMP), [1.0, 1.0], col(RANDOM_TOP));
            {
                let x = cx.view.tree_mut().widget_mut(over);
                x.h_align = HAlign::Fill;
                x.v_align = VAlign::Fill;
                x.transform.angle = 180.0;
            }
            add(cx, clip, over);
            let f = picture(
                cx,
                "RandomFace",
                Some(time_icon(TimePick::Random)),
                [2.0 * EM, 2.0 * EM],
                alpha(col(WHITE), 0.8),
            );
            {
                let x = cx.view.tree_mut().widget_mut(f);
                x.h_align = HAlign::Center;
                x.v_align = VAlign::Center;
            }
            add(cx, clip, f);
            (over, Some(f))
        } else {
            // (on a canvas filling the cut: the upright picture is wider than the cut and an Overlay would squeeze it)
            let room = panel(cx, "CanvasPanel", "CardPictureRoom");
            {
                let x = cx.view.tree_mut().widget_mut(room);
                x.h_align = HAlign::Fill;
                x.v_align = VAlign::Fill;
            }
            add(cx, clip, room);
            let p = picture(cx, "CardPicture", Some(tex), [1.0, 1.0], col(WHITE));
            placed(cx, p);
            add(cx, room, p);
            (p, None)
        };
        // the pick's badge: an orange corner with a check
        let badge = check(cx, "CardBadge", 0.83);
        add(cx, clip, badge);
        let i = interactor(cx, clip, true);
        add(cx, strip.viewport, clip);
        cards.push(CardParts { outline, clip, picture: picture_w, face, badge, interactor: i, tex_size: *size });
    }

    // the hints: stage on the left; on the right one pick's Pick and Back, a rotation's
    // Toggle, Select All and Back (which keeps its picks), or Back (a cancel) and the Start button
    let hints = panel(cx, "HorizontalBox", "Hints");
    on_canvas(cx, hints, [0.0, 1.0], [0.0, 1.0], [2.6 * HINT, -1.05 * HINT]);
    hint(cx, hints, &[("A", "Gamepad_DPad_Left"), ("D", "Gamepad_DPad_Right")], words::STAGE_WORD, &mut glyphs);
    add(cx, root, hints);
    let hint_right = panel(cx, "HorizontalBox", "HintsRight");
    on_canvas(cx, hint_right, [1.0, 1.0], [1.0, 1.0], [-3.0 * HINT + 1.6 * HINT, -0.60 * HINT]);
    let word = if multi { words::TOGGLE_WORD } else { words::PICK_WORD };
    let action = |cx: &mut Cx<'_>, key, label: &str, glyphs: &mut Vec<Glyph>| {
        let spot = panel(cx, "Overlay", "FooterAction");
        let (row, _) = hint(cx, spot, &[key], label, glyphs);
        cx.view.tree_mut().widget_mut(row).pad.r = 0.0;
        cx.view.tree_mut().widget_mut(spot).pad.r = 1.6 * HINT;
        let i = interactor(cx, spot, false);
        add(cx, hint_right, spot);
        i
    };
    let pick = action(cx, ("SpaceBar", "Gamepad_FaceButton_Bottom"), word, &mut glyphs);
    let (select_all, select_all_text) = button(cx, hint_right, ("F", "Gamepad_Special_Left"), "", false, &mut glyphs);
    let footer_back = action(cx, ("Escape", "Gamepad_FaceButton_Right"), words::BACK_WORD, &mut glyphs);
    if !multi && let Some(spot) = cx.view.tree().widget(select_all).parent {
        cx.view.tree_mut().widget_mut(spot).vis = Vis::Collapsed;
    }
    let (start_button, _) =
        button(cx, hint_right, ("V", "Gamepad_Special_Right"), accept.unwrap_or_default(), true, &mut glyphs);
    if accept.is_none()
        && let Some(spot) = cx.view.tree().widget(start_button).parent
    {
        cx.view.tree_mut().widget_mut(spot).vis = Vis::Collapsed;
    }
    add(cx, root, hint_right);

    Ui {
        base,
        shade_top,
        shade_bottom,
        shade_low,
        shade_left,
        top,
        back,
        footer_back,
        pick,
        rules_bar,
        rules,
        weather_row,
        time_name,
        sky_name,
        steps: [prev_time, next_time, prev_sky, next_sky],
        dots,
        wash,
        shuffle,
        cells,
        info,
        number,
        number_of,
        custom_mark,
        name,
        meta,
        tabs_row,
        tabs: tab_list,
        strip,
        cards,
        hints,
        hint_right,
        select_all,
        select_all_text,
        start: start_button,
        glyphs,
        layout_hint,
        banner,
    }
}
