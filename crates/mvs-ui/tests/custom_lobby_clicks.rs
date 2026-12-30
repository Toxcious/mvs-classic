//! The custom lobby driven by the mouse and the keys as a player does: a click in the chat's box gives it the keys,
//! the chat's hint goes while the box has them or holds text, and each of the lobby's modals opens after another one
//! closed. Needs the dev store; without one each test says so and passes.

use std::sync::Arc;

use mvs_protocol::fighters::{LobbyMod, ModKey, ModKind};
use mvs_protocol::lobby_rules::{LobbyData, LobbyPlayer, LobbyRules, LobbyStyle};
use mvs_protocol::messages::{ClientMessage, ServerMessage};
use mvs_protocol::online::{PmBegin, PmKind};
use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::online::{
    LocalReason, OfflineWhy, OnlineCmd, OnlineEvent, OnlineLine, OnlineView, SessionLink, SessionView,
};
use mvs_ui::menu::screens::stage_select::{StageInteractors, StageSelect};
use mvs_ui::menu::widgets::controls::bar_buttons::P_ID;
use mvs_ui::menu::widgets::controls::drop_menu::DropMenu;
use mvs_ui::menu::{Manager, MenuInput, MenuScreen, MenuView, NoSound};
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
}

const SIZE: [u32; 2] = [1920, 1080];

/// The menu's size: `STAGE_SELECT_SIZE=<w>x<h>` for the stage select screen's picture, else `SIZE`.
fn view_size() -> [u32; 2] {
    let size = std::env::var("STAGE_SELECT_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some([w.parse().ok()?, h.parse().ok()?])
    });
    size.unwrap_or(SIZE)
}

fn me() -> LobbyPlayer {
    LobbyPlayer {
        account_id: "local".into(),
        username: "Tester".into(),
        is_bot: false,
        character: "shaggy".into(),
        skin: String::new(),
        difficulty: 0,
        icon: String::new(),
        sits_out: false,
    }
}

/// The lobby a new session answers with: this player alone, its leader.
fn started() -> OnlineEvent {
    let data = LobbyData { leader_id: "local".into(), teams: vec![vec![me()], Vec::new()], ..LobbyRules::new().data() };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: "started".into(), data, who: None }))
}

fn online(events: Vec<OnlineEvent>) -> OnlineView {
    let session = SessionView {
        code: "L1".into(),
        me: "local".into(),
        host: false,
        chosen: true,
        lobby: None,
        queued: false,
        link: Some(SessionLink::Relay),
        mods: Default::default(),
        more_mods: false,
    };
    OnlineView {
        connected: true,
        can_join: true,
        me: "local".into(),
        name: "Tester".into(),
        session: Some(session),
        events,
        ..OnlineView::default()
    }
}

struct Lobby {
    env: Env,
    screen: MenuScreen,
    out: ElementList,
    /// The frames of the menu's clock.
    n: u32,
    /// Online play's clock (`OnlineView::now`), ms: it runs with the frames and on when the menu's clock starts again.
    online_ms: f64,
}

impl Lobby {
    /// The custom game over an online lobby (so it has its chat), a second of frames after it is up.
    fn new(env: Option<Env>) -> Option<Lobby> {
        Some(Lobby::open(env?, 0.0, vec![OnlineEvent::Opened, started()]))
    }

    /// The custom game shown on a new menu (its clock starts) with online play's clock at `online_ms`, a second of
    /// frames after it is up; `events`: the session's first.
    fn open(mut env: Env, online_ms: f64, events: Vec<OnlineEvent>) -> Lobby {
        let view = MenuView::new(env.bundle.clone(), env.text.clone(), view_size());
        let mut screen = MenuScreen::new(view, &mut env.run());
        // (the app's scroll bars: a scroll box takes the wheel)
        screen.view.set_parts(
            Box::new(mvs_ui::menu::scroll::ScrollBars::new(env.bundle.clone())),
            Box::new(mvs_ui::menu::rich_text::RichTexts::new(env.bundle.clone())),
        );
        screen.view.session.online = online(Vec::new());
        screen.with_cx(&mut env.run(), |cx| Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", ""));
        let mut l = Lobby { env, screen, out: ElementList::default(), n: 0, online_ms };
        l.screen.view.session.online = online(events);
        l.frames(60, &[]);
        l
    }

    fn frames(&mut self, count: u32, input: &[MenuInput]) {
        for i in 0..count {
            self.n += 1;
            let now = 1.0 + f64::from(self.n) / 60.0;
            let input = if i == 0 { input } else { &[] };
            self.online_ms += 1000.0 / 60.0;
            self.screen.view.session.online.now = self.online_ms;
            self.screen.frame(&mut self.env.run(), input, now, &mut self.out);
            // (the server's messages come once)
            self.screen.view.session.online.events.clear();
        }
    }

    /// The widget `name` under the modal `id`.
    fn find(&self, id: &str, name: &str) -> WidgetId {
        let v = &self.screen.view;
        let m = v.manager.get_modal(id).unwrap_or_else(|| panic!("the modal {id} is up"));
        v.tree().find_in(m, name)
    }

    /// The centre of `w` as last painted, in device pixels.
    fn centre(&self, w: WidgetId) -> (f64, f64) {
        let p = self.screen.view.tree().painted(w).expect("painted");
        let (x, y) = (p.size[0] / 2.0, p.size[1] / 2.0);
        let m = p.transform;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    /// A left click at the centre of `w`: a move, the button down, the button up, a few frames apart.
    fn click(&mut self, w: WidgetId) {
        let (x, y) = self.centre(w);
        self.frames(3, &[MenuInput::MouseMove { x, y }]);
        self.frames(3, &[MenuInput::MouseButton { button: 0, down: true }]);
        self.frames(10, &[MenuInput::MouseButton { button: 0, down: false }]);
    }

    fn key(&mut self, key: &'static str) {
        self.frames(2, &[MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(10, &[MenuInput::Key { key, down: false, repeat: false, player: 0, keyboard: 0 }]);
    }

    fn up(&self, id: &str) -> bool {
        self.screen.view.manager.get_modal(id).is_some()
    }

    fn chat_box(&self) -> WidgetId {
        let input = self.screen.view.tree().find_in(self.find("customGame", "LobbyChatInputRow"), "UI_TextInput");
        self.screen.view.tree().find_in(input, "TextBox")
    }

    fn typing(&self) -> bool {
        self.screen.view.has_keyboard_focus(self.chat_box())
    }

    /// A line typed in the chat's box and committed with Enter.
    fn say(&mut self, line: &str) {
        if !self.typing() {
            self.key("Enter");
        }
        self.frames(2, &line.chars().map(MenuInput::Char).collect::<Vec<_>>());
        self.key("Enter");
    }

    /// The chat lines the page sent since the last call.
    fn chat_sent(&mut self) -> Vec<String> {
        let sent = self.screen.view.take_online_cmds().into_iter().filter_map(|c| match c {
            OnlineCmd::Send(m) => match *m {
                ClientMessage::Chat { text, .. } => Some(text),
                _ => None,
            },
            _ => None,
        });
        sent.collect()
    }

    fn hint_shown(&self) -> bool {
        self.screen.view.tree().widget(self.find("customGame", "LobbyChatHint")).vis != Vis::Collapsed
    }
}

#[test]
fn a_click_in_the_chat_box_gives_it_the_keys() {
    let Some(mut l) = Lobby::new(env()) else { return };
    assert!(!l.typing(), "the chat box starts without the keys");
    let b = l.chat_box();
    l.click(b);
    assert!(l.typing(), "the clicked chat box has the keys");
    assert!(!l.hint_shown(), "the hint goes with the click");
    l.frames(5, &[MenuInput::Char('h'), MenuInput::Char('i')]);
    let tb = l.chat_box();
    let text = l.screen.view.tree().widget(tb).children[0];
    assert_eq!(l.screen.view.tree().widget(text).text, "hi", "the keys typed go in the clicked box");
}

#[test]
fn the_chat_hint_shows_only_on_an_empty_box_without_the_keys() {
    let Some(mut l) = Lobby::new(env()) else { return };
    assert!(l.hint_shown(), "the hint is up at first");
    l.key("Enter");
    assert!(l.typing(), "Enter opens the chat");
    assert!(!l.hint_shown(), "the hint goes while the box has the keys");
    l.frames(1, &[MenuInput::Char('h'), MenuInput::Char('i')]);
    l.frames(5, &[]);
    l.key("Escape");
    assert!(!l.typing(), "Escape leaves the box");
    assert!(!l.hint_shown(), "the hint stays off over the text");
    l.key("Enter");
    l.frames(1, &[MenuInput::Key { key: "BackSpace", down: true, repeat: false, player: 0, keyboard: 0 }]);
    l.frames(1, &[MenuInput::Key { key: "BackSpace", down: false, repeat: false, player: 0, keyboard: 0 }]);
    l.frames(1, &[MenuInput::Key { key: "BackSpace", down: true, repeat: false, player: 0, keyboard: 0 }]);
    l.frames(5, &[MenuInput::Key { key: "BackSpace", down: false, repeat: false, player: 0, keyboard: 0 }]);
    l.key("Escape");
    assert!(!l.typing(), "Escape leaves the box");
    assert!(l.hint_shown(), "the hint is back on the empty box without the keys");
}

fn invite(code: &str) -> OnlineEvent {
    OnlineEvent::Invited(mvs_ui::menu::online::LobbyInvite {
        kind: mvs_net::service::api::InviteKind::Custom,
        lobby: code.into(),
        from_id: "host".into(),
        from_name: "Host".into(),
    })
}

impl Lobby {
    fn open_invite_list(&mut self) {
        let team = self.find("customGame", "WBP_CustomGameTeam_1");
        let t = self.screen.view.tree();
        let button = t.find_in(t.find_in(team, "EmptySlot1"), "btn_InvitePlayer");
        self.click(button);
        assert!(self.up("socialInvite"));
    }

    fn select_spectator(&mut self) {
        use mvs_ui::menu::online::OnlinePlayer;
        let grid = self.find("customGame", "SpectatorHorizontalBox");
        let t = self.screen.view.tree();
        let add = t.find_in(t.widget(grid).children[1], "Button_AddPlayer");
        self.click(add);
        assert!(self.up("socialInvite"));
        let icons = mvs_ui::menu::hydra::cosmetics_in(&self.env.bundle);
        self.screen.view.session.online.listed = ["Summer", "Comet", "Pixie", "Dash"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| OnlinePlayer {
                id: name.into(),
                name: name.into(),
                present: true,
                icon: icons
                    .as_ref()
                    .and_then(|c| c.profile_icon.get(i))
                    .map(|item| mvs_ui::menu::lobby::loadout::asset_name(&item.path).to_owned())
                    .unwrap_or_default(),
                ..Default::default()
            })
            .collect();
        self.frames(30, &[]);
        let list = self.find("socialInvite", "UI_SocialList_friends");
        let t = self.screen.view.tree();
        let row = t.widget(t.find_in(list, "container")).children[1];
        self.click(t.find_in(row, "WatchCheck"));
    }

    fn home(mut env: Env) -> Lobby {
        env.prefs.profile.name = "Tester".into();
        let view = MenuView::new(env.bundle.clone(), env.text.clone(), view_size());
        let mut screen = MenuScreen::new(view, &mut env.run());
        screen.view.session.online = OnlineView { session: None, ..online(Vec::new()) };
        screen.with_cx(&mut env.run(), |cx| MenuView::add(cx, "UI_MainMenu"));
        Lobby { env, screen, out: ElementList::default(), n: 0, online_ms: 0.0 }
    }

    fn change_screen(&mut self, home: bool) {
        self.screen.remove(&mut self.env.run());
        let mut view = MenuView::new(self.env.bundle.clone(), self.env.text.clone(), view_size());
        view.session = std::mem::take(&mut self.screen.view.session);
        self.screen = MenuScreen::new(view, &mut self.env.run());
        self.n = 0;
        if home {
            self.screen.with_cx(&mut self.env.run(), |cx| MenuView::add(cx, "UI_MainMenu"));
        }
    }

    fn accept_invite(&mut self, code: &str) {
        let notes = self.screen.view.manager.notifications_shown();
        assert_eq!(notes.len(), 1, "one invite is on screen");
        let button = self.screen.view.tree().find_in(notes[0], "buttonAction1");
        assert!(self.screen.view.manager.handle_input);
        self.click(button);
        self.frames(24, &[]);
        let cmds = self.screen.view.take_online_cmds();
        assert!(cmds.contains(&OnlineCmd::Open(mvs_net::service::api::SessionTarget::Join(code.into()))), "{cmds:?}");
        assert!(self.up("customGame"));
    }
}

#[test]
fn the_lobby_invite_button_sends_the_selected_player_the_room_code() {
    use mvs_ui::menu::online::OnlinePlayer;
    let Some(mut l) = Lobby::new(env()) else { return };
    l.open_invite_list();
    l.screen.view.session.online.listed =
        vec![OnlinePlayer { id: "guest".into(), name: "Guest".into(), present: true, ..Default::default() }];
    l.frames(30, &[]);
    let list = l.find("socialInvite", "UI_SocialList_friends");
    let t = l.screen.view.tree();
    let row = t.widget(t.find_in(list, "container")).children[0];
    l.click(row);
    let send = l.find("socialInvite", "buttonInvite");
    assert!(l.takes_clicks(send), "selecting a guest enables Invite");
    l.click(send);
    l.frames(20, &[]);
    assert!(!l.up("socialInvite"));
    let cmds = l.screen.view.take_online_cmds();
    let grant = ClientMessage::LobbyInvite { id: "guest".into(), spectator: false };
    assert!(cmds.contains(&OnlineCmd::Send(Box::new(grant))), "{cmds:?}");
    assert!(cmds.contains(&OnlineCmd::Invite { to: "guest".into() }), "{cmds:?}");
}

/// A spectator seat opens a distinct picker. A roster refresh must keep its selection on the same account
/// and the resulting invitation must specify a spectator seat.
#[test]
fn an_invitation_to_watch_keeps_the_selected_spectator_through_a_refresh() {
    use mvs_ui::menu::custom_text::seats;
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events =
        vec![lobby_of("spec1", vec![vec![spectator(1)], vec![spectator(2)]], vec![me()], &[])];
    l.frames(20, &[]);
    assert!(l.shown("Btn_StartMatch") && !l.start_on());
    l.select_spectator();
    l.screen.view.session.online.listed.swap(0, 1);
    l.frames(10, &[]);
    let send = l.find("socialInvite", "buttonInvite");
    let t = l.screen.view.tree();
    assert_eq!(t.widget(l.find("socialInvite", "TextBlock_219")).text, seats::INVITE_TO_WATCH);
    assert_eq!(t.widget(t.find_in(send, "label")).text, seats::invite(1));
    assert!(l.takes_clicks(send));
    l.click(send);
    l.frames(20, &[]);
    assert!(!l.up("socialInvite"));
    let cmds = l.screen.view.take_online_cmds();
    let grant = ClientMessage::LobbyInvite { id: "Comet".into(), spectator: true };
    assert!(cmds.contains(&OnlineCmd::Send(Box::new(grant))), "{cmds:?}");
    assert!(cmds.contains(&OnlineCmd::Invite { to: "Comet".into() }), "{cmds:?}");
    l.screen.view.session.online.events =
        vec![lobby_of("spec1", vec![vec![spectator(1)], vec![me()]], vec![spectator(2)], &[])];
    l.frames(20, &[]);
    assert!(l.shown("Btn_StartMatch") && l.start_on());
}

#[test]
fn a_custom_invite_from_an_unlisted_player_shows_their_name_and_joins() {
    let Some(e) = env() else { return };
    let mut l = Lobby::home(e);
    l.screen.view.session.online.events = vec![invite("XYZ123"), invite("ABC123")];
    l.frames(100, &[]); // past the home screen's input lock
    let note = l.screen.view.manager.notifications_shown()[0];
    let t = l.screen.view.tree();
    let row = t.find_in(note, "UI_SocialPlayer");
    let name = t.widget(t.find_in(row, "username")).text.clone();
    l.accept_invite("ABC123");
    assert_eq!(name, "Host");
}

#[test]
fn a_custom_invite_survives_a_screen_change_and_a_new_menu_clock() {
    let Some(e) = env() else { return };
    let mut l = Lobby::home(e);
    l.n = 60 * 120;
    l.screen.view.session.online.events = vec![invite("OLD123"), invite("OLD123")];
    l.frames(60, &[]);
    assert_eq!(l.screen.view.manager.notifications_shown().len(), 1);
    l.change_screen(false);
    l.online_ms += 60_000.0;
    l.screen.view.session.online.events = vec![invite("NEW123")];
    l.frames(1, &[]);
    l.change_screen(true);
    l.frames(100, &[]);
    l.accept_invite("NEW123");
}

#[test]
fn a_custom_invite_closes_the_previous_rooms_dialogs() {
    for dialog in ["socialInvite", "mapSelector", "leave"] {
        let Some(e) = env() else { return };
        let mut l = Lobby::home(e);
        l.frames(30, &[]);
        l.screen.with_cx(&mut l.env.run(), |cx| Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", ""));
        let mut state = started();
        if dialog == "leave"
            && let OnlineEvent::Server(msg) = &mut state
            && let ServerMessage::LobbyState { data, .. } = msg.as_mut()
        {
            data.teams[1].push(LobbyPlayer { account_id: "other".into(), username: "Other".into(), ..me() });
        }
        l.screen.view.session.online = online(vec![OnlineEvent::Opened, state]);
        l.frames(60, &[]);
        match dialog {
            "socialInvite" => l.open_invite_list(),
            "mapSelector" => {
                let b = l.find("customGame", "SelectMapsButton");
                l.click(b);
                assert!(l.up(dialog));
            }
            _ => {
                let b = l.find("customGame", "CancelCustomGameButton");
                l.click(b);
                assert!(Manager::is_dialog_active(&mut l.screen.view));
            }
        }
        l.screen.view.session.online.events = vec![invite("ABC123")];
        l.frames(60, &[]);
        l.accept_invite("ABC123");
        assert!(!l.up(dialog), "{dialog} went with the old room");
        assert!(!Manager::is_dialog_active(&mut l.screen.view));
    }
}

#[test]
fn a_click_on_the_social_tab_opens_the_panel() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let panel = l.find("customGame", "UI_SocialPanel_CustomGame");
    let (tab, small) = {
        let t = l.screen.view.tree();
        (t.find_in(panel, "hoverBox"), t.find_in(panel, "headerSmall"))
    };
    assert_ne!(l.screen.view.tree().widget(small).vis, Vis::Collapsed, "the panel starts small");
    l.click(tab);
    // (the page over the panel took this click while the slot's ZOrder 1 was not kept, and the panel had no context)
    assert_eq!(l.screen.view.tree().widget(small).vis, Vis::Collapsed, "the clicked tab opens the panel");
}

impl Lobby {
    fn scroll_settings(&mut self, offset: f64) {
        let sb = self.find("customGameSettings", "SettingsScroll");
        mvs_ui::menu::scroll::set_scroll_offset(self.screen.view.tree_mut(), sb, offset);
        self.frames(30, &[]);
    }

    fn settings_board(&self) -> WidgetId {
        self.find("customGameSettings", "RoomBoard")
    }

    fn settings_text(&self) -> Vec<WidgetId> {
        let t = self.screen.view.tree();
        t.post_order(self.settings_board())
            .into_iter()
            .filter(|&w| t.widget(w).name == "RoomText" && t.painted(w).is_some())
            .collect()
    }

    fn open_mods(&mut self) {
        self.click(self.find("customGame", "LobbySettingsButton"));
        self.click(self.setting("MODS"));
        self.frames(30, &[]);
    }

    fn setting(&self, name: &str) -> WidgetId {
        let t = self.screen.view.tree();
        self.settings_text()
            .into_iter()
            .filter(|&w| t.widget(w).text.eq_ignore_ascii_case(name))
            .min_by(|&a, &b| self.centre(a).0.total_cmp(&self.centre(b).0))
            .unwrap_or_else(|| panic!("no visible setting {name}"))
    }

    // The label, then the closest matching control to its right on the same line.
    fn change_setting(&mut self, label: &str, choice: &str) {
        let (x, y) = self.centre(self.setting(label));
        let button = self
            .settings_text()
            .into_iter()
            .filter(|&w| self.screen.view.tree().widget(w).text.eq_ignore_ascii_case(choice))
            .filter(|&w| {
                let (u, v) = self.centre(w);
                u > x && (v - y).abs() < 3.
            })
            .min_by(|&a, &b| self.centre(a).0.total_cmp(&self.centre(b).0))
            .unwrap_or_else(|| panic!("no {choice} beside {label}"));
        self.click(button);
    }
}

fn left_right(l: &Lobby, w: WidgetId) -> Option<(f64, f64)> {
    let p = l.screen.view.tree().painted(w)?;
    let m = p.transform;
    Some((m[4], m[0] * p.size[0] + m[4]))
}

fn top_bottom(l: &Lobby, w: WidgetId) -> Option<(f64, f64)> {
    let p = l.screen.view.tree().painted(w)?;
    let m = p.transform;
    let (a, b) = (m[5], m[3] * p.size[1] + m[5]);
    Some((a.min(b), a.max(b)))
}

#[test]
fn room_settings_sidebar_steps_back_one_screen_at_a_time() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let nav = l.find("customGame", "WBP_GlobalNav_CustomGame");
    let icon = l.screen.view.tree().find_in(nav, "SettingsTab");
    let back = l.screen.view.tree().find_in(nav, "QuitButton");
    l.click(l.find("customGame", "LobbySettingsButton"));
    assert!(l.up("customGameSettings"));
    let v = &l.screen.view;
    let gear = v.tree().find_in(icon, "UI_Interactor");
    assert_eq!(v.manager.interactor(gear).unwrap().context, v.manager.get_current_context(0));
    l.click(icon);
    assert!(l.up("settings"), "the gear opens global settings");
    assert!(l.up("customGameSettings") && l.up("customGame"));
    l.frames(30, &[]);
    l.click(back);
    l.frames(30, &[]);
    assert!(!l.up("settings") && l.up("customGameSettings") && l.up("customGame"));
    l.click(back);
    l.frames(30, &[]);
    assert!(!l.up("customGameSettings") && l.up("customGame"));
    assert!(l.screen.view.visible_in_hierarchy(l.find("customGame", "LobbyChat")));
    l.click(icon);
    assert!(l.up("settings"), "the lobby sidebar is still active after returning");
}

#[test]
fn the_room_settings_lists_stay_on_screen() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let nav = l.find("customGame", "WBP_GlobalNav_CustomGame");
    let icon = l.screen.view.tree().find_in(nav, "SettingsTab");
    let sidebar = left_right(&l, icon).expect("the lobby sidebar is visible");
    let b = l.find("customGame", "LobbySettingsButton");
    let header = top_bottom(&l, b).expect("the header is visible");
    l.click(b);
    assert!(l.up("customGameSettings"));
    for tab in ["MATCH", "FIGHTERS", "MUTATORS", "CHAOS WHEEL", "OVERVIEW"] {
        l.click(l.setting(tab));
        let board = l.settings_board();
        let v = &l.screen.view;
        assert!(v.visible_in_hierarchy(icon) && v.visible_in_hierarchy(b), "{tab} keeps the lobby navigation");
        assert_eq!(left_right(&l, icon), Some(sidebar));
        assert_eq!(top_bottom(&l, b), Some(header));
        assert!(!v.visible_in_hierarchy(l.find("customGame", "HorizontalBox_281")), "the lobby body is hidden");
        assert!(top_bottom(&l, l.setting("OVERVIEW")).unwrap().0 > header.1, "the tabs clear the header");
        for w in v.tree().post_order(board) {
            if v.tree().widget(w).name == "RoomFill"
                && let Some((x, _)) = left_right(&l, w)
            {
                assert!(x >= sidebar.1 - 1., "{tab} overlaps the sidebar at {x}, sidebar {sidebar:?}");
            }
        }
        let (top, bottom) = top_bottom(&l, board).unwrap();
        let (left, right) = left_right(&l, board).unwrap();
        let [w, h] = view_size();
        assert!(top >= 0. && bottom <= f64::from(h) && left >= 0. && right <= f64::from(w), "{tab}");
        let mut count = 0;
        let sb = l.find("customGameSettings", "SettingsScroll");
        let (start, end) = top_bottom(&l, sb).unwrap();
        assert!(top < start && end < bottom);
        let rows = l.screen.view.tree().post_order(sb);
        for id in l.settings_text() {
            let (x, y) = l.centre(id);
            assert!(
                (rows.contains(&id) || (top..bottom).contains(&y)) && (left..right).contains(&x),
                "{tab}: {x}, {y}"
            );
            count += 1;
        }
        assert!(count > 10, "{tab} paints its contents");
    }
    l.click(b);
    l.frames(30, &[]);
    assert!(!l.up("customGameSettings") && l.up("customGame"), "the same header button returns to the lobby");
    assert!(l.screen.view.visible_in_hierarchy(l.find("customGame", "LobbyChat")));
}

#[test]
fn each_lobby_modal_opens_after_another_closed() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let close = |l: &mut Lobby, id: &str| {
        let b = l.setting("DONE");
        l.click(b);
        assert!(!l.up(id), "{id} closed by its button");
    };
    let maps = |l: &mut Lobby| {
        let b = l.find("customGame", "SelectMapsButton");
        l.click(b);
        assert!(l.up("mapSelector"), "Select Maps opens the stage select screen");
        let b = l.stages().back;
        l.click(b);
        assert!(!l.up("mapSelector"), "the stage select screen closed by its Back");
    };
    // Room Settings, then Select Maps, then Room Settings again
    let b = l.find("customGame", "LobbySettingsButton");
    l.click(b);
    assert!(l.up("customGameSettings"), "the room settings open");
    close(&mut l, "customGameSettings");
    maps(&mut l);
    let b = l.find("customGame", "LobbySettingsButton");
    l.click(b);
    assert!(l.up("customGameSettings"), "the room settings open again");
}

/// Two profile icons of the catalogue that have a picture and are not the empty icon's stand-in (the gizmo icon
/// SetDefaultProfileIcon replaces): their asset names and their pictures.
fn two_icons(e: &Env) -> Option<[(String, String, String); 2]> {
    let c = mvs_ui::menu::hydra::cosmetics_in(&e.bundle)?;
    let mut it = c.profile_icon.iter().filter_map(|i| {
        let tex = mvs_ui::menu::hydra::picture_name(i.icon.as_deref()?)?;
        (!i.slug.eq_ignore_ascii_case("profile_icon_amb_gre_gizmo_1") && e.bundle.textures.contains_key(&tex))
            .then(|| (i.slug.clone(), i.path.clone(), tex))
    });
    Some([it.next()?, it.nth(3)?])
}

/// The picture of the IconButton in the player row titled `name`.
fn row_icon(l: &Lobby, name: &str) -> Option<String> {
    let t = l.screen.view.tree();
    let m = l.screen.view.manager.get_modal("customGame")?;
    let title = t.post_order(m).into_iter().find(|&w| t.widget(w).name == "PlayerTitle" && t.widget(w).text == name)?;
    let mut w = t.widget(title).parent;
    while let Some(x) = w {
        if let Some(b) = t.find_opt(x, "IconButton") {
            return t.widget(t.find_in(b, "iconImage")).tex.clone();
        }
        w = t.widget(x).parent;
    }
    None
}

#[test]
fn the_lobby_rows_show_the_players_profile_icons() {
    let Some(mut e) = env() else { return };
    let Some([(slug, path, mine), (_, other_path, other)]) = two_icons(&e) else {
        eprintln!("no profile icon catalogue in the menu bundle: skipped");
        return;
    };
    e.prefs.hydra.profile_icon = mvs_settings::AssetRef { slug, path };
    let Some(mut l) = Lobby::new(Some(e)) else { return };
    // another player joins with the icon the server hands on (its asset name)
    let asset = mvs_ui::menu::lobby::loadout::asset_name(&other_path).to_string();
    let velma = LobbyPlayer { account_id: "velma".into(), username: "Velma".into(), icon: asset, ..me() };
    let data =
        LobbyData { leader_id: "local".into(), teams: vec![vec![me()], vec![velma]], ..LobbyRules::new().data() };
    l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
        id: "L1".into(),
        ev: "teams".into(),
        data,
        who: None,
    }))];
    l.frames(30, &[]);
    assert_eq!(row_icon(&l, "Tester").as_deref(), Some(mine.as_str()), "the own row shows the stored icon");
    assert_eq!(row_icon(&l, "Velma").as_deref(), Some(other.as_str()), "another's row shows the icon it carries");
}

/// The lobby and its chat budget are kept across a match, and the menu after the match has a clock that starts
/// again: the budget is timed by online play's clock, so a line still goes out there.
#[test]
fn the_chat_sends_in_the_lobby_come_back_to_after_a_match() {
    let Some(mut l) = Lobby::new(env()) else { return };
    // ten minutes in the lobby, then a line
    l.n += 60 * 600;
    l.online_ms += 600_000.0;
    l.say("one");
    assert_eq!(l.chat_sent(), ["one"]);
    // the match starts: the page hands the lobby on, kept for the menu after the match
    let pm = PmBegin {
        content: None,
        id: "pm1".into(),
        kind: PmKind::Lobby,
        mode: None,
        team_style: 0,
        map: String::new(),
        players: Vec::new(),
        me: 0,
        rematch: None,
        watcher: None,
        fighters: Vec::new(),
    };
    l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::PmBegin(pm)))];
    l.frames(90, &[]);
    assert!(!l.up("customGame"), "the lobby's page went with the match's start");
    // the menu after a two minute match: a new screen, its clock at the start again
    let Lobby { env, online_ms, .. } = l;
    let mut l = Lobby::open(env, online_ms + 120_000.0, Vec::new());
    l.say("two");
    assert_eq!(l.chat_sent(), ["two"]);
}

/// A line typed past the chat box's width stays in the box: the text is cut to the box and scrolled left so its end
/// (the caret) is in view; the caret is drawn.
#[test]
fn a_long_chat_line_stays_in_its_box() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.key("Enter");
    assert!(l.typing(), "Enter opens the chat");
    let line = "W".repeat(80);
    l.frames(2, &line.chars().map(MenuInput::Char).collect::<Vec<_>>());
    let tb = l.chat_box();
    let t = l.screen.view.tree();
    let text = t.widget(tb).children[0];
    assert_eq!(t.widget(text).caret, line.chars().count() as i32, "the caret is at the end of the text");
    let boxp = t.painted(tb).expect("the box painted");
    let textp = t.painted(text).expect("the text painted");
    let left = boxp.transform[4];
    let right = left + boxp.size[0] * boxp.transform[0];
    assert!(textp.transform[4] < left, "the text is scrolled left");
    // every element of the text is cut to the box
    let cut: Vec<_> = l
        .out
        .elements
        .iter()
        .filter(|p| matches!(&p.element, mvs_ui::element::Element::Text(e) if e.geometry.transform[4] == textp.transform[4]))
        .collect();
    assert!(!cut.is_empty(), "the text is drawn");
    for p in cut {
        let c = p.clip.expect("a clip");
        assert!(c[0] >= left - 0.5 && c[2] <= right + 0.5, "clip {c:?} in the box {left}..{right}");
    }
    l.key("Escape");
    assert_eq!(l.screen.view.tree().widget(text).caret, -1, "no caret without the keys");
}

/// The lobby's chat drawn to a PNG for a look (`LOBBY_CHAT_SHOT=<file.png> cargo test --test all
/// custom_lobby_clicks:: --
/// --ignored`): another player's line with emoji in the log and a long line with emoji being typed.
#[test]
#[ignore]
fn draw_the_lobby_chat() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let out = std::env::var("LOBBY_CHAT_SHOT").unwrap_or_else(|_| "lobby_chat.png".into());
    let velma = LobbyPlayer { account_id: "velma".into(), username: "Velma".into(), ..me() };
    let data =
        LobbyData { leader_id: "local".into(), teams: vec![vec![me()], vec![velma]], ..LobbyRules::new().data() };
    l.screen.view.session.online.events = vec![
        OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
            id: "L1".into(),
            ev: "teams".into(),
            data,
            who: None,
        })),
        OnlineEvent::Server(Box::new(ServerMessage::Chat {
            from: "velma".into(),
            to: mvs_protocol::messages::ChatTo::Lobby,
            text: "gg \u{1F600}\u{1F525} one more? \u{1F44D}\u{1F3FD} \u{2764}\u{FE0F} \u{1F1FA}\u{1F1F8}".into(),
        })),
    ];
    l.frames(30, &[]);
    l.key("Enter");
    let typed: Vec<MenuInput> =
        "SURE \u{1F602} BUT THIS TIME I AM PICKING A FIGHTER YOU HAVE NEVER SEEN ME PLAY BEFORE \u{1F60E}"
            .chars()
            .map(MenuInput::Char)
            .collect();
    l.frames(2, &typed);
    l.frames(1, &[]);
    draw(&mut l, &out);
}

/// The lobby screen as last painted, drawn to the PNG `out`.
fn draw(l: &mut Lobby, out: &str) {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    let gpu = Gpu::new(None, false).unwrap();
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let assets = mvs_render::Assets::open(store, &gpu).unwrap();
    let [w, h] = SIZE;
    let black = [0u8, 0, 0, 0xff].repeat((w * h) as usize);
    let target = gpu
        .texture(
            &TexDesc {
                kind: TexKind::D2,
                size: [w, h, 1],
                mips: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                views: TexViews { srv: true, rtv: true, ..Default::default() },
            },
            &[Subresource { data: &black, row_pitch: w * 4, slice_pitch: 0 }],
        )
        .unwrap();
    let mut ui = mvs_ui::element::Ui::new(&gpu, &assets).unwrap();
    ui.time = Some(1.0 + f64::from(l.n) / 60.0);
    ui.draw(&gpu, &assets, &mut l.env.fonts, &l.out, &target).unwrap();
    let px = gpu.read_texture(&target).unwrap();
    mvs_render::image::write_png(std::path::Path::new(out), w, h, &px).unwrap();
    eprintln!("{} elements, {out}", l.out.elements.len());
}

/// The lobby leader sees a new report when two other players take seats.
fn mods_lobby(l: &mut Lobby, mods: Vec<LobbyMod>, guest: &str) {
    mods_state(l, mods, guest, "local", Vec::new());
}

fn mods_state(l: &mut Lobby, mods: Vec<LobbyMod>, guest: &str, leader: &str, disabled_mods: Vec<ModKey>) {
    l.screen.view.session.online.session.as_mut().unwrap().mods = mods.into();
    mods_seats(l, guest, leader, disabled_mods);
}

fn mods_seats(l: &mut Lobby, guest: &str, leader: &str, disabled_mods: Vec<ModKey>) {
    let human = |id: &str, name: &str| LobbyPlayer { account_id: id.into(), username: name.into(), ..me() };
    let teams = vec![vec![me(), human("mid", "MiddleName_22")], vec![human("rob", guest), bot(1)]];
    let data = LobbyData {
        leader_id: leader.into(),
        teams,
        spectators: vec![spectator(1)],
        disabled_mods,
        ..LobbyRules::new().data()
    };
    settings_echo(l, data);
}

fn settings_echo(l: &mut Lobby, data: LobbyData) {
    l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
        id: "L1".into(),
        ev: "options".into(),
        data,
        who: None,
    }))];
    l.frames(30, &[]);
}

fn lobby_mod(kind: ModKind, id: &str, name: &str) -> LobbyMod {
    LobbyMod { kind, id: id.into(), name: name.into(), ..Default::default() }
}

fn mods() -> Vec<LobbyMod> {
    vec![
        lobby_mod(ModKind::Fighter, "mod.example.comet", "Comet"),
        lobby_mod(ModKind::Fighter, "mod.example.ember", "Ember"),
        lobby_mod(ModKind::Fighter, "mod.example.nova", "Nova"),
        lobby_mod(ModKind::Stage, "map_stage_landing", "Landing"),
        lobby_mod(ModKind::Stage, "map_custom_moonbridge", "Moonbridge"),
        lobby_mod(ModKind::Stage, "map_stage_switchyard", "Switchyard"),
        lobby_mod(ModKind::Rule, "low_gravity", "Low Gravity"),
        lobby_mod(ModKind::Rule, "meteor", "Meteor Shower"),
    ]
}

/// Include rows outside the viewport. The board draws each row's text from left to right.
fn mod_labels(l: &Lobby) -> Vec<WidgetId> {
    let t = l.screen.view.tree();
    t.post_order(l.find("customGameSettings", "SettingsScroll"))
        .into_iter()
        .filter(|&w| t.widget(w).name == "RoomText")
        .collect()
}

fn mod_order(l: &Lobby) -> Vec<String> {
    let t = l.screen.view.tree();
    let mods = &l.screen.view.session.online.session.as_ref().unwrap().mods;
    let mut order = Vec::new();
    for w in mod_labels(l) {
        let label = &t.widget(w).text;
        if ["MATCH POOL ", "OFF FOR THIS LOBBY ", "BLOCKED "].iter().any(|prefix| label.starts_with(prefix)) {
            order.push(label.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if mods.iter().any(|m| m.name == *label) {
            order.push(label.clone());
        }
    }
    order
}

fn mod_details<'a>(l: &'a Lobby, name: &str) -> [&'a str; 3] {
    let t = l.screen.view.tree();
    let labels = mod_labels(l);
    let at = labels.iter().position(|&w| t.widget(w).text == name).unwrap_or_else(|| panic!("missing mod {name}"));
    std::array::from_fn(|i| t.widget(labels[at + i + 1]).text.as_str())
}

fn hover_first_mod(l: &mut Lobby) {
    let t = l.screen.view.tree();
    let off = mod_labels(l).into_iter().find(|&w| t.widget(w).text.eq_ignore_ascii_case("Off")).expect("first switch");
    let (x, y) = l.centre(off);
    l.frames(3, &[MenuInput::MouseMove { x, y }]);
}

fn focused_mod(l: &Lobby, name: &str) -> WidgetId {
    let hit = l.screen.view.manager.get_currently_focused(0).expect("a mod switch has focus");
    let (_, y) = l.centre(hit);
    let (left, row) = l.centre(l.setting(name));
    assert!(l.centre(hit).0 > left && (row - y).abs() < 3., "focus at {y} should follow {name} at {row}");
    hit
}

#[test]
fn the_lobby_mods_page_follows_the_players_and_their_versions() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let has_mods = |l: &Lobby| l.settings_text().iter().any(|&w| l.screen.view.tree().widget(w).text == "MODS");
    mods_lobby(&mut l, Vec::new(), "Rob");
    l.click(l.find("customGame", "LobbySettingsButton"));
    assert!(!has_mods(&l), "no Mods tab in a vanilla game");
    mods_lobby(&mut l, mods(), "Rob");
    l.click(l.setting("MODS"));
    let all = mod_order(&l);
    assert_eq!(
        all,
        [
            "MATCH POOL 8",
            "Comet",
            "Ember",
            "Nova",
            "Landing",
            "Moonbridge",
            "Switchyard",
            "Low Gravity",
            "Meteor Shower"
        ]
    );
    for row in mods() {
        let kind = match row.kind {
            ModKind::Fighter => "FIGHTER",
            ModKind::Stage => "STAGE",
            ModKind::Rule => "RULE",
        };
        assert_eq!(mod_details(&l, &row.name), [kind, "All 3 players", ""], "only seated humans");
    }
    let mut mixed = mods();
    mixed[0].lacks = vec!["rob".into()];
    mixed[3].differs = vec!["mid".into()];
    mixed[7].lacks = vec!["rob".into()];
    mods_lobby(&mut l, mixed, "Rob");
    assert_eq!(
        mod_order(&l),
        [
            "MATCH POOL 5",
            "Ember",
            "Nova",
            "Moonbridge",
            "Switchyard",
            "Low Gravity",
            "BLOCKED 3",
            "Comet",
            "Landing",
            "Meteor Shower"
        ]
    );
    // Only the name changes. The mod report itself is still the same allocation.
    mods_seats(&mut l, "Robin", "local", Vec::new());
    assert_eq!(mod_details(&l, "Comet"), ["FIGHTER", "Missing", "Robin"]);
    assert_eq!(mod_details(&l, "Landing"), ["STAGE", "Other version", "MiddleName_22"]);
    mods_lobby(&mut l, mods(), "Rob");
    assert_eq!(mod_order(&l), all);
    let mut partial = mods();
    partial[3].unconfirmed = vec!["rob".into()];
    mods_lobby(&mut l, partial, "Rob");
    assert!(mod_order(&l).ends_with(&["BLOCKED 1".into(), "Landing".into()]));
    assert_eq!(mod_details(&l, "Landing"), ["STAGE", "Checking", "Rob"]);
    l.screen.view.session.online.session.as_mut().unwrap().more_mods = true;
    l.frames(3, &[]);
    l.setting(mvs_ui::menu::custom_text::MOD_LIMIT_NOTICE);
    l.screen.view.session.online.session.as_mut().unwrap().more_mods = false;
    l.key("Escape");
    l.frames(30, &[]);
    assert!(!l.up("customGameSettings") && l.up("customGame"));
    mods_lobby(&mut l, vec![mods().remove(3)], "Rob");
    l.open_mods();
    assert_eq!(mod_order(&l), ["MATCH POOL 1", "Landing"], "stages alone are enough for the Mods tab");
    mods_lobby(&mut l, Vec::new(), "Rob");
    l.frames(30, &[]);
    assert!(l.up("customGameSettings") && !has_mods(&l));
    l.setting("ROOM ACCESS");
}

/// A host may exclude a shared mod for this room only. Guests see the same
/// exclusions and can never send the edits, even if the page was already open.
#[test]
fn only_the_lobby_leader_can_switch_mods_on_the_open_page() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let sent = |l: &mut Lobby| {
        l.screen
            .view
            .take_online_cmds()
            .into_iter()
            .filter_map(|cmd| {
                if let OnlineCmd::Send(m) = cmd
                    && let ClientMessage::LobbySetMod { kind, id, enabled } = *m
                {
                    return Some((kind, id, enabled));
                }
                None
            })
            .collect::<Vec<_>>()
    };
    let off = |id: &str| vec![ModKey { kind: ModKind::Fighter, id: id.into() }];
    mods_lobby(&mut l, mods().into_iter().take(3).collect(), "Rob");
    l.open_mods();
    l.frames(30, &[]);
    l.change_setting("Comet", "Off");
    assert_eq!(sent(&mut l), [(ModKind::Fighter, "mod.example.comet".into(), false)]);
    let pool = ["MATCH POOL 3", "Comet", "Ember", "Nova"];
    assert_eq!(mod_order(&l), pool, "wait for the host's echo");
    mods_seats(&mut l, "Rob", "local", off("mod.example.comet"));
    assert_eq!(mod_order(&l), ["MATCH POOL 2", "Ember", "Nova", "OFF FOR THIS LOBBY 1", "Comet"]);
    l.change_setting("Comet", "On");
    assert_eq!(sent(&mut l), [(ModKind::Fighter, "mod.example.comet".into(), true)]);
    mods_seats(&mut l, "Rob", "local", Vec::new());
    assert_eq!(mod_order(&l), pool);
    // Move down from the first switch to Ember, then follow it across both group changes.
    hover_first_mod(&mut l);
    l.key("Down");
    focused_mod(&l, "Ember");
    l.key("Enter");
    assert_eq!(sent(&mut l), [(ModKind::Fighter, "mod.example.ember".into(), false)]);
    mods_seats(&mut l, "Rob", "local", off("mod.example.ember"));
    assert_eq!(mod_order(&l), ["MATCH POOL 2", "Comet", "Nova", "OFF FOR THIS LOBBY 1", "Ember"]);
    focused_mod(&l, "Ember");
    l.key("Right");
    l.key("Enter");
    assert_eq!(sent(&mut l), [(ModKind::Fighter, "mod.example.ember".into(), true)], "focus follows Ember");
    mods_seats(&mut l, "Rob", "rob", off("mod.example.comet"));
    assert_eq!(mod_order(&l), ["MATCH POOL 2", "Ember", "Nova", "OFF FOR THIS LOBBY 1", "Comet"]);
    l.setting("VIEW ONLY");
    l.change_setting("Comet", "Off");
    l.key("Gamepad_DPad_Down");
    l.key("Gamepad_FaceButton_Bottom");
    assert!(sent(&mut l).is_empty());
}

#[test]
fn a_long_mod_list_scrolls_with_the_arrows_and_the_pad() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let many = || {
        (0..64).map(|i| lobby_mod(ModKind::Fighter, &format!("mod.example.f{i}"), &format!("Fighter {i}"))).collect()
    };
    mods_state(&mut l, many(), "Rob", "rob", Vec::new());
    l.open_mods();
    l.setting("VIEW ONLY");
    let first = mod_labels(&l)[0];
    let top = |l: &Lobby| top_bottom(l, first).expect("painted").0;
    let at = top(&l);
    let (x, y) = l.centre(l.find("customGameSettings", "SettingsScroll"));
    l.frames(3, &[MenuInput::MouseMove { x, y }]);
    l.frames(30, &[MenuInput::Wheel { notches: -1.0 }]);
    assert!(top(&l) < at - 5.0, "the mouse wheel works over the guest's read-only rows");
    l.frames(30, &[MenuInput::Wheel { notches: 1.0 }]);
    assert!((top(&l) - at).abs() < 1.0);
    for _ in 0..10 {
        l.frames(1, &[MenuInput::Analog { key: "Gamepad_RightY", value: -1., player: 0 }]);
    }
    l.frames(1, &[MenuInput::Analog { key: "Gamepad_RightY", value: 0., player: 0 }]);
    l.frames(30, &[]);
    assert!(top(&l) < at - 5.0, "the guest can scroll with the right stick");
    l.click(l.setting("BACK TO LOBBY"));
    l.frames(30, &[]);
    assert!(!l.up("customGameSettings"));

    // Start the leader's own lobby without inheriting the guest's scroll or focus.
    let mut l = Lobby::new(env()).expect("store already opened");
    mods_lobby(&mut l, many(), "Rob");
    l.open_mods();
    hover_first_mod(&mut l);
    l.key("Gamepad_DPad_Right");
    l.key("Gamepad_DPad_Left");
    let visible = |l: &Lobby, expected: usize| {
        let order = mod_order(l);
        let index = order.iter().filter(|name| name.starts_with("Fighter ")).position(|name| name == "Fighter 0");
        assert_eq!(index, Some(expected), "Fighter 0 moved to its new group");
        let hit = focused_mod(l, "Fighter 0");
        let (top, bottom) = top_bottom(l, l.find("customGameSettings", "SettingsScroll")).unwrap();
        let (a, b) = top_bottom(l, hit).expect("focused switch painted");
        assert!(a >= top - 1.0 && b <= bottom + 1.0, "focused switch {a}..{b} outside {top}..{bottom}");
    };
    l.frames(30, &[]);
    visible(&l, 0);
    let first = ModKey { kind: ModKind::Fighter, id: "mod.example.f0".into() };
    for (off, expected) in [(vec![first], 63), (Vec::new(), 0)] {
        if off.is_empty() {
            l.key("Gamepad_DPad_Right");
        }
        l.key("Gamepad_FaceButton_Bottom");
        let sent = l.screen.view.take_online_cmds();
        assert!(
            sent.iter().any(|cmd| {
                let OnlineCmd::Send(m) = cmd else { return false };
                matches!(&**m, ClientMessage::LobbySetMod { kind: ModKind::Fighter, id, enabled }
                if id == "mod.example.f0" && *enabled == off.is_empty())
            }),
            "the pad toggles Fighter 0"
        );
        mods_seats(&mut l, "Rob", "local", off);
        l.frames(30, &[]);
        visible(&l, expected);
    }
}

/// The same six mods in a 2v2 and a full 4v4 lobby.
fn draw_mod_groups(dir: &str, file: &str, names: &[&str]) {
    let mut l = Lobby::new(env()).expect("store already opened");
    let ids = ["local", "alex", "sam", "kai", "quinn", "robin", "sky", "max"];
    let players: Vec<_> = names
        .iter()
        .zip(ids)
        .map(|(&name, id)| LobbyPlayer { account_id: id.into(), username: name.into(), ..me() })
        .collect();
    let teams = players.chunks(names.len() / 2).map(<[_]>::to_vec).collect();
    let disabled_mods = vec![ModKey { kind: ModKind::Stage, id: "map_stage_switchyard".into() }];
    let data = LobbyData { leader_id: "local".into(), teams, disabled_mods, ..LobbyRules::new().data() };
    let mut brook = lobby_mod(ModKind::Fighter, "mod.example.brook", "Brook");
    brook.lacks.push("alex".into());
    let mut meteor = lobby_mod(ModKind::Rule, "meteor", "Meteor Shower");
    meteor.differs.push("kai".into());
    l.screen.view.session.online.session.as_mut().unwrap().mods = vec![
        lobby_mod(ModKind::Fighter, "mod.example.rivet", "Rivet"),
        brook,
        lobby_mod(ModKind::Stage, "map_custom_moonbridge", "Moonbridge"),
        lobby_mod(ModKind::Stage, "map_stage_switchyard", "Switchyard"),
        lobby_mod(ModKind::Rule, "low_gravity", "Low Gravity"),
        meteor,
    ]
    .into();
    settings_echo(&mut l, data.clone());
    l.open_mods();
    l.frames(60, &[]);
    assert_eq!(mod_details(&l, "Rivet")[1], format!("All {} players", names.len()));
    assert_eq!(mod_details(&l, "Brook")[2], names[1]);
    assert_eq!(mod_details(&l, "Meteor Shower")[2], names[3]);
    draw(&mut l, &format!("{dir}/{file}"));
    draw_long_list(&mut l, data, dir, names.len() > 4);
}

/// A host with thirty mods. Use the wheel to show each group under the same title.
fn draw_long_list(l: &mut Lobby, mut data: LobbyData, dir: &str, full: bool) {
    use ModKind::{Fighter, Rule, Stage};
    let session = l.screen.view.session.online.session.as_mut().unwrap();
    let mut rows = session.mods.to_vec();
    for (kind, names) in [
        (Fighter, &["Comet", "Ember", "Nova", "Drift", "Echo", "Flint", "Glitch", "Hush"][..]),
        (Stage, &["Landing", "Sunwake", "High Tide", "Canopy", "Glassworks", "Overpass", "Foundry", "Rooftops"]),
        (
            Rule,
            &[
                "Double Jump",
                "Fast Fall",
                "Heavy Hits",
                "Sudden Storm",
                "Ice Floor",
                "Quick Dodge",
                "One Stock",
                "Big Heads",
            ],
        ),
    ] {
        for &name in names {
            let id = name.to_ascii_lowercase().replace(' ', "_");
            let mut row = lobby_mod(kind, &id, name);
            match name {
                "Hush" | "Foundry" | "Rooftops" | "One Stock" | "Big Heads" => {
                    data.disabled_mods.push(ModKey { kind, id })
                }
                "Drift" | "Overpass" | "Ice Floor" => row.differs.push("sam".into()),
                "Echo" | "Canopy" | "Quick Dodge" => row.lacks.push("kai".into()),
                "Flint" | "Glassworks" | "Heavy Hits" => row.lacks.push("alex".into()),
                "Glitch" | "Sudden Storm" => row.lacks.extend(["sam".into(), "kai".into()]),
                _ => {}
            }
            if full && name == "Drift" {
                row.lacks.push("quinn".into());
            }
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    session.mods = rows.into();
    settings_echo(l, data);
    let (x, y) = l.centre(l.find("customGameSettings", "SettingsScroll"));
    let (prefix, step) = if full { ("eight_thirty", -32.0) } else { ("thirty", -28.0) };
    for (part, notches) in [("top", 0.0), ("middle", step), ("end", -80.0)] {
        l.frames(3, &[MenuInput::MouseMove { x, y }]);
        l.frames(40, &[MenuInput::Wheel { notches }]);
        l.frames(3, &[MenuInput::MouseMove { x: 1730.0, y: 80.0 }]);
        draw(l, &format!("{dir}/fighters_{prefix}_{part}.png"));
    }
}

/// The lobby button and Mods page drawn to PNGs for a look (FIGHTERS_LOOK=<folder>
/// cargo test --test all draw_the_custom_fighters -- --ignored).
#[test]
#[ignore]
fn draw_the_custom_fighters() {
    let Some(e) = env() else { return };
    let dir = std::env::var("FIGHTERS_LOOK").unwrap_or_else(|_| ".".into());
    let mut l = shared_rotation(e);
    shared_rules(&mut l);
    l.frames(30, &[]);
    draw(&mut l, &format!("{dir}/fighters_lobby.png"));
    draw_mod_groups(&dir, "fighters_list.png", &["Jade", "Alex", "Sam", "Kai"]);
    draw_mod_groups(
        &dir,
        "fighters_eight.png",
        &[
            "JumpingJade_8024",
            "AlexTheExplorer",
            "SamuelStormbound",
            "KaiDragonHammer",
            "Unstoppable_Quinn",
            "RobinThunderbolt",
            "SkylineSprinter78",
            "MaximumOverdrive",
        ],
    );
    let b = l.find("customGame", "LobbySettingsButton");
    l.click(b);
    l.frames(60, &[]);
    draw(&mut l, &format!("{dir}/fighters_settings.png"));
    l.key("Escape");
    l.frames(30, &[]);
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    l.frames(60, &[]);
    draw(&mut l, &format!("{dir}/stages.png"));
    l.key("Escape");
    l.frames(30, &[]);
    let b = l.find("customGame", "LobbySettingsButton");
    l.click(b);
    l.frames(45, &[]);
    assert!(l.up("customGameSettings"));
    draw(&mut l, &format!("{dir}/rules.png"));
    let mut l = Lobby::new(env()).expect("store already opened");
    l.screen.view.session.online.events = vec![spectator_leader(true)];
    l.frames(45, &[]);
    draw(&mut l, &format!("{dir}/waiting.png"));
}

/// Draw the host's tabs, the bottom of the mutator list and an expanded dodge meter.
#[test]
#[ignore]
fn draw_the_experimental_pages() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let dir = std::env::var("EXPERIMENTAL_SHOT").unwrap_or_else(|_| ".".into());
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.frames(30, &[]);
    for tab in mvs_ui::menu::custom_text::room::TABS.into_iter().filter(|&tab| tab != "Mods") {
        l.click(l.setting(&tab.to_uppercase()));
        l.out = ElementList::default();
        l.frames(1, &[]);
        draw(&mut l, &format!("{dir}/{tab}.png"));
    }
    l.click(l.setting("MUTATORS"));
    l.scroll_settings(5000.);
    l.out = ElementList::default();
    l.frames(1, &[]);
    draw(&mut l, &format!("{dir}/end.png"));
    l.click(l.setting("FIGHTERS"));
    l.scroll_settings(5000.);
    l.change_setting(mvs_ui::menu::custom_text::DODGE_METER, ">");
    l.out = ElementList::default();
    l.frames(1, &[]);
    draw(&mut l, &format!("{dir}/custom.png"));
}

impl Lobby {
    /// The stage select screen's interactors.
    fn stages(&mut self) -> StageInteractors {
        let m = self.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<StageSelect, _>(m, |s, _| s.interactors()))
            .flatten()
            .expect("the screen's widgets")
    }

    /// The maps the screen has ticked.
    fn ticked(&mut self) -> Vec<String> {
        let m = self.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
        self.screen
            .with_cx(&mut self.env.run(), |cx| cx.visit::<StageSelect, _>(m, |s, _| s.board().map(|b| b.picks())))
            .flatten()
            .unwrap_or_default()
    }

    /// The text of the screen's Accept hint.
    /// A click on card `k` (0 the Random card): the pointer over it, the card grown into focus, then the click.
    fn click_card(&mut self, k: usize) {
        let w = self.stages().cards[k];
        let (x, y) = self.centre(w);
        self.frames(40, &[MenuInput::MouseMove { x, y }]);
        self.click(w);
    }

    /// The maps the page sent the lobby since the last call, each with its weather pick.
    fn maps_sent(&mut self) -> Vec<Vec<(String, Weather)>> {
        let sent = self.screen.view.take_online_cmds().into_iter().filter_map(|c| match c {
            OnlineCmd::Send(m) => match *m {
                ClientMessage::LobbySetMaps { maps, weathers } => {
                    let weathers = weathers.unwrap_or_default();
                    assert_eq!(weathers.len(), maps.len(), "a weather for each map");
                    Some(maps.into_iter().zip(weathers).collect())
                }
                ClientMessage::LobbyPropose(p) => Some(p.stages.into_iter().map(|s| (s.map, s.weather)).collect()),
                _ => None,
            },
            _ => None,
        });
        sent.collect()
    }
}

/// (the port's own) The stage select screen picks the lobby's rotation: a click on a card ticks its stage's layout on
/// show and a second unticks it, the Random card ticks every stage and then none, Confirm sends the picks to the
/// lobby.
#[test]
fn the_stage_select_screen_ticks_the_lobbys_rotation() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    assert!(l.up("mapSelector"), "Select Maps opens the stage select screen");
    l.frames(30, &[]);
    let kept = l.ticked();
    assert!(!kept.is_empty(), "the lobby's maps are ticked: {kept:?}");
    let cards = l.stages().cards.len();
    assert!(cards >= 3, "a Random card and the stages: {cards}");
    // the Random card ticks every stage, a second click none
    l.click_card(0);
    let all = l.ticked().len();
    assert!(all > kept.len(), "Random ticks every stage: {all}");
    l.click_card(0);
    assert!(l.ticked().is_empty(), "and then none");
    l.click_card(1);
    l.click_card(2);
    assert_eq!(l.ticked().len(), 2, "two cards, two picks");
    l.click_card(1);
    assert_eq!(l.ticked().len(), 1, "a second click unticks");
    let picks = l.ticked();
    // the picked stage's time and weather: the focus on its card, E the next time it takes, J the next weather
    l.key("D");
    l.key("E");
    l.key("J");
    let want: Vec<(String, Weather)> = picks
        .iter()
        .map(|m| {
            let stage = l.screen.view.map(m).and_then(|i| i.stage).expect("the map's stage");
            (m.clone(), l.env.prefs.weather.of(&stage))
        })
        .collect();
    assert!(want.iter().all(|(_, w)| w.time != TimePick::Default && w.sky != SkyPick::Default), "{want:?}");
    let _ = l.maps_sent();
    l.key("V");
    l.frames(10, &[]);
    assert!(!l.up("mapSelector"), "Confirm closes the screen");
    assert_eq!(l.maps_sent(), [want], "the picks to the lobby, each with its stage's weather");
}

fn shared_rotation(e: Env) -> Lobby {
    rotation_with(e, "map_custom_moonbridge", 1).0
}

fn rotation_with(e: Env, map: &str, copies: usize) -> (Lobby, LobbyData) {
    use mvs_protocol::agreement::{Agreement, Check, Proposal, Reply, StageRef};
    let guest = LobbyPlayer { account_id: "guest".into(), username: "Sam".into(), ..me() };
    let mut r = LobbyRules::new();
    r.leader_id = "local".into();
    r.teams = vec![vec![me()], vec![guest]];
    r.ready = vec!["local".into(), "guest".into()];
    let shared = r.enabled_maps[0].clone();
    let absent = map == "map_stage_uninstalled";
    let missing = StageRef {
        map: map.into(),
        name: if absent { "Landing" } else { "Moonbridge" }.into(),
        revision: Some("a".repeat(64)),
        weather: if absent { Weather::new(TimePick::Night, SkyPick::Default) } else { Weather::DEFAULT },
    };
    let mut stages = vec![missing; copies];
    for (i, stage) in stages.iter_mut().enumerate().skip(1) {
        stage.map = format!("{map}_{i}");
        if i % 2 == 1 {
            stage.weather = Weather::DEFAULT;
        }
    }
    if copies < mvs_protocol::agreement::MAX_STAGES {
        stages.push(StageRef { map: shared, ..Default::default() });
    }
    let (maps, weathers): (Vec<_>, Vec<_>) = stages.iter().map(|s| (s.map.clone(), s.weather)).unzip();
    r.set_maps_with(&maps, &weathers);
    let mut data = r.data();
    data.proposal = true;
    let event = |m| OnlineEvent::Server(Box::new(m));
    let proposal = Proposal { stages, rules: vec![] };
    let checked = |id: &str, status| {
        let mut stages = vec![status; copies];
        stages.resize(maps.len(), Check::Available);
        event(ServerMessage::LobbyChecked {
            id: id.into(),
            reply: Reply { generation: 1, stages, rules: vec![], mode: false },
        })
    };
    let events = vec![
        OnlineEvent::Opened,
        event(ServerMessage::LobbyState { id: "L1".into(), ev: "started".into(), data: data.clone(), who: None }),
        event(ServerMessage::LobbyAgreement(Agreement {
            generation: 1,
            selected_rules: None,
            proposal,
            players: r.ready.clone(),
            teams: vec![0, 1],
            shape: r.match_shape(),
        })),
        checked("local", if absent { Check::Missing } else { Check::Available }),
        checked("guest", if absent { Check::Available } else { Check::Missing }),
    ];
    (Lobby::open(e, 0.0, events), data)
}

#[test]
fn confirming_keeps_a_promoted_leaders_uninstalled_stage_without_a_prompt() {
    use mvs_protocol::agreement::MAX_STAGES;
    let absent = "map_stage_uninstalled";
    for copies in [1, MAX_STAGES] {
        let Some(e) = env() else { return };
        let (mut l, _) = rotation_with(e, absent, copies);
        let _ = l.maps_sent();
        l.click(l.find("customGame", "SelectMapsButton"));
        l.frames(40, &[]);
        if copies == MAX_STAGES {
            assert!(l.ticked().is_empty());
            l.click_card(1);
        }
        let visible = l.ticked();
        assert_eq!(visible.len(), 1);
        l.key("V");
        l.frames(30, &[]);
        assert!(!Manager::is_dialog_active(&mut l.screen.view));
        assert!(!l.up("mapSelector"));
        let sent = l.maps_sent();
        assert_eq!(sent.len(), 1);
        let kept = copies.min(MAX_STAGES - 1);
        assert_eq!(sent[0].len(), kept + 1);
        assert_eq!(sent[0][kept].0, visible[0]);
        for (i, (map, weather)) in sent[0][..kept].iter().enumerate() {
            assert_eq!(map, &if i == 0 { absent.to_owned() } else { format!("{absent}_{i}") });
            let night = Weather::new(TimePick::Night, SkyPick::Default);
            assert_eq!(*weather, if i % 2 == 0 { night } else { Weather::DEFAULT });
        }
    }
}

#[test]
fn a_ready_guests_missing_stage_stays_ticked_and_returns_automatically() {
    use mvs_protocol::agreement::{Check, Reply};
    let Some(e) = env() else { return };
    let (mut l, mut data) = rotation_with(e, "map_custom_moonbridge", 1);
    assert!(l.start_on());
    assert!(l.error_line().is_none());
    let _ = l.maps_sent();
    let button = l.find("customGame", "SelectMapsButton");
    l.click(button);
    l.frames(45, &[]);
    assert!(l.up("mapSelector"));
    assert!(l.ticked().iter().any(|m| m == "map_custom_moonbridge"));
    let hint = l.find("mapSelector", "NumberOf");
    assert!(l.screen.view.tree().widget(hint).text.contains("Sam"));
    // A rename keeps all file checks. The host only sends the team list.
    data.teams[1][0].username = "Robin".into();
    l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
        id: "L1".into(),
        ev: "teams".into(),
        data,
        who: None,
    }))];
    l.frames(5, &[]);
    assert!(l.screen.view.tree().widget(hint).text.contains("Robin"));
    assert!(l.ticked().iter().any(|m| m == "map_custom_moonbridge"));
    let check = |stages| {
        OnlineEvent::Server(Box::new(ServerMessage::LobbyChecked {
            id: "guest".into(),
            reply: Reply { generation: 1, stages, rules: vec![], mode: false },
        }))
    };
    l.screen.view.session.online.events = vec![check(vec![Check::Available; 2])];
    l.frames(5, &[]);
    assert!(!l.screen.view.tree().widget(hint).text.contains("Robin"));
    l.key("Escape");
    l.frames(30, &[]);
    assert!(l.maps_sent().is_empty(), "compatibility never rewrites the rotation");

    // Both players have Moonbridge. The current settings can still rule it out.
    let landing = lobby_mod(ModKind::Stage, "map_stage_landing", "Landing");
    let mut bridge = lobby_mod(ModKind::Stage, "map_custom_moonbridge", "Moonbridge");
    l.screen.view.session.online.session.as_mut().unwrap().mods = vec![landing.clone(), bridge.clone()].into();
    l.frames(5, &[]);
    l.open_mods();
    assert_eq!(mod_order(&l), ["MATCH POOL 2", "Landing", "Moonbridge"]);
    l.screen.view.session.online.events = vec![check(vec![Check::Unsupported, Check::Available])];
    l.frames(5, &[]);
    assert_eq!(mod_order(&l), ["MATCH POOL 1", "Landing", "BLOCKED 1", "Moonbridge"]);
    assert_eq!(mod_details(&l, "Moonbridge"), ["STAGE", "Skipped", ""], "neither player lacks the stage");

    // An abbreviated inventory can omit a copy that the actual stage check confirms.
    bridge.unconfirmed.push("guest".into());
    l.screen.view.session.online.session.as_mut().unwrap().mods = vec![landing, bridge].into();
    l.screen.view.session.online.events = vec![check(vec![Check::Available; 2])];
    l.frames(5, &[]);
    assert_eq!(mod_order(&l), ["MATCH POOL 2", "Landing", "Moonbridge"]);
    assert_eq!(mod_details(&l, "Moonbridge"), ["STAGE", "All 2 players", ""]);

    // A seat can change before the last agreement is replaced. A missing copy
    // must never appear under Match pool while an earlier check is still positive.
    let mut missing = lobby_mod(ModKind::Stage, "map_custom_moonbridge", "Moonbridge");
    missing.lacks.push("guest".into());
    l.screen.view.session.online.session.as_mut().unwrap().mods = vec![missing].into();
    l.frames(5, &[]);
    assert_eq!(mod_order(&l), ["BLOCKED 1", "Moonbridge"]);
    l.key("Escape");
    l.frames(30, &[]);
    assert!(l.maps_sent().is_empty());
    l.screen.view.session.online.events = vec![check(vec![Check::Missing, Check::Unsupported])];
    l.frames(5, &[]);
    assert!(!l.start_on());
    assert_eq!(l.error_line().as_deref(), Some(mvs_ui::menu::custom_text::NO_SHARED));
    l.click(button);
    assert!(l.up("mapSelector"), "the leader can still choose a different stage");
}

/// (the port's own) The stage select screen's Back keeps the lobby's rotation, stages ticked or none: nothing is sent
/// and the screen opens again on the lobby's maps. Confirm with nothing ticked does nothing.
#[test]
fn back_keeps_the_rotation() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    l.frames(30, &[]);
    let _ = l.maps_sent();
    let kept = l.ticked();
    l.click_card(0);
    assert!(l.ticked().len() > kept.len(), "Random ticks every stage");
    l.key("Escape");
    l.frames(10, &[]);
    assert!(!l.up("mapSelector"), "Back closes the screen");
    assert!(l.maps_sent().is_empty(), "and sends nothing");
    l.click(b);
    l.frames(30, &[]);
    assert_eq!(l.ticked(), kept, "the lobby's maps as they were");
    // Select All, then Clear All
    l.key("F");
    l.key("F");
    assert!(l.ticked().is_empty(), "nothing ticked");
    l.key("V");
    l.frames(10, &[]);
    assert!(l.up("mapSelector"), "Confirm with nothing ticked: the screen stays");
    l.key("Escape");
    l.frames(10, &[]);
    assert!(!l.up("mapSelector"), "Back closes the screen");
    assert!(l.maps_sent().is_empty(), "and sends nothing");
}

/// (the port's own) The time and weather kept for a map of the lobby's rotation reach the lobby without its maps
/// picked again: a new lobby's first map with the pick kept from before, and a pick changed on the stage select
/// screen that Back then left. Each list is sent once.
#[test]
fn the_lobby_takes_the_kept_weather_of_its_maps() {
    let Some(mut e) = env() else { return };
    let map = LobbyRules::new().data().enabled_maps[0].clone();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), view_size());
    let stage = view.map(&map).and_then(|i| i.stage).unwrap_or_else(|| map.clone());
    drop(view);
    let pick = Weather::new(TimePick::Day, SkyPick::Snow);
    assert!(mvs_ui::menu::weather::takes(&stage, pick), "{stage} takes a snowy day");
    e.prefs.weather.set(&stage, pick);
    let mut l = Lobby::open(e, 0.0, vec![OnlineEvent::Opened, started()]);
    assert_eq!(l.maps_sent(), [vec![(map.clone(), pick)]], "the new lobby's map with its kept pick, once");
    // another pick made on the screen, which Back leaves
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    l.frames(30, &[]);
    let night = Weather::new(TimePick::Night, SkyPick::Default);
    assert!(mvs_ui::menu::weather::takes(&stage, night), "{stage} takes a night");
    l.env.prefs.weather.set(&stage, night);
    l.key("Escape");
    l.frames(10, &[]);
    assert!(!l.up("mapSelector"), "Back closes the screen");
    assert_eq!(l.maps_sent(), [vec![(map, night)]], "the changed pick, the maps as they were");
    l.click(b);
    l.frames(30, &[]);
    l.key("Escape");
    l.frames(10, &[]);
    assert!(l.maps_sent().is_empty(), "nothing changed: nothing sent");
    l.env.prefs.weather.set(&stage, pick);
    let mut returning = started();
    if let OnlineEvent::Server(message) = &mut returning
        && let ServerMessage::LobbyState { data, .. } = message.as_mut()
    {
        data.proposal = true;
    }
    l.screen.view.session.online.events = vec![returning];
    l.frames(3, &[]);
    assert!(l.maps_sent().is_empty(), "wait for the active rules before changing weather");
}

/// (the port's own) The stage select screen drawn to a PNG for a look (`STAGE_SELECT_SHOT=<file.png> cargo test
/// --test all draw_the_stage_select -- --ignored`, `STAGE_SELECT_SIZE=<w>x<h>` for another size than
/// 1920x1080): the lobby's rotation, Sky Arena's layouts in focus, Day and Rain picked and Snow shown as no stage's.
#[test]
#[ignore]
fn draw_the_stage_select() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let out = std::env::var("STAGE_SELECT_SHOT").unwrap_or_else(|_| "stage_select.png".into());
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    l.frames(30, &[]);
    let m = l.screen.view.manager.get_modal("mapSelector").unwrap();
    // the focus on the place with the most layouts, its second time and weather picked, one weather shut
    let (sky, at, n) = l
        .screen
        .with_cx(&mut l.env.run(), |cx| {
            cx.visit::<StageSelect, _>(m, |s, cx| {
                s.shut_skies(cx, &[SkyPick::Snow]);
                let b = s.board()?;
                let sky = (0..b.places.len()).max_by_key(|&i| b.places[i].variants.len())? + 1;
                Some((sky, b.focus, b.cards()))
            })
        })
        .flatten()
        .expect("the screen's board");
    for _ in 0..(sky + n - at) % n {
        l.key("D");
    }
    l.key("E");
    l.key("J");
    l.frames(120, &[]);
    let n = l.n;
    l.shot(&out, n);
}

impl Lobby {
    /// The frame last drawn, to `out`.
    fn shot(&mut self, out: &str, n: u32) {
        use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
        use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
        let gpu = Gpu::new(None, false).unwrap();
        let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
        let assets = mvs_render::Assets::open(store, &gpu).unwrap();
        let [w, h] = view_size();
        let black = [0u8, 0, 0, 0xff].repeat((w * h) as usize);
        let target = gpu
            .texture(
                &TexDesc {
                    kind: TexKind::D2,
                    size: [w, h, 1],
                    mips: 1,
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    views: TexViews { srv: true, rtv: true, ..Default::default() },
                },
                &[Subresource { data: &black, row_pitch: w * 4, slice_pitch: 0 }],
            )
            .unwrap();
        let mut ui = mvs_ui::element::Ui::new(&gpu, &assets).unwrap();
        ui.time = Some(1.0 + f64::from(n) / 60.0);
        ui.draw(&gpu, &assets, &mut self.env.fonts, &self.out, &target).unwrap();
        let px = gpu.read_texture(&target).unwrap();
        mvs_render::image::write_png(std::path::Path::new(out), w, h, &px).unwrap();
        eprintln!("{} elements, {out}", self.out.elements.len());
    }
}

/// The leader keeps both rules selected. This pair shares one of them.
fn shared_rules(l: &mut Lobby) {
    use mvs_protocol::agreement::{Agreement, Check, Proposal, Reply, RuleRef, StageRef};
    use mvs_ui::menu::widgets::custom_settings::RuleChoice;

    let mut mixed = mods();
    mixed[0].lacks = vec!["guest".into()];
    mixed[3].differs = vec!["guest".into()];
    mixed[4].lacks = vec!["guest".into()];
    mixed[7].lacks = vec!["guest".into()];
    mixed.sort_by(|a, b| (a.kind, !a.ready(), &a.name).cmp(&(b.kind, !b.ready(), &b.name)));
    l.screen.view.session.online.session.as_mut().unwrap().mods = mixed.into();
    let gravity = RuleRef { id: "low_gravity".into(), revision: "a".repeat(64), settings: vec![30] };
    let meteor = RuleRef { id: "meteor".into(), revision: "b".repeat(64), settings: vec![42] };
    for (name, reference) in [("Low Gravity", gravity.clone()), ("Meteor Shower", meteor.clone())] {
        l.screen.view.rule_library.choices.push(RuleChoice { name: name.into(), reference, mode: false, zone: None });
    }
    let stages = vec![
        StageRef { map: "map_custom_moonbridge".into(), revision: Some("a".repeat(64)), ..Default::default() },
        StageRef { map: LobbyRules::new().enabled_maps[0].clone(), ..Default::default() },
    ];
    let event = |m| OnlineEvent::Server(Box::new(m));
    let checked = |id: &str, status| {
        event(ServerMessage::LobbyChecked {
            id: id.into(),
            reply: Reply {
                generation: 2,
                stages: vec![status, Check::Available],
                rules: vec![Check::Available],
                mode: false,
            },
        })
    };
    let _ = l.screen.view.take_online_cmds();
    l.screen.view.session.online.events = vec![
        event(ServerMessage::LobbyAgreement(Agreement {
            generation: 2,
            proposal: Proposal { stages, rules: vec![gravity.clone()] },
            selected_rules: Some(vec![gravity, meteor]),
            players: vec!["local".into(), "guest".into()],
            teams: vec![0, 1],
            shape: LobbyRules::new().match_shape(),
        })),
        checked("local", Check::Available),
        checked("guest", Check::Missing),
    ];
    l.frames(10, &[]);
}

#[test]
fn an_unshared_rule_is_skipped_without_a_prompt_or_a_settings_edit() {
    let Some(e) = env() else { return };
    let mut l = shared_rotation(e);
    shared_rules(&mut l);
    assert!(l.start_on());
    assert!(l.error_line().is_none());
    l.open_mods();
    let order = mod_order(&l);
    let pos = |text: &str| order.iter().position(|v| v == text).unwrap();
    assert!(pos("Low Gravity") < pos("BLOCKED 4"));
    assert!(pos("Meteor Shower") > pos("BLOCKED 4"));
    l.key("Escape");
    l.frames(30, &[]);
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.frames(30, &[]);
    assert!(l.up("customGameSettings"));
    assert!(!Manager::is_dialog_active(&mut l.screen.view));
    assert!(l.maps_sent().is_empty(), "opening the settings must not rewrite the selection");
}

#[test]
fn an_offline_session_keeps_the_leaders_rules_and_filters_incompatible_maps() {
    use mvs_ui::menu::custom_text::{RULE_MAP_REQUIRES, RULE_MODE_REQUIRES};

    let Some(e) = env() else { return };
    let (mut l, data) = rotation_with(e, "map_custom_moonbridge", 1);
    shared_rules(&mut l);
    // The host skipped the second rule. An offline room must still meet the leader's selection.
    let library = &mut l.screen.view.rule_library;
    library.choices[1].mode = true;
    library.supports = |rules, map| rules.len() < 2 || map != "map_custom_moonbridge";
    let stocks = |l: &mut Lobby, on| {
        let mut data = data.clone();
        data.options.stocks = on;
        l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
            id: "L1".into(),
            ev: "options".into(),
            data,
            who: None,
        }))];
        l.frames(3, &[]);
    };
    stocks(&mut l, true);
    assert!(l.start_on(), "an online room can play with the shared rules");
    l.link(SessionLink::Local(LocalReason::MadeOffline));
    assert!(!l.start_on());
    assert_eq!(l.error_line().as_deref(), Some(RULE_MODE_REQUIRES));
    stocks(&mut l, false);
    assert_eq!(l.error_line().as_deref(), Some(RULE_MAP_REQUIRES));

    let _ = l.maps_sent();
    l.click(l.find("customGame", "SelectMapsButton"));
    l.frames(40, &[]);
    let allowed = LobbyRules::new().enabled_maps[0].clone();
    assert_eq!(l.ticked(), std::slice::from_ref(&allowed));
    l.key("V");
    l.frames(30, &[]);
    assert_eq!(l.maps_sent(), [vec![(allowed, Weather::DEFAULT)]], "the closed map stays removed");
}

#[test]
fn the_rule_checklist_proposes_exact_sorted_references() {
    use mvs_protocol::agreement::RuleRef;
    use mvs_ui::menu::widgets::custom_settings::RuleChoice;

    let Some(mut l) = Lobby::new(env()) else { return };
    let snow = RuleRef { id: "snow".into(), revision: "a".repeat(64), settings: vec![30] };
    let clear = RuleRef { id: "clear".into(), revision: "b".repeat(64), settings: vec![42] };
    for (name, reference) in [("Snow", snow.clone()), ("Bright", clear.clone())] {
        l.screen.view.rule_library.choices.push(RuleChoice { name: name.into(), reference, mode: false, zone: None });
    }
    let button = l.find("customGame", "LobbySettingsButton");
    l.click(button);
    l.frames(30, &[]);
    l.click(l.setting("MATCH"));
    let _ = l.screen.view.take_online_cmds();
    let mut sent = Vec::new();
    for name in ["Snow", "Bright"] {
        let label = mvs_ui::menu::custom_text::rule_choice(name, false, None);
        l.scroll_settings(5000.);
        l.click(l.setting(&label));
        l.frames(20, &[]);
        for cmd in l.screen.view.take_online_cmds() {
            if let OnlineCmd::Send(m) = cmd
                && let ClientMessage::LobbyPropose(p) = *m
            {
                assert!(p.valid());
                sent.push(p.rules);
            }
        }
    }
    assert_eq!(sent, [vec![snow.clone()], vec![clear, snow]]);
}

/// The same overview links a host and a guest to the changed fighter rules.
#[test]
fn the_host_can_edit_fighter_settings_and_the_guest_can_inspect_them() {
    use mvs_protocol::messages::OptionWire;
    let Some(mut l) = Lobby::new(env()) else { return };
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.click(l.setting("FIGHTERS"));
    l.change_setting("Gravity", "<");
    l.change_setting("Fighter size", ">");
    let mut edits = Vec::new();
    for cmd in l.screen.view.take_online_cmds() {
        if let OnlineCmd::Send(m) = cmd
            && let ClientMessage::LobbySetOption { key, value: OptionWire::Physics(p), .. } = *m
        {
            assert_eq!(key, "physics");
            edits.push(p);
        }
    }
    assert_eq!(edits.len(), 2);
    assert_eq!((edits[0].gravity, edits[0].size), (75, 100));
    assert_eq!((edits[1].gravity, edits[1].size), (75, 125));
    l.click(l.setting("OVERVIEW"));
    l.setting("75%");
    l.setting("125%");

    let rob = LobbyPlayer { account_id: "rob".into(), username: "Rob".into(), ..me() };
    let mut data =
        LobbyData { leader_id: "rob".into(), teams: vec![vec![me()], vec![rob]], ..LobbyRules::new().data() };
    data.options.physics = edits[1];
    settings_echo(&mut l, data);
    l.setting("VIEW ONLY");
    l.setting("125%");
    l.click(l.setting("Gravity"));
    l.setting("MOVEMENT");
    l.click(l.setting("75%"));
    l.setting("125%");
    assert!(
        !l.settings_text()
            .iter()
            .any(|&w| matches!(l.screen.view.tree().widget(w).text.as_str(), "<" | ">" | "RESET TAB"))
    );
    assert!(
        !l.screen
            .view
            .take_online_cmds()
            .iter()
            .any(|cmd| { matches!(cmd, OnlineCmd::Send(m) if matches!(&**m, ClientMessage::LobbySetOption { .. })) })
    );
}

/// The second player's override inherits Team 2 again after a reset. A guest
/// can inspect the same override and use the picker without sending any edits.
#[test]
fn the_player_picker_edits_and_resets_only_the_selected_fighter() {
    use mvs_protocol::messages::OptionWire;

    let Some(mut l) = Lobby::new(env()) else { return };
    let rob = LobbyPlayer { account_id: "rob".into(), username: "Rob".into(), ..me() };
    let mut data =
        LobbyData { leader_id: "local".into(), teams: vec![vec![me()], vec![rob]], ..LobbyRules::new().data() };
    settings_echo(&mut l, data.clone());
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.click(l.setting("FIGHTERS"));
    l.click(l.setting("TEAM 2"));
    l.change_setting("Gravity", "<");
    l.click(l.setting("PLAYER 1"));
    l.setting("Rob");
    l.click(l.setting("Player 2"));
    l.setting("75%");
    l.change_setting("Gravity", "<");
    l.setting("50%");
    l.click(l.setting("RESET PLAYER 2"));
    l.setting("75%");

    let edits: Vec<_> = l
        .screen
        .view
        .take_online_cmds()
        .into_iter()
        .filter_map(|cmd| {
            if let OnlineCmd::Send(m) = cmd
                && let ClientMessage::LobbySetOption { key, value: OptionWire::Physics(p), slots } = *m
            {
                assert_eq!(key, "physics");
                return Some((p, slots));
            }
            None
        })
        .collect();
    assert_eq!(edits.len(), 3);
    let player = edits[1].0;
    assert_eq!(edits[1].1, ["local", "rob"], "the request identifies the seats shown in the picker");
    assert_eq!(player.gravity, 100);
    assert_eq!(player.resolved(0, 0).gravity, 100);
    assert_eq!(player.resolved(1, 1).gravity, 50);
    assert_eq!(edits[2].0, edits[0].0, "reset preserves the team's gravity");
    assert_eq!(edits[2].0.resolved(1, 1).gravity, 75);

    l.click(l.setting("OVERVIEW"));
    l.setting("Team 2 / Gravity");
    data.leader_id = "rob".into();
    data.options.physics = player;
    settings_echo(&mut l, data);
    l.click(l.setting("Player 2 / Gravity"));
    l.setting("VIEW ONLY");
    l.setting("50%");
    assert!(!l.settings_text().iter().any(|&w| l.screen.view.tree().widget(w).text.starts_with("RESET")));
    l.click(l.setting("PLAYER 2"));
    l.click(l.setting("Player 1"));
    l.setting("PLAYER 1");
    // Switch to the pad with the dropdown open. Down enters the list and moves to Rob.
    l.click(l.setting("PLAYER 1"));
    l.key("Gamepad_DPad_Down");
    l.key("Gamepad_DPad_Down");
    l.key("Gamepad_FaceButton_Bottom");
    l.setting("PLAYER 2");
    l.setting("50%");
    l.click(l.setting("TEAM 2"));
    l.setting("75%");
    assert!(
        !l.screen
            .view
            .take_online_cmds()
            .iter()
            .any(|cmd| { matches!(cmd, OnlineCmd::Send(m) if matches!(&**m, ClientMessage::LobbySetOption { .. })) })
    );
}

/// Multiple clicks before the lobby replies must preserve all selections while scrolling.
#[test]
fn the_mutators_list_ticks_more_than_one() {
    use mvs_protocol::messages::OptionWire;
    use mvs_ui::menu::custom_text;
    let Some(mut l) = Lobby::new(env()) else { return };
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.click(l.setting("MUTATORS"));
    let _ = l.screen.view.take_online_cmds();
    let mut sent = Vec::new();
    for k in [2, 6, 9] {
        if k == 9 {
            l.scroll_settings(420.);
        }
        l.change_setting(custom_text::MUTATORS[k], custom_text::ON);
        for c in l.screen.view.take_online_cmds() {
            if let OnlineCmd::Send(m) = c
                && let ClientMessage::LobbySetOption { key, value: OptionWire::Number(n), .. } = *m
            {
                assert_eq!(key, "mutators");
                sent.push(n);
            }
        }
        assert!(l.up("customGameSettings"));
    }
    assert_eq!(sent, [1 << 2, (1 << 2) | (1 << 6), (1 << 2) | (1 << 6) | (1 << 9)]);
}

/// Turning the wheel on keeps the pool and timing.
#[test]
fn the_wheel_row_asks_for_the_option() {
    use mvs_protocol::messages::OptionWire;
    use mvs_ui::menu::custom_text;
    let Some(mut l) = Lobby::new(env()) else { return };
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.click(l.setting("CHAOS WHEEL"));
    let _ = l.screen.view.take_online_cmds();
    l.click(l.setting(custom_text::ON));
    l.setting(custom_text::WHEEL_TIME);
    l.setting("WHEEL RULES");
    l.setting(custom_text::WHEEL_POOL);
    let sent: Vec<(String, mvs_protocol::lobby_rules::WheelOptions)> = l
        .screen
        .view
        .take_online_cmds()
        .into_iter()
        .filter_map(|c| match c {
            OnlineCmd::Send(m) => match *m {
                ClientMessage::LobbySetOption { key, value: OptionWire::Wheel(o), .. } => Some((key, o)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let on = mvs_protocol::lobby_rules::WheelOptions { on: true, ..Default::default() };
    assert_eq!(sent, [("wheel".to_string(), on)]);
}

impl Lobby {
    /// The page's widget `name`; the connection line's are in the page's header (WBP_MenuHeader).
    fn page_w(&self, name: &str) -> WidgetId {
        if name.starts_with("LobbyConnection") {
            let header = self.find("customGame", "WBP_MenuHeader");
            return self.screen.view.tree().find_in(header, name);
        }
        self.find("customGame", name)
    }

    fn text(&self, name: &str) -> String {
        self.screen.view.tree().widget(self.page_w(name)).text.clone()
    }

    fn color(&self, name: &str) -> [f64; 4] {
        self.screen.view.tree().widget(self.page_w(name)).color
    }

    fn shown(&self, name: &str) -> bool {
        self.screen.view.tree().widget(self.page_w(name)).vis != Vis::Collapsed
    }

    /// The button `w`'s interactor takes clicks.
    fn takes_clicks(&self, w: WidgetId) -> bool {
        let i = self.screen.view.tree().find_in(w, "UI_Interactor");
        self.screen.view.manager.interactor(i).expect("an interactor").enabled
    }

    /// Every empty slot's invite button takes clicks.
    fn invites_take_clicks(&self) -> Vec<bool> {
        let t = self.screen.view.tree();
        let mut out = Vec::new();
        for team in ["WBP_CustomGameTeam", "WBP_CustomGameTeam_1", "WBP_CustomGameTeam_ffa"] {
            let team = self.find("customGame", team);
            for n in 1..=4 {
                let slot = t.find_in(team, &format!("EmptySlot{n}"));
                out.push(self.takes_clicks(t.find_in(slot, "btn_InvitePlayer")));
            }
        }
        out
    }

    /// The session's link becomes `link` (the next frames' view).
    fn link(&mut self, link: SessionLink) {
        if let Some(s) = self.screen.view.session.online.session.as_mut() {
            s.link = Some(link);
        }
        self.frames(2, &[]);
    }
}

/// (the port's own) The connection line under the page's title says how the lobby is connected, its state word in the
/// state's colour and no round trip (the top-right ping line's); a local lobby says why with what to do as its tip,
/// and keeps its code's and settings' buttons in view, greyed, with its invites off; online again gives them back.
#[test]
fn the_connection_line_says_the_link_and_greys_a_local_lobby() {
    use mvs_ui::hud::ping::GREEN;
    use mvs_ui::menu::custom_text as t;
    // the title's cream (WBP_MenuHeader txt_PageTitle)
    const CREAM: [f64; 4] = [0.89627, 0.973446, 0.871367, 1.0];
    let Some(mut l) = Lobby::new(env()) else { return };
    assert!(l.shown("LobbyConnection"));
    assert_eq!(l.text("LobbyConnectionHead"), "ONLINE");
    assert_eq!(l.color("LobbyConnectionHead"), GREEN);
    assert_eq!(l.text("LobbyConnectionDetail"), "via MVS Classic");
    assert_eq!(l.color("LobbyConnectionDetail"), CREAM);
    assert!(!l.shown("LobbyConnectionTip"));
    let header = l.find("customGame", "WBP_MenuHeader");
    assert_eq!(l.screen.view.tree().find_opt(header, "LobbyConnectionPing"), None, "the line has no round trip");
    let (code, settings) = (l.find("customGame", "LobbyCodeButton"), l.find("customGame", "LobbySettingsButton"));
    assert!(l.takes_clicks(code) && l.takes_clicks(settings));
    assert!(l.invites_take_clicks().iter().all(|&b| b));
    assert!(l.shown("LobbyCodeView"));

    l.link(SessionLink::Epic);
    assert_eq!(l.text("LobbyConnectionHead"), "ONLINE");
    assert_eq!(l.text("LobbyConnectionDetail"), "via Epic");
    l.link(SessionLink::Lan { at: "192.168.1.5:7777".into() });
    assert_eq!(l.text("LobbyConnectionHead"), "LAN");
    assert_eq!(l.text("LobbyConnectionDetail"), "192.168.1.5:7777");

    l.link(SessionLink::Local(LocalReason::Offline(OfflineWhy::NotReached)));
    assert_eq!(l.text("LobbyConnectionHead"), "OFFLINE");
    assert_ne!(l.color("LobbyConnectionHead"), GREEN);
    assert_eq!(l.text("LobbyConnectionDetail"), t::WHY_NOT_REACHED);
    assert!(l.shown("LobbyConnectionTip"), "what to do is the line's tip");
    assert!(l.shown("LobbyCodeButton") && l.shown("LobbySettingsButton"), "keep both buttons visible");
    assert!(!l.shown("ResetToDefaultsButton"));
    assert!(!l.takes_clicks(code) && l.takes_clicks(settings));
    l.click(settings);
    assert!(l.up("customGameSettings"));
    l.setting("OVERVIEW");
    l.setting("FIGHTERS");
    assert!(!l.settings_text().iter().any(|&w| l.screen.view.tree().widget(w).text == "ROOM ACCESS"));
    l.click(l.setting("DONE"));
    l.frames(30, &[]);
    assert!(l.invites_take_clicks().iter().all(|&b| !b));
    assert!(!l.shown("LobbyCodeView"), "a local lobby has no code to show");
    l.link(SessionLink::Local(LocalReason::MadeOffline));
    assert_eq!(l.text("LobbyConnectionDetail"), t::LOBBY_LOCAL_MADE_OFFLINE);
    l.link(SessionLink::Local(LocalReason::CannotHost));
    assert_eq!(l.text("LobbyConnectionDetail"), t::LOBBY_LOCAL_CANNOT_HOST);

    l.link(SessionLink::Relay);
    assert!(l.takes_clicks(code) && l.takes_clicks(settings));
    assert!(l.invites_take_clicks().iter().all(|&b| b));
    assert!(!l.shown("LobbyConnectionTip"));
    for name in ["LobbyConnectionHead", "LobbyConnectionDetail"] {
        assert!(!l.text(name).contains('\u{b7}'), "no separator dot: {name}");
    }
}

/// (the port's own) A run with no net service at all makes a UI-only local lobby: its line is local for the menus'
/// reason.
#[test]
fn a_lobby_with_no_net_service_says_why_it_is_local() {
    let Some(mut env) = env() else { return };
    let view = MenuView::new(env.bundle.clone(), env.text.clone(), SIZE);
    let mut screen = MenuScreen::new(view, &mut env.run());
    screen.view.session.online =
        OnlineView { line: OnlineLine::Offline(OfflineWhy::TurnedOff), ..OnlineView::default() };
    screen.with_cx(&mut env.run(), |cx| Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", ""));
    let mut l = Lobby { env, screen, out: ElementList::default(), n: 0, online_ms: 0.0 };
    l.frames(30, &[]);
    assert_eq!(l.text("LobbyConnectionHead"), "OFFLINE");
    assert_eq!(l.text("LobbyConnectionDetail"), mvs_ui::menu::custom_text::WHY_TURNED_OFF);
    let code = l.find("customGame", "LobbyCodeButton");
    assert!(l.shown("LobbyCodeButton") && !l.takes_clicks(code));
}

/// The Versus lobby shows its eight places, and still does after Versus is picked again from the Game Mode drop (a
/// pick the lobby does not answer: the empty slots keep the last count of free places).
#[test]
fn a_versus_lobby_keeps_its_eight_places() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let open = |l: &Lobby, team: &str| {
        let t = l.find("customGame", team);
        (1..=8)
            .filter_map(|n| l.screen.view.tree().find_opt(t, &format!("EmptySlot{n}")))
            .filter(|&s| l.screen.view.tree().widget(s).vis != Vis::Collapsed)
            .count()
    };
    let places = |l: &Lobby| (open(l, "WBP_CustomGameTeam"), open(l, "WBP_CustomGameTeam_1"));
    assert_eq!(places(&l), (3, 4));
    // (the drop's click event as its list's Versus row fires it)
    let drop = l.find("customGame", "UI_DropGameMode");
    l.screen.with_cx(&mut l.env.run(), |cx| {
        cx.visit::<DropMenu, _>(drop, |m, cx| cx.emit(m, |c| &c.on_click, &(0, "versus".to_string())));
    });
    l.frames(10, &[]);
    assert_eq!(places(&l), (3, 4));
}

/// A bot of the lobby's answers.
fn bot(n: usize) -> LobbyPlayer {
    LobbyPlayer { account_id: format!("bot{n}"), username: format!("Bot {n}"), is_bot: true, difficulty: 4, ..me() }
}

/// The lobby's answer with `teams` and `style`.
fn lobby_with(teams: Vec<Vec<LobbyPlayer>>, style: LobbyStyle) -> OnlineEvent {
    let data = LobbyData { leader_id: "local".into(), teams, team_style: style, ..LobbyRules::new().data() };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: "teams".into(), data, who: None }))
}

/// The shown cells (player rows and empty slots) of the column `team`, with their painted (top, bottom).
fn cells(l: &Lobby, team: &str) -> Vec<(f64, f64)> {
    let t = l.screen.view.tree();
    let col = l.find("customGame", team);
    let shown = |w: WidgetId| {
        let mut x = Some(w);
        while let Some(y) = x {
            if t.widget(y).vis == Vis::Collapsed || t.widget(y).vis == Vis::Hidden {
                return false;
            }
            x = t.widget(y).parent;
        }
        true
    };
    t.post_order(col)
        .into_iter()
        .filter(|&w| t.user_class(w) == Some("WBP_CustomGamePlayer") && shown(w))
        .filter_map(|w| top_bottom(l, w))
        .collect()
}

/// The lobby always shows every place it has (two Versus columns of four, eight in Free For All), each above the
/// chat, at every count of players.
#[test]
fn every_place_of_a_big_lobby_shows_above_the_chat() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let chat_top = |l: &Lobby| top_bottom(l, l.find("customGame", "LobbyChat")).expect("the chat painted").0;
    let check = |l: &Lobby, team: &str, want: usize| {
        let c = cells(l, team);
        assert_eq!(c.len(), want, "{team} shows {want} places");
        let top = chat_top(l);
        let chat = top_bottom(l, l.find("customGame", "LobbyChat")).unwrap();
        let start = top_bottom(l, l.find("customGame", "Btn_StartMatch")).unwrap();
        // (the chat runs down beside the buttons, at most to their foot, the spectator block beside it: it keeps
        // at least 80 of the height)
        assert!(chat.1 <= start.1 && chat.1 - chat.0 >= 80.0, "the chat at {chat:?} keeps its room by {start:?}");
        for (a, b) in c {
            assert!(b <= top, "{team}: a place at {a}..{b} under the chat's top {top}");
        }
    };
    check(&l, "WBP_CustomGameTeam", 4);
    check(&l, "WBP_CustomGameTeam_1", 4);
    let versus = vec![vec![me(), bot(1), bot(2), bot(3)], vec![bot(4), bot(5), bot(6), bot(7)]];
    l.screen.view.session.online.events = vec![lobby_with(versus, LobbyStyle::Versus)];
    l.frames(30, &[]);
    check(&l, "WBP_CustomGameTeam", 4);
    check(&l, "WBP_CustomGameTeam_1", 4);
    let five = vec![vec![me(), bot(1), bot(2)], vec![bot(3), bot(4)]];
    l.screen.view.session.online.events = vec![lobby_with(five, LobbyStyle::FreeForAll)];
    l.frames(30, &[]);
    check(&l, "WBP_CustomGameTeam_ffa", 8);
    let ffa = vec![vec![me(), bot(1), bot(2), bot(3)], vec![bot(4), bot(5), bot(6), bot(7)]];
    l.screen.view.session.online.events = vec![lobby_with(ffa, LobbyStyle::FreeForAll)];
    l.frames(30, &[]);
    check(&l, "WBP_CustomGameTeam_ffa", 8);
}

/// (the port's own) The ring-out drop offers 1 to 8 (the build's 1 to 4, then 5 to 8 for the lobbies of up to
/// eight), and a pick of 8 is sent to the lobby.
#[test]
fn the_ringout_drop_offers_up_to_eight() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let drop = l.find("customGame", "UI_DropRingouts");
    let items = l.screen.view.tree().props(drop).get("Items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let id = |i: &serde_json::Value| i.get(P_ID).and_then(|v| v.as_str()).unwrap_or("").to_string();
    assert_eq!(items.iter().map(id).collect::<Vec<_>>(), ["1", "2", "3", "4", "5", "6", "7", "8"]);
    l.screen.view.take_online_cmds();
    l.screen.with_cx(&mut l.env.run(), |cx| {
        cx.visit::<DropMenu, _>(drop, |m, cx| cx.emit(m, |c| &c.on_click, &(7, "8".to_string())));
    });
    l.frames(2, &[]);
    let sent: Vec<u32> = l
        .screen
        .view
        .take_online_cmds()
        .into_iter()
        .filter_map(|c| match c {
            OnlineCmd::Send(m) => match *m {
                ClientMessage::LobbySetNumRingoutsForWin { n } => Some(n),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(sent, [8]);
}

#[test]
fn only_score_based_free_for_all_hides_unlimited_time() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let drop = l.find("customGame", "UI_DropTime");
    let choices = |l: &Lobby| {
        let items = l.screen.view.tree().props(drop)["Items"].as_array().unwrap();
        items.iter().map(|item| item[P_ID].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    let all = choices(&l);
    let timed: Vec<_> = all.iter().filter(|id| id.as_str() != "0").cloned().collect();
    assert_eq!(all.len(), timed.len() + 1);
    let update = |l: &mut Lobby, ev: &str, style: LobbyStyle, stocks: bool, seconds: u32| {
        let mut data = LobbyData {
            leader_id: "local".into(),
            teams: vec![vec![me(), bot(1)], vec![bot(2)]],
            team_style: style,
            match_duration: seconds,
            ..LobbyRules::new().data()
        };
        data.options.stocks = stocks;
        l.screen.view.session.online.events.push(OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
            id: "L1".into(),
            ev: ev.into(),
            data,
            who: None,
        })));
        l.frames(3, &[]);
        let menu = l.screen.view.controller_ref::<DropMenu>(drop).unwrap();
        assert_eq!(menu.current_selected_id, seconds.to_string());
    };
    let pick = |l: &mut Lobby, id: &str| {
        l.screen.view.take_online_cmds();
        l.screen.with_cx(&mut l.env.run(), |cx| {
            cx.visit::<DropMenu, _>(drop, |m, cx| cx.emit(m, |c| &c.on_click, &(0, id.to_string())));
        });
        l.frames(2, &[]);
        l.screen.view.take_online_cmds().into_iter().find_map(|cmd| match cmd {
            OnlineCmd::Send(m) => match *m {
                ClientMessage::LobbySetMatchDuration { sec } => Some(sec),
                _ => None,
            },
            _ => None,
        })
    };

    let stage_rules = |l: &mut Lobby| {
        let select = l.find("customGame", "SelectMapsButton");
        l.click(select);
        let rules = l.find("mapSelector", "Rules");
        let text = l.screen.view.tree().widget(rules).text.clone();
        let back = l.stages().back;
        l.click(back);
        assert!(!l.up("mapSelector"));
        text
    };

    assert_eq!(pick(&mut l, "0"), Some(0));
    update(&mut l, "matchDuration", LobbyStyle::Versus, false, 0);
    update(&mut l, "teamStyle", LobbyStyle::FreeForAll, false, 420);
    assert_eq!(choices(&l), timed);
    assert_eq!(pick(&mut l, "0"), None);
    assert_eq!(pick(&mut l, "150"), Some(150));
    update(&mut l, "matchDuration", LobbyStyle::FreeForAll, false, 150);
    assert_eq!(stage_rules(&mut l), "Free for all · Highest Score Wins · 2:30");
    update(&mut l, "options", LobbyStyle::FreeForAll, true, 150);
    assert_eq!(choices(&l), all);
    assert_eq!(pick(&mut l, "0"), Some(0));
    update(&mut l, "matchDuration", LobbyStyle::FreeForAll, true, 0);
    assert_eq!(stage_rules(&mut l), "Free for all · 4 stocks · Unlimited");
    update(&mut l, "options", LobbyStyle::FreeForAll, false, 420);
    assert_eq!(choices(&l), timed);
    update(&mut l, "teamStyle", LobbyStyle::Versus, false, 420);
    assert_eq!(choices(&l), all);
}

/// A spectator of the lobby's answers.
fn spectator(n: usize) -> LobbyPlayer {
    LobbyPlayer { account_id: format!("spec{n}"), username: format!("Watcher {n}"), ..me() }
}

/// The lobby's answer with `teams` and `spectators`, every human ready.
fn lobby_watched(teams: Vec<Vec<LobbyPlayer>>, spectators: Vec<LobbyPlayer>) -> OnlineEvent {
    let ready = teams.iter().flatten().chain(&spectators).filter(|p| !p.is_bot).map(|p| p.account_id.clone()).collect();
    let data = LobbyData { leader_id: "local".into(), teams, spectators, ready, ..LobbyRules::new().data() };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: "teams".into(), data, who: None }))
}

impl Lobby {
    /// The Start button takes a click.
    fn start_on(&self) -> bool {
        let i = self.screen.view.tree().find_in(self.find("customGame", "Btn_StartMatch"), "UI_Interactor");
        self.screen.view.manager.interactor(i).is_some_and(|s| s.get_interactable())
    }

    /// The error line over the buttons, None while hidden.
    fn error_line(&self) -> Option<String> {
        let w = self.screen.view.tree().widget(self.find("customGame", "ErrorInfoText"));
        (w.vis != Vis::Hidden && w.vis != Vis::Collapsed).then(|| w.text.clone())
    }

    /// The start requests the page sent since the last call.
    fn starts_sent(&mut self) -> usize {
        let cmds = self.screen.view.take_online_cmds();
        cmds.iter()
            .filter(|c| matches!(c, OnlineCmd::Send(m) if matches!(**m, ClientMessage::LobbyStartMatch { .. })))
            .count()
    }
}

/// Beside the chat, the spectator block's box starts at the chat's top and ends over the error line and the buttons,
/// the switch and the slots in it; the chat's foot is the buttons' foot.
#[test]
fn the_spectator_box_lines_up_with_the_chat() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events =
        vec![lobby_watched(vec![vec![me(), bot(1)], vec![bot(2), bot(3)]], vec![spectator(1), spectator(2)])];
    l.frames(30, &[]);
    let at = |l: &Lobby, n: &str| top_bottom(l, l.find("customGame", n)).unwrap_or_else(|| panic!("{n} painted"));
    let (chat, log, panel) = (at(&l, "LobbyChat"), at(&l, "LobbyChatLog"), at(&l, "SpectatorPanel"));
    let (switch, slots, error, start) =
        (at(&l, "JoinSpectatorOrPlayer"), at(&l, "AddSpectatorsBox"), at(&l, "Overlay_87"), at(&l, "Btn_StartMatch"));
    assert!((chat.1 - start.1).abs() < 0.5, "the chat's foot {chat:?} is the buttons' {start:?}");
    assert!((panel.0 - log.0).abs() < 0.5, "the box's top {panel:?} is the chat's {log:?}");
    assert!(panel.1 <= error.0 && error.1 <= start.0, "the box {panel:?} over the error line {error:?} and {start:?}");
    for (n, w) in [("switch", switch), ("slots", slots)] {
        assert!(w.0 >= panel.0 && w.1 <= panel.1, "the {n} at {w:?} in the box {panel:?}");
    }
    assert!(switch.1 <= slots.0, "the switch {switch:?} over the slots {slots:?}");
}

/// (the port's own) A lobby whose humans all joined the spectators has nobody to play its match: Start is off and
/// the error line says why; a click sends no start. With a human back on a team it starts.
#[test]
fn a_lobby_of_spectators_and_bots_does_not_start() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events =
        vec![lobby_watched(vec![vec![bot(1)], vec![bot(2)]], vec![me(), spectator(1)])];
    l.frames(30, &[]);
    assert!(!l.start_on(), "Start is off");
    assert_eq!(l.error_line().as_deref(), Some(mvs_ui::menu::custom_text::BLOCKER_NO_PLAYER));
    l.starts_sent();
    let b = l.find("customGame", "Btn_StartMatch");
    l.click(b);
    assert_eq!(l.starts_sent(), 0, "no start went out");
    assert_eq!(l.screen.view.manager.fader, 0.0, "the lobby did not fade out");
    l.screen.view.session.online.events =
        vec![lobby_watched(vec![vec![me(), bot(1)], vec![bot(2), bot(3)]], vec![spectator(1)])];
    l.frames(30, &[]);
    assert!(l.start_on(), "Start is on with a human playing");
    assert_eq!(l.error_line(), None);
}

fn spectator_leader(busy: bool) -> OnlineEvent {
    let data = LobbyData {
        leader_id: "local".into(),
        teams: vec![vec![spectator(1)], vec![spectator(2)]],
        spectators: vec![me()],
        ready: vec!["spec1".into(), "spec2".into()],
        busy,
        ..LobbyRules::new().data()
    };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: "teams".into(), data, who: None }))
}

#[test]
fn a_spectating_leader_can_start_and_stay_in_the_lobby_until_the_next_compatible_match() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events = vec![spectator_leader(false)];
    l.frames(10, &[]);
    assert!(l.start_on());
    let button = l.find("customGame", "Btn_StartMatch");
    l.click(button);
    assert_eq!(l.starts_sent(), 1);
    l.screen.view.session.online.events = vec![spectator_leader(true)];
    l.frames(60, &[]);
    assert_eq!(l.screen.view.manager.fader, 0.0, "don't wait behind the fade");
    assert!(!l.start_on());
    let label = l.screen.view.tree().find_in(button, "label");
    assert_eq!(l.screen.view.tree().widget(label).text, mvs_ui::menu::custom_text::WAIT_TO_WATCH);
    let join = l.find("customGame", "Button_JoinPlayers");
    let i = l.screen.view.tree().find_in(join, "UI_Interactor");
    let maps = l.find("customGame", "SelectMapsButton");
    assert!(!l.screen.view.manager.interactor(i).unwrap().get_interactable());
    assert_eq!(l.screen.view.tree().widget(maps).vis, Vis::Collapsed);
    l.click(join);
    let cmds = l.screen.view.take_online_cmds();
    assert!(!cmds.iter().any(|c| matches!(c, OnlineCmd::Send(m) if matches!(**m, ClientMessage::LobbyJoinPlayers))));
    let loading = l.find("customGame", "LoadingIndicator");
    assert_eq!(l.screen.view.tree().widget(loading).vis, Vis::Collapsed);
    l.screen.view.session.online.events = vec![spectator_leader(false)];
    l.frames(10, &[]);
    assert!(l.start_on(), "the host can start the next round");
    assert!(l.screen.view.manager.interactor(i).unwrap().get_interactable());
    assert_ne!(l.screen.view.tree().widget(maps).vis, Vis::Collapsed);

    // A late arrival on a team can still switch to watching the current match.
    let mut late = lobby_watched(vec![vec![me()], vec![spectator(1)]], vec![]);
    if let OnlineEvent::Server(msg) = &mut late
        && let ServerMessage::LobbyState { data, .. } = &mut **msg
    {
        data.busy = true;
        data.leader_id = "spec1".into();
    }
    l.screen.view.session.online.events = vec![late];
    l.frames(12, &[]);
    assert!(!l.start_on(), "no ready toggle during a match");
    l.click(l.find("customGame", "Button_JoinSpectators"));
    let cmds = l.screen.view.take_online_cmds();
    assert!(cmds.iter().any(|c| matches!(c, OnlineCmd::Send(m) if matches!(**m, ClientMessage::LobbyJoinSpectators))));
}

/// A start the lobby refuses at once (inside the fade out of the click) fades the lobby back in once that fade is
/// over: the fade in was dropped while the fade out ran, which left the lobby black.
#[test]
fn a_start_refused_at_once_fades_the_lobby_back_in() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events =
        vec![lobby_watched(vec![vec![me(), bot(1)], vec![bot(2), bot(3)]], Vec::new())];
    l.frames(30, &[]);
    assert!(l.start_on(), "Start is on");
    l.starts_sent();
    let b = l.find("customGame", "Btn_StartMatch");
    let (x, y) = l.centre(b);
    l.frames(3, &[MenuInput::MouseMove { x, y }]);
    l.frames(3, &[MenuInput::MouseButton { button: 0, down: true }]);
    l.frames(1, &[MenuInput::MouseButton { button: 0, down: false }]);
    assert_eq!(l.starts_sent(), 1, "the start went out");
    assert!(l.screen.view.manager.transition_running(), "the fade out runs");
    l.screen.view.session.online.events = vec![OnlineEvent::Server(Box::new(ServerMessage::LobbyStartFailed))];
    l.frames(1, &[]);
    assert!(l.screen.view.manager.fader < 1.0, "the refusal came inside the fade out");
    l.frames(60, &[]);
    assert_eq!(l.screen.view.manager.fader, 0.0, "the lobby is back in view");
    assert!(!l.screen.view.manager.is_transitioning());
}

/// (the port's own) A start the lobby never answers fades the lobby back in after a while, Start on again.
#[test]
fn an_unanswered_start_fades_the_lobby_back_in() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.screen.view.session.online.events =
        vec![lobby_watched(vec![vec![me(), bot(1)], vec![bot(2), bot(3)]], Vec::new())];
    l.frames(30, &[]);
    l.starts_sent();
    let b = l.find("customGame", "Btn_StartMatch");
    l.click(b);
    assert_eq!(l.starts_sent(), 1, "the start went out");
    l.frames(60, &[]);
    assert_eq!(l.screen.view.manager.fader, 1.0, "black while the start waits");
    l.frames(11 * 60, &[]);
    assert_eq!(l.screen.view.manager.fader, 0.0, "the lobby is back in view");
    assert!(l.start_on(), "Start is on again");
}

/// A lobby state `ev` from the host core: this player alone and its leader, of `style` with `maps` enabled.
fn state(ev: &str, style: LobbyStyle, maps: &[&str]) -> OnlineEvent {
    let data = LobbyData {
        leader_id: "local".into(),
        teams: vec![vec![me()], Vec::new()],
        team_style: style,
        enabled_maps: maps.iter().map(|m| m.to_string()).collect(),
        map_weathers: vec![Weather::DEFAULT; maps.len()],
        ..LobbyRules::new().data()
    };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: ev.into(), data, who: None }))
}

/// A Free For All lobby offers only CustomFreeForAll's maps (UI_LAB_MapSelector IsMapAvailable? on the
/// lobby's SelectedRotation): Sky Arena's 1 vs 1 layouts, whose players 3 and 4 start past the floor's end, are
/// shown closed and never ticked; a lobby that holds one when it turns Free For All has its leader's game send the
/// maps without it, and the lobby's first map when none is left.
#[test]
fn a_free_for_all_lobby_takes_no_1v1_map() {
    let Some(e) = env() else { return };
    let small = ["map_m011_small", "map_m011_smallnoplat"];
    if small.iter().any(|m| !mvs_ui::menu::widgets::custom_game::lobby_map_fits(&e.bundle, m, LobbyStyle::Versus)) {
        eprintln!("the dev store's bundle has no Sky Arena 1 vs 1 map: skipped");
        return;
    }
    let large = "map_m011_largenoplat";
    let both = [small[0], large];
    // a Free For All lobby made with a 1 vs 1 map: its leader's game sends the lobby's maps without it
    let mut l = Lobby::open(e, 0.0, vec![OnlineEvent::Opened, state("started", LobbyStyle::FreeForAll, &both)]);
    let sent: Vec<Vec<String>> = l.maps_sent().into_iter().map(|v| v.into_iter().map(|(m, _)| m).collect()).collect();
    assert_eq!(sent.first().map(Vec::as_slice), Some(&[large.to_string()][..]), "{sent:?}");
    // the picker: every custom map shown, the 1 vs 1 ones closed and not ticked
    l.screen.view.session.online.events.push(state("enabledMaps", LobbyStyle::FreeForAll, &both));
    l.frames(10, &[]);
    let b = l.find("customGame", "SelectMapsButton");
    l.click(b);
    l.frames(30, &[]);
    let m = l.screen.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    let open: Vec<(String, bool)> = l
        .screen
        .with_cx(&mut l.env.run(), |cx| {
            cx.visit::<StageSelect, _>(m, |s, _| {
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
    assert_eq!(open.iter().find(|(n, _)| n == large).map(|(_, o)| *o), Some(true), "{large} open");
    assert!(!l.ticked().iter().any(|n| small.contains(&n.as_str())), "a 1 vs 1 map is not ticked");
    l.click_card(0);
    let all = l.ticked();
    assert!(!all.is_empty() && !all.iter().any(|n| small.contains(&n.as_str())), "Random ticks no 1 vs 1 map");
    l.key("Escape");
    l.frames(10, &[]);
    let _ = l.maps_sent();
    // a Versus lobby on a 1 vs 1 map alone turns Free For All: the lobby's first map in its place
    l.screen.view.session.online.events.push(state("enabledMaps", LobbyStyle::Versus, &small[..1]));
    l.frames(10, &[]);
    assert!(l.maps_sent().is_empty(), "Versus takes a 1 vs 1 map");
    l.screen.view.session.online.events.push(state("teamStyle", LobbyStyle::FreeForAll, &small[..1]));
    l.frames(10, &[]);
    let sent: Vec<Vec<String>> = l.maps_sent().into_iter().map(|v| v.into_iter().map(|(m, _)| m).collect()).collect();
    assert_eq!(sent, [vec![large.to_string()]], "the lobby's first map");
}

/// A match draws only the maps whose custom rotation holds its team style: a Free For All or teams never a
/// 1 vs 1 map, a 1 vs 1 a 1 vs 1 map or (the port's Versus) a teams map.
#[test]
fn a_match_draws_only_the_maps_of_its_rotation() {
    use mvs_protocol::lobby_rules::MatchShape;
    use mvs_protocol::setup::{FREE_FOR_ALL, ONE_VS_ONE, TWO_VS_TWO};
    use mvs_ui::menu::widgets::custom_game::map_plays;
    let Some(e) = env() else { return };
    let b = &e.bundle;
    let shape = |team_style| MatchShape { team_style, big: false };
    for m in ["map_m011_small", "map_m011_smallnoplat"] {
        if b.menu.as_ref().is_none_or(|x| !x.maps.contains_key(m)) {
            eprintln!("no {m} in the dev store's bundle: skipped");
            return;
        }
        assert!(map_plays(b, m, shape(ONE_VS_ONE)), "{m} 1 vs 1");
        assert!(!map_plays(b, m, shape(TWO_VS_TWO)), "{m} teams");
        assert!(!map_plays(b, m, shape(FREE_FOR_ALL)), "{m} Free For All");
    }
    for s in [ONE_VS_ONE, TWO_VS_TWO, FREE_FOR_ALL] {
        assert!(map_plays(b, "map_m011_largenoplat", shape(s)), "Sky Arena, style {s}");
    }
    // the lobby's start: a Free For All with both enabled draws Sky Arena alone
    let mut r = LobbyRules::new();
    r.add_player("local", "Tester", "");
    for t in [0, 1, 1] {
        r.add_bot(t, "finn", "", 3);
    }
    r.set_team_style(LobbyStyle::FreeForAll);
    r.set_maps(&["map_m011_small".into(), "map_m011_largenoplat".into()]);
    assert_eq!(r.match_maps(&|m, s| map_plays(b, m, s)), ["map_m011_largenoplat"]);
}

#[test]
fn random_in_a_full_lobby_picks_every_layout() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let teams = vec![vec![me(), bot(1), bot(2), bot(3)], vec![bot(4), bot(5), bot(6), bot(7)]];
    l.screen.view.session.online.events = vec![lobby_with(teams, LobbyStyle::Versus)];
    l.frames(30, &[]);
    let button = l.find("customGame", "SelectMapsButton");
    l.click(button);
    l.frames(30, &[]);
    l.click_card(0);
    let picks = l.ticked();
    for map in l.screen.view.offline_maps() {
        assert!(picks.contains(map), "Random missed {map}");
    }
}

#[test]
fn every_playable_map_can_be_the_only_map_of_a_big_match() {
    use mvs_ui::menu::local_play_match::local_map_plays;
    use mvs_ui::menu::widgets::custom_game::map_plays;
    let Some(e) = env() else { return };
    let b = &e.bundle;
    let maps = &b.menu.as_ref().unwrap().offline_maps;
    assert!(maps.iter().any(|m| m == "map_custom_moonbridge"));
    assert!(maps.len() >= 21);
    for style in [LobbyStyle::Versus, LobbyStyle::FreeForAll] {
        let mut r = LobbyRules::new();
        r.add_player("local", "Tester", "");
        r.set_team_style(style);
        let mut lp = mvs_settings::LocalPlaySettings {
            team_style: if style == LobbyStyle::Versus { 1 } else { 2 },
            ..Default::default()
        };
        for i in 1..8 {
            r.add_bot(if style == LobbyStyle::Versus { i % 2 } else { 0 }, "finn", "", 3);
            if i < 4 {
                continue;
            }
            assert!(r.is_big());
            lp.players = (0..=i).map(mvs_settings::LocalPlayPlayer::seat).collect();
            for map in maps {
                r.set_maps(std::slice::from_ref(map));
                assert_eq!(r.match_maps(&|m, s| map_plays(b, m, s)), std::slice::from_ref(map));
                assert!(local_map_plays(b, &lp, map), "{map} {style:?} {i}");
            }
        }
    }
}

/// The first pad press focuses the first tab. Move along the tabs and into a scrolling list.
#[test]
fn a_pad_can_open_and_scroll_through_mutators() {
    let Some(mut l) = Lobby::new(env()) else { return };
    l.click(l.find("customGame", "LobbySettingsButton"));
    l.key("Gamepad_DPad_Down");
    let focus = l.screen.view.manager.get_currently_focused(0).expect("a tab has focus");
    let (x, y) = l.centre(focus);
    let (u, v) = l.centre(l.setting("OVERVIEW"));
    let (left, right) = left_right(&l, focus).unwrap();
    assert!((left..right).contains(&u) && (y - v).abs() < 5., "first focus at {x},{y}, Overview at {u},{v}");
    for _ in 0..3 {
        l.key("Gamepad_DPad_Down");
    }
    l.key("Gamepad_FaceButton_Bottom");
    l.setting(mvs_ui::menu::custom_text::MUTATORS[1]);
    let sb = l.find("customGameSettings", "SettingsScroll");
    assert_eq!(mvs_ui::menu::scroll::scroll_offset(l.screen.view.tree_mut(), sb), 0.);
    for _ in 0..60 {
        l.frames(1, &[MenuInput::Analog { key: "Gamepad_RightY", value: -1.0, player: 0 }]);
    }
    l.frames(1, &[MenuInput::Analog { key: "Gamepad_RightY", value: 0., player: 0 }]);
    l.frames(30, &[]);
    assert!(mvs_ui::menu::scroll::scroll_offset(l.screen.view.tree_mut(), sb) > 100.);
    let (top, bottom) = top_bottom(&l, sb).unwrap();
    let (_, y) = l.centre(l.setting(mvs_ui::menu::custom_text::MUTATORS[9]));
    assert!((top..bottom).contains(&y));
    l.click(l.setting("FIGHTERS"));
    assert_eq!(mvs_ui::menu::scroll::scroll_offset(l.screen.view.tree_mut(), sb), 0.);
}

/// A lobby of `teams` led by `leader`, its team count set, only the players of `ready` ready.
fn lobby_of(leader: &str, teams: Vec<Vec<LobbyPlayer>>, spectators: Vec<LobbyPlayer>, ready: &[&str]) -> OnlineEvent {
    let mut rules = LobbyRules::new();
    rules.options.teams = teams.len() as u8;
    let ready = ready.iter().map(|r| (*r).to_string()).collect();
    let data = LobbyData { leader_id: leader.into(), teams, spectators, ready, ..rules.data() };
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: "teams".into(), data, who: None }))
}

/// The teams go right, then down, over the chat, and the chat and the spectators keep their size: two teams stand side
/// by side, a third and a fourth in a row under them, each as wide as one of two.
#[test]
fn every_team_count_keeps_the_chat_and_the_spectators_their_size() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let mut sizes = Vec::new();
    for n in [2usize, 3, 4, 2, 4] {
        let teams = (0..n).map(|t| if t == 0 { vec![me(), bot(1)] } else { vec![bot(1 + t)] }).collect();
        l.screen.view.session.online.events = vec![lobby_of("local", teams, vec![spectator(1)], &[])];
        l.frames(30, &[]);
        let at = |l: &Lobby, w: &str| top_bottom(l, l.find("customGame", w)).unwrap_or_else(|| panic!("{w} painted"));
        sizes.push((at(&l, "LobbyChat"), at(&l, "SpectatorPanel"), at(&l, "AddSpectatorsBox")));
        let mut boxes = Vec::new();
        for t in 0..n {
            let name = if t == 0 { "WBP_CustomGameTeam".to_string() } else { format!("WBP_CustomGameTeam_{t}") };
            let c = cells(&l, &name);
            assert_eq!(c.len(), 8 / n.next_power_of_two(), "the places of team {} of {n}", t + 1);
            let (top, foot) = c.iter().fold((f64::MAX, 0.0f64), |f, c| (f.0.min(c.0), f.1.max(c.1)));
            assert!(foot <= at(&l, "LobbyChat").0, "team {} of {n} ends at {foot}, over the chat", t + 1);
            let high = if n == 2 { 99.0 } else { 94.5 };
            assert!(c.iter().all(|c| (c.1 - c.0 - high).abs() < 1.5), "one card height: {c:?}");
            let (left, right) = left_right(&l, l.find("customGame", &name)).expect("the team is painted");
            boxes.push((left, right, top, foot));
        }
        for (t, b) in boxes.iter().enumerate() {
            let (over, beside) = (boxes[t % 2], boxes[t - t % 2]);
            assert!((b.0 - over.0).abs() < 1.5 && (b.1 - over.1).abs() < 1.5, "one width a column: {boxes:?}");
            assert!((b.2 - beside.2).abs() < 0.5, "a row starts at one height: {boxes:?}");
            assert!(t % 2 == 0 || b.0 > beside.1, "right of the one before: {boxes:?}");
            assert!(t < 2 || b.2 > over.3, "under the first row: {boxes:?}");
        }
    }
    for s in &sizes {
        for (a, b) in [(s.0, sizes[0].0), (s.1, sizes[0].1), (s.2, sizes[0].2)] {
            assert!((a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5, "one size in every lobby: {sizes:?}");
        }
    }
}

/// The leader sees who is ready on the players' cards and whom the start waits for; the line goes with the lead.
#[test]
fn the_leader_sees_who_is_not_ready() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let (a, b) = (spectator(1), spectator(2));
    let teams = || vec![vec![me(), a.clone()], vec![b.clone()]];
    let ready = [a.account_id.as_str(), "local"];
    l.screen.view.session.online.events = vec![lobby_of("local", teams(), vec![], &ready)];
    l.frames(30, &[]);
    let t = l.screen.view.tree();
    let page = l.screen.view.manager.get_modal("customGame").expect("the lobby");
    let mut tags = Vec::new();
    let mut todo = vec![page];
    while let Some(w) = todo.pop() {
        let x = t.widget(w);
        if x.vis == Vis::Collapsed {
            continue;
        }
        if x.name == "ReadyTag" {
            tags.push(x.text.to_lowercase());
        }
        todo.extend(&x.children);
    }
    tags.sort();
    assert_eq!(tags, ["not ready", "ready"], "a tag on each other player's card");
    let line = l.find("customGame", "ErrorInfoText");
    let shown = l.screen.view.tree().widget(line);
    assert!(shown.vis != Vis::Hidden && shown.text.contains(&b.username), "waits for {}: {}", b.username, shown.text);
    assert!(!shown.text.contains(&a.username), "{} is ready: {}", a.username, shown.text);
    l.screen.view.session.online.events = vec![lobby_of(&b.account_id, teams(), vec![], &ready)];
    l.frames(30, &[]);
    assert_eq!(l.screen.view.tree().widget(line).vis, Vis::Hidden, "no line for one who gave the lead away");
}

/// The online lobby's layouts drawn to PNGs for a look (`LOBBY_LOOK=<folder>` cargo test --test all
/// custom_lobby_clicks::
/// -- --ignored draw_the_lobby_layouts): two, three and four teams and Free For All as the leader sees them, and
/// three teams as a member and as a spectator do, a spectator invitation and a Winner Stays On countdown with chat.
#[test]
#[ignore]
fn draw_the_lobby_layouts() {
    let Some(mut l) = Lobby::new(env()) else { return };
    let dir = std::env::var("LOBBY_LOOK").unwrap_or_else(|_| ".".into());
    let human = |id: &str, name: &str| LobbyPlayer { account_id: id.into(), username: name.into(), ..me() };
    let rob = || human("rob", "Rob");
    let middle = || human("mid", "MiddleName_22");
    let long = || human("long", "AVeryLongName_123");
    let watchers = || vec![human("s1", "SpecTwo"), human("s2", "AnotherLongName_99")];
    let state = |leader: &str, teams: Vec<Vec<LobbyPlayer>>, spectators: Vec<LobbyPlayer>, style: LobbyStyle| {
        let mut rules = LobbyRules::new();
        rules.options.teams = teams.len() as u8;
        let data = LobbyData {
            leader_id: leader.into(),
            ready: vec!["mid".into(), leader.into()],
            teams,
            spectators,
            team_style: style,
            ..rules.data()
        };
        OnlineEvent::Server(Box::new(ServerMessage::LobbyState {
            id: "L1".into(),
            ev: "teams".into(),
            data,
            who: None,
        }))
    };
    let versus = LobbyStyle::Versus;
    let looks = [
        ("two", state("local", vec![vec![me(), middle(), bot(1)], vec![rob(), long()]], watchers(), versus)),
        ("three", state("local", vec![vec![me(), middle()], vec![rob(), bot(1)], vec![long()]], watchers(), versus)),
        (
            "four",
            state("local", vec![vec![me(), middle()], vec![rob()], vec![long(), bot(1)], vec![]], watchers(), versus),
        ),
        ("ffa", state("local", vec![vec![me(), middle(), bot(1)], vec![rob()]], watchers(), LobbyStyle::FreeForAll)),
        ("member", state("rob", vec![vec![me(), middle()], vec![rob(), bot(1)], vec![long()]], vec![], versus)),
        ("spectator", state("rob", vec![vec![middle()], vec![rob(), bot(1)], vec![long()]], vec![me()], versus)),
    ];
    for (name, event) in looks {
        l.screen.view.session.online.events = vec![event];
        l.frames(60, &[MenuInput::MouseMove { x: 1880.0, y: 600.0 }]);
        l.out = ElementList::default();
        l.frames(1, &[]);
        draw(&mut l, &format!("{dir}/{name}.png"));
    }
    l.select_spectator();
    l.out = ElementList::default();
    l.frames(1, &[]);
    draw(&mut l, &format!("{dir}/invite.png"));
    l.click(l.find("socialInvite", "buttonCancel"));
    l.frames(20, &[]);

    let mut stop = state("rob", vec![vec![rob()], vec![human("mid", "Nova")]], vec![me(), long()], versus);
    if let OnlineEvent::Server(msg) = &mut stop
        && let ServerMessage::LobbyState { data, .. } = &mut **msg
    {
        data.options.rotation = true;
        data.stop =
            Some(mvs_protocol::lobby_rules::RotationStop { pair: vec!["rob".into(), "mid".into()], ms: 10_000 });
    }
    let chat = |from: &str, text: &str| {
        OnlineEvent::Server(Box::new(ServerMessage::Chat {
            from: from.into(),
            to: mvs_protocol::messages::ChatTo::Lobby,
            text: text.into(),
        }))
    };
    l.screen.view.session.online.events = vec![stop, chat("rob", "gg"), chat("mid", "that was close!")];
    l.frames(90, &[MenuInput::MouseMove { x: 1880.0, y: 600.0 }]);
    l.out = ElementList::default();
    l.frames(1, &[]);
    draw(&mut l, &format!("{dir}/rotation.png"));
    assert!(l.shown("LobbyChat") && !l.start_on());
    let t = l.screen.view.tree();
    let label = t.find_in(l.find("customGame", "Btn_StartMatch"), "label");
    assert_eq!(t.widget(label).text, mvs_ui::menu::custom_text::next_game_in(9));
}
