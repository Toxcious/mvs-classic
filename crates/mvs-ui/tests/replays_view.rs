//! The Replays screen on the menu bundle: unavailable files, inline mod requirements,
//! clicks picking a row and WATCH alone playing it, with the mouse and the keys, a big match's portraits and
//! players, the empty list's line, its disabled buttons taking no hover, SHOW IN FOLDER's ask, no BACK, the cancel
//! leaving and the screen again at once back from a watched replay. Needs the dev store; without one each test says so
//! and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::custom_text;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::replays::{self, ReplayCmd, ReplayMode, ReplayProblem, ReplayResult, ReplayRow, ReplaysBrowser};
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::slate::{Vis, WidgetId};
use mvs_ui::text::{Fonts, GameText};

struct Env {
    bundle: Arc<Bundle>,
    text: Arc<GameText>,
    fonts: Fonts,
    prefs: Settings,
    bindings: Bindings,
    sink: NoSound,
    pointer: Pointer,
}

fn env() -> Option<Env> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = match Bundle::load(&store, "menu") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("no menu bundle ({e}): skipped");
            return None;
        }
    };
    let fonts = Fonts::new(&store, &bundle).unwrap();
    let text = GameText::load(&store).unwrap_or_default();
    Some(Env {
        bundle: Arc::new(bundle),
        text: Arc::new(text),
        fonts,
        prefs: Settings::default(),
        bindings: Bindings::default(),
        sink: NoSound,
        pointer: Pointer::default(),
    })
}

impl Env {
    fn run(&mut self) -> MenuRun<'_> {
        MenuRun {
            fonts: &mut self.fonts,
            prefs: &mut self.prefs,
            bindings: &mut self.bindings,
            sink: &mut self.sink,
            pointer: &mut self.pointer,
            lab: None,
            pause: None,
            tutorial: None,
        }
    }

    fn screen(&mut self) -> MenuScreen {
        let view = MenuView::new(self.bundle.clone(), self.text.clone(), [1600, 900]);
        MenuScreen::new(view, &mut self.run())
    }
}

fn row(path: &str, playable: bool) -> ReplayRow {
    ReplayRow {
        path: path.to_owned(),
        date: "2026-11-27 10:00".to_owned(),
        map: None,
        fighters: vec!["shaggy".to_owned(), "batman".to_owned()],
        fighter_names: Vec::new(),
        mode: Some(ReplayMode::Versus),
        team_style: 0,
        ticks: 3725,
        result: ReplayResult::Won,
        winners: vec![0],
        teams: Vec::new(),
        playable,
        map_gone: false,
        mod_problem: None,
        version: "0.1.12".to_owned(),
    }
}

/// The widgets under `w` that show `text`, not collapsed.
fn showing(s: &MenuScreen, w: WidgetId, text: &str) -> usize {
    let t = s.view.tree();
    t.post_order(w).into_iter().filter(|&n| t.widget(n).text == text && t.widget(n).vis != Vis::Collapsed).count()
}

#[test]
fn the_list_is_asked_for_and_drawn() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    assert!(s.view.session.replays.wanted, "the screen asks for the list");
    let mut out = ElementList::default();
    s.frame(&mut e.run(), &[], 1.0, &mut out);
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY), 0, "no list read yet: no line");
    s.view.session.replays.set_rows(Vec::new());
    s.frame(&mut e.run(), &[], 1.05, &mut out);
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY), 1, "an empty folder: the empty line");
    // (b's file does not read; c was made on another version: it plays, untagged)
    let b = ReplayRow {
        mode: None,
        fighters: vec![],
        result: ReplayResult::Unknown,
        version: String::new(),
        ticks: 0,
        ..row("b", false)
    };
    let c = ReplayRow { version: "0.0.1".to_owned(), ..row("c", true) };
    let d = ReplayRow { map: Some("map_custom_rising".to_owned()), map_gone: true, ..row("d", false) };
    s.view.session.replays.set_rows(vec![row("a", true), b, c, d]);
    for f in 0..4 {
        s.frame(&mut e.run(), &[], 1.1 + f64::from(f) / 60.0, &mut out);
    }
    let (rows, selected) =
        s.with_cx(&mut e.run(), |cx| cx.visit::<ReplaysBrowser, _>(w, |b, _| (b.rows(), b.selected()))).unwrap();
    let paths: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(paths, ["a", "b", "c", "d"]);
    // (the first row, or the row under the test's cursor: the hover focuses it)
    assert!(selected.is_some(), "a row is selected");
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY), 0);
    assert_eq!(showing(&s, w, &custom_text::replays_count(4)), 1, "the header's count");
    let t = s.view.tree();
    let entries: Vec<WidgetId> =
        t.post_order(w).into_iter().filter(|&n| t.user_class(n) == Some("UI_MatchHistoryEntry")).collect();
    assert_eq!(entries.len(), 4);
    let tags = |text| entries.iter().map(|&n| showing(&s, n, text)).collect::<Vec<_>>();
    assert_eq!(tags(custom_text::replays::UNREADABLE), [0, 1, 0, 0]);
    assert_eq!(tags(custom_text::replays::FILE_ERROR), [0, 1, 0, 0]);
    assert_eq!(showing(&s, entries[1], &replays::length_text(0)), 0, "an unreadable file has no length");
    assert_eq!(tags(custom_text::REPLAY_MAP_GONE), [0, 0, 0, 1]);
    assert_eq!(tags("Rising"), [0, 0, 0, 1], "a gone map by its key");
    let versions = ["0.1.12", "0.0.1"].map(|v| showing(&s, w, &custom_text::replay_version(v)));
    assert_eq!(versions.iter().sum::<usize>(), 1, "the panel's version line, the picked replay's");
}

/// The pointer over a row picks none: a click picks it, more clicks on it play nothing, and WATCH plays it (the menus
/// leave for the replay).
#[test]
fn clicks_pick_a_row_and_watch_alone_plays_it() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    s.view.session.replays.set_rows(vec![row("a", true), row("b", true), row("c", true)]);
    let mut t = 1.0;
    for _ in 0..10 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let selected = |e: &mut Env, s: &mut MenuScreen| {
        s.with_cx(&mut e.run(), |cx| cx.visit::<ReplaysBrowser, _>(w, |b, _| b.selected())).flatten()
    };
    assert_eq!(selected(&mut e, &mut s), Some(0), "the first row is picked when the list comes");
    let tr = s.view.tree();
    let entries: Vec<WidgetId> =
        tr.post_order(w).into_iter().filter(|&n| tr.user_class(n) == Some("UI_MatchHistoryEntry")).collect();
    let third = tr.find_in(entries[2], "UI_Interactor");
    let [x, y] = centre(&s, third);
    step(&mut e, &mut s, &[MenuInput::MouseMove { x: x - 3.0, y }], &mut t);
    for _ in 0..5 {
        step(&mut e, &mut s, &[MenuInput::MouseMove { x, y }], &mut t);
    }
    assert!(s.view.manager.interactor(third).unwrap().is_focused, "the pointer's row has the focus");
    assert_eq!(selected(&mut e, &mut s), Some(0), "and the pick stays");
    let click = |e: &mut Env, s: &mut MenuScreen, t: &mut f64| {
        for _ in 0..3 {
            step(e, s, &[MenuInput::MouseButton { button: 0, down: true }], t);
        }
        for _ in 0..10 {
            step(e, s, &[MenuInput::MouseButton { button: 0, down: false }], t);
        }
    };
    click(&mut e, &mut s, &mut t);
    assert_eq!(selected(&mut e, &mut s), Some(2), "a click picks the row");
    assert!(!s.view.session.replays.reopen, "and plays nothing");
    click(&mut e, &mut s, &mut t);
    assert_eq!(selected(&mut e, &mut s), Some(2), "a second click keeps the pick");
    assert!(!s.view.session.replays.reopen, "and plays nothing");
    let watch = s.view.tree().find_in(w, "Btn_StartMatch");
    let [x, y] = centre(&s, watch);
    for dx in [3.0, 0.0, 0.0, 0.0] {
        step(&mut e, &mut s, &[MenuInput::MouseMove { x: x - dx, y }], &mut t);
    }
    click(&mut e, &mut s, &mut t);
    assert!(s.view.session.replays.reopen, "WATCH plays the picked row");
}

/// The keys' confirm on a row goes on to WATCH, which plays it at the next confirm; a row that cannot play keeps the
/// focus.
#[test]
fn a_confirm_on_a_row_goes_to_watch() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    let press = |e: &mut Env, s: &mut MenuScreen, key: &'static str, t: &mut f64| {
        for down in [true, false] {
            step(e, s, &[MenuInput::Key { key, down, repeat: false, player: 0, keyboard: 0 }], t);
            for _ in 0..20 {
                step(e, s, &[], t);
            }
        }
    };
    let mut t = 1.0;
    s.view.session.replays.set_rows(vec![row("a", true), row("b", false)]);
    // (the rows' places, which the keys move by, are read now and then)
    for _ in 0..120 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let selected = |e: &mut Env, s: &mut MenuScreen| {
        s.with_cx(&mut e.run(), |cx| cx.visit::<ReplaysBrowser, _>(w, |b, _| b.selected())).flatten()
    };
    let watch = s.view.tree().find_in(s.view.tree().find_in(w, "Btn_StartMatch"), "UI_Interactor");
    let on_watch = |s: &MenuScreen| s.view.manager.interactor(watch).unwrap().is_focused;
    press(&mut e, &mut s, "Down", &mut t);
    assert_eq!(selected(&mut e, &mut s), Some(1), "the key picks the row it goes to");
    press(&mut e, &mut s, "Enter", &mut t);
    assert!(!on_watch(&s), "a row that cannot play keeps the focus");
    press(&mut e, &mut s, "Up", &mut t);
    press(&mut e, &mut s, "Enter", &mut t);
    assert!(on_watch(&s), "the confirm goes to WATCH");
    assert!(!s.view.session.replays.reopen, "and plays nothing");
    press(&mut e, &mut s, "Enter", &mut t);
    assert!(s.view.session.replays.reopen, "WATCH plays the picked row");
}

/// The centre of `w` as last painted, in window pixels.
fn centre(s: &MenuScreen, w: WidgetId) -> [f64; 2] {
    let p = s.view.tree().painted(w).expect("painted");
    let (x, y) = (p.size[0] / 2.0, p.size[1] / 2.0);
    let m = p.transform;
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// One window frame at `t` as app.rs runs it.
fn step(e: &mut Env, s: &mut MenuScreen, input: &[MenuInput], t: &mut f64) {
    *t += 1.0 / 60.0;
    e.pointer.begin_frame();
    e.pointer.window_moves(input);
    s.frame(&mut e.run(), input, *t, &mut ElementList::default());
}

#[test]
fn missing_mods_are_explained_in_the_list_and_keep_watch_disabled() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).unwrap();
    let problem = custom_text::replay_stage_disabled("landing");
    s.view.session.replays.set_rows(vec![ReplayRow {
        map: Some("map_stage_landing".into()),
        fighters: vec!["mod.local.river".into(), "shaggy".into()],
        fighter_names: vec![("mod.local.river".into(), "River".into())],
        mod_problem: Some(ReplayProblem::Stage(problem.clone())),
        ..row("landing", false)
    }]);
    let mut t = 1.0;
    for _ in 0..15 {
        step(&mut e, &mut s, &[], &mut t);
    }
    assert!(showing(&s, w, "River") > 0, "the archived fighter keeps its name");
    assert!(showing(&s, w, &problem) > 0);
    let watch = s.view.tree().find_in(w, "Btn_StartMatch");
    let button = s.view.tree().find_in(watch, "UI_Interactor");
    assert!(!s.view.manager.interactor(button).unwrap().is_enabled());
    let [x, y] = centre(&s, watch);
    for dx in [3.0, 0.0, 0.0] {
        step(&mut e, &mut s, &[MenuInput::MouseMove { x: x - dx, y }], &mut t);
    }
    for down in [true, false] {
        step(&mut e, &mut s, &[MenuInput::MouseButton { button: 0, down }], &mut t);
    }
    for _ in 0..32 {
        step(&mut e, &mut s, &[], &mut t);
    }
    assert!(!s.view.session.replays.reopen);
    assert!(s.view.manager.dialog_stack.is_empty());

    // A long requirement in an eight-player match must stay above the two file actions.
    let id = "meteor_shower";
    let revision = "a".repeat(64);
    s.view.session.replays.set_rows(vec![ReplayRow {
        fighters: vec!["shaggy".into(); 8],
        mod_problem: Some(ReplayProblem::Rule { id: id.into(), revision: revision.clone(), disabled: false }),
        ..row("storm", false)
    }]);
    for _ in 0..15 {
        step(&mut e, &mut s, &[], &mut t);
    }
    assert_eq!(showing(&s, w, &custom_text::replays::revision(id, &revision)), 1);
    assert_eq!(showing(&s, w, &problem), 0);
    let tr = s.view.tree();
    let text = tr.painted(tr.find_in(w, "VersionValue")).expect("required version");
    let actions = tr.painted(tr.find_in(w, "buttonShowInFolder")).expect("file actions");
    assert!(text.transform[5] + text.transform[3] * text.size[1] <= actions.transform[5]);
    assert!(!s.view.manager.interactor(button).unwrap().is_enabled());
}

#[test]
fn delete_explains_what_happens_before_removing_the_replay() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).unwrap();
    s.view.session.replays.set_rows(vec![row("a", true)]);
    let mut t = 1.0;
    for _ in 0..15 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let [x, y] = centre(&s, s.view.tree().find_in(w, "buttonDelete"));
    for dx in [3.0, 0.0, 0.0, 0.0] {
        step(&mut e, &mut s, &[MenuInput::MouseMove { x: x - dx, y }], &mut t);
    }
    for down in [true, false] {
        step(&mut e, &mut s, &[MenuInput::MouseButton { button: 0, down }], &mut t);
    }
    for _ in 0..32 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let dialog = s.view.manager.dialog_stack.last().expect("delete asks for confirmation");
    assert!(showing(&s, dialog.0, custom_text::REPLAY_DELETE_BODY) > 0);
    if cfg!(windows) {
        assert!(custom_text::REPLAY_DELETE_BODY.contains("Recycle Bin"));
    } else {
        assert!(custom_text::REPLAY_DELETE_BODY.contains("permanent"));
    }
    assert!(s.view.session.replays.cmds.is_empty());
}

#[test]
fn a_big_match_shows_its_eight_fighters_on_two_lines() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    let keys = ["shaggy", "batman", "superman", "wonderwoman", "harley", "bugs", "taz", "velma"];
    let known: Vec<String> =
        keys.iter().map(|k| (*k).to_owned()).filter(|k| s.view.fighters().contains_key(k)).collect();
    if known.len() < 5 {
        eprintln!("fewer than five of the test's fighters in the bundle: skipped");
        return;
    }
    let mut big = row("big", true);
    big.fighters = known.clone();
    big.winners = vec![0, 1];
    s.view.session.replays.set_rows(vec![big]);
    let mut t = 1.0;
    for _ in 0..6 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let tr = s.view.tree();
    let entry = tr.post_order(w).into_iter().find(|&n| tr.user_class(n) == Some("UI_MatchHistoryEntry")).unwrap();
    let lines: Vec<WidgetId> =
        tr.post_order(entry).into_iter().filter(|&n| tr.widget(n).name == "PortraitLine").collect();
    assert_eq!(lines.len(), 2, "past four: two lines of portraits");
    let per: Vec<usize> = lines.iter().map(|&l| tr.widget(l).children.len()).collect();
    let n = known.len();
    assert_eq!(per, [n.div_ceil(2), n / 2], "the first half, then the rest");
    let players = tr.find_in(w, "PanelPlayers");
    let panel_lines = &tr.widget(players).children;
    assert_eq!(panel_lines.len(), 2, "the panel's players on two lines");
    let marks =
        |under: WidgetId| tr.post_order(under).into_iter().filter(|&n| tr.widget(n).name == "WinnerGlow").count();
    assert_eq!(marks(players), 2, "the panel's winners glow");
    assert_eq!(marks(entry), 2, "the row's winners glow");
}

/// A 4v4 and a 2v2 by team: the team that won first, a thin line between the teams; the 4v4 a team to a line.
#[test]
fn fighters_sit_by_team_the_winners_first() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    let keys = ["shaggy", "batman", "superman", "wonderwoman", "harley", "bugs", "taz", "velma"];
    if !keys.iter().all(|k| s.view.fighters().contains_key(*k)) {
        eprintln!("not all the test's fighters in the bundle: skipped");
        return;
    }
    let mut big = row("big", true);
    big.fighters = keys.iter().map(|k| (*k).to_owned()).collect();
    big.team_style = 1;
    big.teams = vec![0, 1, 0, 1, 0, 1, 0, 1];
    big.winners = vec![1, 3, 5, 7];
    let mut small = row("small", true);
    small.fighters = keys[..4].iter().map(|k| (*k).to_owned()).collect();
    small.team_style = 1;
    small.teams = vec![0, 1, 0, 1];
    small.winners = vec![0, 2];
    s.view.session.replays.set_rows(vec![big, small]);
    let mut t = 1.0;
    for _ in 0..6 {
        step(&mut e, &mut s, &[], &mut t);
    }
    let tr = s.view.tree();
    let named = |under: WidgetId, name: &str| -> Vec<WidgetId> {
        tr.post_order(under).into_iter().filter(|&n| tr.widget(n).name == name).collect()
    };
    let entries: Vec<WidgetId> =
        tr.post_order(w).into_iter().filter(|&n| tr.user_class(n) == Some("UI_MatchHistoryEntry")).collect();
    assert_eq!(entries.len(), 2);
    // the 4v4: the winning team's line first, all four marked; the other line none
    let lines = named(entries[0], "PortraitLine");
    assert_eq!(lines.len(), 2);
    let marks: Vec<usize> = lines.iter().map(|&l| named(l, "WinnerGlow").len()).collect();
    assert_eq!(marks, [4, 0]);
    let losers: Vec<usize> = lines.iter().map(|&l| named(l, "LoserGlow").len()).collect();
    assert_eq!(losers, [0, 4], "the losing team glows its own colour");
    // the 2v2: one line, the winners first; no line between teams anywhere
    assert!(named(entries[1], "PortraitLine").is_empty());
    assert!(named(w, "TeamDivider").is_empty());
    // the panel (the 4v4 picked): a team to a line
    let players = tr.find_in(w, "PanelPlayers");
    let kids: Vec<&str> = tr.widget(players).children.iter().map(|&c| tr.widget(c).name.as_str()).collect();
    assert_eq!(kids, ["PlayersLine", "PlayersLine"]);
    let first = tr.widget(players).children[0];
    assert_eq!(named(first, "WinnerGlow").len(), 4, "the winners' line first");
}

#[test]
fn show_in_folder_asks_the_program_and_the_cancel_leaves() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    s.view.session.replays.set_rows(Vec::new());
    let mut t = 1.0;
    for _ in 0..10 {
        step(&mut e, &mut s, &[], &mut t);
    }
    // (the page's BACK is left out: hidden and off)
    let tr = s.view.tree();
    let back = tr.find_in(w, "CancelCustomGameButton");
    assert_eq!(tr.widget(back).vis, Vis::Collapsed);
    let bi = tr.find_in(back, "UI_Interactor");
    assert!(!s.view.manager.interactor(bi).unwrap().is_enabled());
    // SHOW IN FOLDER works with no replay: the folder alone
    let folder = tr.find_in(w, "buttonShowInFolder");
    let fi = tr.find_in(folder, "UI_Interactor");
    assert!(s.view.manager.interactor(fi).unwrap().is_enabled(), "SHOW IN FOLDER is on with an empty list");
    let click = |e: &mut Env, s: &mut MenuScreen, t: &mut f64| {
        let [x, y] = centre(s, folder);
        step(e, s, &[MenuInput::MouseMove { x: x - 3.0, y }], t);
        for _ in 0..3 {
            step(e, s, &[MenuInput::MouseMove { x, y }], t);
        }
        for _ in 0..3 {
            step(e, s, &[MenuInput::MouseButton { button: 0, down: true }], t);
        }
        for _ in 0..10 {
            step(e, s, &[MenuInput::MouseButton { button: 0, down: false }], t);
        }
    };
    click(&mut e, &mut s, &mut t);
    assert_eq!(s.view.session.replays.cmds, [ReplayCmd::OpenFolder { select: None }]);
    // Even an unavailable replay can be shown selected.
    s.view.session.replays.cmds.clear();
    s.view.session.replays.set_rows(vec![row("a", false)]);
    for _ in 0..10 {
        step(&mut e, &mut s, &[], &mut t);
    }
    click(&mut e, &mut s, &mut t);
    assert_eq!(s.view.session.replays.cmds, [ReplayCmd::OpenFolder { select: Some("a".into()) }]);
    // the cancel (Escape) leaves the screen
    step(
        &mut e,
        &mut s,
        &[MenuInput::Key { key: "Escape", down: true, repeat: false, player: 0, keyboard: 0 }],
        &mut t,
    );
    step(
        &mut e,
        &mut s,
        &[MenuInput::Key { key: "Escape", down: false, repeat: false, player: 0, keyboard: 0 }],
        &mut t,
    );
    for _ in 0..60 {
        step(&mut e, &mut s, &[], &mut t);
    }
    assert!(s.view.manager.get_modal(replays::MODAL_ID).is_none(), "Escape left the Replays screen");
}

#[test]
fn an_empty_list_says_so_and_its_buttons_take_no_hover() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.with_cx(&mut e.run(), replays::open);
    let w = s.view.manager.get_modal(replays::MODAL_ID).expect("the Replays screen is shown");
    s.view.session.replays.set_rows(Vec::new());
    let mut t = 1.0;
    let mut step = |e: &mut Env, s: &mut MenuScreen, input: &[MenuInput]| {
        t += 1.0 / 60.0;
        e.pointer.begin_frame();
        e.pointer.window_moves(input);
        s.frame(&mut e.run(), input, t, &mut ElementList::default());
    };
    for _ in 0..10 {
        step(&mut e, &mut s, &[]);
    }
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY), 1, "the empty list's line");
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY_HINT), 1, "and its hint");
    let t0 = s.view.tree();
    let title = t0.painted(t0.find_in(w, "ErrorInfoText")).expect("the empty list title");
    let hint = t0.find_in(w, "ReplaysEmptyHint");
    let text = t0.painted(hint).expect("the recording rules");
    let bottom = title.transform[5] + title.transform[3] * title.size[1];
    assert!(text.transform[5] >= bottom, "the recording rules start below the title");
    assert!(text.size[0] + 0.5 >= t0.desired_size(hint)[0], "the recording rules fit the list");
    // DELETE and WATCH: disabled, and the mouse over each, then away, leaves them so
    let buttons = [t0.find_in(w, "buttonDelete"), t0.find_in(w, "Btn_StartMatch")];
    let parts: Vec<(WidgetId, WidgetId)> =
        buttons.iter().map(|&b| (t0.find_in(b, "UI_Interactor"), t0.find_in(b, "label"))).collect();
    let look = |s: &MenuScreen| -> Vec<_> { parts.iter().map(|&(_, l)| s.view.tree().widget(l).color).collect() };
    let before = look(&s);
    for &(i, _) in &parts {
        let st = s.view.manager.interactor(i).expect("the button's interactor");
        assert!(!st.is_enabled(), "an empty list's button is disabled");
    }
    for &(i, _) in &parts {
        let [x, y] = centre(&s, i);
        step(&mut e, &mut s, &[MenuInput::MouseMove { x: x - 3.0, y }]);
        for _ in 0..6 {
            step(&mut e, &mut s, &[MenuInput::MouseMove { x, y }]);
        }
        let st = s.view.manager.interactor(i).unwrap();
        assert!(!st.is_focused, "a disabled button takes no focus under the mouse");
        assert_eq!(st.last_hover_time, 0.0, "and no hover");
        assert_eq!(look(&s), before, "and keeps its disabled look under the mouse");
        for _ in 0..6 {
            step(&mut e, &mut s, &[MenuInput::MouseMove { x: 40.0, y: 40.0 }]);
        }
        assert_eq!(look(&s), before, "and once the mouse left it");
    }
}

/// Back from a replay watched from the screen, the main menu shows the Replays screen again from its first frame, not
/// once its fade in is over, and it stays up past the home's readiness.
#[test]
fn back_from_a_watched_replay_the_screen_is_up_at_once() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.session.replays.reopen = true;
    mvs_ui::menu::screens::main_menu::show(&mut s, &mut e.run());
    let mut out = ElementList::default();
    s.frame(&mut e.run(), &[], 1.0, &mut out);
    assert!(s.view.manager.get_modal(replays::MODAL_ID).is_some(), "the Replays screen on the first frame");
    assert!(!s.view.session.replays.reopen, "asked once");
    let mut t = 1.0;
    while t < 4.0 {
        t += 1.0 / 30.0;
        s.frame(&mut e.run(), &[], t, &mut out);
    }
    assert!(s.view.manager.get_modal(replays::MODAL_ID).is_some(), "still up once the home is ready");
}
