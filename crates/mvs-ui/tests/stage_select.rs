//! (the port's own) The stage select screen driven by the keys from a Waves card: the strip's focus, the weather kept
//! for every layout of a stage, the backdrop asked once the focus rests and the pick handed to the run. Needs the dev
//! store; without one each test says so and passes.

use std::sync::Arc;

use mvs_protocol::weather::Weather;
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::scene::SceneCmd;
use mvs_ui::menu::screens::stage_select::StageSelect;
use mvs_ui::menu::widgets::match_options::{CardSelected, GameModeCard};
use mvs_ui::menu::widgets::modals::show_modal_generic;
use mvs_ui::menu::{MenuInput, MenuScreen, MenuView, NoSound};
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
}

struct Menu {
    env: Env,
    screen: MenuScreen,
    n: u32,
    scene: Vec<SceneCmd>,
}

impl Menu {
    fn frames(&mut self, count: u32, input: &[MenuInput]) {
        for i in 0..count {
            self.n += 1;
            let now = 1.0 + f64::from(self.n) / 60.0;
            let input = if i == 0 { input } else { &[] };
            let mut out = ElementList::default();
            self.screen.frame(&mut self.env.run(), input, now, &mut out);
            self.scene.extend(self.screen.view.take_scene_cmds());
        }
    }

    fn key(&mut self, key: &'static str) {
        self.frames(2, &[MenuInput::Key { key, down: true, repeat: false, player: 0 }]);
        self.frames(10, &[MenuInput::Key { key, down: false, repeat: false, player: 0 }]);
    }

    /// The screen's state read: its focused card, the place's stage keys and the map on show.
    fn board<R>(&mut self, f: impl FnOnce(&mvs_ui::menu::screens::stage_select::places::Board) -> R) -> R {
        let m = self.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<StageSelect, _>(m, |s, _| s.board().map(f)))
            .flatten()
            .expect("the board")
    }
}

#[test]
fn a_waves_card_opens_the_stage_select_screen_and_its_keys_pick() {
    let Some(env) = env() else { return };
    let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
    let mut env = env;
    let screen = MenuScreen::new(view, &mut env.run());
    let mut m = Menu { env, screen, n: 0, scene: Vec::new() };
    let mo = m
        .screen
        .with_cx(&mut m.env.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""))
        .expect("match options are shown");
    m.frames(60, &[]);
    let card = m.screen.view.tree().find_in(mo, "WBP_GameModeCard_Waves100");
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let e = CardSelected {
            card,
            mode: 0,
            mode_override: "Waves100".into(),
            is_toggle: false,
            selected: true,
            enabled: true,
        };
        cx.visit::<GameModeCard, _>(card, |c, cx| cx.emit(c, |c| &c.on_selected_card, &e));
    });
    m.frames(30, &[]);
    assert!(m.screen.view.manager.get_modal("mapSelector").is_some(), "the Waves card opens the stage select screen");
    let first = m.board(|b| b.focus);
    assert!(first >= 1, "the focus on a stage");
    // the focus steps along the strip and round it
    m.key("D");
    assert_eq!(m.board(|b| b.focus), first + 1, "D steps right");
    m.key("A");
    m.key("A");
    assert_eq!(m.board(|b| b.focus), first - 1, "A steps left");
    // the screen opens on All; Tab steps the filter: the strip shows the cards of its kind
    assert_eq!(m.board(|b| (b.filter, b.shown_cards().len())), (0, m.board(|b| b.cards())), "All shows every map");
    m.key("Tab");
    let (kind, shown, focus) = m.board(|b| (b.filters[1].clone(), b.shown_cards(), b.focus));
    assert_eq!(m.board(|b| b.filter), 1, "Tab shows the next filter");
    assert!(shown.len() < m.board(|b| b.cards()), "a filter hides the other kinds");
    assert!(shown.contains(&focus), "the focus on a shown card");
    assert!(m.board(|b| shown[1..].iter().all(|&k| b.places[k - 1].kind == kind)), "its kind's cards only");
    // to a card of a stage of several layouts, along the shown cards: E the next weather, kept for every layout
    let at = m.board(|b| {
        shown.iter().copied().find(|&k| k > 0 && b.places[k - 1].stages().count() > 1).expect("a stage of layouts")
    });
    let steps = (shown.iter().position(|&k| k == at).unwrap() + shown.len()
        - shown.iter().position(|&k| k == focus).unwrap())
        % shown.len();
    for _ in 0..steps {
        m.key("D");
    }
    assert_eq!(m.board(|b| b.focus), at);
    m.key("E");
    let stages: Vec<String> = m.board(|b| b.place().unwrap().stages().map(str::to_string).collect());
    let kept: Vec<Weather> = stages.iter().map(|s| m.env.prefs.weather.of(s)).collect();
    assert!(kept.iter().all(|&w| w == kept[0] && w != Weather::Default), "E keeps one weather for each: {kept:?}");
    // the backdrop asked once the focus rests on it
    m.scene.clear();
    m.frames(30, &[]);
    let map = m.board(|b| b.place().unwrap().variant().map.name.clone());
    let asked =
        m.scene.iter().any(|c| matches!(c, SceneCmd::Backdrop(Some(b)) if b.map == map && b.weather == kept[0]));
    assert!(asked, "the focused layout asked behind the screen: {:?}", m.scene);
    // a pick on a place goes to the run
    m.key("SpaceBar");
    m.frames(30, &[]);
    assert!(m.screen.view.manager.get_modal("mapSelector").is_none(), "a pick closes the screen");
    assert_eq!(m.screen.view.session.waves.stage.as_deref(), Some(map.as_str()), "the run takes the pick");
    assert!(m.scene.iter().any(|c| matches!(c, SceneCmd::Backdrop(None))), "the backdrop let go at the close");
}
