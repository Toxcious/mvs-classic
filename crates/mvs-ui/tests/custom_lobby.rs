//! The custom lobby widgets on the menu bundle: each is made, ticked and painted without a panic. Needs the dev
//! store; without one each test says so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::Manager;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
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

fn shown(cls: &str, id: &str) {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, cls, id, "", ""));
    assert!(w.is_some(), "{cls} shown");
    let mut out = ElementList::default();
    for f in 0..8 {
        s.frame(&mut e.run(), &[], 1.0 + f64::from(f) / 60.0, &mut out);
    }
}

#[test]
fn the_custom_game_lobby_shows() {
    shown("WBP_CustomGame", "customGame");
}

/// A watcher never submits a pick. The last confirmed perk art stays on the loading frame, without
/// the lobby's controls. Cancel while waiting must hand a leader back to the lobby.
#[test]
fn spectator_leave_and_perk_reveal() {
    use mvs_protocol::online::{PmBegin, PmKind, QueuePlayer};
    use mvs_ui::element::Element;
    use mvs_ui::menu::online::{NetPick, OnlineCmd, OnlineEvent, PreMatchCmd, PreMatchEvent};
    use mvs_ui::menu::widgets::custom_game::{SPECTATE_CLASS, SPECTATE_MODAL};
    use mvs_ui::menu::widgets::spectate_pre_match::SpectatePreMatchStart;
    use mvs_ui::slate::Vis;

    let Some(mut e) = env() else { return };
    let begin = PmBegin {
        id: "pm".into(),
        kind: PmKind::Lobby,
        mode: None,
        team_style: 0,
        map: String::new(),
        content: None,
        players: (0..2)
            .map(|team| QueuePlayer {
                id: format!("p{team}"),
                name: format!("Player {team}"),
                team,
                ..Default::default()
            })
            .collect(),
        me: u32::try_from(mvs_protocol::match_wire::MAX_SLOTS).unwrap(),
        rematch: None,
        watcher: Some(0),
        fighters: vec![],
    };
    let show = |e: &mut Env, leader| {
        let data = serde_json::to_string(&SpectatePreMatchStart { begin: begin.clone(), leader }).unwrap();
        let mut s = e.screen();
        let modal = s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, SPECTATE_CLASS, SPECTATE_MODAL, "", &data));
        assert!(s.view.take_online_cmds().iter().any(|c| matches!(c, OnlineCmd::PreMatch(PreMatchCmd::ScreenUp))));
        (s, modal.unwrap())
    };
    let mut out = ElementList::default();
    let (mut leader, _) = show(&mut e, true);
    leader.frame(&mut e.run(), &[], 1., &mut out);
    leader.with_cx(&mut e.run(), |cx| Manager::cancel(cx, 0, true));
    assert!(leader.view.take_online_cmds().iter().any(|c| matches!(c, OnlineCmd::PreMatch(PreMatchCmd::BackToLobby))));

    let (mut guest, modal) = show(&mut e, false);
    let picks = ["finn", "taz"].map(|c| NetPick { character: c.into(), skin: String::new() }).to_vec();
    let events = &mut guest.view.session.online.events;
    events.push(OnlineEvent::PreMatch(PreMatchEvent::PlayersReady { picks, map: "map_m011".into() }));
    events.push(OnlineEvent::PreMatch(PreMatchEvent::ReadyPerks { account: "p1".into() }));
    guest.frame(&mut e.run(), &[], 1., &mut out);
    let tree = guest.view.tree();
    assert!(tree.widget(tree.find_in(modal, "LineupCount")).text.starts_with('1'));
    assert!(guest.view.session.spectator_reveal.is_none());

    let menu = e.bundle.menu.as_ref().unwrap();
    let (id, icon) = menu.perks.iter().find_map(|(id, perk)| Some((id, perk.icon.as_ref()?))).unwrap();
    let texture = e.bundle.textures.get(icon).map_or(icon.as_str(), |t| t.entry()).to_owned();
    let perks = vec![vec![], vec![String::new(), id.clone()]];
    guest.view.session.online.events = vec![OnlineEvent::PreMatch(PreMatchEvent::AllLockedPerks { perks })];
    guest.frame(&mut e.run(), &[], 1.1, &mut out);
    let tree = guest.view.tree();
    assert_eq!(tree.widget(tree.find_in(modal, "Switcher_Lobby")).vis, Vis::Collapsed);
    let reveal = guest.view.session.spectator_reveal.as_mut().expect("confirmed lineup");
    let frame = reveal.frame([1600, 900], &out).unwrap();
    assert!(
        frame.elements.iter().any(|el| matches!(&el.element, Element::Box(b) if b.texture.as_ref() == Some(&texture)))
    );
    assert!(reveal.frame([1280, 720], &out).is_none());
}

/// A player who is not ready keeps a full-colour portrait (the port's own: the build's dim
/// SetReady portrait read as a player still joining) and shows NOT READY under the name in an online
/// lobby when the row is not the leader's.
#[test]
fn a_player_who_is_not_ready_keeps_the_portrait_and_shows_a_tag() {
    use mvs_ui::element::Element;
    use mvs_ui::menu::widgets::custom_game::CustomGamePlayer;
    use mvs_ui::slate::Vis;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", ""));
    let w = w.expect("the lobby is shown");
    let mut out = ElementList::default();
    s.frame(&mut e.run(), &[], 1.0, &mut out);
    let dim = |out: &ElementList| {
        out.elements
            .iter()
            .filter(|p| {
                let tint = match &p.element {
                    Element::Box(b) => b.tint,
                    Element::Material(m) => m.tint,
                    Element::Retained(r) => r.tint,
                    _ => return false,
                };
                tint[..3].iter().all(|c| (c - 0.213542).abs() < 1e-4)
            })
            .count()
    };
    assert_eq!(dim(&out), 0, "the leader is ready");
    let rows: Vec<_> = {
        let t = s.view.tree();
        t.post_order(w).into_iter().filter(|&r| t.user_class(r) == Some("WBP_CustomGamePlayer")).collect()
    };
    let unready = s.with_cx(&mut e.run(), |cx| {
        rows.iter().copied().find(|&r| {
            cx.visit::<CustomGamePlayer, _>(r, |c, cx| {
                let Some(p) = c.player.clone() else { return false };
                // (another player leads an online lobby)
                let mut f = c.facts.clone();
                f.ready_tags = true;
                c.update_data(cx, p, "someone-else", false, false, f);
                true
            }) == Some(true)
        })
    });
    let row = unready.expect("the leader's row");
    s.frame(&mut e.run(), &[], 1.1, &mut out);
    assert_eq!(dim(&out), 0, "the portrait keeps its colour");
    let t = s.view.tree();
    let tag = t.widget(t.find_in(row, "ReadyTag"));
    assert_eq!(tag.text, mvs_ui::menu::custom_text::SLOT_NOT_READY);
    assert_ne!(tag.vis, Vis::Collapsed);
}

#[test]
fn the_custom_browser_shows() {
    shown("CustomGameBrowser", "customBrowser");
}

/// The browser leaves the lobby page's BACK out (hidden and off), and the cancel (Escape) still leaves it.
#[test]
fn the_custom_browser_has_no_back_and_the_cancel_leaves() {
    use mvs_ui::menu::input::MenuInput;
    use mvs_ui::slate::Vis;
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let w = s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, "CustomGameBrowser", "customBrowser", "", ""));
    let w = w.expect("the browser is shown");
    let mut out = ElementList::default();
    let mut t = 1.0;
    for _ in 0..8 {
        t += 1.0 / 60.0;
        s.frame(&mut e.run(), &[], t, &mut out);
    }
    let tr = s.view.tree();
    let back = tr.find_in(w, "CancelCustomGameButton");
    assert_eq!(tr.widget(back).vis, Vis::Collapsed);
    let bi = tr.find_in(back, "UI_Interactor");
    assert!(!s.view.manager.interactor(bi).unwrap().is_enabled());
    for down in [true, false] {
        t += 1.0 / 60.0;
        s.frame(
            &mut e.run(),
            &[MenuInput::Key { key: "Escape", down, repeat: false, player: 0, keyboard: 0 }],
            t,
            &mut out,
        );
    }
    for _ in 0..60 {
        t += 1.0 / 60.0;
        s.frame(&mut e.run(), &[], t, &mut out);
    }
    assert!(s.view.manager.get_modal("customBrowser").is_none(), "Escape left the browser");
}

#[test]
fn the_quick_match_settings_show() {
    shown("UI_QuickMatchSettings", "quickMatch");
}

#[test]
fn the_input_binding_modal_shows() {
    shown("UI_InputBindingModal", "inputSettings");
}

/// The page Local Play's player 2 opens follows their device: a pad's page has their own set, a keyboard's page the
/// keys of player 0's set, which every keyboard player plays with.
#[test]
fn the_input_binding_modal_opens_on_the_players_device() {
    use mvs_ui::menu::local_play_match::{Device, set_local_player_devices};
    use mvs_ui::menu::widgets::controls::input_binding::InputBindingSet;
    for (device, keyboard, set) in [(Device::Pad(0), false, 1), (Device::Kbm, true, 0), (Device::Keyboard(1), true, 0)]
    {
        let Some(mut e) = env() else { return };
        set_local_player_devices(vec![Some(Device::Pad(3)), Some(device)]);
        let mut s = e.screen();
        let got = s.with_cx(&mut e.run(), |cx| {
            let w = Manager::show_modal(cx, "UI_InputBindingModal", "inputSettings", "1", "").expect("shown");
            let page = cx.view.tree().find_in(w, "UI_PreferencesControlsRework");
            let rows = cx.view.tree().find_in(page, "Bindings");
            cx.visit::<InputBindingSet, _>(rows, |b, _| (b.keyboard_mode, b.player_index))
        });
        assert_eq!(got, Some((keyboard, set)), "{device:?}");
    }
    set_local_player_devices(vec![Some(Device::KbmPad0)]);
}
