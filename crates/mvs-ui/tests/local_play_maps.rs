//! Local lobby through real menu inputs, stage selection and match creation. Needs the dev store.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::MenuPad;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::local_play_match::{
    Device, InputSource, local_player_devices, local_player_of, pad_connection_changed, set_last_menu_device,
};
use mvs_ui::menu::screens::stage_select::StageSelect;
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

    /// Follow the device table for both edges. Joining can change the pad's player number.
    fn press_pad(&mut self, pad: usize, buttons: u32) {
        for buttons in [buttons, 0] {
            let player = local_player_of(InputSource::Pad(pad), 0).expect("pad has an owner");
            self.frames(1, &[MenuInput::Pad { pad, player, state: MenuPad { buttons, ..Default::default() } }]);
        }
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

    fn at(&mut self, x: f64, y: f64) {
        self.frames(2, &[MenuInput::MouseMove { x, y }]);
        self.frames(2, &[MenuInput::MouseButton { button: 0, down: true }]);
        self.frames(2, &[MenuInput::MouseButton { button: 0, down: false }]);
    }

    fn started(&self) -> bool {
        self.screen.view.session.started.is_some()
    }
}

/// Local Play up in Versus, its two slots joined with a fighter each.
fn local_play(env: Env) -> Menu {
    local_play_in(env, 1, 2)
}

fn open_local_play(mut env: Env, style: u8, organiser: InputSource) -> Menu {
    set_last_menu_device(organiser);
    env.prefs.local_play.team_style = style;
    let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
    let mut screen = MenuScreen::new(view, &mut env.run());
    screen
        .with_cx(&mut env.run(), |cx| show_modal_generic(cx, false, "UI_LocalPlay", "localPlay", ""))
        .expect("Local Play is shown");
    let mut m = Menu { env, screen, n: 0 };
    m.frames(60, &[]);
    m
}

/// Local Play up in its style `style`, its first `n` slots joined with a fighter each.
fn local_play_in(env: Env, style: u8, n: usize) -> Menu {
    let mut m = open_local_play(env, style, InputSource::Kbm);
    m.at(130., 210.);
    let pads = |buttons| {
        (1..n)
            .map(|player| MenuInput::Pad { pad: player - 1, player, state: MenuPad { buttons, ..Default::default() } })
            .collect::<Vec<_>>()
    };
    // Simultaneous joins, release, then each controller locks its own choice.
    for buttons in [1, 0, 1, 0] {
        m.frames(1, &pads(buttons));
    }
    m.frames(10, &[]);
    m
}

fn ready(m: &mut Menu) {
    m.key("G");
    m.frames(30, &[]);
    assert!(m.up(), "stage picker opens for a complete lineup");
    // (a key of the keys' navigation first: the pointer's hover had the focus on Back)
    m.key("S");
}

#[test]
fn reconnecting_the_organisers_pad_keeps_player_one_and_can_start_again() {
    let Some(env) = env() else { return };
    let mut m = open_local_play(env, 1, InputSource::Pad(2));
    // A reconnect before the next menu tick must not leave the keyboard offered to P1.
    pad_connection_changed(2, false, 0);
    pad_connection_changed(2, true, 0);
    m.frames(2, &[]);
    assert_ne!(local_player_of(InputSource::Kbm, 0), Some(0));
    m.press_pad(2, 1);
    m.press_pad(0, 1);
    m.press_pad(0, 1);
    let devices = local_player_devices();
    assert_eq!(devices[..2], [Some(Device::Pad(2)), Some(Device::Pad(0))]);
    m.press_pad(2, 1 << 9);
    m.frames(30, &[]);
    assert!(m.up());

    pad_connection_changed(2, false, 0);
    m.frames(35, &[]);
    assert!(!m.up(), "losing the organiser closes stage select");
    m.frames(2, &[MenuInput::MouseMove { x: 130., y: 210. }]);
    pad_connection_changed(2, true, 0);
    assert_eq!(local_player_devices(), devices);
    assert_ne!(local_player_of(InputSource::Kbm, 0), Some(0));
    m.press_pad(2, 1);
    assert_eq!(m.screen.view.local_slots(), Some([true, true, false, false]));
    m.press_pad(2, 1 << 9);
    m.frames(30, &[]);
    assert!(m.up(), "the reconnected pad still starts the match as P1");
}

#[test]
fn a_free_keyboard_can_take_over_when_the_organisers_pad_is_gone() {
    let Some(env) = env() else { return };
    let mut m = open_local_play(env, 1, InputSource::Pad(0));
    pad_connection_changed(0, false, -1);
    m.frames(2, &[]);
    assert_eq!(local_player_devices()[0], Some(Device::Pad(0)));
    assert_eq!(local_player_of(InputSource::Kbm, -1), Some(0));
    m.at(130., 210.);
    pad_connection_changed(0, true, 0);
    assert_eq!(local_player_devices()[0], Some(Device::Kbm), "the mouse click claimed P1");
    assert_eq!(m.screen.view.local_slots(), Some([true, false, false, false]));
    m.press_pad(0, 1);
    m.press_pad(0, 1);
    ready(&mut m);
}

#[test]
fn the_organisers_disconnected_pad_does_not_take_a_guests_keyboard() {
    let Some(env) = env() else { return };
    let mut m = open_local_play(env, 1, InputSource::Pad(0));
    m.at(130., 210.);
    assert_eq!(m.screen.view.local_slots(), Some([true, true, false, false]));
    pad_connection_changed(0, false, -1);
    m.frames(2, &[]);
    assert_eq!(local_player_of(InputSource::Kbm, -1), Some(1));
    m.frames(2, &[MenuInput::MouseButton { button: 2, down: true }]);
    m.frames(2, &[MenuInput::MouseButton { button: 2, down: false }]);
    assert_eq!(m.screen.view.local_slots(), Some([true, false, false, false]));
    assert_eq!(local_player_of(InputSource::Kbm, -1), Some(0), "the guest left the keyboard free");
    pad_connection_changed(0, true, 0);
    assert_eq!(local_player_devices()[..2], [Some(Device::Pad(0)), Some(Device::Kbm)]);
    assert_eq!(local_player_of(InputSource::Kbm, 0), Some(1));
}

#[test]
fn the_organiser_can_switch_to_keyboard_if_the_pad_went_away_during_a_match() {
    let Some(env) = env() else { return };
    let mut m = open_local_play(env, 1, InputSource::Pad(0));
    m.press_pad(0, 1);
    m.press_pad(1, 1);
    m.press_pad(1, 1);
    m.press_pad(0, 1 << 9);
    m.frames(30, &[]);
    assert!(m.up());
    m.press_pad(0, 1);
    assert_eq!(m.ticked(), 1);
    m.press_pad(0, 1 << 9);
    m.frames(120, &[]);
    assert!(m.started());

    // The results screen still polls controllers, but the lobby is no longer listening.
    pad_connection_changed(0, false, 1);
    assert_ne!(local_player_of(InputSource::Kbm, 1), Some(0));
    let mut back = open_local_play(m.env, 1, InputSource::Pad(1));
    assert_eq!(local_player_of(InputSource::Kbm, 1), Some(0));
    assert_eq!(back.screen.view.local_slots(), Some([true, true, false, false]));
    ready(&mut back);
    assert_eq!(local_player_devices()[..2], [Some(Device::Kbm), Some(Device::Pad(1))]);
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
    assert_eq!(m.env.prefs.local_play.lineup, [Some(0), Some(1)]);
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
    ready(&mut m);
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

#[test]
fn a_retired_team_does_not_leave_the_organiser_out_of_the_match() {
    let Some(mut env) = env() else { return };
    env.prefs.local_play.players[0].team_index = 3;
    let mut m = local_play(env);
    ready(&mut m);
    assert_eq!(m.env.prefs.local_play.players[0].team_index, 0);
    assert_eq!(m.env.prefs.local_play.players[1].team_index, 1);
}

#[test]
fn reducing_the_team_count_updates_active_and_absent_players_before_start() {
    use mvs_ui::menu::widgets::controls::drop_menu::DropMenu;
    let Some(mut env) = env() else { return };
    let p = &mut env.prefs.local_play;
    p.teams = 4;
    p.players[0].team_index = 3;
    p.players[2].team_index = 2;
    let mut m = local_play(env);
    m.key("Tab");
    let modal = m.screen.view.manager.get_modal("localPlayMatchSettings").unwrap();
    m.screen.with_cx(&mut m.env.run(), |cx| {
        let tree = cx.view.tree();
        let style = tree.find_in(modal, "UI_DropMenu_TeamStyle");
        let parent = tree.widget(style).parent.unwrap();
        let row =
            tree.widget(parent).children.iter().copied().find(|&w| tree.widget(w).name == "UI_DropMenu_Teams").unwrap();
        cx.visit::<DropMenu, _>(row, |d, cx| d.set_active_by_id(cx, "2")).unwrap();
        mvs_ui::menu::Manager::dismiss_modal(cx, "localPlayMatchSettings");
    });
    m.frames(35, &[]);
    let p = &m.env.prefs.local_play;
    assert_eq!(p.teams, 2);
    assert_eq!((p.players[0].team_index, p.players[1].team_index), (0, 1));
    assert!(p.players.iter().all(|p| p.team_index < 2));
    ready(&mut m);
}

#[test]
fn a_cpu_between_humans_survives_back_and_a_skin_change() {
    let Some(env) = env() else { return };
    let mut m = local_play_in(env, 2, 1);
    m.at(1616., 513.);
    let pad = |buttons| MenuInput::Pad { pad: 0, player: 1, state: MenuPad { buttons, ..Default::default() } };
    for buttons in [1, 0, 1, 0] {
        m.frames(1, &[pad(buttons)]);
    }
    m.key("E");
    ready(&mut m);
    assert_eq!(m.env.prefs.local_play.lineup, [Some(0), Some(4), Some(1)]);
    assert_ne!(m.env.prefs.local_play.players[0].character_slug, m.env.prefs.local_play.players[1].character_slug);
    m.key("Escape");
    m.frames(30, &[]);
    ready(&mut m);
    m.key("SpaceBar");
    m.key("V");
    m.frames(120, &[]);
    assert!(m.started());
}

#[test]
fn the_first_card_can_be_a_cpu_and_the_organiser_keeps_their_fighter() {
    let Some(env) = env() else { return };
    let mut m = local_play_in(env, 1, 1);
    let pick = m.env.prefs.local_play.players[0].character_slug.clone();
    assert!(!pick.is_empty());
    m.at(100., 590.);
    ready(&mut m);
    assert_eq!(m.env.prefs.local_play.lineup, [Some(4), Some(0)]);
    assert_eq!(m.env.prefs.local_play.players[0].character_slug, pick);
    m.key("SpaceBar");
    m.key("V");
    m.frames(120, &[]);
    let start = m.screen.view.session.started.as_ref().unwrap();
    assert_eq!(start.lobby.setup.players.len(), 2);
    assert!(!start.lobby.setup.players[0].bot);
    assert!(start.lobby.setup.players[1].bot);
}

/// A new lobby has no bots, whatever an earlier run saved; the lobby a match comes back to keeps them.
#[test]
fn a_new_lobby_drops_the_last_ones_bots_and_a_return_keeps_them() {
    let Some(mut env) = env() else { return };
    // (an earlier run's file: a bot's record, no card order)
    let bot = env.prefs.local_play.players[0].clone();
    env.prefs.local_play.players.push(bot);
    env.prefs.local_play.ringouts = 2;
    let mut m = local_play_in(env, 1, 1);
    m.key("G");
    m.frames(30, &[]);
    assert!(!m.up(), "one player and an open card: no match to start");
    // a CPU on the open card, a match, then Local Play again as the return from it opens it
    m.at(1616., 513.);
    ready(&mut m);
    assert_eq!(m.env.prefs.local_play.lineup, [Some(0), Some(4)]);
    let mut back = local_play_in(m.env, 1, 1);
    ready(&mut back);
    assert_eq!(back.env.prefs.local_play.lineup, [Some(0), Some(4)], "the bot is still there");
    back.env.prefs.local_play.new_lobby();
    assert_eq!(back.env.prefs.local_play.players.len(), 4, "the humans' records stay");
    assert_eq!(back.env.prefs.local_play.ringouts, 2, "and the match settings");
    let mut fresh = local_play_in(back.env, 1, 1);
    fresh.key("G");
    fresh.frames(30, &[]);
    assert!(!fresh.up(), "the bot is gone");
}

#[test]
fn second_pad_can_open_and_close_its_own_perks_without_resetting_the_lobby() {
    let Some(env) = env() else { return };
    let mut m = local_play(env);
    let saved = m.env.prefs.local_play.players[0].clone();
    let press = |m: &mut Menu, button| {
        for buttons in [button, 0] {
            m.frames(1, &[MenuInput::Pad { pad: 0, player: 1, state: MenuPad { buttons, ..Default::default() } }]);
        }
        m.frames(35, &[]);
    };
    press(&mut m, 4);
    let perks = m.env.prefs.local_play.players[1].perk_slugs.clone();
    assert!(!perks[0].is_empty());
    m.key("G");
    assert!(!m.up(), "P1 cannot start while P2 edits perks");
    press(&mut m, 1); // Remove P2's signature.
    press(&mut m, 2);
    let edited = &m.env.prefs.local_play.players[1].perk_slugs;
    assert!(edited[0].is_empty());
    assert_eq!(edited[1..], perks[1..]);
    assert_eq!(m.env.prefs.local_play.players[0], saved);
    ready(&mut m);
}

#[cfg(feature = "custom-fighters")]
#[test]
fn a_new_variant_starts_with_its_own_signature_and_recommended_perks() {
    use mvs_ui::menu::lobby::loadout::simulate_perk_unlock;

    let Some(mut env) = env() else { return };
    let menu = Arc::get_mut(&mut env.bundle).unwrap().menu.as_mut().unwrap();
    // Two fighter tiles and Random. Only the original is in the imported menu.
    menu.roster.retain(|r| r.fighter.as_deref() == Some("shaggy"));
    let mut row = menu.roster[0].clone();
    let mut info = menu.fighters["shaggy"].clone();
    let id = "mod.test.alternate";
    row.fighter = Some(id.into());
    row.slug = id.into();
    info.slug = id.into();
    let mut slots = simulate_perk_unlock(menu, "shaggy", 8);
    let mut signature = menu.perks[&slots[0]].clone();
    signature.slug = format!("{id}#{}", slots[0]);
    signature.fighter = Some(id.into());
    slots[0].clone_from(&signature.slug);
    let expected = [
        signature.slug.clone(),
        menu.perks[&slots[1]].slug.clone(),
        menu.perks[&slots[2]].slug.clone(),
        menu.perks[&slots[3]].slug.clone(),
    ];
    info.signatures = vec![signature];
    info.perks.as_mut().unwrap().recommended = slots;
    let mut m = open_local_play(env, 1, InputSource::Kbm);
    m.screen.view.set_packages(vec![(row, info)]);
    m.frames(3, &[]);
    m.at(1050., 210.);
    let player = &m.env.prefs.local_play.players[0];
    assert_eq!(player.character_slug, id);
    assert_eq!(player.perk_slugs, expected);
}

#[test]
fn mouse_changes_one_perk_and_the_loadout_survives_reopening() {
    let Some(env) = env() else { return };
    let mut m = local_play(env);
    let initial = m.env.prefs.local_play.players[0].perk_slugs.clone();
    m.key("X");
    m.at(1200., 950.);
    m.at(1540., 950.);
    assert!(m.env.prefs.local_play.players[0].perk_slugs.iter().all(String::is_empty));
    m.key("X");
    m.at(930., 950.);
    m.at(1540., 950.);
    assert_eq!(m.env.prefs.local_play.players[0].perk_slugs, initial);
    m.key("X");
    m.at(1110., 255.);
    m.key("V");
    m.key("Escape");
    let edited = m.env.prefs.local_play.players[0].perk_slugs.clone();
    assert!(edited[2].is_empty());
    for i in [0, 1, 3] {
        assert_eq!(edited[i], initial[i]);
    }
    m.key("X");
    m.key("Escape");
    ready(&mut m);
    assert_eq!(m.env.prefs.local_play.players[0].perk_slugs, edited);
}

#[test]
fn local_editors_keep_their_mouse_targets_when_reopened() {
    let Some(env) = env() else { return };
    let mut m = local_play(env);
    for _ in 0..2 {
        m.key("Y");
        m.at(260., 725.);
        m.frames(40, &[]);
        assert!(m.screen.view.local_slots().is_none());
        m.at(420., 390.);
        m.frames(35, &[]);
        m.key("Escape");
        m.frames(20, &[]);
        assert!(m.screen.view.local_slots().is_none(), "Back closes just the banner picker");
        m.at(550., 865.);
        m.frames(30, &[]);
        assert!(m.screen.view.local_slots().is_some(), "Cosmetics Done returns to the lineup");
        m.key("Y");
        m.at(260., 791.);
        m.frames(40, &[]);
        assert!(m.screen.view.local_slots().is_none());
        m.at(960., 676.);
        m.frames(30, &[]);
        assert!(m.screen.view.local_slots().is_some(), "Name Done returns to the lineup");
    }
    ready(&mut m);
}

#[test]
fn pad_hints_and_options_follow_the_player_opening_the_panel() {
    let Some(env) = env() else { return };
    let mut m = local_play(env);
    let press = |m: &mut Menu, button| {
        for buttons in [button, 0] {
            m.frames(1, &[MenuInput::Pad { pad: 0, player: 1, state: MenuPad { buttons, ..Default::default() } }]);
        }
    };
    assert_ne!(m.screen.view.manager.last_interaction_type[0], 0);
    press(&mut m, 8);
    press(&mut m, 1 << 13);
    press(&mut m, 1);
    assert!(m.screen.view.local_slots().is_none(), "P2 reached cosmetics by D-pad");
    assert_eq!(m.screen.view.manager.last_interaction_type[1], 0);
    m.frames(45, &[]);
    press(&mut m, 2);
    m.frames(35, &[]);
    assert!(m.screen.view.local_slots().is_some());
    m.key("Tab");
    assert_ne!(m.screen.view.manager.last_interaction_type[0], 0);
    assert!(m.screen.view.manager.get_modal("localPlayMatchSettings").is_some());
}
