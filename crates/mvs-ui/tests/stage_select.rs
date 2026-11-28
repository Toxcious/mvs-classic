//! (the port's own) The stage select screen driven by the keys from a Waves card: the strip's focus, the weather kept
//! for every layout of a stage, the backdrop asked and the pick handed to the run; the right stick's pan, the layers
//! under the screen covered, and a rotation's toggles, Select All, Save and Cancel. Needs the dev store; without one
//! each test says so and passes.

use std::sync::Arc;

use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::scene::SceneCmd;
use mvs_ui::menu::screens::stage_select::{self, StageSelect, StageSpec};
use mvs_ui::menu::widgets::match_options::{CardSelected, GameModeCard};
use mvs_ui::menu::widgets::modals::show_modal_generic;
use mvs_ui::menu::{MenuInput, MenuScreen, MenuView, NoSound};
use mvs_ui::slate::WidgetId;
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

    fn up(&self) -> bool {
        self.screen.view.manager.get_modal("mapSelector").is_some()
    }

    /// The centre of `w` as last painted.
    fn centre(&self, w: WidgetId) -> (f64, f64) {
        let p = self.screen.view.tree().painted(w).expect("painted");
        let (x, y) = (p.size[0] / 2.0, p.size[1] / 2.0);
        let m = p.transform;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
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

fn menu(env: Env) -> Menu {
    let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
    let mut env = env;
    let screen = MenuScreen::new(view, &mut env.run());
    Menu { env, screen, n: 0, scene: Vec::new() }
}

/// Match Options up and its Waves card's stage select opened over it: Match Options' root.
fn waves(m: &mut Menu) -> WidgetId {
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
    assert!(m.up(), "the Waves card opens the stage select screen");
    mo
}

#[test]
fn a_waves_card_opens_the_stage_select_screen_and_its_keys_pick() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    waves(&mut m);
    let first = m.board(|b| b.focus);
    assert!(first >= 1, "the focus on a stage");
    // the focus steps along the strip and round it
    m.key("D");
    assert_eq!(m.board(|b| b.focus), first + 1, "D steps right");
    m.key("A");
    m.key("A");
    assert_eq!(m.board(|b| b.focus), first - 1, "A steps left");
    // to a place of several layouts: Tab shows the next, E the next time and J the next weather, kept for every
    // layout
    let (at, n) = m.board(|b| {
        let k = (0..b.places.len()).find(|&i| b.places[i].variants.len() > 1).expect("a place of several layouts");
        (k + 1, b.cards())
    });
    for _ in 0..(at + n - m.board(|b| b.focus)) % n {
        m.key("D");
    }
    assert_eq!(m.board(|b| b.focus), at);
    m.key("Tab");
    assert_eq!(m.board(|b| b.place().unwrap().current), 1, "Tab shows the second layout");
    m.scene.clear();
    m.key("E");
    m.key("J");
    let stages: Vec<String> = m.board(|b| b.place().unwrap().stages().map(str::to_string).collect());
    let kept: Vec<Weather> = stages.iter().map(|s| m.env.prefs.weather.of(s)).collect();
    // (from Default: E to Day; J past Default, shown as Clear on a beta stage, to the next sky the stage takes; a
    // stage where nothing falls, as the training room, stays on Clear, kept as Default)
    let takes = |s: SkyPick| mvs_ui::menu::weather::takes_sky(&stages[0], s);
    let sky = [SkyPick::Rain, SkyPick::Thunder, SkyPick::Snow].into_iter().find(|&s| takes(s));
    let want = Weather::new(TimePick::Day, sky.unwrap_or_default());
    assert!(kept.iter().all(|&w| w == want), "E and J keep one pick for each: {kept:?}");
    // H back to Clear: kept as Default, the same look on a beta stage
    m.key("H");
    let back: Vec<Weather> = stages.iter().map(|s| m.env.prefs.weather.of(s)).collect();
    assert!(back.iter().all(|&w| w == Weather::new(TimePick::Day, SkyPick::Default)), "H back to Clear: {back:?}");
    m.key("J");
    let kept: Vec<Weather> = stages.iter().map(|s| m.env.prefs.weather.of(s)).collect();
    // the backdrop asked at once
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

#[test]
fn the_right_stick_pans_the_strip_and_keeps_the_focus() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    waves(&mut m);
    let first = m.board(|b| b.focus);
    let card = |m: &mut Menu, k: usize| {
        let mm = m.screen.view.manager.get_modal("mapSelector").unwrap();
        let w = m
            .screen
            .with_cx(&mut m.env.run(), |cx| cx.visit::<StageSelect, _>(mm, |s, _| s.interactors()))
            .flatten()
            .unwrap()
            .cards[k];
        m.centre(w).0
    };
    let x0 = card(&mut m, 1);
    for key in ["Gamepad_RightX", "Gamepad_RightY"] {
        for _ in 0..40 {
            let v = if key == "Gamepad_RightX" { 1.0 } else { -1.0 };
            m.frames(1, &[MenuInput::Analog { key, value: v, player: 0 }]);
        }
        assert_eq!(m.board(|b| b.focus), first, "{key} keeps the focus");
    }
    m.frames(40, &[]);
    assert!(card(&mut m, 1) < x0 - 50.0, "the strip moved on: {x0} to {}", card(&mut m, 1));
    // the D-pad moves the focus and brings the strip back to it
    m.key("Gamepad_DPad_Right");
    assert_eq!(m.board(|b| b.focus), first + 1, "the D-pad moves the focus");
}

#[test]
fn the_layers_under_the_screen_take_no_pointer() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    let mo = m
        .screen
        .with_cx(&mut m.env.run(), |cx| show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", ""))
        .expect("match options are shown");
    m.frames(60, &[]);
    // a painted interactor of Match Options that hovers under the pointer
    fn interactors(t: &mvs_ui::slate::Tree, w: WidgetId, out: &mut Vec<WidgetId>) {
        if t.widget(w).kind == "UI_Interactor" && t.painted(w).is_some() {
            out.push(w);
        }
        for &c in &t.widget(w).children {
            interactors(t, c, out);
        }
    }
    let mut list = Vec::new();
    interactors(m.screen.view.tree(), mo, &mut list);
    let hovered = |m: &Menu, i: WidgetId| m.screen.view.manager.interactor(i).is_some_and(|s| s.hovered);
    let mut found = None;
    for i in list {
        let (x, y) = m.centre(i);
        m.frames(3, &[MenuInput::MouseMove { x, y }]);
        if hovered(&m, i) {
            found = Some((i, x, y));
            break;
        }
    }
    let (i, x, y) = found.expect("a button of Match Options hovers");
    m.frames(5, &[MenuInput::MouseMove { x: 5.0, y: 5.0 }]);
    assert!(!hovered(&m, i));
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let maps = cx.view.offline_maps().to_vec();
        stage_select::open(cx, StageSpec { maps, ..StageSpec::default() })
    });
    m.frames(30, &[]);
    assert!(m.up());
    m.frames(5, &[MenuInput::MouseMove { x, y }]);
    assert!(!hovered(&m, i), "a covered button does not hover");
    m.frames(3, &[MenuInput::MouseButton { button: 0, down: true }]);
    m.frames(5, &[MenuInput::MouseButton { button: 0, down: false }]);
    assert!(m.up(), "nor take the click");
}

#[test]
fn a_rotation_toggles_selects_all_saves_and_cancels() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    let open = |m: &mut Menu| {
        m.screen.with_cx(&mut m.env.run(), |cx| {
            let maps = cx.view.offline_maps().to_vec();
            stage_select::open(cx, StageSpec { maps, multi: true, ..StageSpec::default() })
        });
        m.frames(30, &[]);
        assert!(m.up());
    };
    open(&mut m);
    // one card per custom map, one Lab card
    let (coral, frost, rising, labs) = m.board(|b| {
        let own =
            |n: &str| b.places.iter().any(|p| p.name == n && p.variants.len() == 1 && p.variant().map.data.custom);
        let labs = b
            .places
            .iter()
            .filter(|p| p.stages().any(|s| s.starts_with("trainingroom") || s.starts_with("classic3platform")))
            .count();
        (own("Coral Cove"), own("Frostfall Village"), own("Rising Arena"), labs)
    });
    assert!(coral && frost && rising, "each custom map a card of its own");
    assert_eq!(labs, 1, "one Lab card");
    // Space toggles the focused card
    assert!(m.board(|b| b.picks().is_empty()));
    m.key("SpaceBar");
    assert_eq!(m.board(|b| b.picks().len()), 1, "Space ticks");
    m.key("SpaceBar");
    assert!(m.board(|b| b.picks().is_empty()), "and unticks");
    // Select All, then Clear All
    m.key("F");
    assert!(m.board(|b| b.all_picked()), "F selects all");
    m.key("F");
    assert!(m.board(|b| b.picks().is_empty()), "F again clears all");
    // Save with nothing picked does nothing; with a pick it closes
    m.key("V");
    assert!(m.up(), "nothing to save");
    m.key("SpaceBar");
    m.key("V");
    assert!(!m.up(), "Save closes the screen");
    // Escape leaves without saving
    open(&mut m);
    m.key("SpaceBar");
    m.key("Escape");
    m.frames(10, &[]);
    assert!(!m.up(), "Escape closes the screen");
}
