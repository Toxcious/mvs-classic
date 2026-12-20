//! Full-page launcher settings. File changes and diagnostics use the launcher's existing actions.
use super::super::{Focus, OnlineSettingsView, Way};
use super::*;

pub(super) fn reset(st: &mut PageState) {
    st.confirm_rebuild = false;
    st.reveal_advanced = false;
    st.connections = false;
    st.test_details = false;
    st.reset_network = false;
    st.edit_server = false;
    st.applying_server = false;
    st.online_scroll = 0.;
    st.focus = Focus::None;
    st.feedback_at = None;
}

pub(super) fn draw(c: &mut Canvas, m: &Model, st: &mut PageState, r: [f32; 4], out: &mut Vec<Action>) {
    match st.tab {
        0 => general(c, m, r, out),
        1 => files(c, m, st, r, out),
        ONLINE_TAB => network(c, &m.settings.online, st, r, out),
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
    let hint = if busy {
        w::FILES_BUSY
    } else if s.prebuilt {
        w::REBUILD_OFF
    } else if s.beta_health.0 == Tone::Bad {
        w::REBUILD_MISSING
    } else if !can {
        w::REBUILD_OFF
    } else if confirm {
        w::REBUILD_TIME
    } else {
        w::REBUILD_HINT
    };
    c.text(Face::Bold, 18., x, top, 27., title, if confirm { WARN } else { WHITE });
    c.para(Face::Body, 15., 21., x, top + 32., wd, hint, DIM);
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

fn network(c: &mut Canvas, o: &OnlineSettingsView, st: &mut PageState, [x, y, wd, h]: [f32; 4], out: &mut Vec<Action>) {
    let bw = (wd - 8.) * 0.5;
    for (i, label) in [w::CONNECTION_STATUS, w::CONNECTIONS].iter().enumerate() {
        let r = [x + i as f32 * (bw + 8.), y, bw, 43.];
        let selected = st.connections == (i == 1);
        let bg = if selected {
            0x2053a7
        } else if c.hover(r) {
            0x253f7d
        } else {
            0x1b3061
        };
        c.solid(r, hex(bg, 1.), 5.);
        if selected {
            c.solid([r[0] + 2., y + 40., bw - 4., 3.], CYAN, 1.);
        }
        let tw = c.width(Face::Semi, 16., 0., label);
        c.text(Face::Semi, 16., r[0] + (bw - tw) * 0.5, y, 43., label, if selected { WHITE } else { DIM });
        if c.clicked(r) && !selected {
            st.connections = i == 1;
            st.reset_network = false;
            st.edit_server = false;
            st.online_scroll = 0.;
            st.focus = Focus::None;
        }
    }
    let pane = [x, y + 61., wd, h - 61.];
    if !st.connections {
        online_pane(c, o, st, pane, out);
        return;
    }
    if st.applying_server {
        st.applying_server = false;
        if !o.relay_bad && o.relay == st.relay_box.trim() {
            st.edit_server = false;
            st.focus = Focus::None;
        }
    }
    let mut scroll = st.online_scroll;
    let mut content_height = 0.;
    body(c, pane, &mut scroll, |c, top| {
        let mut y = top;
        if o.held {
            y += c.para(Face::Semi, 15., 21., x, y, wd, w::APPLIES_LATER, WARN) + 8.;
        }
        content_height = online_switches(c, o, st, x, wd, y, out) - top + 4.;
        content_height
    });
    if o.advanced && st.reveal_advanced {
        st.reveal_advanced = false;
        scroll = (content_height - pane[3]).max(0.);
    }
    st.online_scroll = scroll;
}

pub(super) fn status(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    x: f32,
    mut y: f32,
    wd: f32,
    out: &mut Vec<Action>,
) -> f32 {
    let tested = !o.testing && !o.test.is_empty();
    let (caption, routes) = if o.live {
        (w::IN_GAME_NOW, o.summary)
    } else if let Some(result) = o.tested_routes.filter(|_| tested) {
        (w::CHECK_RESULT, result)
    } else {
        (w::CONFIGURED, o.summary)
    };
    let (head, detail, color) = if o.testing {
        (w::TEST_WAIT, w::TEST_WAIT_HELP, CYAN)
    } else if tested && o.tested_routes.is_none() {
        (w::TEST_ERROR, o.test[0].text.as_str(), WARN)
    } else if routes.queue == Way::RelayVersion {
        (w::VERSION_TITLE, w::VERSION_HELP, WARN)
    } else if routes.custom == Way::Lan && !matches!(routes.queue, Way::SigningIn) {
        (w::LAN_ONLY, w::LAN_ONLY_HELP, CYAN)
    } else if routes.queue == Way::Off && routes.custom == Way::Local {
        (w::NO_SERVICES, w::NO_SERVICES_HELP, WARN)
    } else if !o.live && tested && routes.queue == Way::SignedOut {
        (w::CHECK_FAILED, w::CHECK_FAILED_HELP, WARN)
    } else if !o.live && tested && o.line.tone == Tone::Ok {
        (w::TEST_OK, w::play_success(routes.queue), tone(Tone::Ok, DIM))
    } else if !o.line.text.is_empty() {
        (o.line.text.as_str(), o.line_detail.as_str(), tone(o.line.tone, DIM))
    } else {
        (w::CHECK_PLAY, w::CONNECTION_HINT, CYAN)
    };
    let label = if tested { w::RETEST } else { w::TEST_CONNECTION };
    let bw = c.btn_width(label, false, Btn::Primary);
    let tw = wd - bw - 64.;
    let hh = c.lines(Face::Bold, 20., tw, head).len() as f32 * 26.;
    let h = (hh + c.lines(Face::Body, 15., tw, detail).len() as f32 * 21. + 43.).max(112.);
    c.solid([x, y, wd, h], hex(0x1b366f, 1.), 7.);
    c.solid([x, y + 15., 4., h - 30.], color, 2.);
    c.para(Face::Bold, 20., 26., x + 21., y + 18., tw, head, WHITE);
    c.para(Face::Body, 15., 21., x + 21., y + 24. + hh, tw, detail, DIM);
    if c.button(x + wd - bw - 19., y + (h - 42.) * 0.5, label, false, Btn::Primary, o.testing).0 {
        st.test_details = false;
        out.push(Action::TestConnection);
    }
    y += h + 21.;
    if o.held {
        y += c.para(Face::Semi, 15., 21., x, y, wd, w::APPLIES_LATER, WARN) + 10.;
    }
    c.text(Face::Bold, 17., x, y, 24., caption, WHITE);
    y += 33.;
    let bw = (wd - 12.) * 0.5;
    for (i, (name, way)) in
        [(w::SUMMARY_CUSTOM, routes.custom), (w::SUMMARY_QUEUE, routes.queue)].into_iter().enumerate()
    {
        let left = x + i as f32 * (bw + 12.);
        let warn = matches!(way, Way::Off | Way::SignedOut | Way::RelayVersion);
        c.solid([left, y, bw, 100.], hex(0x192c58, 1.), 6.);
        c.text(Face::Semi, 15., left + 17., y + 12., 21., name, CYAN);
        c.text(Face::Bold, 18., left + 17., y + 36., 25., w::play_scope(way, i == 1), if warn { WARN } else { WHITE });
        c.text(Face::Body, 14., left + 17., y + 65., 20., w::route_detail(way), DIM);
    }
    y += 116.;
    if tested {
        let expanded = st.test_details || o.test_trust;
        if !o.test_trust
            && c.button(x, y, if expanded { w::DETAILS_CLOSE } else { w::DETAILS_OPEN }, true, Btn::Plain, false).0
        {
            st.test_details = !st.test_details;
        }
        let cw = c.btn_width(w::COPY_TEST, true, Btn::Ghost);
        if c.button(x + wd - cw, y, w::COPY_TEST, true, Btn::Ghost, false).0 {
            st.feedback_at = Some(c.t);
            out.push(Action::CopyTest);
        }
        y += 32.;
        if expanded {
            y = diagnostics(c, o, x, wd, y, out);
        }
    }
    y + 8.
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
pub(super) fn server(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    x: f32,
    y: f32,
    wd: f32,
    out: &mut Vec<Action>,
) -> f32 {
    let default = !o.relay_default.is_empty() && o.relay == o.relay_default;
    let regions = !o.relay_na.is_empty() && !o.relay_default.is_empty();
    let na = regions && o.relay == o.relay_na;
    let (title, help) = if o.relay.is_empty() {
        (w::SERVER_MISSING, w::SERVER_ADD)
    } else if !o.relay_on {
        (w::SERVER_DISABLED, w::SERVER_ENABLE)
    } else if regions && (na || default) {
        (w::COMMUNITY, w::REGIONS_HELP)
    } else if default {
        (w::COMMUNITY, w::SERVER_INTRO)
    } else {
        (w::CUSTOM_SERVER, w::SERVER_PRIVATE)
    };
    let left = x + 19.;
    let right = x + wd - 19.;
    let h = if st.edit_server {
        181.
    } else if regions {
        173.
    } else {
        133.
    };
    c.solid([x, y, wd, h], hex(0x1b366f, 1.), 7.);
    c.solid([x, y + 15., 4., h - 30.], CYAN, 2.);
    c.text(Face::Bold, 19., left, y + 13., 26., if st.edit_server { w::CHANGE_SERVER } else { title }, WHITE);
    if !st.edit_server && regions && o.relay_on && (o.checking_regions || o.region_ms == [None, None]) {
        let tag = if o.checking_regions { w::CHECKING_PING } else { w::NO_PING };
        let tw = c.width(Face::Semi, 14., 0., tag);
        c.text(Face::Semi, 14., right - tw, y + 14., 24., tag, DIM);
    }
    if st.edit_server {
        c.text(Face::Body, 15., left, y + 43., 22., w::SERVER_ENTER, DIM);
        let rb = [left, y + 76., right - left, 38.];
        if field(
            c,
            rb,
            &st.relay_box,
            w::RELAY_PLACEHOLDER,
            st.focus == Focus::Relay,
            o.relay_bad,
            false,
            &mut st.editor,
            Focus::Relay,
        ) {
            st.focus = Focus::Relay;
        }
        let by = y + 132.;
        let (apply, bw) = c.button(
            left,
            by,
            if !o.relay_on && !o.relay.is_empty() { w::SAVE_SERVER } else { w::APPLY_SERVER },
            true,
            Btn::Plain,
            st.relay_box.trim().is_empty(),
        );
        if apply {
            st.applying_server = true;
            out.push(Action::RelayEnter(st.relay_box.clone()));
        }
        if c.button(left + bw + 9., by, w::CANCEL, true, Btn::Ghost, false).0 {
            st.edit_server = false;
            st.focus = Focus::None;
        }
        if !o.relay_default.is_empty() && (st.relay_box != o.relay_default || o.relay != o.relay_default) {
            let tw = c.btn_width(w::USE_DEFAULT, true, Btn::Ghost);
            if c.button(right - tw, by, w::USE_DEFAULT, true, Btn::Ghost, false).0 {
                st.relay_box.clone_from(&o.relay_default);
                out.push(Action::RelayEnter(o.relay_default.clone()));
                st.focus = Focus::None;
                st.edit_server = false;
            }
        }
    } else {
        c.para(Face::Body, 15., 21., left, y + 43., right - left, help, DIM);
        let bw = c.width(Face::Semi, 15., 0., w::CHANGE_SERVER) + 60.;
        let choice_width = (right - left - bw - 24.) * 0.5;
        let by = y + if regions { 87. } else { 75. };
        let height = 44.;
        let mut tx = left;
        if regions {
            for (i, (label, addr, selected)) in
                [(w::EU, &o.relay_default, default), (w::NA, &o.relay_na, na)].into_iter().enumerate()
            {
                let r = [tx, by, choice_width, height];
                let hover = c.hover(r);
                let fill = if selected {
                    0x135db7
                } else if hover {
                    0x234687
                } else {
                    0x102550
                };
                let edge = if selected {
                    hex(0x65d6ff, 1.)
                } else if hover {
                    CYAN
                } else {
                    hex(0x415c93, 1.)
                };
                c.framed(r, Fill::Solid(hex(fill, 1.)), if selected { 2. } else { 1. }, edge, 6.);
                let center = [tx + 22., by + height * 0.5];
                c.ring(center, 8., 1.8, if selected { WHITE } else { DIM }, None);
                if selected {
                    c.dot(center, 4., WHITE);
                }
                c.text(Face::Bold, 17., tx + 40., by, height, label, WHITE);
                let ping = w::region_ping(o.region_ms[i], o.checking_regions);
                let tw = c.width(Face::Semi, 14., 0., &ping);
                c.text(
                    Face::Semi,
                    14.,
                    tx + choice_width - 16. - tw,
                    by,
                    height,
                    &ping,
                    if selected { hex(0xe4f6ff, 1.) } else { DIM },
                );
                if (!selected || o.checking_regions) && c.clicked(r) {
                    out.push(Action::RelayEnter(addr.clone()));
                }
                tx += choice_width + 10.;
            }
            tx = left;
        }
        let region = if na {
            w::NORTH_AMERICA
        } else if default {
            &o.relay_region
        } else {
            ""
        };
        let row_y = y + if regions { 133. } else { 82. };
        let end = if regions { right } else { right - bw - 12. };
        if !region.is_empty() {
            let width = c.width(Face::Bold, 14., 0., region).min((end - tx) * 0.45);
            c.text_cut(Face::Bold, 14., tx, row_y, 30., region, WHITE, width + 1.);
            tx += width + 12.;
        }
        c.text_cut(Face::Body, 14., tx, row_y, 30., &o.relay, CYAN, end - tx);
        let change = [right - bw, by, bw, height];
        let hover = c.hover(change);
        c.framed(
            change,
            Fill::Solid(hex(if hover { 0x345998 } else { 0x24447f }, 1.)),
            1.,
            if hover { CYAN } else { hex(0x5577ae, 1.) },
            6.,
        );
        let (ix, iy) = (change[0] + 23., by + height * 0.5);
        c.path(
            &[
                [ix - 7., iy + 7.],
                [ix - 6., iy + 3.],
                [ix + 4., iy - 7.],
                [ix + 7., iy - 4.],
                [ix - 3., iy + 6.],
                [ix - 7., iy + 7.],
            ],
            1.65,
            WHITE,
        );
        c.seg([ix + 1., iy - 4.], [ix + 4., iy - 1.], 1.65, WHITE);
        c.text(Face::Semi, 15., change[0] + 40., by, height, w::CHANGE_SERVER, WHITE);
        if c.clicked(change) {
            st.edit_server = true;
            st.focus = Focus::Relay;
            st.relay_box.clone_from(&o.relay);
            st.editor = Default::default();
            st.editor.bind(Focus::Relay, &st.relay_box);
            st.editor.select_all(&st.relay_box);
        }
    }
    y + h
}

pub(super) fn restore(c: &mut Canvas, st: &mut PageState, x: f32, y: f32, wd: f32, out: &mut Vec<Action>) -> f32 {
    c.hline(x, y, wd, LINE);
    if st.reset_network {
        c.text(Face::Semi, 15., x, y + 14., 30., w::RESET_HELP, WHITE);
        let bw = c.btn_width(w::RESET_YES, true, Btn::Plain);
        let cw = c.btn_width(w::CANCEL, true, Btn::Ghost);
        if c.button(x + wd - bw - cw - 8., y + 14., w::CANCEL, true, Btn::Ghost, false).0 {
            st.reset_network = false;
        }
        if c.button(x + wd - bw, y + 14., w::RESET_YES, true, Btn::Plain, false).0 {
            st.reset_network = false;
            st.edit_server = false;
            st.focus = Focus::None;
            out.push(Action::RestoreOnline);
        }
    } else if c.button(x, y + 14., w::RESET_NETWORK, true, Btn::Plain, false).0 {
        st.reset_network = true;
    }
    y + 52.
}
