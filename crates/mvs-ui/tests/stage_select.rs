//! (the port's own) The stage select screen driven by the keys from a Waves card: the strip's focus, the weather kept
//! for every layout of a stage, the backdrop asked and the pick handed to the run; the right stick's pan, the layers
//! under the screen covered, and a rotation's toggles, Select All and Back. Needs the dev store; without one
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
        self.frames(2, &[MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(10, &[MenuInput::Key { key, down: false, repeat: false, player: 0, keyboard: 0 }]);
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
fn waves_result_returns_to_its_tab_or_replays_the_same_pick() {
    use mvs_sim::setup::{MatchMode, WavesVariant};
    use mvs_ui::menu::waves::{WavesPick, WavesResult, show_result};

    let Some(env) = env() else { return };
    let mut m = menu(env);
    let variant = WavesVariant::Endless;
    let character = "finn".to_string();
    let result = WavesResult {
        character: character.clone(),
        variant,
        ring_outs: 9,
        target: None,
        seconds: 62.,
        cleared: false,
        new_record: false,
        best: Some(12.),
    };
    let w = &mut m.screen.view.session.waves;
    w.variant = Some(variant);
    w.stage = Some("map_m011".into());
    w.pick = Some(WavesPick { character, ..WavesPick::default() });
    w.last = Some(result.clone());
    m.screen.with_cx(&mut m.env.run(), show_result);
    m.frames(40, &[]);
    let modal = m.screen.view.manager.get_modal("wavesResult").unwrap();
    let back = m.screen.view.tree().find_in(modal, "WavesBack");
    click(&mut m, back);
    m.frames(60, &[]);
    assert!(m.screen.view.manager.get_modal("wavesResult").is_none());
    let options = m.screen.view.manager.get_modal("matchoptions").expect("Back to Waves");
    let t = m.screen.view.tree();
    assert!(t.widget(t.find_in(options, "WBP_GameModeCard_Waves100")).shown());
    m.key("Escape");
    m.frames(30, &[]);

    // A previous mouse position over Back must not displace the default keyboard action.
    m.frames(2, &[MenuInput::MouseMove { x: 40., y: 30. }]);
    m.screen.view.session.waves.last = Some(result);
    m.screen.with_cx(&mut m.env.run(), show_result);
    m.frames(40, &[]);
    m.key("SpaceBar");
    let start = mvs_ui::menu::lobby::take_start().expect("Play Again launches one match");
    assert_eq!(start.map.as_deref(), Some("map_m011"));
    assert_eq!(start.setup.players[0].character.as_deref(), Some("finn"));
    assert!(matches!(start.setup.mode, Some(MatchMode::Waves { variant: WavesVariant::Endless, .. })));
    assert!(m.screen.view.session.waves.last.is_none());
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
    // to a place of several layouts: Tab shows the next; E and J pick no time or weather (a Waves run takes none:
    // the rows are hidden), so every layout keeps Default and the backdrop asks the stage's own look
    let (at, n) = m.board(|b| {
        let k = (0..b.places.len()).find(|&i| b.places[i].variants.len() > 1).expect("a place of several layouts");
        (k + 1, b.cards())
    });
    for _ in 0..(at + n - m.board(|b| b.focus)) % n {
        m.key("D");
    }
    assert_eq!(m.board(|b| b.focus), at);
    m.scene.clear();
    m.key("Tab");
    assert_eq!(m.board(|b| b.place().unwrap().current), 1, "Tab shows the second layout");
    m.key("E");
    m.key("J");
    let stages: Vec<String> = m.board(|b| b.place().unwrap().stages().map(str::to_string).collect());
    let kept: Vec<Weather> = stages.iter().map(|s| m.env.prefs.weather.of(s)).collect();
    assert!(kept.iter().all(|&w| w == Weather::DEFAULT), "E and J keep nothing in a Waves pick: {kept:?}");
    let map = m.board(|b| b.place().unwrap().variant().map.name.clone());
    let asked = m
        .scene
        .iter()
        .any(|c| matches!(c, SceneCmd::Backdrop(Some(b)) if b.map == map && b.weather == Weather::DEFAULT));
    assert!(asked, "the focused layout asked behind the screen: {:?}", m.scene);
    // a pick on a place goes to the run
    m.key("SpaceBar");
    m.frames(30, &[]);
    assert!(m.screen.view.manager.get_modal("mapSelector").is_none(), "a pick closes the screen");
    assert_eq!(m.screen.view.session.waves.stage.as_deref(), Some(map.as_str()), "the run takes the pick");
    assert!(m.scene.iter().any(|c| matches!(c, SceneCmd::BackdropClosed)), "the backdrop let go at the close");
}

#[test]
fn the_right_stick_pans_the_strip_and_keeps_the_focus() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    // (a narrow screen: the strip runs past its edges, so there is room to pan)
    m.screen.view.resize([900, 1080]);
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

/// A pad's stick pointer over a layout's tile and A picks the layout, not the stage; A over the card then starts it.
#[test]
fn the_stick_pointer_picks_a_layout() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let maps = cx.view.offline_maps().to_vec();
        stage_select::open(cx, StageSpec { maps, ..StageSpec::default() })
    });
    m.frames(30, &[]);
    while m.board(|b| b.place().is_none_or(|p| p.variants.len() < 2)) {
        m.key("Gamepad_DPad_Right");
    }
    m.frames(60, &[]);
    let mm = m.screen.view.manager.get_modal("mapSelector").unwrap();
    let ui = m
        .screen
        .with_cx(&mut m.env.run(), |cx| cx.visit::<StageSelect, _>(mm, |s, _| s.interactors()))
        .flatten()
        .unwrap();
    let focus = m.board(|b| b.focus);
    // a steer of the pointer onto `w` with the stick alone
    let steer = |m: &mut Menu, w: WidgetId| {
        for _ in 0..900 {
            if m.screen.view.manager.cursor_hovered == Some(w) {
                m.frames(20, &[MenuInput::Analog { key: "Gamepad_LeftX", value: 0.0, player: 0 }]);
                return;
            }
            let (x, y) = m.centre(w);
            let at = m.screen.view.pointer().unwrap_or([960.0, 540.0]);
            let (dx, dy) = (x - at[0], y - at[1]);
            let far = dx.hypot(dy).max(1.0);
            m.frames(
                1,
                &[
                    MenuInput::Analog { key: "Gamepad_LeftX", value: dx / far, player: 0 },
                    MenuInput::Analog { key: "Gamepad_LeftY", value: -dy / far, player: 0 },
                ],
            );
        }
        panic!("the stick never reached the control");
    };
    steer(&mut m, ui.tabs[1]);
    m.key("Gamepad_FaceButton_Bottom");
    assert!(m.up(), "A on a layout keeps the screen");
    assert_eq!(m.board(|b| (b.focus, b.place().unwrap().current)), (focus, 1), "A picks the layout");
    m.frames(30, &[]);
    m.key("Gamepad_FaceButton_Bottom");
    assert!(m.up(), "a second A on it loads nothing");
    // the pad's own key steps the layouts too
    m.key("Gamepad_FaceButton_Top");
    assert_ne!(m.board(|b| b.place().unwrap().current), 1, "Y steps to the next layout");
    m.key("Gamepad_DPad_Right");
    m.key("Gamepad_DPad_Left");
    m.key("Gamepad_FaceButton_Bottom");
    m.frames(10, &[]);
    assert!(!m.up(), "A on the card picks the stage");
}

#[test]
fn hovering_near_the_edge_previews_without_scrolling_and_the_wheel_moves_one_card() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    m.screen.view.resize([900, 1080]);
    waves(&mut m);
    let cards = interactors(&mut m).cards;
    let (x0, y) = m.centre(cards[1]);
    let pitch = m.centre(cards[2]).0 - x0;
    let edge = cards.iter().rposition(|&w| m.centre(w).0 + pitch * 0.5 < 900.0).unwrap();
    let x = m.centre(cards[edge]).0;
    m.frames(45, &[MenuInput::MouseMove { x, y }]);
    assert_eq!(m.board(|b| b.focus), edge);
    assert_eq!(m.centre(cards[1]).0, x0, "hover must leave the cards in place");

    m.frames(40, &[MenuInput::Wheel { notches: -1.0 }]);
    assert!((m.centre(cards[1]).0 - x0 + pitch).abs() < 0.1);
    assert_eq!(m.board(|b| b.focus), edge, "the wheel keeps the focus");
    m.frames(3, &[MenuInput::MouseMove { x: x - 3.0, y }]);
    assert_eq!(m.board(|b| b.focus), edge + 1, "even a move within the same tile resumes previews");
    m.key("D");
    m.frames(30, &[]);
    assert_eq!(m.board(|b| b.focus), edge + 2);
    assert!((m.centre(cards[edge + 2]).0 - x).abs() < 0.1, "the keys reveal the next card");

    // Put the preview just beyond the left edge. Moving right to the first visible card
    // should leave the row still, even if the pointer last focused a different card.
    m.frames(3, &[MenuInput::MouseMove { x: x0 - pitch, y }]);
    assert_eq!(m.board(|b| b.focus), 2);
    m.frames(30, &[MenuInput::Wheel { notches: -1.0 }]);
    let at = m.centre(cards[3]).0;
    m.key("D");
    m.frames(30, &[]);
    assert_eq!(m.board(|b| b.focus), 3);
    assert!((m.centre(cards[3]).0 - at).abs() < 0.1);
    for _ in 0..3 {
        m.key("PageUp");
    }
    m.frames(30, &[]);
    assert!((m.centre(cards[1]).0 - x0).abs() < 0.1, "each page key pans by one card");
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

fn weather_picker(m: &mut Menu) {
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let maps = cx.view.offline_maps().to_vec();
        stage_select::open(cx, StageSpec { maps, multi: true, weather: true, backdrop: true, ..StageSpec::default() })
    });
    m.frames(30, &[]);
}

#[test]
fn the_first_confirm_after_mouse_input_picks_the_highlighted_stage() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    m.frames(4, &[MenuInput::MouseMove { x: 700.0, y: 450.0 }]);
    weather_picker(&mut m);
    let first = m.board(|b| b.place().unwrap().variant().map.name.clone());
    m.key("SpaceBar");
    assert!(m.board(|b| b.picked.contains(&first)));
    let controls = interactors(&mut m);
    let (x, y) = m.centre(controls.back);
    m.frames(5, &[MenuInput::MouseMove { x, y }]);
    m.key("Gamepad_FaceButton_Bottom");
    assert!(m.up());
    assert!(m.board(|b| b.picked.is_empty()));
    let stages = sunny_place(&mut m);
    let default = time_cell(&mut m, TimePick::Default);
    click(&mut m, default);
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Day);
    assert_eq!(shown_times(&mut m), 1);
    assert!(m.board(|b| b.picked.is_empty()));
    click(&mut m, controls.select_all);
    assert!(m.board(|b| b.all_picked()));
}

#[test]
fn a_large_stage_library_keeps_pad_focus_selection_and_filter_separate() {
    let Some(mut env) = env() else { return };
    let data = Arc::get_mut(&mut env.bundle).unwrap().menu.as_mut().unwrap();
    let mut maps = vec!["map_custom_moonbridge".to_owned()];
    let base = data.maps.get(&maps[0]).unwrap().clone();
    for i in 1..=310 {
        let mut stage = base.clone();
        stage.display_name = if matches!(i, 255 | 256) { "Étoile".to_owned() } else { format!("Test {i}") };
        stage.slug = format!("map_stage_test{i}");
        maps.push(stage.slug.clone());
        data.maps.insert(stage.slug.clone(), stage);
    }
    let mut m = menu(env);
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let picked = vec![maps[255].clone()];
        stage_select::open(cx, StageSpec { maps, picked, multi: true, max_picks: Some(64), ..StageSpec::default() })
    });
    m.frames(30, &[]);
    assert!(interactors(&mut m).cards.len() < 64);
    assert_eq!(m.board(|b| b.focus), 256);

    let panel = m.screen.view.manager.get_modal("mapSelector").unwrap();
    let tree = m.screen.view.tree();
    let part = |name| tree.post_order(panel).into_iter().find(|&w| tree.widget(w).name == name).unwrap();
    let (prev, next, thumb) = (part("PreviousStages"), part("NextStages"), part("Thumb"));
    let (x, y) = m.centre(thumb);
    click(&mut m, next);
    m.frames(30, &[]);
    assert!(m.centre(thumb).0 > x, "page forward");
    click(&mut m, prev);
    m.frames(30, &[]);
    assert!((m.centre(thumb).0 - x).abs() < 0.1, "page back");

    // Scroll well past the pool of visible widgets. The pad must still start from the preview.
    m.frames(3, &[MenuInput::MouseMove { x, y }]);
    m.frames(3, &[MenuInput::MouseButton { button: 0, down: true }]);
    m.frames(3, &[MenuInput::MouseMove { x: 1.0, y }]);
    m.frames(30, &[MenuInput::MouseButton { button: 0, down: false }]);
    assert!(m.centre(thumb).0 < 200.0, "drag back to the start");
    assert_eq!(m.board(|b| b.focus), 256);
    m.key("Gamepad_DPad_Right");
    let highlighted = m.screen.view.manager.get_currently_focused(0).unwrap();
    assert_eq!(m.board(|b| b.focus), 257);
    assert!((0.0..1920.0).contains(&m.centre(highlighted).0), "the D-pad brings the highlight back into view");
    m.key("Gamepad_DPad_Left");
    m.key("Gamepad_DPad_Right");
    m.key("Gamepad_FaceButton_Bottom");
    assert_eq!(m.board(|b| b.picks()), ["map_stage_test255", "map_stage_test256"]);
    m.key("X");
    assert_eq!(m.board(|b| b.places.len()), 310);
    assert_eq!(m.board(|b| b.focus), 256);
    // Select All would exceed the rotation limit. Offer Clear All while any visible picks remain.
    m.key("F");
    assert!(m.board(|b| b.picks().is_empty()));
    m.key("F");
    assert!(m.board(|b| b.picks().is_empty()), "an oversized selection is refused");
    m.key("Gamepad_FaceButton_Bottom");
    m.key("Gamepad_DPad_Left");
    m.key("Gamepad_FaceButton_Bottom");
    assert_eq!(m.board(|b| b.picks()), ["map_stage_test255", "map_stage_test256"]);
    m.key("X");
    assert_eq!(m.board(|b| b.places.len()), 311);
    let tree = m.screen.view.tree();
    let search = tree.post_order(panel).into_iter().find(|&w| tree.user_class(w) == Some("UI_TextInput")).unwrap();
    let field = tree.find_in(search, "TextBox");
    click(&mut m, field);
    assert!(m.screen.view.has_keyboard_focus(field));
    m.key("Gamepad_FaceButton_Right");
    assert!(m.up() && !m.screen.view.has_keyboard_focus(field));
    assert!(!m.screen.view.manager.text_entry_mode);
    let focus = m.board(|b| b.focus);
    m.key("Gamepad_DPad_Right");
    assert_eq!(m.board(|b| b.focus), focus + 1, "Back returned navigation to the pad");
    click(&mut m, field);
    m.frames(8, &[]); // TextInput ignores the opening key for 0.1 s.
    assert!(m.screen.view.has_keyboard_focus(field));
    m.frames(2, &"TEST 310".chars().map(MenuInput::Char).collect::<Vec<_>>());
    assert_eq!(m.board(|b| b.places.len()), 1);
    assert!(!m.screen.view.visible_in_hierarchy(next));
    assert!(!m.screen.view.visible_in_hierarchy(thumb));
    m.key("Escape");
    assert!(m.up() && !m.screen.view.has_keyboard_focus(field));
    assert_eq!(m.board(|b| b.places.len()), 1, "leaving search keeps the current filter");
    click(&mut m, field);
    m.frames(8, &[]);
    m.key("Enter");
    assert_eq!(m.board(|b| b.picks()), ["map_stage_test255", "map_stage_test256"]);
    m.key("F");
    assert_eq!(m.board(|b| b.picks()), ["map_stage_test255", "map_stage_test256", "map_stage_test310"]);
}

#[test]
fn a_rotation_toggles_selects_all_and_backs_out() {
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
    use mvs_sim::setup::TeamStyle;
    for style in [TeamStyle::OneVsOne, TeamStyle::TwoVsTwo, TeamStyle::FreeForAll] {
        assert!(m.env.bundle.map_fits("map_custom_moonbridge", style));
        assert_eq!(m.env.bundle.map_holds_big("map_custom_moonbridge", style), style != TeamStyle::OneVsOne);
    }
    let (custom, labs) = m.board(|b| {
        let own =
            |n: &str| b.places.iter().any(|p| p.name == n && p.variants.len() == 1 && p.variant().map.data.custom);
        let labs = b
            .places
            .iter()
            .filter(|p| p.stages().any(|s| s.starts_with("trainingroom") || s.starts_with("classic3platform")))
            .count();
        assert!(!b.places.iter().flat_map(|p| &p.variants).any(|v| v.map.name == "map_custom_rising"));
        // a variant is a tab of its base's card, after the build's
        for (map, word) in [
            ("map_custom_sky_arena_large", "Large"),
            ("map_custom_sky_arena_platforms_large", "Platforms Large"),
            ("map_custom_trophys_edge_large", "Large"),
        ] {
            let (p, v) = b.find(map).unwrap_or_else(|| panic!("no {map}"));
            let p = &b.places[p];
            assert_eq!(p.variants[v].word, word, "{map}");
            assert!(p.variants[..v].iter().any(|v| !v.map.data.custom), "{map} on the build's card");
            assert!(p.variants[v].map.data.display_name.starts_with(&p.name), "{map}: {}", p.name);
        }
        (own("Moonbridge"), labs)
    });
    assert!(custom, "each custom map a card of its own");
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
    // Escape closes, with picks or without (the lobby's tests check what it gives back)
    m.key("SpaceBar");
    m.key("Escape");
    m.frames(10, &[]);
    assert!(!m.up(), "Escape closes the screen");
    open(&mut m);
    m.key("Escape");
    m.frames(10, &[]);
    assert!(!m.up(), "Escape closes the screen with nothing ticked");
}

/// A custom map's card carries no words of its own: its mark stands by the number while the map is in focus, and
/// on no other card.
#[test]
fn a_custom_maps_mark_stands_by_the_number() {
    use mvs_ui::slate::Vis;
    let Some(env) = env() else { return };
    let mut m = menu(env);
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let maps = cx.view.offline_maps().to_vec();
        stage_select::open(cx, StageSpec { maps, ..StageSpec::default() })
    });
    m.frames(30, &[]);
    let root = m.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    let mark = m.screen.view.tree().find_in(root, "CustomMark");
    let places = m.board(|b| b.places.len());
    let mut seen = 0;
    for _ in 0..=places {
        let custom = m.board(|b| {
            b.place().is_some_and(|p| p.variant().map.data.custom && p.variant().map.data.variant.is_none())
        });
        let shown = m.screen.view.tree().widget(mark).vis != Vis::Collapsed;
        assert_eq!(shown, custom, "the mark shows on a custom map alone");
        seen += usize::from(custom);
        m.key("D");
    }
    assert!(seen > 0, "a custom map came into focus");
}

/// The screen's interactors (the time cells first among `weathers`, in `TimePick::ALL`'s order).
fn interactors(m: &mut Menu) -> stage_select::StageInteractors {
    let mm = m.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    m.screen
        .with_cx(&mut m.env.run(), |cx| cx.visit::<StageSelect, _>(mm, |s, _| s.interactors()))
        .flatten()
        .expect("the screen's interactors")
}

fn time_cell(m: &mut Menu, t: TimePick) -> WidgetId {
    let k = TimePick::ALL.iter().position(|&p| p == t).unwrap();
    interactors(m).weathers[k]
}

/// The time cells shown, and whether `w` can be clicked or focused.
fn shown_times(m: &mut Menu) -> usize {
    let cells = interactors(m).weathers;
    cells[..TimePick::ALL.len()].iter().filter(|&&w| m.screen.view.visible_in_hierarchy(w)).count()
}

fn enabled(m: &Menu, w: WidgetId) -> bool {
    m.screen.view.manager.interactor(w).is_some_and(|s| s.enabled)
}

/// A mouse click on `w`: a move next to it, onto it, a press and a release, two frames apart.
fn click(m: &mut Menu, w: WidgetId) {
    let (x, y) = m.centre(w);
    m.frames(2, &[MenuInput::MouseMove { x: x - 3.0, y }]);
    m.frames(2, &[MenuInput::MouseMove { x, y }]);
    m.frames(2, &[MenuInput::MouseButton { button: 0, down: true }]);
    m.frames(2, &[MenuInput::MouseButton { button: 0, down: false }]);
}

/// The focused place's stage keys and its kept time, the focus moved on to a stage that takes the sun.
fn sunny_place(m: &mut Menu) -> Vec<String> {
    for _ in 0..40 {
        let stages: Option<Vec<String>> = m.board(|b| b.place().map(|p| p.stages().map(str::to_string).collect()));
        if let Some(s) = stages.filter(|s| mvs_ui::menu::weather::takes_time(&s[0], TimePick::Day)) {
            return s;
        }
        m.key("D");
    }
    panic!("no stage takes the sun");
}

fn kept_time(m: &Menu, stage: &str) -> TimePick {
    m.env.prefs.weather.of(stage).time
}

/// The screen's Rave banner is shown and its title says `words`.
fn bannered(m: &Menu, words: &str) -> bool {
    let mm = m.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    let t = m.screen.view.tree();
    let banner = t.find_in(mm, "RaveBanner");
    let title = t.find_in(mm, "RaveBannerTitle");
    m.screen.view.visible_in_hierarchy(banner) && t.widget(title).text == words
}

#[test]
#[ignore = "the Rave is parked (mvs_protocol::weather::RAVE_OPEN)"]
fn the_rave_cell_stays_hidden_until_found_and_the_keys_pass_it() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    weather_picker(&mut m);
    let stages = sunny_place(&mut m);
    m.frames(5, &[]);
    assert_eq!(shown_times(&mut m), 1, "only the current time shows");
    let rave = time_cell(&mut m, TimePick::Rave);
    assert!(!enabled(&m, rave), "the hidden Rave cell takes no focus");
    // from Default back round the row: Random, not the hidden Rave
    m.key("Q");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Random, "Q from Default passes the hidden Rave");
    m.key("E");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Default, "E from Random passes it too");
}

#[test]
#[ignore = "the Rave is parked (mvs_protocol::weather::RAVE_OPEN)"]
fn three_quick_sun_clicks_reveal_the_rave() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    weather_picker(&mut m);
    let stages = sunny_place(&mut m);
    m.key("E");
    let sun = time_cell(&mut m, TimePick::Day);
    // a lone click steps the time on, once no other follows
    click(&mut m, sun);
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Day, "the sun waits for a second click: {stages:?}");
    m.frames(30, &[]);
    let next = kept_time(&m, &stages[0]);
    assert_ne!(next, TimePick::Day, "a click on the sun steps the time");
    m.key("Q");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Day);
    // two clicks are not enough: they step twice
    click(&mut m, sun);
    click(&mut m, sun);
    m.frames(70, &[]);
    assert!(!m.env.prefs.weather.rave_found, "two quick clicks do not reveal it");
    m.key("Q");
    assert_eq!(kept_time(&m, &stages[0]), next, "two clicks stepped twice");
    m.key("Q");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Day);
    assert_eq!(shown_times(&mut m), 1);
    // three quick ones
    m.frames(100, &[]);
    m.scene.clear();
    click(&mut m, sun);
    click(&mut m, sun);
    click(&mut m, sun);
    m.frames(30, &[]);
    assert!(m.env.prefs.weather.rave_found, "three quick clicks reveal the Rave, kept found");
    assert!(stages.iter().all(|s| kept_time(&m, s) == TimePick::Rave), "Rave picked for every layout");
    assert_eq!(shown_times(&mut m), 1, "the Rave cell shows");
    assert!(bannered(&m, mvs_ui::menu::custom_text::RAVE_FOUND), "the reveal says so in the screen's banner");
    let map = m.board(|b| b.place().unwrap().variant().map.name.clone());
    let asked = m
        .scene
        .iter()
        .any(|c| matches!(c, SceneCmd::Backdrop(Some(b)) if b.map == map && b.weather.time == TimePick::Rave));
    assert!(asked, "the backdrop asked with the Rave: {:?}", m.scene);
    // the banner goes after about 3 s
    m.frames(180, &[]);
    assert!(!bannered(&m, mvs_ui::menu::custom_text::RAVE_FOUND), "the banner fades out");
    // found stays found: off the Rave, the new pick shows
    m.key("E");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Default, "E from the Rave round to Default");
    assert_eq!(shown_times(&mut m), 1, "only the new pick shows");
}

#[test]
#[ignore = "the Rave is parked (mvs_protocol::weather::RAVE_OPEN)"]
fn the_shoulders_landing_on_the_sun_three_times_reveal_the_rave() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    weather_picker(&mut m);
    let stages = sunny_place(&mut m);
    // slow: three landings over more than 1.5 s
    for k in ["E", "Q", "E", "Q", "E"] {
        m.key(k);
        m.frames(15, &[]);
    }
    assert!(!m.env.prefs.weather.rave_found, "three slow landings do not reveal it");
    m.key("Q");
    m.frames(100, &[]);
    // quick: Default, Day, Default, Day, Default, Day
    for k in ["E", "Q", "E", "Q", "E"] {
        m.key(k);
    }
    m.frames(5, &[]);
    assert!(m.env.prefs.weather.rave_found, "three landings within 1.5 s reveal the Rave");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Rave, "the Rave picked");
    assert_eq!(shown_times(&mut m), 1);
}

#[test]
#[ignore = "the Rave is parked (mvs_protocol::weather::RAVE_OPEN)"]
fn a_kept_rave_pick_shows_its_cell_unfound() {
    let Some(env) = env() else { return };
    let mut m = menu(env);
    weather_picker(&mut m);
    let stages = sunny_place(&mut m);
    // (an older or copied settings file: kept Rave, never found here)
    for s in &stages {
        m.env.prefs.weather.set(s, Weather::new(TimePick::Rave, SkyPick::Default));
    }
    m.key("D");
    m.key("A");
    assert_eq!(m.board(|b| b.place().map(|p| p.variant().stage.clone())), Some(stages[0].clone()));
    assert_eq!(shown_times(&mut m), 1, "the kept Rave's cell shows");
    assert!(!m.env.prefs.weather.rave_found);
    // stepped off it, the cell goes again
    m.key("E");
    assert_eq!(kept_time(&m, &stages[0]), TimePick::Default);
    assert_eq!(shown_times(&mut m), 1, "off the kept Rave, unfound, the cell hides");
}
