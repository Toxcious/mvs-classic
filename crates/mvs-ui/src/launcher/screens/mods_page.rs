//! (the port's own) The Mods page over Home (the settings' box): the "All mods" switch, the mods folder with its
//! buttons, the list of mods (each its name, what it changes, its size, its arrows and its switch; dragged up or
//! down to change the order), a mod opened with its problems and its files, and the apply line at the foot. With no
//! mod the page says what a mod is and the three ways to add one.

use super::super::mods::{Applied, ModRow};
use super::super::{Action, Drag, Model, Note, PageState, Tone, words as w};
use super::{body, close_button, dialog, path_box, tone};
use crate::launcher::draw::*;
use crate::launcher::fonts::Face;
use crate::launcher::paint::{Fill, rgba};

/// The pointer moves this far (page pixels) from where it took a row before the row is dragged.
const DRAG_START: f32 = 5.0;
/// A row's height without its marks, a mark line's, the space between rows.
const ROW_H: f32 = 64.0;
const MARK_H: f32 = 19.0;
const ROW_GAP: f32 = 8.0;
/// The row's controls at its right: the size's room, an arrow button, the switch.
const SIZE_W: f32 = 70.0;
const ARROW: f32 = 28.0;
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
    ROW_H + marks(r).len() as f32 * MARK_H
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
    if st.mod_open.as_ref().is_some_and(|f| !v.rows.iter().any(|r| &r.file == f)) {
        st.mod_open = None;
    }
    let (r, x, wd, y) = if super::classic() {
        if super::workspace(c, w::MODS, super::super::RICK, st.sweep) {
            if st.mod_open.take().is_none() {
                st.mods = false;
                st.mods_scroll = 0.;
            } else {
                st.mods_scroll = st.library_scroll;
            }
            st.drag = None;
        }
        let [width, height] = c.size;
        let x = super::fort::content_x(c, st);
        let wd = width - 419.;
        let path = &v.folder;
        c.text_with(Face::Bold, 12., 1.4, 39., 180., 22., &w::MODS_FOLDER.to_uppercase(), Fill::Solid(CYAN), None, 1.);
        let lines = c.lines(Face::Body, 14., 241., path);
        for (i, line) in lines.iter().take(3).enumerate() {
            c.text_cut(Face::Body, 14., 39., 209. + i as f32 * 20., 20., line, WHITE, 242.);
        }
        let y = 221. + lines.len().clamp(1, 3) as f32 * 20.;
        let (open, bw) = c.button(39., y, w::OPEN_MODS_FOLDER, true, Btn::Plain, false);
        if open {
            out.push(Action::OpenModsFolder);
        }
        let result = st.copied_at.filter(|&t| c.t > t && c.t - t < 2.).and(m.settings.copied);
        let copy = match result {
            Some(true) => w::COPIED,
            Some(false) => w::RETRY_COPY,
            None => w::COPY,
        };
        if c.button(43. + bw, y, copy, true, Btn::Ghost, false).0 {
            st.copied_at = Some(c.t);
            out.push(Action::CopyText(path.clone()));
        }
        super::page_title(c, x, if st.mod_open.is_some() { w::MOD_INFO } else { w::MOD_LIBRARY });
        let bw = c.btn_width(w::ADD_MOD, false, Btn::Primary);
        let browse = c.btn_width(w::BROWSE_MODS, false, Btn::Plain);
        if c.button(x + wd - bw - 12. - browse, 78., w::BROWSE_MODS, false, Btn::Plain, false).0 {
            out.push(Action::BrowseMods);
        }
        if c.button(x + wd - bw, 78., w::ADD_MOD, false, Btn::Primary, false).0 {
            out.push(Action::AddMod);
        }
        let y = if v.rows.is_empty() {
            141.
        } else {
            c.text(Face::Semi, 16., x, 139., 26., &w::mod_count(v.on, v.rows.len()), WHITE);
            let sx = x + wd - TOGGLE[0];
            let lw = c.width(Face::Semi, 15., 0., w::MOD_MASTER);
            c.text(Face::Semi, 15., sx - lw - 12., 139., 26., w::MOD_MASTER, WHITE);
            if toggle(c, sx, 140., v.use_mods, false) {
                out.push(Action::ToggleUseMods);
            }
            178.
        };
        ([0., 0., width, height], x, wd, y)
    } else {
        let r = dialog(c, 900., 560.);
        let (x, wd) = (r[0] + 30., r[2] - 60.);
        let mut y = r[1] + 24.;
        let tl = c.fonts.normal(Face::Display, 24. * c.s) / c.s;
        c.text_with(Face::Display, 24., 0.24, x, y, tl, &w::MODS.to_uppercase(), Fill::Solid(WHITE), None, 1.);
        if close_button(c, r[0] + r[2] - 54., r[1] + 16.) {
            st.mods = false;
            st.mod_open = None;
        }
        y += tl + 8.;
        // The folder: its path, Copy, Open mods folder, Add mod.
        let (cw, ow, aw) = (
            c.btn_width(w::COPY, true, Btn::Ghost),
            c.btn_width(w::OPEN_MODS_FOLDER, true, Btn::Plain),
            c.btn_width(w::ADD_MOD, true, Btn::Primary),
        );
        let pw = wd - cw - ow - aw - 3.0 * 8.0;
        let ph = path_box(c, [x, y, pw], &v.folder, [10.0, 6.0]);
        let by = y + (ph - 30.0) * 0.5;
        let copied = st.copied_at.is_some_and(|t| c.t - t < 2.0);
        let (bx, label) = (x + pw + 8.0, if copied { w::COPIED } else { w::COPY });
        if c.button(bx, by, label, true, Btn::Ghost, false).0 {
            st.copied_at = Some(c.t);
            out.push(Action::CopyText(v.folder.clone()));
        }
        if c.button(bx + cw + 8.0, by, w::OPEN_MODS_FOLDER, true, Btn::Plain, false).0 {
            out.push(Action::OpenModsFolder);
        }
        if c.button(bx + cw + 8.0 + ow + 8.0, by, w::ADD_MOD, true, Btn::Primary, false).0 {
            out.push(Action::AddMod);
        }
        y += ph + 14.0;
        (r, x, wd, y)
    };
    c.hline(x, y, wd, LINE);
    // The foot: where the layer stands, the switch for every mod, Apply now, and Play without mods after a failed
    // apply.
    let foot_y = r[1] + r[3] - 22.0 - 38.0;
    let hide_footer = super::classic() && v.rows.is_empty() && v.use_mods && matches!(v.applied, Applied::Current);
    if !hide_footer {
        foot(c, m, x, wd, foot_y, out);
        c.hline(x, foot_y - 14.0, wd, LINE);
    }
    let end = if hide_footer { r[1] + r[3] - 22. } else { foot_y - 22. };
    let pane = [x, y + 1.0, wd, end - (y + 1.0)];
    let details = st.mod_open.is_some();
    let mut scroll = st.mods_scroll;
    let rise = st.sweep.as_mut().map_or(0., |s| s.section_offset(c.t, usize::from(st.mod_open.is_some())));
    let mark = c.p.mark();
    body(c, pane, &mut scroll, |c, top| {
        let mut start = top + 12. + rise;
        if super::classic()
            && let Applied::Failed(why) = &v.applied
        {
            start += super::notice(c, x, start, wd, &w::mods_failed(why), Tone::Bad) + 12.;
        }
        let bottom = match st.mod_open.clone() {
            Some(file) => {
                let row = v.rows.iter().find(|r| r.file == file).cloned().unwrap_or_default();
                opened(c, &row, st, x, wd, start, v.use_mods, out)
            }
            None if v.rows.is_empty() => empty(c, &v.notes, x, wd, start, out),
            None => list(c, m, st, x, wd, start, pane, out),
        };
        bottom - top - rise
    });
    if rise > 0. {
        c.p.fade_since(mark, 1. - rise / 16.);
    }
    if details == st.mod_open.is_some() {
        st.mods_scroll = scroll;
    }
    if c.pointer.click && !c.hover(r) && !dragging {
        st.mods = false;
        st.mod_open = None;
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

/// The empty page: what a mod is, what works and what not, the three ways to add one; the y after it.
fn empty(c: &mut Canvas, n: &[Note], x: f32, wd: f32, y: f32, out: &mut Vec<Action>) -> f32 {
    let mut y = notes(c, n, x, wd, y);
    if super::classic() {
        let hero = [x, y, wd, 145.];
        let f = c.linear(&[(0., rgba(37, 76, 151, 1.)), (1., rgba(25, 49, 105, 1.))], [x, y], [x + wd, y]);
        c.framed(hero, f, 1.5, if c.hover(hero) { CYAN } else { rgba(115, 201, 255, 0.65) }, 4.);
        if c.clicked(hero) {
            out.push(Action::AddMod);
        }
        let mx = x + wd * 0.5;
        super::icon(c, mx - 20., y + 17., 40., 1.8, CYAN, super::ICON_DOWN);
        for (label, face, px, dy, col) in
            [(w::MOD_START, Face::Bold, 21., 61., WHITE), (w::MOD_ADD, Face::Body, 15., 94., DIM)]
        {
            let tw = c.width(face, px, 0., label);
            c.text(face, px, mx - tw * 0.5, y + dy, 24., label, col);
        }
        y += 172.;
        for (i, detail) in [w::MOD_SOURCE, w::MOD_FIRST_PLAY].iter().enumerate() {
            c.solid([x, y, 4., 23.], CYAN, 0.);
            c.text(Face::Bold, 17., x + 16., y, 23., w::MOD_GUIDE[i], WHITE);
            y += 30.;
            y += c.para(Face::Body, 15., 22., x + 16., y, wd - 24., detail, DIM) + 21.;
        }
        return y;
    }
    let text = rgba(232, 240, 255, 0.86);
    y += c.para(Face::Body, 15.5, 15.5 * 1.5, x, y, wd, w::MODS_WHAT, text) + 8.0;
    y += c.para(Face::Body, 15.5, 15.5 * 1.5, x, y, wd, w::MODS_WORKS, text) + 20.0;
    c.text_with(Face::Bold, 12.5, 1.76, x, y, 15.95, &w::MODS_HOW.to_uppercase(), Fill::Solid(CYAN), None, 1.0);
    y += 15.95 + 10.0;
    let lh = 15.0 * 1.5;
    for (k, way) in w::MODS_WAYS.iter().enumerate() {
        let num = format!("{}.", k + 1);
        let nw = c.width(Face::Bold, 15.0, 0.0, &num);
        c.text(Face::Bold, 15.0, x + 18.0 - nw, y, lh, &num, ORANGE);
        y += c.para(Face::Body, 15.0, lh, x + 26.0, y, wd - 26.0, way, text) + 8.0;
    }
    y + 8.0
}

/// The hints under the list: the order, the `.sig`, the team colours; the y after them.
fn hints(c: &mut Canvas, x: f32, wd: f32, mut y: f32) -> f32 {
    for h in [w::MODS_ORDER, w::MODS_SIG, w::MODS_TEAM_COLOURS] {
        y += c.para(Face::Body, 13.5, 13.5 * 1.45, x, y, wd, h, FAINT) + 4.0;
    }
    y
}

/// A small square button with a chevron up or down; its click (never when `disabled`).
fn arrow(c: &mut Canvas, x: f32, y: f32, up: bool, disabled: bool) -> bool {
    let r = [x, y, ARROW, ARROW];
    let hover = !disabled && c.clickable(r);
    let op = if disabled { 0.3 } else { 1.0 };
    c.framed(r, Fill::Solid(rgba(255, 255, 255, if hover { 0.13 } else { 0.06 })), 1.0, LINE, 8.0);
    let (cx, cy, k) = (x + ARROW * 0.5, y + ARROW * 0.5, 4.5);
    let mut col = if hover { WHITE } else { DIM };
    col[3] *= op;
    let pts = if up {
        [[cx - k, cy + k * 0.5], [cx, cy - k * 0.5], [cx + k, cy + k * 0.5]]
    } else {
        [[cx - k, cy - k * 0.5], [cx, cy + k * 0.5], [cx + k, cy - k * 0.5]]
    };
    c.path(&pts, 1.8, col);
    hover && c.pointer.click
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
/// would land; the hints under it. The y after it.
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
    let mut y = notes(c, &v.notes, x, wd, y);
    if super::classic() {
        y += c.para(Face::Body, 14., 21., x, y, wd, w::MOD_PRIORITY, DIM) + 13.;
    }
    let n = v.rows.len();
    // The rows' places first: the drag's landing place is the row the pointer is over.
    let mut tops = Vec::with_capacity(n);
    let mut ty = y;
    for r in &v.rows {
        tops.push(ty);
        ty += row_height(r) + ROW_GAP;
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
    let mut released_drag = false;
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
            released_drag = d.moved;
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
        let lifted = held.as_ref().is_some_and(|d| d.moved && d.from == k);
        if lifted {
            // (its place stays as a hollow; the row is drawn over the others after the loop)
            c.framed([x, top, wd, h], Fill::Solid(rgba(255, 255, 255, 0.015)), 1.0, LINE, 12.0);
            continue;
        }
        let ctl = row_controls(c, row, k, n, x, wd, top, h, false, v.use_mods, out);
        let rect = [x, top, wd, h];
        let over_ctl = ctl.iter().any(|r| c.hover(*r));
        if pressed && c.hover(rect) && !over_ctl {
            st.drag = Some(Drag { file: row.file.clone(), from: k, y0: at.map_or(0.0, |p| p[1]), moved: false });
        }
        if !over_ctl && !released_drag && held.as_ref().is_none_or(|d| !d.moved) && c.clicked(rect) {
            st.library_scroll = st.mods_scroll;
            st.mod_open = Some(row.file.clone());
            st.mods_scroll = 0.0;
        }
    }
    if let (Some(d), Some(to)) = (held.as_ref().filter(|d| d.moved), landing) {
        // the gold line where it lands, then the row under the pointer
        let line_y =
            if to <= d.from { tops[to] - ROW_GAP * 0.5 } else { tops[to] + row_height(&v.rows[to]) + ROW_GAP * 0.5 };
        c.solid([x, line_y - 1.5, wd, 3.0], GOLD, 1.5);
        let row = &v.rows[d.from];
        let h = row_height(row);
        let dy = at.map_or(0.0, |p| p[1] - d.y0);
        let top = tops[d.from] + dy;
        c.shadow([x, top + 10.0, wd, h], rgba(0, 0, 0, 0.5), 12.0, 24.0);
        row_controls(c, row, d.from, n, x, wd, top, h, true, v.use_mods, &mut Vec::new());
    }
    y = ty + 6.0;
    if super::classic() { y } else { hints(c, x, wd, y) }
}

/// A row: its frame, the handle, the name and its lines, the size, the arrows and the switch; their actions (none
/// while `lifted`). The controls' boxes, which a press on does not drag the row.
#[allow(clippy::too_many_arguments)] // the row, its place in the list, its box, whether the pointer holds it
fn row_controls(
    c: &mut Canvas,
    row: &ModRow,
    k: usize,
    n: usize,
    x: f32,
    wd: f32,
    top: f32,
    h: f32,
    lifted: bool,
    all_on: bool,
    out: &mut Vec<Action>,
) -> Vec<[f32; 4]> {
    let rect = [x, top, wd, h];
    let hover = !lifted && c.hover(rect);
    let marked = row.marked();
    let border = if lifted {
        rgba(244, 207, 122, 0.8)
    } else if hover {
        rgba(244, 207, 122, 0.45)
    } else if marked {
        rgba(242, 189, 92, 0.3)
    } else {
        LINE
    };
    let bg = if lifted { PANEL_SOLID } else { rgba(255, 255, 255, if hover { 0.05 } else { 0.03 }) };
    if super::classic() {
        let active = row.on && all_on;
        let fill = if lifted || hover {
            rgba(51, 82, 151, 1.)
        } else if active {
            rgba(32, 56, 113, 1.)
        } else {
            rgba(25, 42, 84, 1.)
        };
        c.framed(rect, Fill::Solid(fill), 1., border, 3.);
        c.solid(
            [x, top, 4., h],
            if marked {
                WARN
            } else if active {
                CYAN
            } else {
                FAINT
            },
            0.,
        );
    } else {
        c.framed(rect, Fill::Solid(bg), 1., border, 12.);
    }

    // the handle: two columns of three dots
    for (i, j) in (0..2).flat_map(|i| (0..3).map(move |j| (i, j))) {
        c.dot([x + 14.0 + i as f32 * 6.0, top + 24.0 + j as f32 * 6.0], 1.6, if hover || lifted { DIM } else { FAINT });
    }
    // the controls at the right
    let sw_x = x + wd - 16.0 - TOGGLE[0];
    let down_x = sw_x - 18.0 - ARROW;
    let up_x = down_x - 6.0 - ARROW;
    let size_x = up_x - 14.0 - SIZE_W;
    let cy = top + 32.0 - TOGGLE[1] * 0.5 - 2.0;
    let ay = top + 32.0 - ARROW * 0.5 - 2.0;
    let ctl = vec![[up_x, ay, ARROW, ARROW], [down_x, ay, ARROW, ARROW], [sw_x, cy, TOGGLE[0], TOGGLE[1]]];
    let sw = c.width(Face::Body, 14.0, 0.0, &row.size);
    c.text(Face::Body, 14.0, size_x + SIZE_W - sw, top + 32.0 - 11.0, 20.0, &row.size, DIM);
    let up = arrow(c, up_x, ay, true, lifted || k == 0);
    let down = arrow(c, down_x, ay, false, lifted || k + 1 >= n);
    // (with All mods off every mod's switch shows off and waits; each keeps its own choice for when it is back on)
    let switched = toggle(c, sw_x, cy, row.on, !all_on);
    if !lifted {
        if up {
            out.push(Action::MoveMod(row.file.clone(), k - 1));
        }
        if down {
            out.push(Action::MoveMod(row.file.clone(), k + 1));
        }
        if switched {
            out.push(Action::ToggleMod(row.file.clone()));
        }
    }
    // the name and its lines
    let tx = x + 40.0;
    let tw = size_x - 12.0 - tx;
    let name_col = if row.on && all_on { WHITE } else { DIM };
    c.text_cut(Face::Semi, 15.5, tx, top + 12.0, 22.0, &row.name, name_col, tw);
    let line = if super::classic() && !row.on {
        w::MOD_DISABLED.to_owned()
    } else if super::classic() && !row.applied {
        row.file.clone()
    } else if !row.applied {
        w::NOT_APPLIED.to_owned()
    } else if row.changes.is_empty() {
        w::MOD_NO_FILES.to_owned()
    } else {
        row.changes.clone()
    };
    c.text_cut(Face::Body, 13.5, tx, top + 34.0, 19.0, &line, if row.applied { DIM } else { FAINT }, tw);
    let mut my = top + 34.0 + 19.0 + 2.0;
    for (t, text) in marks(row) {
        c.dot([tx + 3.0, my + MARK_H * 0.5], 3.0, tone(t, DIM));
        c.text_cut(Face::Body, 13.5, tx + 12.0, my, MARK_H, &text, tone(t, DIM), wd - (tx - x) - 28.0);
        my += MARK_H;
    }
    ctl
}

/// The opened mod: back to the list, its name and file, its problems in full, its files; the y after it.
#[allow(clippy::too_many_arguments)] // the mod, the page's state, its place, the All mods switch, the actions
fn opened(
    c: &mut Canvas,
    row: &ModRow,
    st: &mut PageState,
    x: f32,
    wd: f32,
    y: f32,
    all_on: bool,
    out: &mut Vec<Action>,
) -> f32 {
    let mut y = y;
    if !super::classic() {
        let label = format!("\u{2039} {}", w::BACK_TO_MODS);
        if c.button(x - 10.0, y, &label, true, Btn::Ghost, false).0 {
            st.mod_open = None;
            st.mods_scroll = 0.0;
        }
        y += 30.0 + 10.0;
    }
    let hl = c.fonts.normal(Face::Display, 26.0 * c.s) / c.s;
    let sw_x = x + wd - TOGGLE[0];
    let mut limit = sw_x - x - 12.;
    if super::classic() {
        let label = if !all_on {
            w::MODS_NONE_ON
        } else if row.on {
            w::MOD_ENABLED
        } else {
            w::MOD_DISABLED
        };
        let lw = c.width(Face::Semi, 15., 0., label);
        c.text(Face::Semi, 15., sw_x - lw - 12., y, hl, label, DIM);
        limit -= lw + 12.;
    }
    c.text_cut(Face::Display, 26., x, y, hl, &row.name.to_uppercase(), WHITE, limit);
    if toggle(c, sw_x, y + (hl - TOGGLE[1]) * 0.5, row.on, !all_on) {
        out.push(Action::ToggleMod(row.file.clone()));
    }
    y += hl + 2.0;
    let facts = format!("{} \u{b7} {}", row.file, row.size);
    c.text_cut(Face::Body, 13.5, x, y, 19.0, &facts, FAINT, wd);
    y += 19.0 + 8.0;
    let line = if !row.applied && super::classic() {
        ""
    } else if !row.applied {
        w::NOT_APPLIED
    } else {
        row.changes.as_str()
    };
    if !line.is_empty() {
        y += c.para(Face::Body, 15.0, 15.0 * 1.45, x, y, wd, line, DIM) + 8.0;
    }
    let mono = c.fonts.normal(Face::Mono, 13.0 * c.s) / c.s;
    if let Some(why) = &row.refused {
        y += 4.0 + c.para(Face::Body, 14.5, 14.5 * 1.45, x, y + 4.0, wd, why, BAD) + 6.0;
    }
    if !row.gameplay.is_empty() {
        y += 4.0 + c.para(Face::Body, 14.5, 14.5 * 1.45, x, y + 4.0, wd, w::MOD_GAMEPLAY, WARN) + 4.0;
        for p in &row.gameplay {
            c.text_cut(Face::Mono, 12.0, x + 12.0, y, mono, p, FAINT, wd - 12.0);
            y += mono;
        }
        y += 6.0;
    }
    if row.looks {
        y += 4.0 + c.para(Face::Body, 14.5, 14.5 * 1.45, x, y + 4.0, wd, w::MOD_LOOK_FIELDS, DIM) + 4.0;
    }
    if !row.failures.is_empty() {
        y += 4.0;
        for f in &row.failures {
            c.dot([x + 3.0, y + mono * 0.5], 3.0, BAD);
            c.text_cut(Face::Mono, 12.0, x + 12.0, y, mono, &f.path, hex_text(), wd - 12.0);
            y += mono;
            let why = format!("{}: {}", f.kind, f.reason);
            y += c.para(Face::Body, 13.5, 13.5 * 1.45, x + 12.0, y, wd - 12.0, &why, BAD) + 6.0;
        }
    }
    if !row.left_out.is_empty() {
        y += 4.0;
        for l in &row.left_out {
            c.dot([x + 3.0, y + mono * 0.5], 3.0, WARN);
            c.text_cut(Face::Mono, 12.0, x + 12.0, y, mono, &l.path, hex_text(), wd - 12.0);
            y += mono;
            y += c.para(Face::Body, 13.5, 13.5 * 1.45, x + 12.0, y, wd - 12.0, &l.reason, WARN) + 6.0;
        }
    }
    for clash in &row.clashes {
        y += c.para(Face::Body, 14.5, 14.5 * 1.45, x, y, wd, clash, WARN) + 4.0;
    }
    y += 12.0;
    let heading = if super::classic() { w::MOD_CONTENTS } else { w::MOD_FILES };
    c.text_with(Face::Bold, 12.5, 1.76, x, y, 15.95, &heading.to_uppercase(), Fill::Solid(CYAN), None, 1.0);
    y += 15.95 + 8.0;
    if !row.applied {
        let hint = if super::classic() { w::MOD_PENDING_FILES } else { w::MOD_FILES_LATER };
        return y + c.para(Face::Body, 14.0, 14.0 * 1.45, x, y, wd, hint, DIM) + 8.0;
    }
    if row.files.is_empty() {
        return y + c.para(Face::Body, 14.0, 14.0 * 1.45, x, y, wd, w::MOD_NO_FILES, FAINT) + 8.0;
    }
    let part_w = 120.0;
    for (path, part) in &row.files {
        let ignored = row.gameplay.iter().any(|g| g.eq_ignore_ascii_case(path));
        let failed = row.failures.iter().any(|f| f.path.eq_ignore_ascii_case(path));
        let col = if failed { BAD } else { hex_text() };
        c.text_cut(Face::Mono, 12.0, x, y, mono, path, col, wd - part_w - 10.0);
        let p = if ignored { w::MOD_IGNORED } else { part.as_str() };
        c.text_cut(Face::Body, 13.0, x + wd - part_w, y, mono, p, if ignored { WARN } else { FAINT }, part_w);
        y += mono;
    }
    y + 8.0
}

/// The colour of a path's text (the page's .path).
fn hex_text() -> crate::launcher::paint::Rgba {
    crate::launcher::paint::hex(0xe8e3ff, 1.0)
}

/// The foot: where the layer stands at the left; the All mods switch, Apply now and (after a failed apply) Play
/// without mods at the right.
fn foot(c: &mut Canvas, m: &Model, x: f32, wd: f32, y: f32, out: &mut Vec<Action>) {
    let v = &m.mods;
    let (t, text) = match &v.applied {
        Applied::Pending if super::classic() => (Tone::Plain, w::MOD_NEXT.to_owned()),
        Applied::Current if super::classic() && !v.use_mods => (Tone::Plain, w::MOD_PAUSED.to_owned()),
        Applied::Current if v.on == 0 => (Tone::Plain, w::MODS_NONE_ON.to_owned()),
        Applied::Current => (Tone::Ok, w::MODS_CURRENT.to_owned()),
        Applied::Pending => (Tone::Warn, w::MODS_PENDING.to_owned()),
        Applied::Applying => (Tone::Plain, w::MODS_APPLYING.to_owned()),
        Applied::Failed(_) if super::classic() => (Tone::Bad, w::MODS_STOPPED.to_owned()),
        Applied::Failed(why) => (Tone::Bad, w::mods_failed(why)),
    };
    let aw = c.btn_width(w::APPLY_NOW, false, Btn::Primary);
    let failed = matches!(v.applied, Applied::Failed(_));
    let pw = if failed { c.btn_width(w::PLAY_WITHOUT_MODS, false, Btn::Plain) + 10.0 } else { 0.0 };
    // The All mods switch: its label, then the switch, left of the buttons.
    let sx = x + wd - aw - pw - 24.0 - TOGGLE[0];
    let lw = c.width(Face::Medium, 14.5, 0.0, w::ALL_MODS);
    let master = !super::classic() || v.rows.is_empty();
    if master {
        c.text(Face::Medium, 14.5, sx - 10.0 - lw, y + 19.0 - 10.0, 20.0, w::ALL_MODS, WHITE);
        if toggle(c, sx, y + 19.0 - TOGGLE[1] * 0.5, v.use_mods, false) {
            out.push(Action::ToggleUseMods);
        }
    }
    let tw = if master { sx - 10.0 - lw - 20.0 - x } else { wd - aw - pw - 18. };
    let col = tone(t, DIM);
    c.dot([x + 4.0, y + 19.0], 4.0, col);
    let lines = c.lines(Face::Body, 14.5, tw - 18.0, &text);
    let lh = 14.5 * 1.4;
    let ty = y + 19.0 - lines.len().min(2) as f32 * lh * 0.5;
    for (k, l) in lines.iter().take(2).enumerate() {
        c.text(Face::Body, 14.5, x + 18.0, ty + k as f32 * lh, lh, l, if t == Tone::Bad { BAD } else { DIM });
    }
    let can_apply = matches!(v.applied, Applied::Pending | Applied::Failed(_));
    if failed && c.button(x + wd - aw - pw, y, w::PLAY_WITHOUT_MODS, false, Btn::Plain, false).0 {
        out.push(Action::PlayWithoutMods);
    }
    if c.button(x + wd - aw, y, w::APPLY_NOW, false, Btn::Primary, !can_apply).0 {
        out.push(Action::ApplyMods);
    }
}
