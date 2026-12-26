//! Full-page launcher settings. File changes and diagnostics use the launcher's existing actions.
use super::super::Focus;
use super::*;

pub(super) fn reset(st: &mut PageState) {
    st.confirm_rebuild = false;
    st.test_details = false;
    st.reset_network = false;
    st.add_server = false;
    st.server_box.clear();
    st.online_scroll = 0.;
    st.focus = Focus::None;
    st.feedback_at = None;
}

pub(super) fn draw(c: &mut Canvas, m: &Model, st: &mut PageState, r: [f32; 4], out: &mut Vec<Action>) {
    match st.tab {
        0 => general(c, m, r, out),
        1 => files(c, m, st, r, out),
        ONLINE_TAB => online_page::draw(c, &m.settings.online, st, r, out),
        _ => about(c, m, st, r, out),
    }
    if let Some(at) = st.feedback_at
        && c.t > at
        && c.t - at < 2.
        && let Some(ok) = m.settings.copied
    {
        let label = if ok { w::TEXT_COPIED } else { w::COPY_ERROR };
        let width = c.width(Face::Semi, 14., 0., label);
        c.text(Face::Semi, 14., r[0] + r[2] - width, 87., 26., label, if ok { GOOD } else { WARN });
    }
}

fn general(c: &mut Canvas, m: &Model, [x, y, wd, _]: [f32; 4], out: &mut Vec<Action>) {
    let y = overview(c, m, x, y, wd, out);
    let sc = m.settings.shortcuts;
    c.text(Face::Bold, 19., x, y, 26., w::SHORTCUTS, WHITE);
    let hint = if !sc.available {
        w::LINK_DEV
    } else if m.settings.shortcut_error {
        w::LINK_ERROR
    } else {
        w::LINK_HINT
    };
    c.text(Face::Body, 15., x, y + 32., 22., hint, if m.settings.shortcut_error { WARN } else { DIM });
    for (k, (label, on, action)) in [
        (w::LINK_DESKTOP, sc.desktop, Action::ShortcutDesktop),
        (w::LINK_START, sc.start_menu, Action::ShortcutStartMenu),
    ]
    .into_iter()
    .enumerate()
    {
        let cy = y + 67. + k as f32 * 61.;
        c.hline(x, cy, wd, LINE);
        let col = if on { GOOD } else { CYAN };
        let px = x + 9.;
        if k == 0 {
            c.framed([px, cy + 19., 24., 16.], Fill::Solid(hex(0x173568, 1.)), 2., col, 3.);
            c.solid([px + 11., cy + 35., 2., 5.], col, 0.);
            c.solid([px + 5., cy + 39., 14., 2.], col, 1.);
        } else {
            for i in 0..4 {
                c.solid([px + 1. + (i % 2) as f32 * 12., cy + 19. + (i / 2) as f32 * 12., 10., 10.], col, 1.);
            }
        }
        c.text(Face::Semi, 16., x + 50., cy, 60., label, WHITE);
        if on {
            let tx = x + wd - 14. - c.width(Face::Semi, 15., 0., w::LINK_EXISTS);
            check(c, [tx - 18., cy + 30.], 0.85, GOOD, 2.4);
            c.text(Face::Semi, 15., tx, cy, 60., w::LINK_EXISTS, GOOD);
        } else {
            let bw = c.btn_width(w::ADD_LINK, true, Btn::Plain);
            if c.button(x + wd - bw, cy + 15., w::ADD_LINK, true, Btn::Plain, !sc.available).0 {
                out.push(action);
            }
        }
    }
}

fn files(c: &mut Canvas, m: &Model, st: &mut PageState, [x, y, wd, _]: [f32; 4], out: &mut Vec<Action>) {
    let s = &m.settings;
    let busy = s.busy || matches!(m.home.state, HomeState::Rebuild | HomeState::Running | HomeState::Updating);
    let can = s.can_rebuild && m.home.can_rebuild && !busy;
    if !can {
        st.confirm_rebuild = false;
    }
    for (i, (title, path, status, change, action)) in [
        (w::FILES_TARGET, Some(s.root.as_str()), &s.data, w::PICK_LOCATION, Action::MoveRoot),
        (w::FILES_ORIGIN, s.beta.as_deref(), &s.beta_health, w::PICK_ORIGIN, Action::ChangeBeta),
    ]
    .into_iter()
    .enumerate()
    {
        let cy = y + i as f32 * 147.;
        let left = x + 20.;
        c.solid([x, cy, wd, 133.], hex(0x1b3061, 1.), 8.);
        icon(c, left, cy + 18., 22., 2., CYAN, ICON_FOLDER);
        c.text(Face::Semi, 17., left + 34., cy + 15., 26., title, WHITE);
        let sw = c.width(Face::Semi, 14., 0., &status.1).min(wd - 320.);
        let sx = x + wd - sw - 20.;
        c.dot([sx - 13., cy + 28.], 4., tone(status.0, GOOD));
        c.text_cut(Face::Semi, 14., sx, cy + 15., 26., &status.1, DIM, sw + 1.);
        first_run::folder_path(c, left, cy + 43., wd - 40., path.unwrap_or(w::NOT_CHOSEN));
        let (hit, bw) = c.button(left, cy + 91., change, true, Btn::Plain, busy || s.prebuilt);
        if hit {
            st.settings = false;
            out.push(action);
        }
        let mut bx = left + bw + 8.;
        if i == 0 {
            let (open, ow) = c.button(bx, cy + 91., w::OPEN, true, Btn::Ghost, false);
            if open {
                out.push(Action::OpenRoot);
            }
            bx += ow + 8.;
        }
        if let Some(path) = path
            && c.button(bx, cy + 91., w::COPY_PATH, true, Btn::Ghost, false).0
        {
            st.feedback_at = Some(c.t);
            out.push(Action::CopyText(path.into()));
        }
    }
    let top = y + 307.;
    let confirm = st.confirm_rebuild;
    let title = if confirm { w::REBUILD_CONFIRM } else { w::FILES_HELP };
    if !confirm {
        st.rebuild_space = None;
    }
    let hint = if busy {
        w::FILES_BUSY
    } else if s.prebuilt {
        w::REBUILD_OFF
    } else if s.beta_health.0 == Tone::Bad {
        w::REBUILD_MISSING
    } else if !can {
        w::REBUILD_OFF
    } else if confirm {
        st.rebuild_space.as_deref().unwrap_or(w::REBUILD_TIME)
    } else {
        w::REBUILD_HINT
    };
    c.text(Face::Bold, 18., x, top, 27., title, if confirm { WARN } else { WHITE });
    c.para(Face::Body, 15., 21., x, top + 32., wd, hint, if st.rebuild_space.is_some() { WARN } else { DIM });
    let by = top + 76.;
    if confirm {
        let bw = c.btn_width(w::START_REBUILD, false, Btn::Primary);
        let hit = c.button(x + wd - bw, by, w::START_REBUILD, false, Btn::Primary, false).0;
        if hit {
            st.confirm_rebuild = false;
            st.settings = false;
            out.push(Action::Rebuild);
        }
        if c.button(x, by, w::CANCEL, false, Btn::Ghost, false).0 {
            st.confirm_rebuild = false;
        }
    } else if c.button(x, by, w::REBUILD_GAME, false, Btn::Plain, !can).0 {
        st.confirm_rebuild = true;
    }
}

fn about(c: &mut Canvas, m: &Model, st: &mut PageState, [x, y, wd, _]: [f32; 4], out: &mut Vec<Action>) {
    let v = &m.settings.version;
    c.solid([x, y, wd, 139.], hex(0x203a79, 1.), 8.);
    sky::wordmark(c, x + 18., y + 21., 96.);
    let tx = x + 220.;
    c.text(Face::Medium, 15., tx, y + 19., 22., w::RELEASE_LABEL, DIM);
    c.text_cut(Face::Bold, 23., tx, y + 43., 32., v, WHITE, wd - 245.);
    let (copy, bw) = c.button(tx, y + 90., w::COPY_VERSION, true, Btn::Plain, v.is_empty());
    if copy {
        st.feedback_at = Some(c.t);
        out.push(Action::CopyText(v.clone()));
    }
    let mut bx = tx + bw + 10.;
    if let Some(on) = m.home.check_updates {
        let (check, cw) = c.button(bx, y + 90., w::CHECK_UPDATES, true, Btn::Plain, !on);
        if check {
            st.settings = false;
            out.push(Action::CheckUpdates);
        }
        bx += cw + 10.;
    }
    // (the port's own) the crash reports' folder
    if c.button(bx, y + 90., w::OPEN_CRASH_REPORTS, true, Btn::Plain, false).0 {
        out.push(Action::OpenCrashFolder);
    }
    let mut y = y + 166.;
    for (title, t) in [(w::PROJECT, w::ABOUT_BODY), (w::DISCLAIMER, w::DISCLAIMER_DESC)] {
        c.text(Face::Bold, 18., x, y, 25., title, WHITE);
        y += 32.;
        y += c.para(Face::Body, 15., 23., x, y, wd, t, DIM) + 22.;
    }
}
