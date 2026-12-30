//! (the port's own) The settings' Online page, one page in both looks: the state of online play with Test connection,
//! the match servers and Epic (each with its ping and its switch, and a box to add a server), then the local network
//! and direct connections. Nothing is folded away.
use super::super::{Focus, OnlineSettingsView, Ping};
use super::*;

/// A row of the servers' card.
const ROW: f32 = 60.;
const PAD: f32 = 18.;

/// The page in `r`, scrolled when it passes its foot.
pub(super) fn draw(c: &mut Canvas, o: &OnlineSettingsView, st: &mut PageState, r: [f32; 4], out: &mut Vec<Action>) {
    // (an address the app took: its box closes)
    if st.servers_added != o.added {
        st.servers_added = o.added;
        close_box(st);
    }
    let mut scroll = st.online_scroll;
    // (the old look's heading ends right over the page)
    let gap = if classic() { 0. } else { 14. };
    let mut box_foot = None;
    body(c, r, &mut scroll, |c, top| page(c, o, st, [r[0], top + gap, r[2]], &mut box_foot, out) - top);
    // (the box just opened, or given a line on what is wrong: all of it in view)
    let shown = (box_foot.is_some(), !add_note(o, st).is_empty());
    if let Some(foot) = box_foot
        && st.add_shown != shown
    {
        scroll += (foot + 10. - r[1] - r[3]).max(0.);
    }
    st.add_shown = shown;
    st.online_scroll = scroll;
}

/// What is wrong with the box's address: of the text last tried, gone once it is changed or the box closed.
fn add_note<'a>(o: &'a OnlineSettingsView, st: &PageState) -> &'a str {
    if !st.server_box.is_empty() && st.server_box == st.server_tried { &o.add_note.text } else { "" }
}

fn close_box(st: &mut PageState) {
    st.add_server = false;
    st.server_box.clear();
    if st.focus == Focus::Server {
        st.focus = Focus::None;
    }
}

fn page(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    [x, y, wd]: [f32; 3],
    box_foot: &mut Option<f32>,
    out: &mut Vec<Action>,
) -> f32 {
    let mut in_box = false;
    let mut y = status(c, o, st, [x, y, wd], out);
    y = servers(c, o, st, [x, y, wd], &mut in_box, box_foot, out);
    y = local(c, o, st, [x, y, wd], &mut in_box, out);
    y = restore(c, st, [x, y, wd], out);
    // (a click outside both boxes lets the keyboard go)
    if c.pointer.click && !in_box {
        st.focus = Focus::None;
    }
    y + 4.
}

/// The state card: online play in a line, what it means, Test connection; the test's lines under it.
fn status(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    [x, y, wd]: [f32; 3],
    out: &mut Vec<Action>,
) -> f32 {
    let tested = !o.testing && !o.test.is_empty();
    let (head, detail, color) = if o.testing {
        (w::TEST_WAIT, w::TEST_WAIT_HELP, CYAN)
    } else if !o.line.text.is_empty() {
        (o.line.text.as_str(), o.line_detail.as_str(), tone(o.line.tone, DIM))
    } else {
        (w::CHECK_PLAY, w::CONNECTION_HINT, CYAN)
    };
    let label = if tested { w::RETEST } else { w::TEST_CONNECTION };
    let bw = c.btn_width(label, false, Btn::Primary);
    let tw = wd - bw - 64.;
    let hh = c.lines(Face::Bold, 20., tw, head).len() as f32 * 26.;
    let dh = if detail.is_empty() { 0. } else { c.lines(Face::Body, 15., tw, detail).len() as f32 * 21. + 6. };
    let h = (hh + dh + 36.).max(84.);
    c.solid([x, y, wd, h], hex(0x1b366f, 1.), 7.);
    c.solid([x, y + 15., 4., h - 30.], color, 2.);
    let ty = y + (h - hh - dh) * 0.5;
    c.para(Face::Bold, 20., 26., x + 21., ty, tw, head, WHITE);
    if dh > 0. {
        c.para(Face::Body, 15., 21., x + 21., ty + hh + 6., tw, detail, DIM);
    }
    if c.button(x + wd - bw - 19., y + (h - 42.) * 0.5, label, false, Btn::Primary, o.testing).0 {
        st.test_details = false;
        out.push(Action::TestConnection);
    }
    let mut y = y + h + 12.;
    if tested {
        let label = if st.test_details { w::DETAILS_CLOSE } else { w::DETAILS_OPEN };
        if c.button(x, y, label, true, Btn::Plain, false).0 {
            st.test_details = !st.test_details;
        }
        let cw = c.btn_width(w::COPY_TEST, true, Btn::Ghost);
        if c.button(x + wd - cw, y, w::COPY_TEST, true, Btn::Ghost, false).0 {
            st.feedback_at = Some(c.t);
            out.push(Action::CopyTest);
        }
        y += 32.;
        if st.test_details {
            y = diagnostics(c, o, x, wd, y);
        }
        y += 12.;
    }
    if o.held {
        y += c.para(Face::Semi, 15., 21., x, y, wd, w::APPLIES_LATER, WARN) + 8.;
    }
    y + 10.
}

/// The match servers and Epic, what decides between them, and the box that adds a server.
fn servers(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    [x, mut y, wd]: [f32; 3],
    in_box: &mut bool,
    box_foot: &mut Option<f32>,
    out: &mut Vec<Action>,
) -> f32 {
    c.text(Face::Bold, 19., x, y, 26., w::MATCH_SERVERS, WHITE);
    y += 30.;
    y += c.para(Face::Body, 15., 21., x, y, wd, w::MATCH_SERVERS_HELP, DIM) + 12.;
    let rows = o.servers.len() + 1;
    c.solid([x, y, wd, rows as f32 * ROW], hex(0x192c58, 1.), 8.);
    // (the last way to play a match stays on)
    let one_left = o.servers.iter().filter(|s| s.on).count() + usize::from(o.eos) <= 1;
    for (i, s) in o.servers.iter().enumerate() {
        let ry = y + i as f32 * ROW;
        if i > 0 {
            c.hline(x + PAD, ry, wd - 2. * PAD, LINE);
        }
        let mut right = x + wd - PAD - TOGGLE[0];
        if toggle(c, [right, ry + (ROW - TOGGLE[1]) * 0.5], s.on, one_left && s.on) {
            out.push(Action::ToggleServer(s.address.clone()));
        }
        right -= 22.;
        let (words, col) = ping_words(s.ping);
        let pw = c.width(Face::Semi, 15., 0., &words);
        c.text(Face::Semi, 15., right - pw, ry, ROW, &words, if s.on { col } else { FAINT });
        right -= pw + 14.;
        if s.added {
            let bw = c.btn_width(w::REMOVE_SERVER, true, Btn::Ghost);
            if c.button(right - bw, ry + (ROW - 30.) * 0.5, w::REMOVE_SERVER, true, Btn::Ghost, one_left && s.on).0 {
                out.push(Action::RemoveServer(s.address.clone()));
            }
            right -= bw + 10.;
        }
        let title = if s.name.is_empty() { &s.address } else { &s.name };
        let sub = if s.added { w::ADDED_BY_YOU } else { &s.address };
        row_words(c, [x + PAD, ry, right - x - PAD], title, sub, s.on);
    }
    let ry = y + (rows - 1) as f32 * ROW;
    if rows > 1 {
        c.hline(x + PAD, ry, wd - 2. * PAD, LINE);
    }
    let right = x + wd - PAD - TOGGLE[0];
    if toggle(c, [right, ry + (ROW - TOGGLE[1]) * 0.5], o.eos, one_left && o.eos) {
        out.push(Action::ToggleEos);
    }
    row_words(c, [x + PAD, ry, right - 22. - x - PAD], w::EOS_LABEL, w::EPIC_ROW, o.eos);
    y += rows as f32 * ROW;
    if o.eos && o.epic_now.tone == Tone::Bad {
        let help = match (one_left && !o.servers.is_empty(), !o.test.is_empty()) {
            (true, false) => w::EPIC_TRY_SERVER,
            (true, true) => w::EPIC_ENABLE_SERVER,
            (false, false) => w::EPIC_TRY_TEST,
            (false, true) => w::EPIC_SEE_DETAILS,
        };
        let title = &o.epic_now.text;
        let tx = x + 44. + c.width(Face::Semi, 15., 0., title) + 10.;
        if classic() && tx + c.width(Face::Body, 15., 0., help) <= x + wd - 14. {
            y += 12.;
            notice_background(c, x, y, wd, 42., Tone::Bad);
            c.text(Face::Semi, 15., x + 44., y, 42., title, WHITE);
            c.text(Face::Body, 15., tx, y, 42., help, WHITE);
            y += 42.;
        } else {
            y += note(c, x, y, wd, &format!("{title} {help}"), Tone::Bad);
        }
    } else if o.eos {
        y = note_line(c, &o.epic_now, x, y, wd);
    }
    if one_left {
        y += 10. + c.para(Face::Body, 14., 20., x, y + 10., wd, w::ONE_LEFT, DIM);
    }
    y += 14.;
    if st.add_server {
        y = add_box(c, o, st, [x, y, wd], in_box, out);
        *box_foot = Some(y);
    } else if o.servers_full {
        y += c.para(Face::Body, 14., 20., x, y, wd, w::SERVERS_FULL, DIM);
    } else {
        if c.button(x, y, w::ADD_SERVER, true, Btn::Plain, false).0 {
            st.add_server = true;
            st.focus = Focus::Server;
            st.server_box.clear();
            st.editor = Default::default();
            *in_box = true;
        }
        y += 30.;
    }
    y += 12.;
    // (the first is online.json's own relay: the core falls back on it)
    let Some(last) = o.servers.first() else { return y + 12. };
    let last = if last.name.is_empty() { &last.address } else { &last.name };
    y + c.para(Face::Body, 14., 20., x, y, wd, &w::match_servers_foot(last), DIM) + 24.
}

/// A row's name over its small line, cut at `wd`.
fn row_words(c: &mut Canvas, [x, y, wd]: [f32; 3], title: &str, sub: &str, on: bool) {
    c.text_cut(Face::Bold, 16., x, y + 9., 22., title, if on { WHITE } else { DIM }, wd);
    c.text_cut(Face::Body, 14., x, y + 31., 19., sub, if on { DIM } else { FAINT }, wd);
}

fn ping_words(p: Ping) -> (String, Rgba) {
    match p {
        Ping::Checking => (w::CHECKING_PING.into(), DIM),
        Ping::Ms(ms) => (w::ping(ms), GOOD),
        Ping::NoAnswer => (w::PING_NO_ANSWER.into(), WARN),
        Ping::OtherVersion => (w::PING_OTHER_VERSION.into(), WARN),
    }
}

/// The box for a server's address, with Add and Cancel and why an address was not taken.
fn add_box(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    [x, y, wd]: [f32; 3],
    in_box: &mut bool,
    out: &mut Vec<Action>,
) -> f32 {
    let inner = wd - 2. * PAD;
    let help = c.lines(Face::Body, 15., inner, w::ADD_SERVER_HELP).len() as f32 * 21.;
    let note = add_note(o, st);
    let bad = if note.is_empty() { 0. } else { c.lines(Face::Semi, 14., inner, note).len() as f32 * 20. + 8. };
    let h = 14. + 26. + 4. + help + 12. + 38. + bad + 16.;
    let area = [x, y, wd, h];
    c.solid(area, hex(0x1b366f, 1.), 8.);
    let left = x + PAD;
    c.text(Face::Bold, 17., left, y + 14., 26., w::ADD_SERVER, WHITE);
    c.para(Face::Body, 15., 21., left, y + 44., inner, w::ADD_SERVER_HELP, DIM);
    let fy = y + 44. + help + 12.;
    let (aw, cw) = (c.btn_width(w::ADD_YES, true, Btn::Primary), c.btn_width(w::CANCEL, true, Btn::Ghost));
    let text = st.server_box.clone();
    let focused = st.focus == Focus::Server;
    let fb = [left, fy, inner - aw - cw - 18., 38.];
    if field(c, fb, &text, w::SERVER_PLACEHOLDER, focused, bad > 0., &mut st.editor, Focus::Server) {
        st.focus = Focus::Server;
    }
    let by = fy + 4.;
    let empty = text.trim().is_empty();
    if c.button(left + inner - aw - cw - 8., by, w::ADD_YES, true, Btn::Primary, empty).0 {
        st.server_tried.clone_from(&text);
        out.push(Action::AddServer(text));
    }
    if c.button(left + inner - cw, by, w::CANCEL, true, Btn::Ghost, false).0 {
        close_box(st);
    }
    if bad > 0. {
        c.para(Face::Semi, 14., 20., left, fy + 46., inner, note, WARN);
    }
    *in_box |= c.hover(area);
    y + h
}

/// The local network with its port, and direct connections.
fn local(
    c: &mut Canvas,
    o: &OnlineSettingsView,
    st: &mut PageState,
    [x, mut y, wd]: [f32; 3],
    in_box: &mut bool,
    out: &mut Vec<Action>,
) -> f32 {
    c.hline(x, y, wd, LINE);
    y += 17.;
    let (hit, ny) = switch(c, x, y, wd, w::LAN_LABEL, w::LAN_HELP, o.lan.is_some());
    if hit {
        out.push(Action::ToggleLan);
    }
    y = note_line(c, &o.lan_now, x, ny, wd);
    // (the port while LAN is on: a port typed with LAN off would turn it on)
    if o.lan.is_some() {
        y += 12.;
        if st.focus != Focus::Port {
            st.port_box.clone_from(&o.lan_port);
        }
        c.text(Face::Bold, 15., x, y + 9., 20., w::LAN_PORT, WHITE);
        let pb = [x + c.width(Face::Bold, 15., 0., w::LAN_PORT) + 16., y, 90., 38.];
        let text = st.port_box.clone();
        let focused = st.focus == Focus::Port;
        if field(c, pb, &text, "", focused, o.port_bad, &mut st.editor, Focus::Port) {
            st.focus = Focus::Port;
        }
        *in_box |= c.hover(pb);
        y += 38.;
    } else if st.focus == Focus::Port {
        st.focus = Focus::None;
    }
    y += 16.;
    c.hline(x, y, wd, LINE);
    y += 17.;
    let (hit, ny) = switch(c, x, y, wd, w::DIRECT_LABEL, w::DIRECT_DESC, o.direct);
    if hit {
        out.push(Action::ToggleDirect);
    }
    ny + 16.
}

fn restore(c: &mut Canvas, st: &mut PageState, [x, y, wd]: [f32; 3], out: &mut Vec<Action>) -> f32 {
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
            close_box(st);
            st.focus = Focus::None;
            out.push(Action::RestoreOnline);
        }
    } else if c.button(x, y + 14., w::RESET_NETWORK, true, Btn::Plain, false).0 {
        st.reset_network = true;
    }
    y + 52.
}
