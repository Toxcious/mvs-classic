//! The social panel on the queue's pre-match screen (UI_PreMatch FindOrCreateGlobalNavAndSocialPanel): there while
//! signed in, opened by its shortcut in place of the move list, and closed by Back without leaving the screen. Needs
//! the dev store; without one each test says so and passes.

use std::sync::Arc;

use mvs_protocol::online::QueueMode;
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::online::{PreMatchNet, QueueSetup};
use mvs_ui::menu::screens::pre_match::{self, setup::*, widget::PreMatch};
use mvs_ui::menu::widgets::social::SocialPanel;
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::slate::WidgetId;
use mvs_ui::text::{Fonts, GameText};

/// The panel's open mode after the screen came up, after its shortcut and after Back, and the pre-match's state at
/// the end; no mode where there is no panel. `queue` false: a custom game's screen.
fn modes(queue: bool) -> Option<([Option<i32>; 3], bool, i32)> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = Arc::new(Bundle::load(&store, "menu").expect("the menu bundle"));
    let mut fonts = Fonts::new(&store, &bundle).expect("the menu fonts");
    let text = Arc::new(GameText::load(&store).unwrap_or_default());
    let (mut prefs, mut bindings, mut sink, mut pointer) =
        (Settings::default(), Bindings::default(), NoSound, Pointer::default());
    let mut run = MenuRun {
        fonts: &mut fonts,
        prefs: &mut prefs,
        bindings: &mut bindings,
        sink: &mut sink,
        pointer: &mut pointer,
        lab: None,
        pause: None,
        tutorial: None,
    };
    let mut s = MenuScreen::new(MenuView::new(bundle, text, [1920, 1080]), &mut run);
    s.view.session.online.connected = true;
    let me = PreMatchPlayer { account_id: "local".into(), username: "local".into(), ..PreMatchPlayer::default() };
    let search = QueueSetup { modes: vec![QueueMode::Ffa], party: None, resume: None };
    let setup = PreMatchSetup {
        players: vec![me],
        leader: !queue,
        net: queue.then_some(PreMatchNet { queue: Some(search) }),
        ..PreMatchSetup::default()
    };
    let pm = pre_match::show(&mut s, &mut run, PreMatchStart { setup, lobby: None });
    pm.set_level(&mut s, false);
    let mut t = 1.0;
    let mut frames = |s: &mut MenuScreen, n: usize, first: &[MenuInput]| {
        for i in 0..n {
            s.frame(&mut run, if i == 0 { first } else { &[] }, t, &mut ElementList::default());
            t += 1.0 / 60.0;
        }
    };
    let panel = |s: &MenuScreen| -> Option<WidgetId> {
        let t = s.view.tree();
        t.ids().find(|&w| t.user_class(w) == Some("UI_SocialPanel") && s.view.visible_in_hierarchy(w))
    };
    let mode = |s: &mut MenuScreen| panel(s).and_then(|w| s.view.controller::<SocialPanel>(w).map(|p| p.mode));
    let key = |down| [MenuInput::Key { key: "Gamepad_FaceButton_Top", down, repeat: false, player: 0, keyboard: 0 }];
    let back = |down| [MenuInput::Key { key: "Escape", down, repeat: false, player: 0, keyboard: 0 }];
    frames(&mut s, 200, &[]);
    let rest = mode(&mut s);
    frames(&mut s, 5, &key(true));
    frames(&mut s, 60, &key(false));
    let (open, list) = (mode(&mut s), s.view.manager.get_modal("movelist").is_some());
    frames(&mut s, 5, &back(true));
    frames(&mut s, 60, &back(false));
    let state = s.view.controller::<PreMatch>(pm.widget).map(|p| p.state).expect("the pre-match is still up");
    Some(([rest, open, mode(&mut s)], list, state))
}

#[test]
fn the_queue_shows_the_social_panel_and_back_only_closes_it() {
    let Some((m, move_list, state)) = modes(true) else { return };
    assert_eq!(m, [Some(0), Some(2), Some(0)], "small, opened by the shortcut, closed by Back");
    assert!(!move_list, "the shortcut is the panel's");
    assert_eq!(state, 1, "still choosing a fighter");
}

#[test]
fn a_custom_games_screen_has_none() {
    let Some((m, _, _)) = modes(false) else { return };
    assert_eq!(m, [None; 3]);
}
