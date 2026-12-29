//! The Mod Library keeps category selection and installation above the scrolling list.

use super::super::library::{Cursor, Key, TABS};
use super::super::mods::{Applied, ModRow};
use super::super::{
    Action, Drag, FighterSwap, LibraryAction, LibraryView, ModTab, Model, Note, PageState, Tone, words as w,
};
use super::{body, close_button, dialog, path_box, tone};
use crate::launcher::draw::*;
use crate::launcher::fonts::Face;
use crate::launcher::paint::{Fill, rgba};

/// The pointer moves this far (page pixels) from where it took a row before the row is dragged.
const DRAG_START: f32 = 5.0;
// Only the mod and its switch fade. Removal, warnings and confirmations remain usable.
const DISABLED_OPACITY: f32 = 0.48;
const ROW_H: f32 = 80.;
const MARK_H: f32 = 19.;
const TOGGLE: [f32; 2] = [44.0, 24.0];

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
    for c in &r.clashes {
        out.push((Tone::Warn, c.clone()));
    }
    out
}

fn row_height(r: &ModRow) -> f32 {
    let lines = usize::from(r.refused.is_some())
        + usize::from(!r.gameplay.is_empty())
        + usize::from(!r.failures.is_empty())
        + usize::from(!r.left_out.is_empty())
        + r.clashes.len();
    ROW_H + lines as f32 * MARK_H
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
    let mut end = footer(c, st, x, wd, r[1] + r[3] - 22., out);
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
    let pane = [x, y + 1.0, wd, end - (y + 1.0)];
    let mut scroll = st.mods_scroll;
    let rise = st.sweep.as_mut().map_or(0., |s| s.section_offset(c.t, 0));
    let mark = c.p.mark();
    body(c, pane, &mut scroll, |c, top| {
        let mut start = top + 5. + rise;
        let (next, hit) = heading(c, x, start, wd, w::MOD_MASTER, w::MOD_LOCAL, v.use_mods);
        st.mod_cursor.mark(c, 0, x, start, 30.);
        if hit || st.mod_cursor.hit(0, Key::Toggle) {
            out.push(Action::ToggleUseMods);
        }
        start = next;
        if let Applied::Failed(why) = &v.applied {
            start += super::notice(c, x, start, wd, &w::mods_failed(why), Tone::Bad) + 12.;
        }
        let bottom =
            if v.rows.is_empty() { empty(c, &v.notes, x, wd, start) } else { list(c, m, st, x, wd, start, pane, out) };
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

fn empty(c: &mut Canvas, n: &[Note], x: f32, wd: f32, y: f32) -> f32 {
    let y = notes(c, n, x, wd, y);
    y + c.para(Face::Body, 16., 24., x, y + 12., wd, w::MOD_EMPTY, WHITE) + 24.
}

/// A mod's on / off switch at `x`, `y`; its click (never when `disabled`: drawn off and faded).
fn toggle(c: &mut Canvas, x: f32, y: f32, on: bool, disabled: bool) -> bool {
    let sw = [x, y, TOGGLE[0], TOGGLE[1]];
    let on = on && !disabled;
    let hover = !disabled && c.clickable(sw);
    let track = super::switch_track(on, hover);
    let mut knob = WHITE;
    if disabled {
        knob[3] = 0.4;
    }
    c.solid(sw, track, 12.0);
    let kx = if on { sw[0] + 22.0 } else { sw[0] + 2.0 };
    c.solid([kx, sw[1] + 2.0, 20.0, 20.0], knob, 10.0);
    hover && c.pointer.click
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
    let y = notes(c, &v.notes, x, wd, y);
    if !v.rows.iter().any(|r| Some(&r.file) == st.remove_mod.as_ref()) {
        st.remove_mod = None;
    }
    let n = v.rows.len();
    // The rows' places first: the drag's landing place is the row the pointer is over.
    let mut tops = Vec::with_capacity(n);
    let mut ty = y;
    for r in &v.rows {
        tops.push(ty);
        ty += row_height(r);
        if st.remove_mod.as_ref() == Some(&r.file) {
            ty += 66.;
        }
    }
    let at = c.pointer.at;
    let in_pane = at.is_some_and(|[px, py]| {
        px >= pane[0] - 40.0 && px < pane[0] + pane[2] + 40.0 && py >= pane[1] - 200.0 && py < pane[1] + pane[3] + 200.0
    });
    // The drag: its landing place while held, its move when let go.
    if st.drag.as_ref().is_some_and(|d| d.from >= n || v.rows[d.from].file != d.file) {
        st.drag = None;
    }
    let mut landing = None;
    if let Some(d) = st.drag.as_mut() {
        let py = at.map_or(d.y0, |p| p[1]);
        if (py - d.y0).abs() > DRAG_START {
            d.moved = true;
        }
        if d.moved {
            let place = tops
                .iter()
                .zip(&v.rows)
                .position(|(t, r)| py < t + row_height(r) * 0.5)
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
    let pressed = c.pointer.down && !st.was_down && in_pane;
    let held = st.drag.clone();
    for (k, row) in v.rows.iter().enumerate() {
        let h = row_height(row);
        let top = tops[k];
        let confirm = st.remove_mod.as_ref() == Some(&row.file);
        st.mod_cursor.mark(c, k + 1, x, top, if confirm { h + 66. } else { h });
        if v.use_mods && st.mod_cursor.hit(k + 1, Key::Toggle) {
            out.push(Action::ToggleMod(row.file.clone()));
        }
        if st.mod_cursor.hit(k + 1, Key::Remove) {
            st.remove_mod = Some(row.file.clone());
            st.mod_cursor.reveal(k + 1);
        }
        if !confirm && (top + h < pane[1] || top > pane[1] + pane[3]) {
            continue;
        }
        let lifted = held.as_ref().is_some_and(|d| d.moved && d.from == k);
        if lifted {
            // (its place stays as a hollow; the row is drawn over the others after the loop)
            c.framed([x, top, wd, h], Fill::Solid(rgba(255, 255, 255, 0.015)), 1.0, LINE, 12.0);
            continue;
        }
        let ctl = row_controls(c, row, x, wd, top, false, v.use_mods, out);
        if c.clicked(ctl[0]) {
            st.remove_mod = Some(row.file.clone());
            st.mod_cursor.reveal(k + 1);
        }
        if confirm {
            let at = top + h;
            c.text(Face::Body, 14., x, at, 20., w::REMOVE_PAK, WHITE);
            let (hit, width) = c.button(x, at + 26., w::REMOVE_MOD, true, Btn::Plain, m.adding_mod);
            if hit || (st.mod_cursor.key == Key::Confirm && !m.adding_mod) {
                out.push(Action::RemoveMod(row.file.clone()));
                st.remove_mod = None;
            }
            let (cancel, buttons) = c.button(x + width + 10., at + 26., w::CANCEL_MOD, true, Btn::Ghost, false);
            c.text(Face::Body, 13., x + width + buttons + 24., at + 26., 30., w::CONFIRM_KEYS, DIM);
            if cancel {
                st.remove_mod = None;
            }
        }
        let rect = [x, top, wd, h];
        let over_ctl = ctl.iter().any(|r| c.hover(*r));
        if pressed && st.remove_mod.is_none() && c.hover(rect) && !over_ctl {
            st.drag = Some(Drag { file: row.file.clone(), from: k, y0: at.map_or(0.0, |p| p[1]), moved: false });
        }
    }
    if let (Some(d), Some(to)) = (held.as_ref().filter(|d| d.moved), landing) {
        // the gold line where it lands, then the row under the pointer
        let line_y = if to <= d.from { tops[to] } else { tops[to] + row_height(&v.rows[to]) };
        c.solid([x, line_y - 1.5, wd, 3.0], GOLD, 1.5);
        let row = &v.rows[d.from];
        let h = row_height(row);
        let dy = at.map_or(0.0, |p| p[1] - d.y0);
        let top = tops[d.from] + dy;
        c.shadow([x, top + 10.0, wd, h], rgba(0, 0, 0, 0.5), 12.0, 24.0);
        row_controls(c, row, x, wd, top, true, v.use_mods, &mut Vec::new());
    }
    c.hline(x, ty, wd, LINE);
    ty + 6.
}

#[allow(clippy::too_many_arguments)] // A cosmetic row and its placement in the scrolling list.
fn row_controls(
    c: &mut Canvas,
    row: &ModRow,
    x: f32,
    wd: f32,
    y: f32,
    lifted: bool,
    on: bool,
    out: &mut Vec<Action>,
) -> [[f32; 4]; 2] {
    if lifted || c.hover([x, y, wd, row_height(row)]) {
        c.solid(
            [x, y, wd, row_height(row)],
            if lifted { rgba(36, 57, 104, 1.) } else { rgba(255, 255, 255, 0.04) },
            4.,
        );
    }
    c.hline(x, y, wd, LINE);
    let mark = c.p.mark();
    c.solid([x, y + 12., 56., 56.], rgba(92, 157, 212, 0.36), 6.);
    // The same package for every pak, including mixed or as yet unapplied mods.
    let icon = |c: &mut Canvas, points: &[[f32; 2]]| super::icon(c, x + 12., y + 24., 32., 1.7, CYAN, &[points]);
    icon(c, &[[2., 7.], [12., 2.], [22., 7.], [22., 17.], [12., 22.], [2., 17.], [2., 7.], [12., 12.], [22., 7.]]);
    icon(c, &[[12., 12.], [12., 22.]]);
    icon(c, &[[7., 4.5], [17., 9.5], [17., 13.]]);
    let right = x + wd;
    let width = c.btn_width(w::REMOVE_MOD, false, Btn::Ghost);
    let bx = right - 62. - width;

    if toggle(c, right - TOGGLE[0], y + 28., row.on, !on || lifted) {
        out.push(Action::ToggleMod(row.file.clone()));
    }
    row_text(c, x, y, wd - width - 150., &row.name, &row.size);
    if !on {
        c.p.fade_since(mark, DISABLED_OPACITY);
    }
    c.button(bx, y + 21., w::REMOVE_MOD, false, Btn::Ghost, lifted);
    for (i, (t, text)) in marks(row).into_iter().enumerate() {
        c.text_cut(Face::Body, 13.5, x + 72., y + 72. + i as f32 * MARK_H, MARK_H, &text, tone(t, DIM), wd - 80.);
    }
    [[bx, y + 21., width, 38.], [right - TOGGLE[0], y + 28., TOGGLE[0], TOGGLE[1]]]
}

fn row_text(c: &mut Canvas, x: f32, y: f32, wd: f32, name: &str, detail: &str) {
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
    y + 61.
}

const BOOK: super::Icon = &[
    &[[12., 6.], [8., 4.], [2., 4.], [2., 19.], [8., 19.], [12., 21.], [12., 6.]],
    &[[12., 6.], [16., 4.], [22., 4.], [22., 19.], [16., 19.], [12., 21.]],
];
const EXTERNAL: super::Icon = &[&[[5., 19.], [19., 5.]], &[[6., 5.], [19., 5.], [19., 18.]]];

/// The guide stays at the bottom right. On narrow windows the tip wraps upward beside it.
fn footer(c: &mut Canvas, st: &PageState, x: f32, wd: f32, end: f32, out: &mut Vec<Action>) -> f32 {
    let message = match (st.mod_tab, st.mod_cursor.at) {
        (ModTab::Cosmetics, Some(1..)) => w::COSMETIC_KEYS,
        (_, Some(_)) => w::MOD_KEYS,
        #[cfg(feature = "custom-fighters")]
        (ModTab::Fighters, None) => w::fighters::TIP,
        (ModTab::Stages, None) => w::STAGE_TIP,
        (ModTab::Rules, None) => w::RULE_TIP,
        (_, None) => w::COSMETIC_TIP,
    };
    let label = c.width(Face::Semi, 14., 0., w::MODDING_GUIDE);
    let link = 18. + 6. + label + 4. + 16.;
    let left = x + wd - link;
    let inset = c.width(Face::Bold, 14., 0., w::MOD_TIP) + 10.;
    let lines = c.lines(Face::Body, 14., wd - inset - link - 20., message);
    let top = end - lines.len() as f32 * 20.;
    c.hline(x, top - 14., wd, LINE);
    c.text(Face::Bold, 14., x, top, 20., w::MOD_TIP, GOLD);
    for (i, line) in lines.iter().enumerate() {
        c.text(Face::Body, 14., x + inset, top + i as f32 * 20., 20., line, DIM);
    }
    let hover = c.clickable([left - 6., end - 26., link + 12., 32.]);
    let ink = if hover { WHITE } else { CYAN };
    super::icon(c, left, end - 19., 18., 2., ink, BOOK);
    c.text(Face::Semi, 14., left + 24., end - 20., 20., w::MODDING_GUIDE, ink);
    super::icon(c, x + wd - 16., end - 18., 16., 2.4, ink, EXTERNAL);
    if hover {
        c.hline(left + 24., end, label, ink);
        if c.pointer.click {
            out.push(Action::ModdingGuide);
        }
    }
    top - 22.
}

fn folder_button(c: &mut Canvas, right: f32, y: f32, out: &mut Vec<Action>) {
    let label = w::OPEN_MODS_FOLDER;
    let width = c.btn_width(label, false, Btn::Primary);
    if c.button(right - width, y, label, false, Btn::Primary, false).0 {
        out.push(Action::OpenModsFolder);
    }
}

fn heading(c: &mut Canvas, x: f32, y: f32, wd: f32, title: &str, hint: &str, on: bool) -> (f32, bool) {
    c.text(Face::Bold, 19., x, y, 28., title, WHITE);
    let hit = toggle(c, x + wd - TOGGLE[0], y + 2., on, false);
    let end = y + 50. + c.para(Face::Body, 14., 20., x, y + 34., wd, hint, DIM);
    (end, hit)
}

fn awaiting_replacement(m: &Model) -> bool {
    #[cfg(feature = "custom-fighters")]
    if m.fighters.replace.is_some() {
        return true;
    }
    m.stages.replace.is_some() || m.rules.replace.is_some()
}

fn gameplay(c: &mut Canvas, m: &Model, st: &mut PageState, pane: [f32; 4], out: &mut Vec<Action>) {
    let [x, _, wd, _] = pane;
    let mut scroll = st.mods_scroll;
    body(c, pane, &mut scroll, |c, top| {
        let start = top + 6.;
        #[cfg(feature = "custom-fighters")]
        if st.mod_tab == ModTab::Fighters {
            return fighters(c, &m.fighters, st, x, wd, start, out) - top;
        }
        let v = if st.mod_tab == ModTab::Stages { &m.stages } else { &m.rules };
        entries(c, v, st, x, wd, start, out) - top
    });
    st.mods_scroll = scroll;
}

/// Prompt details wrap so a long mod name cannot hide the version or the author.
fn prompt(
    c: &mut Canvas,
    cursor: &Cursor,
    swap: Option<&FighterSwap>,
    tab: ModTab,
    area: [f32; 3],
) -> (f32, Option<bool>) {
    let [x, mut y, wd] = area;
    if let Some(swap) = swap {
        for (label, item) in [(w::INSTALLED_MOD, &swap.old), (w::NEW_MOD, &swap.new)] {
            y += c.para(Face::Semi, 15., 21., x, y, wd, &w::named_mod(label, item), WHITE) + 3.;
        }
    }
    let warning = if tab == ModTab::Fighters { w::FIGHTER_BACKUP } else { w::MOD_BACKUP };
    let accept = if swap.is_some() { w::REPLACE_MOD } else { w::BACK_UP_MOD };
    y += c.para(Face::Body, 14., 20., x, y, wd, warning, WARN) + 6.;
    if tab == ModTab::Stages {
        y += c.para(Face::Body, 14., 20., x, y, wd, w::REPLAY_WARNING, WARN) + 6.;
    }
    let (yes, width) = c.button(x, y, accept, true, Btn::Plain, false);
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
    let remove = &mut st.remove_mod;
    let cursor = &mut st.mod_cursor;
    if busy || !v.rows.iter().any(|r| r.managed && !r.included && remove.as_ref() == Some(&r.id)) {
        *remove = None;
    }
    let (master, hint, empty) = if stage {
        (w::STAGE_MASTER, w::STAGE_WHERE, w::STAGE_EMPTY)
    } else {
        (w::RULE_MASTER, w::RULE_WHERE, w::RULE_EMPTY)
    };
    cursor.mark(c, 0, x, y, 30.);
    let (next, hit) = heading(c, x, y, wd, master, hint, v.on);
    if !busy && (hit || cursor.hit(0, Key::Toggle)) {
        send(A::Master);
    }
    y = next;
    if v.replace.is_some() {
        let (next, answer) = prompt(c, cursor, v.replace.as_ref(), st.mod_tab, [x, y, wd]);
        if let Some(accept) = answer {
            send(if accept { A::Confirm } else { A::Cancel });
        }
        y = next;
    } else if v.checking {
        y += c.para(Face::Body, 14., 20., x, y, wd, w::CHECKING_MOD, WHITE) + 10.;
    }
    y = notes(c, &v.notes, x, wd, y);
    if v.rows.is_empty() && !busy {
        y += c.para(Face::Body, 16., 24., x, y + 12., wd, empty, WHITE) + 24.;
    }
    let right = x + wd;
    for (i, row) in v.rows.iter().enumerate() {
        let top = y;
        let confirm = remove.as_ref() == Some(&row.id);
        let managed = row.managed && !row.included;
        let disabled = busy || !v.on || (!row.problem.is_empty() && !row.on);
        let visible = (y + ROW_H) * c.s >= c.p.clip[1] && y * c.s < c.p.clip[3];
        let mut toggled = cursor.hit(i + 1, Key::Toggle);
        let mut clicked = false;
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
            let width = if managed { c.btn_width(w::REMOVE_MOD, false, Btn::Ghost) } else { 0. };
            let included = row.included.then(|| w::included(&row.detail));
            row_text(c, x, y, wd - width - 150., &row.name, included.as_deref().unwrap_or(&row.detail));
            toggled |= toggle(c, right - TOGGLE[0], y + 28., row.on, disabled);
            if !v.on {
                c.p.fade_since(mark, DISABLED_OPACITY);
            }
            if managed {
                clicked = c.button(right - 62. - width, y + 21., w::REMOVE_MOD, false, Btn::Ghost, busy).0;
                if cursor.at == Some(i + 1) {
                    let hint = w::MOD_DELETE_KEYS;
                    let width = c.width(Face::Body, 12., 0., hint);
                    c.text(Face::Body, 12., right - 62. - width, y + 58., 16., hint, DIM);
                }
            }
        }
        if !disabled && toggled {
            send(A::Toggle(row.id.clone()));
        }
        if managed && !busy && (clicked || cursor.hit(i + 1, Key::Remove)) {
            *remove = Some(row.id.clone());
        }
        y += ROW_H;
        if !row.problem.is_empty() {
            y += c.para(Face::Body, 14., 20., x + 72., y, wd - 80., &row.problem, BAD) + 8.;
        }
        if confirm {
            let (next, answer) = prompt(c, cursor, None, st.mod_tab, [x, y, wd]);
            if let Some(delete) = answer {
                if delete {
                    send(A::Remove(row.id.clone()));
                }
                *remove = None;
            }
            y = next;
        }
        cursor.mark(c, i + 1, x, top, y - top);
        if !confirm && remove.as_ref() == Some(&row.id) {
            cursor.reveal(i + 1);
        }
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
    let remove = &mut st.remove_mod;
    let busy = v.checking || v.replace.is_some();
    if busy || !v.rows.iter().any(|r| r.managed && remove.as_ref() == Some(&r.id)) {
        *remove = None;
    }
    let right = x + wd;
    cursor.mark(c, 0, x, y, 30.);
    let (next, hit) = heading(c, x, y, wd, text::MASTER, text::WHERE, v.on);
    if !busy && (hit || cursor.hit(0, Key::Toggle)) {
        send(A::Master);
    }
    y = next;
    if v.replace.is_some() {
        let (next, answer) = prompt(c, cursor, v.replace.as_ref(), st.mod_tab, [x, y, wd]);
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
        y += c.para(Face::Body, 16., 24., x, y + 12., wd, text::EMPTY, WHITE) + 24.;
    }
    for (i, r) in v.rows.iter().enumerate() {
        let top = y;
        c.hline(x, y, wd, LINE);
        let installed = r.version > 0;
        let width = if r.managed { c.btn_width(w::REMOVE_MOD, false, Btn::Ghost) } else { 0. };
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
        row_text(c, x, y, wd - width - 150., &name, &detail);
        if toggle(c, right - TOGGLE[0], y + 28., r.on, !v.on || busy)
            || (v.on && !busy && cursor.hit(i + 1, Key::Toggle))
        {
            send(A::Toggle(r.id.clone()));
        }
        if !v.on {
            c.p.fade_since(mark, DISABLED_OPACITY);
        }
        let confirm = remove.as_ref() == Some(&r.id);
        if r.managed
            && (c.button(right - 62. - width, y + 21., w::REMOVE_MOD, false, Btn::Ghost, busy).0
                || (!busy && cursor.hit(i + 1, Key::Remove)))
        {
            *remove = Some(r.id.clone());
        }
        y += ROW_H;
        if confirm {
            let (next, answer) = prompt(c, cursor, None, st.mod_tab, [x, y, wd]);
            if let Some(delete) = answer {
                if delete {
                    send(A::Remove(r.id.clone()));
                }
                *remove = None;
            }
            y = next;
        }
        cursor.mark(c, i + 1, x, top, y - top);
        if !confirm && remove.as_ref() == Some(&r.id) {
            cursor.reveal(i + 1);
        }
        if !r.page.is_empty() {
            y += c.para(Face::Body, 13., 18., x, y, wd, &r.page, CYAN) + 8.;
        }
    }
    c.hline(x, y, wd, LINE);
    y + 8.
}
