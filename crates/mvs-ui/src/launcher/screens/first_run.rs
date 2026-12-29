//! Setup before the player has a store. The destination and source are separate choices.
use super::super::Focus;
use super::*;

fn primary(c: &mut Canvas, r: [f32; 4], label: &str, disabled: bool) -> bool {
    let x = r[0] + r[2] - c.btn_width(label, false, Btn::Primary);
    c.button(x, r[1] + r[3] - 38., label, false, Btn::Primary, disabled).0
}

fn folder(c: &mut Canvas, x: f32, y: f32, col: Rgba) {
    c.solid([x, y, 13., 8.], col, 2.);
    c.solid([x, y + 4., 29., 18.], col, 3.);
    c.solid([x + 3., y + 7., 23., 2.], hex(0x102255, 0.5), 1.);
}

pub(super) fn destination(c: &mut Canvas, m: &Model, st: &mut PageState, r: [f32; 4], out: &mut Vec<Action>) {
    let s = &m.install;
    let [x, top, width, height] = r;
    let y = head(c, r, &w::step_of(1), None, w::SETUP_TITLE, Some(w::SETUP_LEAD)) + 24.;
    let bottom = top + height - 38.;
    if st.root_origin != s.root {
        st.rejected_root = None;
        st.root_origin.clone_from(&s.root);
        st.root_box.clone_from(&s.root);
    }
    let dirty = st.root_box != s.root;
    let problem = if dirty {
        s.rejected_path.as_ref().filter(|_| st.rejected_root.as_ref() == Some(&st.root_box))
    } else {
        s.problem.as_ref()
    };
    body(c, [x, y, width, bottom - y - 14.], &mut st.scroll[0], |c, mut y| {
        let start = y;
        c.solid([x, y, width, 91.], hex(0x253d77, 0.62), 9.);
        folder(c, x + 18., y + 20., hex(0xffcf33, 1.));
        c.text(Face::Semi, 16., x + 62., y + 12., 23., w::NEED_FILES, WHITE);
        c.text(Face::Medium, 15., x + 62., y + 36., 21., w::NEED_BETA, WHITE);
        c.text(Face::Body, 14., x + 62., y + 58., 20., w::NEED_HELP, DIM);
        y += 114.;
        c.text(Face::Semi, 15., x, y, 22., w::TARGET, WHITE);
        y += 29.;
        let bw = c.btn_width(w::CHANGE_LOCATION, true, Btn::Plain);
        let rb = [x, y, width - bw - 10., 40.];
        if field(
            c,
            rb,
            &st.root_box,
            w::ROOT_PLACEHOLDER,
            st.focus == Focus::Root,
            problem.is_some() && (dirty || !s.can_continue),
            &mut st.editor,
            Focus::Root,
        ) {
            st.focus = Focus::Root;
        } else if c.pointer.click && st.focus == Focus::Root {
            st.focus = Focus::None;
        }
        if c.button(x + width - bw, y + 5., w::CHANGE_LOCATION, true, Btn::Plain, false).0 {
            out.push(Action::PickRoot);
        }
        y += 49.;
        if dirty || s.can_default {
            let label = if dirty { w::UNDO_PATH } else { w::USE_DEFAULT };
            let left = x + width - c.btn_width(label, true, Btn::Ghost);
            if c.button(left, y, label, true, Btn::Ghost, false).0 {
                if dirty {
                    st.rejected_root = None;
                    st.root_box.clone_from(&s.root);
                } else {
                    out.push(Action::DefaultRoot);
                }
            }
        }
        if let Some(n) = &s.space
            && !dirty
        {
            if n.tone == Tone::Ok {
                c.dot([x + 9., y + 15.], 8., GOOD);
                check(c, [x + 9., y + 15.], 0.6, hex(0x11304d, 1.), 2.);
                c.text(Face::Medium, 14., x + 25., y, 30., &n.text, DIM);
                y += 30.;
            } else {
                if s.can_default {
                    y += 32.;
                }
                y += notice(c, x, y, width, &n.text, n.tone);
            }
        } else {
            y += 30.;
        }
        if let Some(n) = problem {
            y += 6.;
            y += notice(c, x, y, width, &n.text, n.tone);
        }
        y - start
    });
    if s.can_cancel && c.button(x, bottom, w::CANCEL, false, Btn::Ghost, false).0 {
        out.push(Action::CancelSetup);
    }
    if dirty {
        if primary(c, r, w::VERIFY_FOLDER, false) {
            st.rejected_root = Some(st.root_box.clone());
            out.push(Action::RootTyped(st.root_box.clone()));
        }
    } else if primary(c, r, w::FIND_FILES, !s.can_continue) {
        out.push(Action::ToBeta);
    }
}

pub(super) fn source(c: &mut Canvas, m: &Model, st: &mut PageState, r: [f32; 4], out: &mut Vec<Action>) {
    let b = &m.beta;
    let [x, top, width, height] = r;
    let ready = b.chosen.is_some();
    let busy = b.sources.is_none() || b.checking_folder;
    let (title, lead) = if b.overlap {
        (w::OVERLAP_TITLE, w::OVERLAP)
    } else if ready {
        (w::FOUND_FILES, w::FOUND_LEAD)
    } else {
        (w::BETA_TITLE, w::FIND_LEAD)
    };
    let y = head(c, r, &w::step_of(2), None, title, Some(lead)) + 18.;
    let bottom = top + height - 38.;
    let dirty = !st.beta_box.is_empty();
    body(c, [x, y, width, bottom - y - 14.], &mut st.scroll[1], |c, mut y| {
        let start = y;
        if let Some(why) = &b.why {
            y += notice(c, x, y, width, &w::beta_again(why), Tone::Warn) + 10.;
        }
        let mut inset = 0.;
        if busy {
            let msg = if b.checking_folder { w::VERIFYING } else { w::LOOKING };
            c.text(Face::Semi, 16., x, y, 24., msg, WHITE);
            progress(c, [x, y + 36., width, 7.], None, false);
            y += 66.;
        } else if let Some(n) = &b.problem {
            y += notice(c, x, y, width, &n.text, n.tone) + 12.;
        } else if let Some(list) = &b.sources {
            if list.is_empty() {
                c.text(Face::Semi, 16., x, y, 25., w::NO_FILES, WHITE);
                y += 42.;
            }
            for item in list {
                let on = b.chosen.as_ref() == Some(&item.paks);
                let h = if c.width(Face::Body, 14., 0., &item.path) > width - 96. { 92. } else { 72. };
                let row = [x, y, width, h];
                let hover = item.usable && c.clickable(row);
                let col = if on {
                    GOOD
                } else if hover {
                    CYAN
                } else {
                    LINE
                };
                if on && list.len() == 1 {
                    inset = 14.;
                }
                let panel_h = if inset > 0. { h + 10. + 40. + inset } else { h };
                let panel = [x, y, width, panel_h];
                c.framed(panel, Fill::Solid(if on { hex(0x16465b, 0.7) } else { hex(0x203668, 1.) }), 1., col, 8.);
                folder(c, x + 16., y + 24., if on { GOOD } else { FAINT });
                if on {
                    check(c, [x + width - 26., y + 35.], 1., GOOD, 3.);
                }
                let label = if item.usable { w::FILES_FROM } else { &item.note };
                c.text_cut(
                    Face::Semi,
                    15.,
                    x + 60.,
                    y + 12.,
                    22.,
                    label,
                    if item.usable { WHITE } else { ORANGE },
                    width - 105.,
                );
                folder_path(c, x + 60., y + 36., width - 96., &item.path);
                if hover && c.pointer.click {
                    st.beta_box.clear();
                    out.push(Action::Choose(item.paks.clone()));
                }
                y += h + 10.;
            }
        }
        let (detect, dw) = c.button(x + inset, y + 5., w::AUTO_DETECT, true, Btn::Ghost, busy);
        if detect {
            st.beta_box.clear();
            out.push(Action::Detect);
        }
        let left = x + inset + dw + 10.;
        let fb = [left, y, width - 2. * inset - dw - 10., 40.];
        if field(c, fb, &st.beta_box, w::PASTE_FOLDER, st.focus == Focus::Beta, false, &mut st.editor, Focus::Beta) {
            st.focus = Focus::Beta;
        } else if c.pointer.click && st.focus == Focus::Beta {
            st.focus = Focus::None;
        }
        y += 58. + inset;
        if ready && !m.install.root.is_empty() {
            let h = if c.width(Face::Body, 14., 0., &m.install.root) > width - 76. { 92. } else { 72. };
            c.solid([x, y, width, h], hex(0x213766, 1.), 8.);
            folder(c, x + 16., y + 24., hex(0xffcf33, 1.));
            let col = if b.overlap { ORANGE } else { WHITE };
            c.text(Face::Semi, 15., x + 60., y + 12., 22., w::TARGET, col);
            folder_path(c, x + 60., y + 36., width - 76., &m.install.root);
            y += h + 12.;
        }
        if !ready && !busy {
            c.solid([x, y, width, 78.], hex(0x243b73, 0.78), 8.);
            c.text(Face::Semi, 16., x + 18., y + 15., 23., w::STEAM_HELP, WHITE);
            c.text(Face::Body, 14., x + 18., y + 40., 21., w::STEAM_HINT, DIM);
            let sw = c.btn_width(w::SHOW_ME, true, Btn::Plain);
            if c.button(x + width - sw - 16., y + 24., w::SHOW_ME, true, Btn::Plain, false).0 {
                st.guide = true;
            }
            y += 78.;
        }
        y - start
    });
    if c.button(x, bottom, w::BACK, false, Btn::Ghost, false).0 {
        out.push(Action::BackToInstall);
    }
    if (ready || dirty) && c.button(x + 90., bottom, w::BROWSE_BETA, false, Btn::Plain, false).0 {
        st.beta_box.clear();
        out.push(Action::PickBeta);
    }
    if dirty {
        if primary(c, r, w::VERIFY_FOLDER, false) {
            out.push(Action::BetaTyped(std::mem::take(&mut st.beta_box)));
        }
    } else if b.overlap {
        let label = if b.default_inside_beta { w::CHANGE_LOCATION } else { w::USE_RECOMMENDED };
        if primary(c, r, label, busy) {
            out.push(Action::UseRecommended);
        }
    } else if ready {
        if primary(c, r, w::BUILD_NOW, busy) {
            out.push(Action::StartBuild);
        }
    } else if primary(c, r, w::BROWSE_BETA, false) {
        out.push(Action::PickBeta);
    }
}

// Prefer a line break between folders. Keep the end of very long paths visible.
pub(super) fn folder_path(c: &mut Canvas, x: f32, y: f32, width: f32, path: &str) {
    let mut tail = path;
    let mut top = y;
    if c.width(Face::Body, 14., 0., path) > width {
        let split = path
            .match_indices(['\\', '/'])
            .map(|(i, _)| i + 1)
            .take_while(|i| c.width(Face::Body, 14., 0., &path[..*i]) <= width)
            .last();
        if let Some(i) = split {
            c.text(Face::Body, 14., x, top, 20., &path[..i], DIM);
            tail = &path[i..];
            top += 20.;
        }
    }
    let end = path_end(c, tail, width);
    c.text(Face::Body, 14., x, top, 20., &end, DIM);
}

pub(super) fn path_end(c: &mut Canvas, path: &str, width: f32) -> String {
    if c.width(Face::Body, 14., 0., path) <= width {
        return path.to_string();
    }
    let mut left = width - c.width(Face::Body, 14., 0., "…");
    let mut start = path.len();
    for (i, ch) in path.char_indices().rev() {
        left -= c.width(Face::Body, 14., 0., &ch.to_string());
        if left < 0. {
            break;
        }
        start = i;
    }
    format!("…{}", &path[start..])
}
