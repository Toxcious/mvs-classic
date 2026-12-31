//! Tree Fort Home. The scene and card art come from the player's store.
use super::super::{CrashButton, FINN, FORT, FORT_ART, JAKE, PlayProblem};
use super::*;

pub(super) fn page(c: &mut Canvas, m: &Model, st: &mut PageState, out: &mut Vec<Action>) {
    let [width, height] = c.size;
    let p = st.sweep.map_or(0., |s| s.progress(c.t));
    let shift = 150. * ease(p, 0., 0.9);
    let sw = height * 900. / 840.;
    let x = width - sw + shift;
    c.solid([0., 0., width, height], hex(0x121e45, 1.), 0.);
    let elapsed = st.from_setup.map_or(1., |start| (c.t - start) as f32);
    let arrival = ease(elapsed, 0.12, 0.61);
    let art_alpha = if st.from_setup.is_some() && c.p.has_picture(FORT) {
        let at = *st.reveal_at.get_or_insert(c.t);
        ease((c.t - at) as f32, 0.14, 0.65)
    } else {
        1.
    };
    let loaded = c.picture(FORT, [x, 0., sw, height], 0., 1., art_alpha, None);
    if !loaded {
        studio(c, false);
        if st.from_setup.is_none()
            && !c.picture(HOME_PICTURE, [x, 0., sw, height], 0., 1., 1., None)
            && m.home.state == HomeState::Problem
        {
            recovery(c, [width - sw * 0.46 + shift, height * 0.47]);
        }
    }
    let edge = (width - 640.) * (1. - arrival) + panel_edge(c.size, p) * arrival;
    let offset = (width - sw + 120. - 511.) * 0.5 - 45. * ease(p, 0., 0.29);
    // Finn's sword crosses the resting edge. Let the moving panel pass in front of it.
    if p < 0.19 {
        panel(c, edge);
    }
    if loaded {
        let people = c.p.mark();
        // Keep both portraits anchored to the planks as the window scales.
        let scale = height / 720.;
        let right = |x: f32| width + shift - (1200. - x) * scale;
        for (u, v, rx, ry) in [
            (730., 608., 202., 23.),
            (1026., 611., 147., 19.),
            (610., 618., 66., 13.),
            (845., 599., 62., 13.),
            (955., 603., 54., 13.),
            (1098., 616., 51., 12.),
        ] {
            let mid = [right(u), v * scale];
            let (rx, ry) = (rx * scale, ry * scale);
            let f = c.radial(&[(0., hex(0x371d12, 0.55)), (1., hex(0x44280c, 0.))], mid, [rx, ry]);
            c.rect([mid[0] - rx, mid[1] - ry, 2. * rx, 2. * ry], f, 0.);
        }
        for (slot, u, v, size) in [(FINN, 421., 55., 585.), (JAKE, 801., 205., 450.)] {
            c.picture(slot, [right(u), v * scale, size * scale, size * scale], 0., 1., 1., None);
        }
        if art_alpha < 1. {
            c.p.fade_since(people, art_alpha);
        }
    }
    if p > 0. {
        let start = c.p.mark();
        panel(c, edge);
        c.p.fade_since(start, ease(p, 0., 0.19));
    }
    for row in 0..13 {
        for col in 0..30 {
            let weight = 1. - row as f32 / 13. - col as f32 / 30.;
            if weight > 0. {
                c.dot([col as f32 * 9. + (row % 2) as f32 * 4.5, row as f32 * 9.], 2.3 * weight, hex(0x0d1d53, 0.42));
            }
        }
    }
    let was_blocked = c.blocked;
    if arrival < 1. {
        // Keep the logo and diagonal divider continuous as the setup list gives way to Home.
        let logo_y = 37.;

        let previous = c.p.mark();
        let from = brand(c, 3, false);
        if elapsed < 0.24 {
            let x = width - 48. - CARD_W;
            c.solid([x + 32., 82., 45., 4.], hex(0xffd335, 1.), 0.);
            c.blocked = true;
            build(c, m, st, [x + 34., 100., CARD_W - 68., height - 170.], &mut Vec::new());
            c.blocked = false;
        }
        c.p.fade_since(previous, 1. - ease(elapsed, 0., 0.24));
        sky::wordmark(c, 60. + (offset - 12.) * arrival, from + (logo_y - from) * arrival, 138. + 28. * arrival);
        c.blocked = was_blocked || elapsed < 0.44;
    }
    let controls = c.p.mark();
    if arrival >= 1. {
        sky::wordmark(c, 48. + offset, 37., 166.);
    }
    let left = 52. + offset;
    let top = height - 128.;
    let tools = width - 305.;
    // Let the sky show through the tools, with a soft falloff behind the white labels.
    let shade = c.radial(
        &[(0., hex(0x06183b, 0.6)), (0.62, hex(0x06183b, 0.35)), (1., hex(0x06183b, 0.))],
        [width - 122., 0.],
        [275., 83.],
    );
    c.rect([width - 398., 0., 398., 84.], shade, 0.);
    c.solid([width - 106., 15., 1., 18.], rgba(255, 255, 255, 0.32), 0.);
    for (i, text) in [w::MODS, w::SETTINGS].into_iter().enumerate() {
        let a = tools + 6. + i as f32 * 87.;
        let r = [a, 7., if i == 0 { 84. } else { 102. }, 34.];
        if c.hover(r) {
            c.solid(r, rgba(255, 255, 255, 0.16), 8.);
        }
        if i == 0 {
            mods_icon(c, [a + 16., 24.], WHITE);
        } else {
            gear(c, [a + 16., 24.], WHITE);
        }
        c.text(Face::Semi, 14., a + 33., 4., 40., text, WHITE);
        if c.clicked(r) {
            st.menu = false;
            if i == 0 {
                st.mods = true;
                st.mods_scroll = 0.;
                st.copied_at = None;
                out.push(Action::ModsOpened);
            } else {
                preferences::reset(st);
                st.settings = true;
                st.tab = 0;
                out.push(Action::SettingsOpened);
            }
        }
    }
    let aqua = hex(0x89eaff, 1.);
    let gold = hex(0xffcf33, 1.);
    let r = [left, top, 315., 73.];
    let more = [left + 257., top, 58., 73.];
    let h = &m.home;
    let busy =
        matches!(h.state, HomeState::Updating | HomeState::Rebuild) || (h.testing && h.state != HomeState::Running);
    let hover = c.hover(r) && (!busy || c.hover(more));
    let lift = if hover && c.pointer.down {
        4.
    } else if hover {
        -3.
    } else {
        0.
    };
    let y = top + lift;
    let (kind, title, detail) = &h.status;
    let status = if title.is_empty() { w::READY_TO_PLAY } else { title };
    let work = match h.state {
        HomeState::Updating => Some((h.percent.clamp(0., 100.), h.progress_label.as_str())),
        HomeState::Rebuild => {
            let task = if m.build.recovering { w::RECOVERING } else { m.build.now.as_str() };
            Some((m.build.frac.clamp(0., 1.) * 100., task))
        }
        _ => None,
    };
    let running = h.state == HomeState::Running;
    let info =
        if running || h.state == HomeState::Problem || (h.state == HomeState::Update && h.update_problem.is_some()) {
            ""
        } else {
            detail
        };
    let sy = top
        - if work.is_some() {
            72.
        } else if !info.is_empty() {
            65.
        } else {
            30.
        };
    let offer = matches!(h.state, HomeState::Update | HomeState::Updating)
        && h.update_problem.is_none()
        && h.play_problem.is_none()
        && !matches!(m.mods.applied, super::super::mods::Applied::Failed(_))
        && m.app_problem.is_none();
    if !st.menu && !offer {
        c.dot([left + 5., sy], 4.5, tone(*kind, hex(0x69ffd3, 1.)));
        c.text_cut(Face::Semi, 15., left + 21., sy - 13., 26., status, WHITE, 220.);
        // (the game's time beside "Playing", one line)
        if running && !detail.is_empty() {
            let tx = left + 21. + c.width(Face::Semi, 15., 0., status) + 10.;
            c.text_cut(Face::Medium, 14., tx, sy - 13., 26., detail, DIM, 100.);
        }
        if let Some((pct, task)) = work {
            c.text(Face::Bold, 14., left + 266., sy - 13., 26., &format!("{}%", pct.floor()), aqua);
            progress(c, [left, sy + 19., 315., 7.], Some((pct / 100.) as f32), false);
            c.text_cut(Face::Medium, 13., left, sy + 31., 21., task, DIM, 320.);
        } else {
            if h.state != HomeState::Update
                && let Some(note) = m.notes.iter().find(|n| n.age == super::super::notes::NoteAge::Current)
            {
                c.text_cut(Face::Medium, 14., left + 244., sy - 13., 26., &format!("v{}", note.version), CYAN, 79.);
            }
            if !info.is_empty() {
                for (i, line) in c.lines(Face::Body, 13., 329., info).iter().take(2).enumerate() {
                    c.text_cut(Face::Body, 13., left, sy + 14. + i as f32 * 17., 17., line, DIM, 329.);
                }
            }
        }
    }
    let label = match h.state {
        HomeState::Rebuild => w::PLAY_BUILDING,
        HomeState::Updating => w::UPDATING,
        HomeState::Running => w::RUNNING,
        _ if h.testing => w::PLAY_TESTING,
        HomeState::Update if h.update_problem.is_some() && !h.check_failed => w::UPDATE_RETRY,
        HomeState::Update if !cfg!(windows) => w::UPDATE_LINK,
        HomeState::Update => w::UPDATE,
        HomeState::Ready => w::PLAY,
        HomeState::Problem => w::LOCATE_FILES,
    };
    c.xf = Some(([1., -0.18, 0., 1.], [left, y + 36.]));
    if busy {
        c.solid([left, y, 315., 73.], hex(0x354f94, 1.), 0.);
        c.solid([left + 257., y + 11., 2., 51.], hex(0x90adff, 0.5), 0.);
    } else {
        c.solid([left, y + 6., 315., 73.], hex(0xdf7418, 1.), 0.);
        let f = c.down(&[(0., hex(if hover { 0xffee8e } else { 0xffde55 }, 1.)), (1., hex(0xffbd18, 1.))], r);
        c.rect([left, y, 315., 73.], f, 0.);
        c.solid([left, y, 315., 3.], hex(0xffef9a, 1.), 0.);
        c.solid([left + 257., y + 11., 2., 51.], hex(0x853d04, 0.34), 0.);
    }
    c.xf = None;
    let ink = hex(0x0c204b, 1.);
    if label == w::PLAY {
        c.text(Face::Display, 46., left + 95., y - 2., 73., w::PLAY, ink);
        for j in 0..21 {
            let dx = j as f32;
            c.seg([left + 67. + dx, y + 24. + dx * 0.56], [left + 63. + dx, y + 48. - dx * 0.56], 1.6, ink);
        }
    } else {
        let px = 36.;
        let tw = c.width(Face::Display, px, 0., label);
        let x = left + (257. - tw) * 0.5;
        c.text(Face::Display, px, x, y, 73., label, if busy { WHITE } else { ink });
    }
    let dy = if st.menu { 4. } else { -4. };
    let arrow = &[[left + 279., y + 37. + dy], [left + 287., y + 37. - dy], [left + 295., y + 37. + dy]];
    c.path(arrow, 3., if busy { WHITE } else { ink });
    if !busy && !st.menu && !c.hover(more) && c.clicked(r) {
        out.push(Action::Play);
    }
    if !st.menu && offer {
        play_options::update(c, m, st, left, top, out);
    } else if !st.menu && !issues(c, m, st, left, sy, out) {
        let cy = if work.is_some() || !info.is_empty() { height * 0.385 } else { height * 0.42 };
        let card = [left, cy, 333., 132.];
        c.text_with(
            Face::Bold,
            14.,
            1.7,
            left,
            cy - 37.,
            23.,
            if m.notes.is_empty() { w::FORT_INFO } else { w::FORT_NEWS },
            Fill::Solid(WHITE),
            None,
            1.,
        );
        let over = c.hover(card);
        let y = cy - if over { 3. } else { 0. };
        c.xf = Some(([1., -0.09, 0., 1.], [left, cy + 66.]));
        let f = c.linear(
            &[(0., hex(0x263581, 1.)), (0.65, hex(0x1e69c8, 1.)), (1., hex(0x4ecdff, 1.))],
            [left, y],
            [left + 334., y],
        );
        c.rect([left, y, 333., 132.], f, 0.);
        if !m.notes.is_empty() {
            st.featured = st.featured.min(m.notes.len() - 1);
            let note = &m.notes[st.featured];
            let picture = patch_notes::banner(c, note, [left, y, 333., 132.], st.note_pictures_at);
            c.xf = None;
            if !picture {
                c.picture(FORT_ART, [left + 180., y - 24., 155., 155.], 0., 1., 1., None);
            }
            c.text(
                Face::Bold,
                13.,
                left + 17.,
                y + 12.,
                24.,
                &format!("{}  {}", w::PATCH_NOTES.to_uppercase(), note.version),
                aqua,
            );
            let title = if note.title.is_empty() { &note.version } else { &note.title }.to_uppercase();
            for (i, line) in patch_notes::title_lines(c, 26., 182., &title).iter().take(2).enumerate() {
                c.text_cut(Face::Display, 26., left + 15., y + 36. + 26. * i as f32, 28., line, WHITE, 185.);
            }
            c.text(Face::Medium, 14., left + 16., y + 99., 23., w::FORT_READ, WHITE);
            c.path(&[[left + 151., y + 106.], [left + 156., y + 111.], [left + 151., y + 116.]], 2., WHITE);
            if c.clicked(card) {
                st.note = Some(st.featured);
                st.note_scroll = 0.;
            }
            if m.notes.len() > 1 {
                for i in 0..m.notes.len().min(10) {
                    c.solid(
                        [left + i as f32 * 21., cy + 153., 16., 4.],
                        if i == st.featured { gold } else { hex(0x7488bb, 1.) },
                        0.,
                    );
                }
                for i in 0..2 {
                    let a = left + 278. + i as f32 * 40.;
                    let dir = if i == 0 { -1. } else { 1. };
                    let r = [a - 19., cy + 135., 38., 38.];
                    c.path(
                        &[[a - dir * 3., cy + 148.], [a + dir * 3., cy + 155.], [a - dir * 3., cy + 162.]],
                        2.5,
                        if c.hover(r) { gold } else { WHITE },
                    );
                    if c.clicked(r) {
                        st.featured =
                            (st.featured + m.notes.len() + if i == 0 { m.notes.len() - 1 } else { 1 }) % m.notes.len();
                    }
                }
            }
        } else {
            c.xf = None;
            c.picture(FORT_ART, [left + 180., y - 24., 155., 155.], 0., 1., 1., None);
            c.text(Face::Display, 27., left + 17., y + 13., 32., &w::TAB_ABOUT.to_uppercase(), WHITE);
            c.para(Face::Body, 15., 21., left + 17., y + 51., 184., w::TAGLINE, WHITE);
            if c.clicked(card) {
                st.settings = true;
                st.tab = 3;
                out.push(Action::SettingsOpened);
            }
        }
    }
    play_options::menu(c, m, st, left, top, out);
    if p > 0. {
        c.p.fade_since(controls, 1. - ease(p, 0., 0.28));
    }
    if arrival < 1. {
        c.p.fade_since(controls, ease(elapsed, 0.24, 0.60));
        c.blocked = was_blocked;
    }
}

fn panel(c: &mut Canvas, edge: f32) {
    let height = c.size[1];
    c.xf = Some(([1., -0.18, 0., 1.], [0., 0.]));
    // Only the trim may brighten as the panel passes over Finn's sword.
    // A full-width underlay would flash through the fill during the fade.
    c.solid([edge - 1., 0., 9., height], hex(0x637bff, 1.), 0.);
    let r = [-20., 0., edge + 20., height];
    let fill = c.down(&[(0., hex(0x304598, 1.)), (0.55, hex(0x1a2962, 1.)), (1., hex(0x101b3d, 1.))], r);
    c.rect(r, fill, 0.);
    c.xf = None;
}

fn ease(p: f32, start: f32, end: f32) -> f32 {
    let t = ((p - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn panel_edge([w, h]: [f32; 2], p: f32) -> f32 {
    let start = w - h * 900. / 840. + 120.;
    start + (w + 0.18 * h - start + 1.) * ease(p, 0., 0.91)
}

fn rail_x(size: [f32; 2], p: f32) -> f32 {
    337. + (panel_edge(size, 0.) - 337.) * (1. - ease(p, 0.18, 0.79))
}

pub(super) fn content_x(c: &Canvas, st: &PageState) -> f32 {
    rail_x(c.size, st.sweep.map_or(1., |s| s.progress(c.t))) + 34.
}

fn interior(c: &mut Canvas, p: f32) {
    let [width, height] = c.size;
    let rail = rail_x(c.size, p);
    studio(c, false);
    c.xf = Some(([1., -0.13, 0., 1.], [0., 0.]));
    c.solid([rail, 0., 7., height], hex(0x637bff, 1.), 0.);
    let r = [rail + 6., 0., width, height];
    let f = c.down(&[(0., hex(0x172b64, 1.)), (1., hex(0x0b1638, 1.))], r);
    c.rect(r, f, 0.);
    c.xf = None;
}

const BACK_TIME: f32 = 0.36;
#[derive(Clone, Copy, Debug, PartialEq)]
enum Destination {
    Settings,
    Mods,
    Notes(usize),
}

fn destination(st: &PageState) -> Option<Destination> {
    if st.mods {
        Some(Destination::Mods)
    } else if st.settings {
        Some(Destination::Settings)
    } else {
        st.note.map(Destination::Notes)
    }
}

#[derive(Clone, Copy, Debug)]
pub(in crate::launcher) struct Sweep {
    page: Destination,
    start: f64,
    returning: bool,
    section: usize,
    changed: Option<f64>,
}

impl Sweep {
    /// A lighter entrance inside the fixed rail when changing tabs or opening a mod.
    pub(super) fn section_offset(&mut self, now: f64, section: usize) -> f32 {
        if self.section != section {
            self.section = section;
            self.changed = Some(now);
        }
        self.changed.map_or(0., |t| 12. * (1. - ((now - t) / 0.17).clamp(0., 1.) as f32).powi(3))
    }

    fn progress(self, t: f64) -> f32 {
        let elapsed = (t - self.start) as f32;
        if self.returning { (1. - elapsed / BACK_TIME).clamp(0., 1.) } else { (elapsed / 0.46).clamp(0., 1.) }
    }

    pub(super) fn portrait_offset(self, t: f64) -> f32 {
        let p = self.progress(t);
        66. * (1. - ease(p, 0.28, 1.)).powi(2)
    }
}

/// Keep Home live under the slanted edge. The window controls stay above both pages.
pub(super) fn navigate(c: &mut Canvas, m: &Model, st: &mut PageState, stars: &[Star], out: &mut Vec<Action>) {
    if destination(st).is_none()
        && let Some(s) = &mut st.sweep
        && !s.returning
    {
        // Escape can reverse an unfinished entrance.
        s.start = c.t - f64::from(BACK_TIME) * f64::from(1. - s.progress(c.t));
        s.returning = true;
    }
    if st.sweep.is_some_and(|s| s.returning && s.progress(c.t) <= 0.) {
        st.sweep = None;
    }
    let Some(s) = st.sweep else {
        c.blocked = st.note.is_some();
        home(c, m, st, stars, out);
        title_bar(c, out);
        if let Some(page) = destination(st) {
            st.sweep =
                Some(Sweep { page, start: c.t, returning: false, section: st.note.unwrap_or_default(), changed: None });
        }
        return;
    };
    let p = s.progress(c.t);
    let pointer = c.pointer;
    if p < 1. || s.returning {
        c.blocked = true;
        c.pointer = Pointer::default();
        home(c, m, st, stars, out);
    }
    c.blocked = false;
    let mark = c.p.mark();
    interior(c, p);
    if p < 1. {
        c.p.fade_since(mark, ease(p, 0.21, 0.48));
    }
    let content = c.p.mark();
    let page = destination(st).unwrap_or(s.page);
    match page {
        Destination::Mods => mods_page::window(c, m, st, out),
        Destination::Settings => settings(c, m, st, out),
        Destination::Notes(index) => patch_notes::reader(c, m, st, index),
    }
    // Keep the last visible release on screen during the return to Home.
    let last = destination(st).unwrap_or(page);
    if let Some(s) = &mut st.sweep {
        s.page = last;
    }
    if p < 1. {
        c.p.fade_since(content, ease(p, 0.255, 0.71));
        c.p.reveal_since(mark, panel_edge(c.size, p) * c.s);
    }
    c.pointer = pointer;
    title_bar(c, out);
}
/// Use the news area for recovery so the player can still reach Play and the menu.
fn issues(c: &mut Canvas, m: &Model, st: &mut PageState, x: f32, sy: f32, out: &mut Vec<Action>) -> bool {
    use super::super::mods::Applied;
    let repair = m.home.state == HomeState::Problem;
    let failed = if let Applied::Failed(why) = &m.mods.applied { Some(why) } else { None };
    let play = m.home.play_problem.as_ref();
    let update = m.home.update_problem.as_deref();
    let crash = m.home.crash.as_ref();
    let other = repair || failed.is_some() || play.is_some() || update.is_some() || m.app_problem.is_some();
    if !other && crash.is_none() {
        st.issue_scroll = 0.;
        return false;
    }
    let retry = matches!(play, Some(PlayProblem::Rebuild(_))) && m.home.can_rebuild;
    let y = if retry { 234. } else { 223. };
    let wd = 317.;
    // (a crash with another problem in the panel comes after it, under its own title in the pane: the other
    // problem's title and buttons stay together)
    let crash_titled = crash.is_some() && !other;
    let title = if repair {
        w::CHECK_BETA
    } else if failed.is_some() {
        w::CHECK_MODS
    } else if crash_titled {
        w::CRASH_TITLE
    } else if let Some(problem) = play {
        match problem {
            PlayProblem::Play(_) => w::CANT_PLAY,
            PlayProblem::Rebuild(_) => w::REBUILD_STOPPED,
        }
    } else if update.is_some() {
        if m.home.check_failed { w::CHECK_FAILED_TITLE } else { w::UPDATE_FAILED_TITLE }
    } else {
        w::CHECK_FOLDER
    };
    let closes = crash_titled || ((play.is_some() || update.is_some()) && !repair && failed.is_none());
    // (the crash's long title made smaller to stay on one line beside the close)
    let title = title.to_uppercase();
    let room = if crash_titled { wd - 46. } else { f32::INFINITY };
    let px = (28. * room / c.width(Face::Display, 28., 0., &title)).clamp(20., 28.);
    c.text(Face::Display, px, x, y + (28. - px) * 0.6, 36., &title, WHITE);
    if closes && close_button(c, x + wd - 38., y - 3.) {
        if let Some(n) = crash.filter(|_| crash_titled) {
            out.extend(n.action(CrashButton::Close));
        } else if play.is_some() {
            out.push(Action::DismissPlayProblem);
        } else {
            out.push(Action::DismissUpdateProblem);
        }
    }
    // When the main button offers an update, keep Play without updating beside its failure. An update to unzip by hand
    // has its download there, in view however long the reason: the arrow's menu still plays without updating.
    let action = if repair {
        None
    } else if failed.is_some() {
        Some((w::PLAY_WITHOUT_MODS, Action::PlayWithoutMods, false))
    } else if play.is_none() && update.is_some() && m.home.update_by_hand && !m.home.check_failed {
        Some((w::GET_UPDATE_PAGE, Action::OpenUpdatePage, false))
    } else if m.home.state == HomeState::Update && (play.is_some() || (update.is_some() && !m.home.check_failed)) {
        Some((w::PLAY_NOW, Action::PlayNow, m.home.testing))
    } else if update.is_some() && m.home.check_failed && m.home.check_updates == Some(true) {
        Some((w::UPDATE_CHECK_RETRY, Action::CheckUpdates, false))
    } else {
        None
    };
    let end = sy - if action.is_some() { 62. } else { 26. };
    let body_top = y + if retry { 48. } else { 39. };
    let pane = [x, body_top, wd, end - body_top];
    let mut retry_clicked = false;
    body(c, pane, &mut st.issue_scroll, |c, top| {
        let mut py = top;
        if repair {
            py += notice(c, x, py, wd, &m.home.problem, Tone::Bad) + 8.;
        }
        if let Some(why) = failed {
            py += notice(c, x, py, wd, &w::mods_failed(why), Tone::Bad) + 8.;
        }
        if let Some(problem) = play {
            py += notice(c, x, py, wd, problem.message(), Tone::Bad) + 8.;
            if retry {
                py += 4.;
                let (hit, bw) = c.button(x, py, w::RETRY_REBUILD, false, Btn::Primary, false);
                retry_clicked = hit;
                if m.build.diagnostics {
                    import_diagnostics(c, &m.build, x + bw + 10., py + 4., out);
                }
                py += 49.;
            } else if m.build.diagnostics {
                import_diagnostics(c, &m.build, x, py, out);
                py += 38.;
            }
        }
        if let Some(msg) = update {
            py += notice(c, x, py, wd, msg, Tone::Warn) + 8.;
        }
        if let Some(msg) = &m.app_problem {
            py += notice(c, x, py, wd, msg, Tone::Warn) + 8.;
        }
        if let Some(n) = crash {
            if !crash_titled {
                py += 10.;
                c.text(Face::Display, 21., x, py + 8., 27., &w::CRASH_TITLE.to_uppercase(), WHITE);
                if close_button(c, x + wd - 38., py) {
                    out.extend(n.action(CrashButton::Close));
                }
                py += 46.;
            }
            py += notice(c, x, py, wd, &n.text, Tone::Bad) + 8.;
            let copied = st.copied_at.is_some_and(|t| c.t - t < 2.);
            let label = if copied { w::COPIED } else { w::COPY_REPORT };
            let (copy, bw) = c.button(x, py, label, true, Btn::Plain, false);
            if copy && let Some(a) = n.action(CrashButton::Copy) {
                st.copied_at = Some(c.t);
                out.push(a);
            }
            if c.button(x + bw + 10., py, w::OPEN_CRASH_FOLDER, true, Btn::Plain, false).0 {
                out.extend(n.action(CrashButton::Folder));
            }
            py += 30. + 8.;
        }
        py - top
    });
    if retry_clicked {
        // Recheck the folders and let the player confirm before replacing any files.
        preferences::reset(st);
        st.settings = true;
        st.tab = 1;
        st.confirm_rebuild = true;
        st.rebuild_space = None;
        out.push(Action::SettingsOpened);
    }
    if let Some((label, action, disabled)) = action
        && c.button(x, end + 6., label, false, Btn::Plain, disabled).0
    {
        out.push(action);
    }
    true
}
/// Repair can be the first screen seen without a readable store.
fn recovery(c: &mut Canvas, [x, y]: [f32; 2]) {
    let glow = c.radial(&[(0., hex(0x166bd2, 0.84)), (1., hex(0x2454ae, 0.))], [x, y - 24.], [308., 275.]);
    c.rect([x - 308., y - 299., 616., 550.], glow, 0.);
    let gold = hex(0xffbf22, 1.);
    let blue = hex(0x0b2052, 1.);
    c.solid([x - 109., y - 115., 90., 40.], gold, 10.);
    c.solid([x - 109., y - 98., 209., 135.], gold, 10.);
    c.solid([x - 98., y - 88., 187., 54.], hex(0xfff7dc, 1.), 6.);
    c.xf = Some(([1., -0.18, 0., 1.], [x, y + 34.]));
    c.solid([x - 109., y - 70., 210., 112.], hex(0xd47e13, 1.), 9.);
    let r = [x - 109., y - 74., 210., 109.];
    let face = c.down(&[(0., hex(0xffe762, 1.)), (1., gold)], r);
    c.rect(r, face, 9.);
    c.xf = None;
    sky::wordmark(c, x - 71., y - 56., 74.);
    c.seg([x + 118., y + 37.], [x + 154., y + 77.], 19., blue);
    c.seg([x + 118., y + 37.], [x + 154., y + 77.], 10., CYAN);
    c.dot([x + 91., y + 8.], 49., blue);
    c.ring([x + 91., y + 8.], 40., 7., WHITE, None);
    c.dot([x + 91., y + 8.], 36., hex(0x2066c8, 1.));
    c.seg([x + 91., y - 9.], [x + 91., y + 9.], 7., WHITE);
    c.dot([x + 91., y + 19.], 3.7, WHITE);
    let title = w::FIND_BETA.to_uppercase();
    let tw = c.width(Face::Display, 38., 0., &title);
    c.text(Face::Display, 38., x - tw * 0.5, y + 99., 45., &title, WHITE);
    for (i, line) in c.lines(Face::Body, 16., 395., w::FIND_HINT).iter().enumerate() {
        let tw = c.width(Face::Body, 16., 0., line);
        c.text(Face::Body, 16., x - tw * 0.5, y + 155. + i as f32 * 23., 23., line, DIM);
    }
}
