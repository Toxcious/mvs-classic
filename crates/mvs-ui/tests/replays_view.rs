//! The Replays screen and the results screen's Keep Replay on the menu bundle: the list asked for and drawn (a
//! replay of another version greyed and tagged), the empty list's line, its disabled buttons taking no hover, the Keep
//! button's label and when it shows. Needs the dev store; without one each test says so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::custom_text;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::replays::{self, ReplayMode, ReplayResult, ReplayRow, ReplaysBrowser};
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

fn row(path: &str, playable: bool, kept: bool) -> ReplayRow {
    ReplayRow {
        path: path.to_owned(),
        date: "2026-11-27 10:00".to_owned(),
        map: None,
        fighters: vec!["shaggy".to_owned(), "batman".to_owned()],
        mode: Some(ReplayMode::Versus),
        team_style: 0,
        ticks: 3725,
        result: ReplayResult::Won,
        winners: vec![0],
        kept,
        playable,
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
    s.view.session.replays.set_rows(vec![row("a", true, false), row("b", false, false), row("c", true, true)]);
    for f in 0..4 {
        s.frame(&mut e.run(), &[], 1.1 + f64::from(f) / 60.0, &mut out);
    }
    let (rows, selected) =
        s.with_cx(&mut e.run(), |cx| cx.visit::<ReplaysBrowser, _>(w, |b, _| (b.rows(), b.selected()))).unwrap();
    let paths: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(paths, ["a", "b", "c"]);
    // (the first row, or the row under the test's cursor: the hover focuses it)
    assert!(selected.is_some(), "a row is selected");
    assert_eq!(showing(&s, w, custom_text::REPLAYS_EMPTY), 0);
    assert_eq!(showing(&s, w, &custom_text::replays_count(3, 1)), 1, "the header's count");
    let t = s.view.tree();
    let entries: Vec<WidgetId> =
        t.post_order(w).into_iter().filter(|&n| t.user_class(n) == Some("UI_MatchHistoryEntry")).collect();
    assert_eq!(entries.len(), 3);
    let tags = |text| entries.iter().map(|&n| showing(&s, n, text)).collect::<Vec<_>>();
    assert_eq!(tags(custom_text::REPLAY_OTHER_VERSION), [0, 1, 0]);
    assert_eq!(tags(custom_text::REPLAY_KEPT_TAG), [0, 0, 1]);
    let faded: Vec<bool> = entries.iter().map(|&n| t.widget(n).opacity < 1.0).collect();
    assert_eq!(faded.iter().filter(|&&f| f).count(), 1, "another version's row alone is greyed");
}

#[test]
fn keep_replay_follows_the_replay_and_the_results_input() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    // (no replay recorded: no button)
    let none = s.with_cx(&mut e.run(), |cx| replays::add_keep_button(cx, "ctx"));
    assert_eq!(none, None);
    s.view.session.replays.last = Some(false);
    s.view.manager.set_handle_input(false);
    let w = s.with_cx(&mut e.run(), |cx| replays::add_keep_button(cx, "ctx")).expect("the button");
    let mut out = ElementList::default();
    s.frame(&mut e.run(), &[], 1.0, &mut out);
    let t = s.view.tree();
    let b = t.find_in(w, "buttonKeepReplay");
    assert_eq!(t.widget(b).vis, Vis::Collapsed, "hidden until the results take input");
    s.view.manager.set_handle_input(true);
    s.frame(&mut e.run(), &[], 1.1, &mut out);
    assert_ne!(s.view.tree().widget(b).vis, Vis::Collapsed);
    assert_eq!(showing(&s, w, custom_text::REPLAY_KEEP_LAST), 1);
    s.view.session.replays.last = Some(true);
    s.frame(&mut e.run(), &[], 1.2, &mut out);
    assert_eq!(showing(&s, w, custom_text::REPLAY_KEPT), 1);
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
    // KEEP, DELETE and WATCH: disabled, and the mouse over each, then away, leaves them so
    let t0 = s.view.tree();
    let buttons = [t0.find_in(w, "buttonKeep"), t0.find_in(w, "buttonDelete"), t0.find_in(w, "Btn_StartMatch")];
    let parts: Vec<(WidgetId, WidgetId)> =
        buttons.iter().map(|&b| (t0.find_in(b, "UI_Interactor"), t0.find_in(b, "label"))).collect();
    let look = |s: &MenuScreen| -> Vec<_> { parts.iter().map(|&(_, l)| s.view.tree().widget(l).color).collect() };
    let before = look(&s);
    for &(i, _) in &parts {
        let st = s.view.manager.interactor(i).expect("the button's interactor");
        assert!(!st.is_enabled(), "an empty list's button is disabled");
    }
    for &(i, _) in &parts {
        let [x, y] = s.view.manager.interactor(i).unwrap().position;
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
