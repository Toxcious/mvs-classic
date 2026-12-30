//! The Mod Library keeps category selection and installation above the scrolling list.

use super::super::library::{Cursor, Key, TABS, Target};
use super::super::mods::{Applied, ModRow};
use super::super::{
    Action, Drag, FighterSwap, LibraryAction, LibraryView, ModTab, Model, Note, PageState, Tone, words as w,
};
use super::{TOGGLE, body, close_button, dialog, path_box, toggle, tone};
use crate::launcher::draw::*;
use crate::launcher::fonts::Face;
use crate::launcher::paint::{Fill, hex, rgba};

/// The pointer moves this far (page pixels) from where it took a row before the row is dragged.
const DRAG_START: f32 = 5.0;
const ROW_H: f32 = 80.;
const MARK_H: f32 = 19.;
const GRIP_W: f32 = 32.;
const WARNING_H: f32 = 22.;
const WARNING_PAD: f32 = 10.;
const WARNING_GAP: f32 = 18.;
const PAUSED_OPACITY: f32 = 0.62;

/// The lines of marks a row carries.
fn marks(r: &ModRow) -> Vec<(Tone, String)> {
    let mut out = Vec::new();
    if let Some(why) = &r.refused {
        out.push((Tone::Bad, why.clone()));
    }
    if !r.gameplay.is_empty() {
        out.push((Tone::Warn, w::gameplay_ignored(r.gameplay.len())));
    }
    if !r.failures.is_empty() {
        out.push((Tone::Bad, w::files_failed(r.failures.len())));
    }
    if !r.left_out.is_empty() {
        out.push((Tone::Warn, w::parts_left_out(r.left_out.len())));
    }
    out
}

/// The same wrapped text sets the row bounds for drawing, keyboard focus and the drag target.
struct RowLayout {
    top: f32,
    height: f32,
    indent: f32,
    marks: Vec<(Tone, String)>,
    clashes: Vec<String>,
}

impl RowLayout {
    fn new(c: &mut Canvas, row: &ModRow, top: f32, wd: f32, indent: f32) -> Self {
        let width = wd - indent;
        let mut lines = Vec::new();
        for (tone, text) in marks(row) {
            for line in c.lines(Face::Body, 13.5, width - 80., &text) {
                lines.push((tone, line));
            }
        }
        let mut clashes = Vec::new();
        for text in &row.clashes {
            clashes.extend(c.lines(Face::Body, 15., width - 36., text));
        }
        let mut height = ROW_H + lines.len() as f32 * MARK_H;
        if !clashes.is_empty() {
            height += clashes.len() as f32 * WARNING_H + 2. * WARNING_PAD + WARNING_GAP;
        }
        Self { top, height, indent, marks: lines, clashes }
    }
}

/// The page, while it is open over Home.
pub(super) fn window(c: &mut Canvas, m: &Model, st: &mut PageState, out: &mut Vec<Action>) {
    let v = &m.mods;
    // (a drag let go outside the box is no click outside it)
    let dragging = st.drag.is_some();
    // A drag released over the header, footer or another row is only a drop.
    if st.drag.as_ref().is_some_and(|d| d.moved) {
        c.pointer.click = false;
    }
    let (r, x, wd, y) = if super::classic() {
        if super::workspace(c, w::MODS, super::super::RICK, st.sweep) {
            st.mods = false;
            st.mods_scroll = 0.;
            st.drag = None;
        }
        let [width, height] = c.size;
        let x = super::fort::content_x(c, st);
        let wd = width - 419.;
        let y = tabs(c, m, st, x, wd, 132.);

        let (path, folder) = (&v.folder, w::MODS_FOLDER);
        c.text_with(Face::Bold, 12., 1.4, 39., 180., 22., &folder.to_uppercase(), Fill::Solid(CYAN), None, 1.);
        let lines = c.lines(Face::Body, 14., 241., path);
        for (i, line) in lines.iter().take(3).enumerate() {
            c.text_cut(Face::Body, 14., 39., 209. + i as f32 * 20., 20., line, WHITE, 242.);
        }
        let folder_y = 221. + lines.len().clamp(1, 3) as f32 * 20.;
        let result = st.copied_at.filter(|&t| c.t > t && c.t - t < 2.).and(m.settings.copied);
        let copy = match result {
            Some(true) => w::COPIED,
            Some(false) => w::RETRY_COPY,
            None => w::COPY,
        };
        if c.button(39., folder_y, copy, true, Btn::Plain, false).0 {
            st.copied_at = Some(c.t);
            out.push(Action::CopyText(path.clone()));
        }
        super::page_title(c, x, w::MOD_LIBRARY);
        folder_button(c, x + wd, 78., out);
        if st.mod_tab == ModTab::Cosmetics {
            let right = x + wd - c.btn_width(w::OPEN_MODS_FOLDER, false, Btn::Primary) - 12.;
            let browse = c.btn_width(w::BROWSE_MODS, false, Btn::Plain);
            if c.button(right - browse, 78., w::BROWSE_MODS, false, Btn::Plain, false).0 {
                out.push(Action::BrowseMods);
            }
        }
        ([0., 0., width, height], x, wd, y)
    } else {
        let r = dialog(c, 900., 560.);
        let (x, wd) = (r[0] + 30., r[2] - 60.);
        let mut y = r[1] + 24.;
        let tl = c.fonts.normal(Face::Display, 24. * c.s) / c.s;
        c.text_with(Face::Display, 24., 0.24, x, y, tl, &w::MODS.to_uppercase(), Fill::Solid(WHITE), None, 1.);
        if close_button(c, r[0] + r[2] - 54., r[1] + 16.) {
            st.mods = false;
        }
        y += tl + 8.;
        y = tabs(c, m, st, x, wd, y);
        let cw = c.btn_width(w::COPIED, true, Btn::Ghost).max(c.btn_width(w::COPY, true, Btn::Ghost));
        let ow = c.btn_width(w::OPEN_MODS_FOLDER, true, Btn::Primary);
        let cosmetics = st.mod_tab == ModTab::Cosmetics;
        let browse = if cosmetics { c.btn_width(w::BROWSE_MODS, true, Btn::Plain) + 8. } else { 0. };
        let pw = wd - cw - ow - browse - 16.;
        let ph = path_box(c, [x, y, pw], &v.folder, [10.0, 6.0]);
        let by = y + (ph - 30.0) * 0.5;
        let copied = st.copied_at.is_some_and(|t| c.t - t < 2.0);
        let (bx, label) = (x + pw + 8.0, if copied { w::COPIED } else { w::COPY });
        if c.button(bx, by, label, true, Btn::Ghost, false).0 {
            st.copied_at = Some(c.t);
            out.push(Action::CopyText(v.folder.clone()));
        }
        if cosmetics && c.button(bx + cw + 8., by, w::BROWSE_MODS, true, Btn::Plain, false).0 {
            out.push(Action::BrowseMods);
        }
        if c.button(x + wd - ow, by, w::OPEN_MODS_FOLDER, true, Btn::Primary, false).0 {
            out.push(Action::OpenModsFolder);
        }
        y += ph + 14.0;
        (r, x, wd, y)
    };
    let mut y = y;
    if let Some(file) = &m.archive
        && !awaiting_replacement(m)
    {
        let right = x + wd;
        let skip = right - c.btn_width(w::SKIP_ARCHIVE, true, Btn::Ghost);
        let install = skip - 6. - c.btn_width(w::INSTALL_ARCHIVE, true, Btn::Plain);
        c.text_cut(Face::Semi, 15., x, y, 30., &w::offer_archive(file), WHITE, install - x - 8.);
        if c.button(install, y, w::INSTALL_ARCHIVE, true, Btn::Plain, false).0 {
            out.push(Action::InstallArchive(true));
        }
        if c.button(skip, y, w::SKIP_ARCHIVE, true, Btn::Ghost, false).0 {
            out.push(Action::InstallArchive(false));
        }
        y += 42.;
    }
    let mut end = footer(c, m, st, [x, r[1] + r[3] - 22., wd], out);
    if st.mod_tab != ModTab::Cosmetics {
        gameplay(c, m, st, [x, y, wd, end - y], out);
        if c.pointer.click && !c.hover(r) {
            st.mods = false;
        }
        return;
    }
    // Pending changes are automatic on Play. Only a failure needs another action.
    if matches!(v.applied, Applied::Failed(_)) {
        let width = c.btn_width(w::PLAY_WITHOUT_MODS, false, Btn::Plain);
        if c.button(x + wd - width, end - 38., w::PLAY_WITHOUT_MODS, false, Btn::Plain, false).0 {
            out.push(Action::PlayWithoutMods);
        }
        end -= 50.;
    }
    let pane = [x, y, wd, end - y];
    let mut scroll = st.mods_scroll;
    let rise = st.sweep.as_mut().map_or(0., |s| s.section_offset(c.t, 0));
    let mark = c.p.mark();
    body(c, pane, &mut scroll, |c, top| {
        let mut start = top + rise;
        if let Some(swap) = &v.replace {
            let (next, answer) = prompt(c, &st.mod_cursor, swap, ModTab::Cosmetics, [x, start, wd]);
            // Escape may already have rejected this copy in the same frame.
            if let Some(accept) = answer
                && !out.iter().any(|a| matches!(a, Action::ReplaceCosmetic(_)))
            {
                out.push(Action::ReplaceCosmetic(accept));
            }
            start = next;
        }
        start = notes(c, &v.notes, x, wd, start);
        if let Applied::Failed(why) = &v.applied {
            start += super::notice(c, x, start, wd, &w::mods_failed(why), Tone::Bad) + 12.;
        }
        let bottom = if v.rows.is_empty() {
            empty(c, x, wd, start, w::MOD_EMPTY, w::COSMETIC_TIP)
        } else {
            list(c, m, st, x, wd, start, pane, out)
        };
        bottom - top - rise
    });
    if rise > 0. {
        c.p.fade_since(mark, 1. - rise / 16.);
    }
    st.mods_scroll = scroll;
    if c.pointer.click && !c.hover(r) && !dragging {
        st.mods = false;
    }
}

/// The notes of the last add and of the folder, from `y`; the y after them.
fn notes(c: &mut Canvas, notes: &[Note], x: f32, wd: f32, mut y: f32) -> f32 {
    for n in notes {
        let h = c.para(Face::Body, 14.0, 14.0 * 1.45, x, y, wd, &n.text, tone(n.tone, DIM));
        y += h + 6.0;
    }
    if notes.is_empty() { y } else { y + 8.0 }
}

fn empty(c: &mut Canvas, x: f32, wd: f32, y: f32, title: &str, tip: &str) -> f32 {
    let y = y + 12. + c.para(Face::Semi, 16., 24., x, y + 12., wd, title, WHITE);
    y + c.para(Face::Body, 14., 20., x, y + 4., wd, tip, DIM) + 16.
}

/// The list: each mod's row, the one held by the pointer drawn where the pointer takes it, a gold line where it
/// would land. The y after it.
#[allow(clippy::too_many_arguments)] // the list's place, the pane it scrolls in, the actions
fn list(
    c: &mut Canvas,
    m: &Model,
    st: &mut PageState,
    x: f32,
    wd: f32,
    y: f32,
    pane: [f32; 4],
    out: &mut Vec<Action>,
) -> f32 {
    let v = &m.mods;
    let n = v.rows.len();
    // The rows' places first: the drag's landing place is the row the pointer is over.
    let mut layouts = Vec::with_capacity(n);
    let mut ty = y;
    let active = v.use_mods && v.replace.is_none();
    let indent = if n > 1 {
        let ink = if active { DIM } else { FAINT };
        ty += 20. + c.para(Face::Body, 15.5, 22., x, ty + 20., wd, w::COSMETIC_ORDER, ink) + 13.;
        GRIP_W
    } else {
        0.
    };
    for r in &v.rows {
        let layout = RowLayout::new(c, r, ty, wd, indent);
        ty += layout.height;
        layouts.push(layout);
    }
    let at = c.pointer.at;
    let in_pane = at.is_some_and(|[px, py]| {
        px >= pane[0] - 40.0 && px < pane[0] + pane[2] + 40.0 && py >= pane[1] - 200.0 && py < pane[1] + pane[3] + 200.0
    });
    // The drag: its landing place while held, its move when let go.
    if !active || n < 2 || st.drag.as_ref().is_some_and(|d| d.from >= n || v.rows[d.from].file != d.file) {
        st.drag = None;
    }
    let mut landing = None;
    if let Some(d) = st.drag.as_mut() {
        let py = at.map_or(d.y0, |p| p[1]);
        if (py - d.y0).abs() > DRAG_START {
            d.moved = true;
        }
        if d.moved {
            let place = layouts
                .iter()
                .position(|r| py < r.top + r.height * 0.5)
                .map_or(n - 1, |k| if k > d.from { k - 1 } else { k });
            landing = Some(place.min(n - 1));
        }
        if !c.pointer.down {
            if d.moved
                && let Some(to) = landing
                && to != d.from
            {
                out.push(Action::MoveMod(d.file.clone(), to));
            }
            st.drag = None;
        }
    }
    let pressed = active && n > 1 && c.pressed && in_pane;
    let held = st.drag.clone();
    for (k, row) in v.rows.iter().enumerate() {
        let layout = &layouts[k];
        let h = layout.height;
        let top = layout.top;
        st.mod_cursor.mark(c, k, x, top, h);
        if active && st.mod_cursor.toggled(k) {
            out.push(Action::ToggleMod(row.file.clone()));
        }
        if top + h < pane[1] || top > pane[1] + pane[3] {
            continue;
        }
        let lifted = held.as_ref().is_some_and(|d| d.moved && d.from == k);
        if lifted {
            // (its place stays as a hollow; the row is drawn over the others after the loop)
            c.framed([x, top, wd, h], Fill::Solid(rgba(255, 255, 255, 0.015)), 1.0, LINE, 12.0);
            continue;
        }
        let control = row_controls(c, row, layout, [x, top, wd], false, active, out);
        if pressed && c.hover([x, top, wd, h]) && !c.hover(control) {
            st.drag = Some(Drag { file: row.file.clone(), from: k, y0: at.map_or(0.0, |p| p[1]), moved: false });
        }
    }
    if let (Some(d), Some(to)) = (held.as_ref().filter(|d| d.moved), landing) {
        // the gold line where it lands, then the row under the pointer
        let line_y = layouts[to].top + if to <= d.from { 0. } else { layouts[to].height };
        c.solid([x, line_y - 1.5, wd, 3.0], GOLD, 1.5);
        let row = &v.rows[d.from];
        let layout = &layouts[d.from];
        let h = layout.height;
        let dy = at.map_or(0.0, |p| p[1] - d.y0);
        let top = layout.top + dy;
        c.shadow([x, top + 10.0, wd, h], rgba(0, 0, 0, 0.5), 12.0, 24.0);
        row_controls(c, row, layout, [x, top, wd], true, v.use_mods, out);
    }
    c.hline(x, ty, wd, LINE);
    ty + 6.
}

fn row_controls(
    c: &mut Canvas,
    row: &ModRow,
    layout: &RowLayout,
    area: [f32; 3],
    lifted: bool,
    active: bool,
    out: &mut Vec<Action>,
) -> [f32; 4] {
    let [x, y, wd] = area;
    if lifted || (active && c.hover([x, y, wd, layout.height])) {
        c.solid([x, y, wd, layout.height], if lifted { rgba(36, 57, 104, 1.) } else { rgba(255, 255, 255, 0.04) }, 4.);
    }
    c.hline(x, y, wd, LINE);
    let mark = c.p.mark();
    if layout.indent > 0. {
        let hover = active && c.clickable([x, y, GRIP_W, ROW_H]);
        let ink = if lifted || hover { WHITE } else { hex(0x9fb9e6, 1.) };
        for dx in [2., 10.] {
            for dy in [30., 38., 46.] {
                c.solid([x + dx, y + dy, 4., 4.], ink, 1.);
            }
        }
    }
    let (x, wd) = (x + layout.indent, wd - layout.indent);
    c.solid([x, y + 13., 54., 54.], hex(0x325486, 1.), 6.);
    // The same package for every pak, including mixed or as yet unapplied mods.
    let icon =
        |c: &mut Canvas, points: &[[f32; 2]]| super::icon(c, x + 12., y + 25., 30., 1.5, hex(0x73efff, 1.), &[points]);
    icon(c, &[[2., 7.], [12., 2.], [22., 7.], [22., 17.], [12., 22.], [2., 17.], [2., 7.], [12., 12.], [22., 7.]]);
    icon(c, &[[12., 12.], [12., 22.]]);
    icon(c, &[[7., 4.5], [17., 9.5], [17., 13.]]);
    let right = x + wd;
    let at = [right - TOGGLE[0], y + 28.];
    row_text(c, x, y, wd, &row.name, &row.size);
    if !active {
        c.p.fade_since(mark, PAUSED_OPACITY);
    }
    if toggle(c, at, row.on, lifted || !active) {
        out.push(Action::ToggleMod(row.file.clone()));
    }
    for (i, (t, text)) in layout.marks.iter().enumerate() {
        c.text(Face::Body, 13.5, x + 72., y + 72. + i as f32 * MARK_H, MARK_H, text, tone(*t, DIM));
    }
    if !layout.clashes.is_empty() {
        let top = y + ROW_H + layout.marks.len() as f32 * MARK_H;
        let h = layout.clashes.len() as f32 * WARNING_H + 2. * WARNING_PAD;
        c.solid([x, top, wd, h], hex(0x423443, 1.), 0.);
        c.solid([x, top, 3., h], hex(0xffd36e, 1.), 0.);
        for (i, line) in layout.clashes.iter().enumerate() {
            let at = top + WARNING_PAD + i as f32 * WARNING_H;
            c.text(Face::Body, 15., x + 19., at, WARNING_H, line, hex(0xffe7ad, 1.));
        }
    }
    [at[0], at[1], TOGGLE[0], TOGGLE[1]]
}

fn row_text(c: &mut Canvas, x: f32, y: f32, wd: f32, name: &str, detail: &str) {
    let wd = wd - 72. - TOGGLE[0] - 16.;
    c.text_cut(Face::Bold, 17., x + 72., y + 14., 26., name, WHITE, wd);
    c.text_cut(Face::Body, 14., x + 72., y + 41., 22., detail, DIM, wd);
}

fn tabs(c: &mut Canvas, m: &Model, st: &mut PageState, x: f32, wd: f32, y: f32) -> f32 {
    let tab_w = wd / TABS.len() as f32;
    let gold = super::hex(0xffcf33, 1.);
    c.hline(x, y + 47., wd, LINE);
    for (i, &tab) in TABS.iter().enumerate() {
        let left = x + i as f32 * tab_w;
        let area = [left, y, tab_w, 47.];
        let selected = st.mod_tab == tab;
        let hover = c.clickable(area);
        if !selected && hover && c.pointer.click {
            st.select_mod_tab(tab);
            c.bar = None;
        }
    }
    for (i, &tab) in TABS.iter().enumerate() {
        let title = w::tab_name(tab);
        let enabled = |view: &LibraryView| {
            if view.on { view.rows.iter().filter(|r| r.on && r.problem.is_empty()).count() } else { 0 }
        };
        let count = match tab {
            #[cfg(feature = "custom-fighters")]
            ModTab::Fighters if m.fighters.on => m.fighters.rows.iter().filter(|r| r.on && r.version > 0).count(),
            ModTab::Cosmetics if m.mods.use_mods => m.mods.on,
            ModTab::Stages => enabled(&m.stages),
            ModTab::Rules => enabled(&m.rules),
            _ => 0,
        };
        let left = x + i as f32 * tab_w;
        let selected = st.mod_tab == tab;
        let area = [left, y, tab_w, 47.];
        let hover = c.hover(area);
        if selected || hover {
            c.solid(area, rgba(255, 255, 255, if selected { 0.085 } else { 0.045 }), 0.);
        }
        if selected {
            c.solid([left, y + 44., tab_w, 3.], gold, 0.);
        }
        let ink = if selected {
            gold
        } else if hover {
            WHITE
        } else {
            DIM
        };
        let tw = c.width(Face::Bold, 17., 0., title);
        let number = count.to_string();
        let nw = c.width(Face::Bold, 13., 0., &number);
        let start = left + (tab_w - tw - nw - 28.) * 0.5;
        c.text(Face::Bold, 17., start, y, 45., title, ink);
        c.solid(
            [start + tw + 10., y + 11., nw + 18., 22.],
            if selected { gold } else { rgba(255, 255, 255, 0.12) },
            11.,
        );
        c.text(
            Face::Bold,
            13.,
            start + tw + 19.,
            y + 11.,
            22.,
            &number,
            if selected { super::hex(0x102552, 1.) } else { WHITE },
        );
    }
    y + 48.
}

const BOOK: super::Icon = &[
    &[[12., 6.], [8., 4.], [2., 4.], [2., 19.], [8., 19.], [12., 21.], [12., 6.]],
    &[[12., 6.], [16., 4.], [22., 4.], [22., 19.], [16., 19.], [12., 21.]],
];
const EXTERNAL: super::Icon = &[&[[5., 19.], [19., 5.]], &[[6., 5.], [19., 5.], [19., 18.]]];

/// Pause just this tab, leaving the saved switches and load order intact.
fn footer(c: &mut Canvas, m: &Model, st: &PageState, area: [f32; 3], out: &mut Vec<Action>) -> f32 {
    let [x, end, wd] = area;
    let y = end - 38.;
    let cursor = &st.mod_cursor;
    let tab = st.mod_tab;
    let active = m.tab_active(tab);
    let (rows, busy, action) = match tab {
        #[cfg(feature = "custom-fighters")]
        ModTab::Fighters => {
            let v = &m.fighters;
            (v.rows.len(), v.checking || v.replace.is_some(), Action::Fighters(super::super::FighterAction::Master))
        }
        ModTab::Stages | ModTab::Rules => {
            let (v, action) = if tab == ModTab::Stages {
                (&m.stages, Action::Stages(LibraryAction::Master))
            } else {
                (&m.rules, Action::Rules(LibraryAction::Master))
            };
            (v.rows.len(), v.checking || v.replace.is_some(), action)
        }
        _ => (m.mods.rows.len(), m.mods.replace.is_some(), Action::ToggleUseMods),
    };
    let mut top = y - 14.;
    if rows > 0 && active && cursor.at.is_some() {
        let hint = if tab == ModTab::Cosmetics { w::COSMETIC_KEYS } else { w::MOD_KEYS };
        c.text(Face::Body, 14., x, top - 12., 20., hint, DIM);
        top -= 20.;
    }
    c.hline(x, top, wd, LINE);
    guide(c, x, y + 29., out);
    if rows > 0 {
        let label = if active { w::DISABLE_ALL } else { w::ENABLE_ALL };
        let width = c.btn_width(label, false, Btn::Plain);
        let left = x + wd - width;
        let focused = cursor.at == Some(Target::Master);
        if focused {
            c.solid([left + 6., y + 40., width - 12., 3.], GOLD, 1.);
        }
        if c.button(left, y, label, false, Btn::Plain, busy).0 || (!busy && focused && cursor.key == Key::Toggle) {
            out.push(action);
        }
    }
    top - 6.
}

fn guide(c: &mut Canvas, left: f32, end: f32, out: &mut Vec<Action>) {
    let label = c.width(Face::Semi, 14., 0., w::MODDING_GUIDE);
    let link = 18. + 6. + label + 4. + 16.;
    let hover = c.clickable([left - 6., end - 26., link + 12., 32.]);
    let ink = if hover { WHITE } else { CYAN };
    super::icon(c, left, end - 19., 18., 2., ink, BOOK);
    c.text(Face::Semi, 14., left + 24., end - 20., 20., w::MODDING_GUIDE, ink);
    super::icon(c, left + link - 16., end - 18., 16., 2.4, ink, EXTERNAL);
    if hover {
        c.hline(left + 24., end, label, ink);
        if c.pointer.click {
            out.push(Action::ModdingGuide);
        }
    }
}

fn folder_button(c: &mut Canvas, right: f32, y: f32, out: &mut Vec<Action>) {
    let label = w::OPEN_MODS_FOLDER;
    let width = c.btn_width(label, false, Btn::Primary);
    if c.button(right - width, y, label, false, Btn::Primary, false).0 {
        out.push(Action::OpenModsFolder);
    }
}

fn awaiting_replacement(m: &Model) -> bool {
    #[cfg(feature = "custom-fighters")]
    if m.fighters.replace.is_some() {
        return true;
    }
    m.mods.replace.is_some() || m.stages.replace.is_some() || m.rules.replace.is_some()
}

fn gameplay(c: &mut Canvas, m: &Model, st: &mut PageState, pane: [f32; 4], out: &mut Vec<Action>) {
    let [x, _, wd, _] = pane;
    let mut scroll = st.mods_scroll;
    body(c, pane, &mut scroll, |c, top| {
        #[cfg(feature = "custom-fighters")]
        if st.mod_tab == ModTab::Fighters {
            return fighters(c, &m.fighters, st, x, wd, top, out) - top;
        }
        let v = if st.mod_tab == ModTab::Stages { &m.stages } else { &m.rules };
        entries(c, v, st, x, wd, top, out) - top
    });
    st.mods_scroll = scroll;
}

/// Prompt details wrap so a long mod name cannot hide the version or the author.
fn prompt(c: &mut Canvas, cursor: &Cursor, swap: &FighterSwap, tab: ModTab, area: [f32; 3]) -> (f32, Option<bool>) {
    let [x, mut y, wd] = area;
    for (label, item) in [(w::INSTALLED_MOD, &swap.old), (w::NEW_MOD, &swap.new)] {
        y += c.para(Face::Semi, 15., 21., x, y, wd, &w::named_mod(label, item), WHITE) + 3.;
    }
    let warning = if tab == ModTab::Fighters { w::FIGHTER_BACKUP } else { w::MOD_BACKUP };
    y += c.para(Face::Body, 14., 20., x, y, wd, warning, WARN) + 6.;
    let (yes, width) = c.button(x, y, w::REPLACE_MOD, true, Btn::Plain, false);
    let (no, width2) = c.button(x + width + 10., y, w::CANCEL_MOD, true, Btn::Ghost, false);
    c.text(Face::Body, 13., x + width + width2 + 24., y, 30., w::CONFIRM_KEYS, DIM);
    let answer = if yes || cursor.key == Key::Confirm {
        Some(true)
    } else if no {
        Some(false)
    } else {
        None
    };
    (y + 40., answer)
}

fn entries(
    c: &mut Canvas,
    v: &LibraryView,
    st: &mut PageState,
    x: f32,
    wd: f32,
    mut y: f32,
    out: &mut Vec<Action>,
) -> f32 {
    use LibraryAction as A;
    let stage = st.mod_tab == ModTab::Stages;
    let mut send = |a| out.push(if stage { Action::Stages(a) } else { Action::Rules(a) });
    let busy = v.checking || v.replace.is_some();
    let cursor = &mut st.mod_cursor;
    if let Some(swap) = &v.replace {
        let (next, answer) = prompt(c, cursor, swap, st.mod_tab, [x, y, wd]);
        if let Some(accept) = answer {
            send(if accept { A::Confirm } else { A::Cancel });
        }
        y = next;
    } else if v.checking {
        y += c.para(Face::Body, 14., 20., x, y, wd, w::CHECKING_MOD, WHITE) + 10.;
    }
    y = notes(c, &v.notes, x, wd, y);
    if v.rows.is_empty() && !busy {
        let (title, tip) = if stage { (w::STAGE_EMPTY, w::STAGE_TIP) } else { (w::RULE_EMPTY, w::RULE_TIP) };
        return empty(c, x, wd, y, title, tip);
    }
    let right = x + wd;
    for (i, row) in v.rows.iter().enumerate() {
        let top = y;
        let disabled = busy || !v.on || (!row.problem.is_empty() && !row.on);
        let visible = (y + ROW_H) * c.s >= c.p.clip[1] && y * c.s < c.p.clip[3];
        let mut toggled = cursor.toggled(i);
        if visible {
            c.hline(x, y, wd, LINE);
            let mark = c.p.mark();
            c.solid([x, y + 12., 56., 56.], rgba(92, 157, 212, 0.36), 6.);
            let mut line = |points: &[[f32; 2]]| super::icon(c, x + 12., y + 24., 32., 1.7, CYAN, &[points]);
            if stage {
                line(&[[2., 15.], [22., 15.], [18., 20.], [6., 20.], [2., 15.]]);
                line(&[[3., 9.], [9., 9.]]);
                line(&[[15., 6.], [21., 6.]]);
            } else {
                line(&[[4., 6.], [20., 6.], [20., 19.], [4., 19.], [4., 6.]]);
                line(&[[8., 12.], [11., 15.], [16., 10.]]);
            }
            let included = row.included.then(|| w::included(&row.detail));
            row_text(c, x, y, wd, &row.name, included.as_deref().unwrap_or(&row.detail));
            if !v.on {
                c.p.fade_since(mark, PAUSED_OPACITY);
            }
            toggled |= toggle(c, [right - TOGGLE[0], y + 28.], row.on, disabled);
        }
        if !disabled && toggled {
            send(A::Toggle(row.id.clone()));
        }
        y += ROW_H;
        if !row.problem.is_empty() {
            y += c.para(Face::Body, 14., 20., x + 72., y, wd - 80., &row.problem, BAD) + 8.;
        }
        cursor.mark(c, i, x, top, y - top);
    }
    c.hline(x, y, wd, LINE);
    y + 8.
}

#[cfg(feature = "custom-fighters")]
fn fighters(
    c: &mut Canvas,
    v: &crate::launcher::FighterView,
    st: &mut PageState,
    x: f32,
    wd: f32,
    mut y: f32,
    out: &mut Vec<Action>,
) -> f32 {
    use crate::launcher::{FighterAction as A, words::fighters as text};
    let mut send = |a| out.push(Action::Fighters(a));
    let cursor = &mut st.mod_cursor;
    let busy = v.checking || v.replace.is_some();
    let right = x + wd;
    if let Some(swap) = &v.replace {
        let (next, answer) = prompt(c, cursor, swap, st.mod_tab, [x, y, wd]);
        if let Some(accept) = answer {
            send(if accept { A::Confirm } else { A::Cancel });
        }
        y = next;
    }
    let note = if v.checking { w::FIGHTER_CHECK } else { v.note.as_str() };
    if !note.is_empty() {
        y += c.para(Face::Body, 14., 20., x, y, wd, note, WHITE) + 10.;
    }
    if v.rows.is_empty() && !busy {
        return empty(c, x, wd, y, text::EMPTY, text::TIP);
    }
    for (i, r) in v.rows.iter().enumerate() {
        let top = y;
        c.hline(x, y, wd, LINE);
        let installed = r.version > 0;
        let mark = c.p.mark();
        let tile = [x, y + 12., 56., 56.];
        c.solid(tile, rgba(92, 157, 212, 0.36), 6.);
        if i >= super::super::FIGHTER_PICTURES || !c.picture(8 + i as u32, tile, 6., 1., 1., None) {
            let letter = r.name.chars().next().unwrap_or('?').to_string();
            let tw = c.width(Face::Display, 28., 0., &letter);
            c.text(Face::Display, 28., x + 28. - tw * 0.5, y + 12., 56., &letter, WHITE);
        }
        let detail = if !installed {
            text::MISSING.to_owned()
        } else if r.creator.is_empty() {
            text::version(r.version)
        } else {
            format!("{}  ·  {}", text::version(r.version), r.creator)
        };
        let name = if installed { r.name.clone() } else { format!("{} · {}", text::UNAVAILABLE, r.id) };
        row_text(c, x, y, wd, &name, &detail);
        if !v.on {
            c.p.fade_since(mark, PAUSED_OPACITY);
        }
        let disabled = busy || !v.on;
        if toggle(c, [right - TOGGLE[0], y + 28.], r.on, disabled) || (!disabled && cursor.toggled(i)) {
            send(A::Toggle(r.id.clone()));
        }
        y += ROW_H;
        cursor.mark(c, i, x, top, y - top);
        if !r.page.is_empty() {
            y += c.para(Face::Body, 13., 18., x, y, wd, &r.page, CYAN) + 8.;
        }
    }
    c.hline(x, y, wd, LINE);
    y + 8.
}
