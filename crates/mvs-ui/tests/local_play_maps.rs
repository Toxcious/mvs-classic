//! Local Play's map step on the stage select screen (the port's own): with every slot Ready the screen opens, Back
//! cancels with stages ticked or none (the first Ready slot back to Confirm Ready, no match) and Start begins the
//! match with the ticked stages. Needs the dev store; without one the test says so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::{Cx, MenuRun};
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::screens::stage_select::StageSelect;
use mvs_ui::menu::widgets::local_play::{CHARACTER, CONFIRM_READY, MatchSetupPlayer, READY};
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
    slots: Vec<WidgetId>,
}

impl Menu {
    fn frames(&mut self, count: u32, input: &[MenuInput]) {
        for i in 0..count {
            self.n += 1;
            let now = 1.0 + f64::from(self.n) / 60.0;
            let input = if i == 0 { input } else { &[] };
            let mut out = ElementList::default();
            self.screen.frame(&mut self.env.run(), input, now, &mut out);
            self.screen.view.take_scene_cmds();
        }
    }

    fn key(&mut self, key: &'static str) {
        self.frames(2, &[MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(10, &[MenuInput::Key { key, down: false, repeat: false, player: 0, keyboard: 0 }]);
    }

    /// The stage select screen is up.
    fn up(&self) -> bool {
        self.screen.view.manager.get_modal("mapSelector").is_some()
    }

    /// The stages ticked on the stage select screen.
    fn ticked(&mut self) -> usize {
        let m = self.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<StageSelect, _>(m, |s, _| s.board().map(|b| b.picks().len())))
            .flatten()
            .expect("the board")
    }

    /// The stage select screen's Start button.
    fn start_button(&mut self) -> WidgetId {
        let m = self.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<StageSelect, _>(m, |s, _| s.interactors()))
            .flatten()
            .expect("the screen's interactors")
            .start
    }

    /// A mouse click on `w`: a move next to it, onto it, a press and a release, two frames apart.
    fn click(&mut self, w: WidgetId) {
        let p = self.screen.view.tree().painted(w).expect("painted");
        let (x, y) = (p.size[0] / 2.0, p.size[1] / 2.0);
        let t = p.transform;
        let (x, y) = (t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5]);
        self.frames(2, &[MenuInput::MouseMove { x: x - 3.0, y }]);
        self.frames(2, &[MenuInput::MouseMove { x, y }]);
        self.frames(2, &[MenuInput::MouseButton { button: 0, down: true }]);
        self.frames(2, &[MenuInput::MouseButton { button: 0, down: false }]);
    }

    fn slot<R>(&mut self, i: usize, f: impl FnOnce(&mut MatchSetupPlayer, &mut Cx<'_>) -> R) -> R {
        let w = self.slots[i];
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<MatchSetupPlayer, _>(w, f))
            .expect("the slot's controller")
    }

    fn state(&mut self, i: usize) -> i32 {
        self.slot(i, |p, _| p.state)
    }

    /// A match was handed to the program.
    fn started(&self) -> bool {
        self.screen.view.session.started.is_some()
    }
}

/// Local Play up in its 1 vs 1 style, its two slots joined with a fighter each.
fn local_play(env: Env) -> Menu {
    local_play_in(env, 0, 2)
}

/// Local Play up in its style `style`, its first `n` slots joined with a fighter each.
fn local_play_in(env: Env, style: u8, n: usize) -> Menu {
    let mut env = env;
    env.prefs.local_play.team_style = style;
    let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
    let mut screen = MenuScreen::new(view, &mut env.run());
    let lp = screen
        .with_cx(&mut env.run(), |cx| show_modal_generic(cx, false, "UI_LocalPlay", "localPlay", ""))
        .expect("Local Play is shown");
    let slots = (0..4).map(|i| screen.view.tree().find_in(lp, &format!("UI_LP_Player{i}"))).collect();
    let mut m = Menu { env, screen, n: 0, slots };
    m.frames(120, &[]);
    let roster = m.screen.view.roster().to_vec();
    assert!(roster.len() >= n, "the roster");
    for (i, c) in roster.iter().take(n).cloned().enumerate() {
        m.slot(i, move |p, cx| {
            p.set_state(cx, CHARACTER, true);
            p.set_character(cx, Some(&c));
            p.selected_character(cx, &c);
        });
    }
    m.frames(10, &[]);
    m
}

/// Every joined slot Ready: the map step.
fn ready(m: &mut Menu) {
    ready_n(m, 2);
}

/// The first `n` slots Ready: the map step.
fn ready_n(m: &mut Menu, n: usize) {
    for i in 0..n {
        m.slot(i, |p, cx| p.set_state(cx, READY, false));
    }
    m.frames(30, &[]);
    assert!(m.up(), "every slot Ready opens the stage select screen");
    // (a key of the keys' navigation first: the pointer's hover had the focus on Back)
    m.key("S");
}

#[test]
fn back_cancels_the_map_step_and_start_begins_the_match() {
    let Some(env) = env() else { return };
    let mut m = local_play(env);
    ready(&mut m);
    // Start with no stage ticked: nothing
    assert_eq!(m.ticked(), 0, "no stage saved, none ticked");
    let start = m.start_button();
    assert!(!m.screen.view.manager.interactor(start).is_some_and(|s| s.enabled), "the Start button is shut");
    m.key("V");
    m.frames(100, &[]);
    assert!(m.up() && !m.started(), "Start with nothing ticked does nothing");
    // Back with a stage ticked: a cancel, no match
    m.key("SpaceBar");
    assert_eq!(m.ticked(), 1, "Space ticks");
    m.key("Escape");
    m.frames(100, &[]);
    assert!(!m.up(), "Back closes the screen");
    assert!(!m.started(), "and starts no match");
    assert_eq!(m.state(0), CONFIRM_READY, "the first Ready slot is back at Confirm Ready");
    assert_eq!(m.state(1), READY);
    assert!(m.env.prefs.local_play.maps.is_empty(), "the ticked stage was not saved");
    // Ready again, a stage ticked, Start: the match begins with it (its 1.25 s, then the level's 0.3 s)
    ready(&mut m);
    m.key("SpaceBar");
    assert_eq!(m.ticked(), 1);
    let start = m.start_button();
    m.click(start);
    assert!(m.up(), "the screen stays up until the level opens");
    m.frames(120, &[]);
    assert!(m.started(), "Start begins the match");
    assert_eq!(m.env.prefs.local_play.maps.len(), 1, "with the ticked stage saved");
}

/// Local Play's map step offers a Free For All only CustomFreeForAll's maps (IsMapAvailable? on the
/// style's SelectedRotation, UI_LocalPlay @9185): Sky Arena's 1 vs 1 layouts are shown closed and a saved pick of
/// them is not ticked.
#[test]
fn a_free_for_all_takes_no_1v1_map() {
    let Some(mut env) = env() else { return };
    let small = ["map_m011_small", "map_m011_smallnoplat"];
    let slugs: Vec<String> = small
        .iter()
        .filter_map(|n| env.bundle.menu.as_ref().and_then(|m| m.maps.get(*n)).map(|d| d.slug.clone()))
        .collect();
    if slugs.len() != small.len() {
        eprintln!("the dev store's bundle has no Sky Arena 1 vs 1 map: skipped");
        return;
    }
    env.prefs.local_play.maps = slugs;
    let mut m = local_play_in(env, 2, 4);
    ready_n(&mut m, 4);
    let w = m.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    let open: Vec<(String, bool)> = m
        .screen
        .with_cx(&mut m.env.run(), |cx| {
            cx.visit::<StageSelect, _>(w, |s, _| {
                let b = s.board().expect("the board");
                b.places
                    .iter()
                    .flat_map(|p| p.variants.iter().map(|v| (v.map.name.clone(), v.open)))
                    .collect::<Vec<_>>()
            })
        })
        .unwrap_or_default();
    for name in small {
        assert_eq!(open.iter().find(|(n, _)| n == name).map(|(_, o)| *o), Some(false), "{name} shown closed");
    }
    assert!(open.iter().any(|(_, o)| *o), "other maps open");
    assert_eq!(m.ticked(), 0, "the saved 1 vs 1 maps are not ticked");
}
