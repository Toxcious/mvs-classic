//! The online lobby's menu tapes: the oracle's lobby-ready and lobby-code scripts played
//! on the custom game page, a fake `OnlineView` standing for the page's net client. The oracle patched a local lobby by
//! hand (`lobbySet`, `lobbyCode`); here the page runs an online lobby fed the server's messages that give the same
//! rules. The tape is written when `MVS_LOBBY_TAPE_OUT` names a folder, to compare with `menu-tape-diff --path
//! CustomGame`. Needs the dev store; without one each test says so and passes.

use std::path::PathBuf;
use std::sync::Arc;

use mvs_protocol::lobby_rules::{LobbyData, LobbyPlayer, LobbyRules};
use mvs_protocol::messages::ServerMessage;
use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::online::{BrowseAnswer, BrowseNote, OnlineCmd, OnlineEvent, OnlineView, SessionLink, SessionView};
use mvs_ui::menu::tape::{MenuHeader, MenuTape};
use mvs_ui::menu::widgets::custom_game::CustomGame;
use mvs_ui::menu::{Manager, MenuInput, MenuScreen, MenuView, NoSound};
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

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("MVS_LOBBY_TAPE_OUT").map(PathBuf::from)
}

fn player(id: &str, name: &str, bot: bool, character: &str, difficulty: i32) -> LobbyPlayer {
    LobbyPlayer {
        account_id: id.into(),
        username: name.into(),
        is_bot: bot,
        character: character.into(),
        skin: String::new(),
        difficulty,
        icon: String::new(),
        sits_out: false,
    }
}

/// lobbySet: {leader, humans [[id, name, team]], bot (team or -1), ready []}; "me" is this player.
fn lobby_set(leader: &str, humans: &[(&str, &str, usize)], bot: i32, ready: &[&str]) -> LobbyData {
    let id = |a: &str| if a == "me" { "local".to_string() } else { a.to_string() };
    let mut teams = vec![vec![player("local", "Tester", false, "shaggy", 0)], Vec::new()];
    for (account, name, team) in humans {
        teams[*team].push(player(account, name, false, "wonderwoman", 0));
    }
    if bot >= 0 {
        teams[bot as usize].push(player("bot1", "Bot", true, "irongiant", 1));
    }
    // (the rules a new lobby starts with, as the oracle's local lobby had them)
    LobbyData { leader_id: id(leader), teams, ready: ready.iter().map(|r| id(r)).collect(), ..LobbyRules::new().data() }
}

fn state(ev: &str, data: LobbyData) -> OnlineEvent {
    OnlineEvent::Server(Box::new(ServerMessage::LobbyState { id: "L1".into(), ev: ev.into(), data, who: None }))
}

fn session() -> SessionView {
    SessionView {
        code: String::new(),
        me: "local".into(),
        host: false,
        chosen: true,
        lobby: None,
        queued: false,
        link: Some(SessionLink::Relay),
        mods: Default::default(),
        more_mods: false,
    }
}

/// A frame of the script: `online` the view the page's client gives this frame.
struct Play {
    env: Env,
    screen: MenuScreen,
    tape: MenuTape,
    out: ElementList,
}

impl Play {
    fn new(env: Option<Env>, script: &str) -> Option<Play> {
        let mut env = env?;
        let view = MenuView::new(env.bundle.clone(), env.text.clone(), SIZE);
        let mut screen = MenuScreen::new(view, &mut env.run());
        // the tape's root 0 is the main menu under the page: a bare layer holds its place
        screen.with_cx(&mut env.run(), |cx| {
            let bundle = cx.view.bundle.clone();
            let w = cx.view.tree_mut().create_plain(&bundle, "CanvasPanel", "UI_MainMenu");
            MenuView::add_to_viewport(cx, w, 0);
        });
        let header =
            MenuHeader { tape: "menu".into(), version: 1, script: script.into(), start: "menu".into(), size: SIZE };
        Some(Play { env, screen, tape: MenuTape { header, frames: Vec::new() }, out: ElementList::default() })
    }

    fn show(&mut self, cls: &str, id: &str) {
        let (s, e) = (&mut self.screen, &mut self.env);
        s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, cls, id, "", "")).expect("modal shown");
    }

    fn dismiss(&mut self, id: &str) {
        let (s, e) = (&mut self.screen, &mut self.env);
        s.with_cx(&mut e.run(), |cx| Manager::dismiss_modal(cx, id));
    }

    fn on_game<R>(&mut self, f: impl FnOnce(&mut CustomGame, &mut mvs_ui::menu::controller::Cx<'_>) -> R) -> R {
        let (s, e) = (&mut self.screen, &mut self.env);
        s.with_cx(&mut e.run(), |cx| {
            let w = cx.view.manager.get_modal("customGame").expect("the custom game is up");
            cx.visit::<CustomGame, _>(w, f).expect("a CustomGame")
        })
    }

    /// The frame `n` at the script's clock, the page's net view given first.
    fn frame(&mut self, n: u32, online: OnlineView, input: &[MenuInput]) {
        let now = f64::from(n) / 60.0;
        self.screen.view.session.online = OnlineView { now: now * 1000.0, ..online };
        self.screen.frame(&mut self.env.run(), input, now, &mut self.out);
        self.tape.frames.push(self.screen.tape_frame());
    }

    fn finish(self, name: &str) {
        if let Some(d) = out_dir() {
            self.tape.write(&d.join(name)).unwrap();
        }
    }
}

/// The page's view of a signed-in client with a session open.
fn view(events: Vec<OnlineEvent>, open: bool) -> OnlineView {
    OnlineView {
        connected: true,
        can_join: true,
        me: "local".into(),
        name: "Tester".into(),
        session: open.then(session),
        events,
        ..OnlineView::default()
    }
}

#[test]
fn lobby_ready_script() {
    let Some(mut p) = Play::new(env(), "lobby-ready") else { return };
    if out_dir().is_none() {
        eprintln!("MVS_LOBBY_TAPE_OUT not set: nothing written");
    }
    let sets: [(u32, LobbyData); 4] = [
        (270, lobby_set("velma", &[("velma", "Velma", 0), ("fred", "Fred", 1)], 1, &["velma"])),
        (378, lobby_set("me", &[("velma", "Velma", 0), ("fred", "Fred", 1)], 1, &["me", "velma"])),
        (432, lobby_set("me", &[("velma", "Velma", 0), ("fred", "Fred", 1)], 1, &["me", "velma", "fred"])),
        (
            486,
            lobby_set(
                "me",
                &[("velma", "Velma_With_A_Rather_Long_Name_1234", 0), ("fred", "WWWWWWWWWWWWWWWWWWWWWWWW", 1)],
                -1,
                &["me", "velma"],
            ),
        ),
    ];
    let mut open = false;
    for n in 0..=558u32 {
        let mut events = Vec::new();
        // (the modal's layer is up in the tape one frame after its show: the oracle's do runs inside the frame)
        if n == 29 {
            p.show("WBP_CustomGame", "customGame");
        }
        // the session opens and answers with the lobby (lobby.enter): the first frame after the page is up
        if n == 29 {
            events.push(OnlineEvent::Opened);
            open = true;
        }
        if n == 29 {
            events.push(state("started", lobby_set("me", &[], -1, &["me"])));
        }
        // (the oracle's hook runs before its frame's tick; the page's view is given before the frame, so one frame early)
        if let Some((_, d)) = sets.iter().find(|(f, _)| *f == n) {
            events.push(state("teams", d.clone()));
        }
        // startClicked (f324): the READY button; the server's answer comes with the next frame
        if n == 324 {
            p.on_game(|g, cx| g.start_clicked(cx));
        }
        if n == 325 {
            events.push(state(
                "ready",
                lobby_set("velma", &[("velma", "Velma", 0), ("fred", "Fred", 1)], 1, &["velma", "me"]),
            ));
        }
        p.frame(n, view(events, open), &[]);
    }
    p.finish("lobby-ready.native.menutape.zst");
}

#[test]
fn lobby_code_script() {
    let Some(mut p) = Play::new(env(), "lobby-code") else { return };
    let code = "0f3a9c1e5b7d42a6b8e1c3d5f7a9b2c4";
    let mouse = |x: f64, y: f64| {
        [
            vec![MenuInput::MouseMove { x, y }],
            vec![MenuInput::MouseButton { button: 0, down: true }],
            vec![MenuInput::MouseButton { button: 0, down: false }],
        ]
    };
    let click = mouse(1571.0, 59.0 + 12.0);
    for n in 0..=1038u32 {
        // the join card opens the custom game (a local lobby: no client to join through); the oracle's identity
        // is named Tester
        if n == 253 {
            p.show("WBP_CustomGame", "customGame");
        }
        // lobbyCode: the code button shown with the code as its label
        if n == 720 {
            p.on_game(|g, cx| g.force_code(cx, code));
        }
        if n == 827 {
            p.dismiss("customGame");
        }
        let input: &[MenuInput] = match n {
            780 => &click[0],
            782 => &click[1],
            784 => &click[2],
            _ => &[],
        };
        p.frame(n, OnlineView { name: "Tester".into(), ..OnlineView::default() }, input);
    }
    p.finish("lobby-code.native.menutape.zst");
}

#[test]
fn browser_lists_the_answer() {
    use mvs_net::backend::BackendKind;
    use mvs_net::service::api::BrowseWhy;
    use mvs_protocol::lobby_listing::{LISTING_V, ListingState, LobbyListing};
    use mvs_protocol::lobby_rules::LobbyStyle;
    use mvs_ui::menu::online::BrowsedGame;
    use mvs_ui::menu::widgets::custom_browser::CustomGameBrowser;
    let Some(mut p) = Play::new(env(), "browser") else { return };
    let icons = &p.env.bundle.menu.as_ref().unwrap().cosmetics.profile_icon;
    let listing = |name: &str, humans: u32, state: ListingState, stage: &str, icon: usize| LobbyListing {
        v: LISTING_V,
        name: name.into(),
        title: None,
        icon: icons.get(icon).map(|p| mvs_ui::menu::lobby::loadout::asset_name(&p.path).to_owned()).unwrap_or_default(),
        compat: "c1".into(),
        app: "1.0".into(),
        style: LobbyStyle::Versus,
        maps: vec![stage.to_owned()],
        map_count: 1,
        players: humans,
        humans,
        slots: 8,
        state,
        time: 0,
        ringouts: 0,
        hazards: false,
    };
    let game = |code: &str, listing: LobbyListing| BrowsedGame {
        code: code.into(),
        backend: Some(BackendKind::Relay),
        members: 1,
        max: 8,
        listing,
    };
    let mut solo = listing("Night Brawl", 4, ListingState::Lobby, "Map_trophy_room_large_platform", 72);
    solo.humans = 2;
    solo.style = LobbyStyle::FreeForAll;
    solo.map_count = 3;
    let mut old = listing("Spooky Sparring", 1, ListingState::Lobby, "map_scooby_doo_2", 65);
    old.compat = "other".into();
    let answer = BrowseAnswer {
        games: vec![
            game("full", listing("Friday Finals", 8, ListingState::Lobby, "map_m011", 20)),
            game("b", listing("Weekend Rivals", 2, ListingState::Lobby, "Map_batcave", 52)),
            game("a", solo),
            game("active", listing("After Hours", 3, ListingState::Match, "Map_TreeHouse_2v2", 34)),
            game("old", old),
        ],
        why: BrowseNote::Net(BrowseWhy::All),
    };
    let (s, e) = (&mut p.screen, &mut p.env);
    s.with_cx(&mut e.run(), |cx| Manager::show_modal(cx, "CustomGameBrowser", "customGames", "", "")).expect("shown");
    let base = |browse| OnlineView { compat: "c1".into(), connected: true, browse, ..OnlineView::default() };
    for n in 0..20 {
        p.frame(n, base(None), &[]);
    }
    // Let the new interactors take their positions before hovering a room.
    for n in 20..42 {
        p.frame(n, base(Some(answer.clone())), &[]);
    }
    let (s, e) = (&mut p.screen, &mut p.env);
    let rows = s.with_cx(&mut e.run(), |cx| {
        let w = cx.view.manager.get_modal("customGames").expect("up");
        cx.visit::<CustomGameBrowser, _>(w, |b, _| b.rows()).expect("a browser")
    });
    assert_eq!(
        rows,
        [("a", true), ("b", true), ("full", false), ("active", false), ("old", false)]
            .map(|(code, joinable)| (code.to_string(), joinable))
    );

    // the look: CREATE LOBBY at its row's right, the list's foot clear above that row
    let w = p.screen.view.manager.get_modal("customGames").expect("up");
    let t = p.screen.view.tree();
    let named = |under, name: &str| t.post_order(under).into_iter().find(|&n| t.widget(n).name == name).unwrap();
    assert!(t.widget(named(w, "OpenLobbies")).text.starts_with("2 "), "count joinable rooms only");
    let [bx, _, bw, _] = t.arranged(t.find_in(w, "Btn_StartMatch"));
    let [_, ry, rw, _] = t.arranged(t.find_in(w, "HorizontalBox_507"));
    assert!((bx + bw - rw).abs() < 1.0, "CREATE LOBBY at the right: {bx} + {bw} of {rw}");
    let scroll = t.find_in(w, "AddPlayerScrollContainer");
    let [_, sy, _, sh] = t.arranged(scroll);
    assert!(sy + sh + 30.0 <= ry, "the list ends above the button row: {sy} + {sh}, row at {ry}");

    // a focused row: its words keep their own colours (no orange)
    let entries = &t.widget(scroll).children;
    let status = |r| named(r, "VictoryDefeatText");
    let seat_count = |r| &t.widget(named(r, "LobbySeats")).text;
    assert_eq!(seat_count(entries[3]), "3/8", "a running match still shows seats");
    assert_eq!(seat_count(entries[4]), "1/8", "a version mismatch still shows seats");
    assert_ne!(t.widget(status(entries[2])).text, t.widget(status(entries[3])).text);
    assert_ne!(t.widget(status(entries[3])).text, t.widget(status(entries[4])).text);
    assert!(t.widget(named(entries[4], "Spectate_VictoryTextHeader")).text.contains("1.0"));
    let selected = entries[1];
    let (i, name) = (t.find_in(selected, "UI_Interactor"), named(selected, "MapText"));
    let action = status(selected);
    let open = t.widget(action).text.clone();
    let [_, _, width, height] = t.arranged(i);
    let [x, y] = p.screen.view.local_to_viewport(i, width / 2.0, height / 2.0).map(|p0| p0 * p.screen.view.dpi);
    p.frame(42, base(None), &[MenuInput::MouseMove { x: 0., y: 0. }, MenuInput::MouseMove { x, y }]);
    p.frame(43, base(None), &[]);
    assert_eq!(p.screen.view.manager.get_currently_focused(0), Some(i));
    let c = p.screen.view.tree().widget(name).color;
    assert!((c[0] - c[2]).abs() < 0.1, "the name stays cream, not orange: {c:?}");
    assert_ne!(p.screen.view.tree().widget(action).text, open, "focus offers the join action");
    browser_picture(&mut p, "browser-rooms.png");
}

#[test]
fn browser_retry_after_timeout_recovers_to_create_lobby() {
    use mvs_net::service::api::BrowseWhy;
    use mvs_ui::menu::widgets::controls::interactor;
    let Some(mut p) = Play::new(env(), "browser-retry") else { return };
    p.show("CustomGameBrowser", "customGames");
    let view = |why: Option<BrowseNote>| OnlineView {
        browse: why.map(|why| BrowseAnswer { games: Vec::new(), why }),
        ..OnlineView::default()
    };
    p.frame(0, view(None), &[]);
    assert!(p.screen.view.take_online_cmds().contains(&OnlineCmd::Browse));
    // MenuView clamps each update to 100 ms. Advance the interactor's startup delay too.
    for n in (6..132).step_by(6) {
        p.frame(n, view(None), &[]);
    }
    // Test pad navigation. UI_Cursor places the pointer in the middle on startup, which
    // otherwise switches to hover mode where programmatic focus is intentionally skipped.
    p.screen.view.manager.allow_cursor_mode = false;
    p.env.pointer.interaction.cursor_mode = false;
    for n in 132..136 {
        p.frame(n, view(Some(BrowseNote::NoAnswer)), &[]);
    }
    let browser = p.screen.view.manager.get_modal("customGames").unwrap();
    let tree = p.screen.view.tree();
    let refresh = tree.find_in(tree.find_in(browser, "buttonRefresh"), "UI_Interactor");
    let button = tree.find_in(browser, "Btn_StartMatch");
    let create = tree.find_in(button, "UI_Interactor");
    let create_position = p.screen.view.local_to_viewport(button, 0.0, 0.0);
    let title = tree.find_in(browser, "ErrorInfoText");
    let failure = tree.widget(title).text.clone();
    assert_eq!(p.screen.view.manager.get_currently_focused(0), Some(refresh));
    browser_picture(&mut p, "browser-timeout.png");
    p.screen.with_cx(&mut p.env.run(), |cx| interactor::submit(cx, refresh, 0));
    assert!(p.screen.view.take_online_cmds().contains(&OnlineCmd::Browse));
    p.frame(136, view(None), &[]);
    for n in 137..141 {
        p.frame(n, view(Some(BrowseNote::Net(BrowseWhy::All))), &[]);
    }
    assert_eq!(p.screen.view.manager.get_currently_focused(0), Some(create));
    let tree = p.screen.view.tree();
    assert_ne!(tree.widget(title).text, failure);
    let [x, _, width, _] = tree.arranged(button);
    let [_, _, row, _] = tree.arranged(tree.find_in(browser, "HorizontalBox_507"));
    assert!((x + width - row).abs() < 1.0, "create stays at the right edge after an empty search");
    assert_eq!(p.screen.view.local_to_viewport(button, 0.0, 0.0), create_position, "retry keeps the button in place");
    browser_picture(&mut p, "browser-empty.png");

    // The hub repeats the last answer until a new browse reaches it at the end of the frame.
    // The timer must not take that old empty answer for the new request.
    let mut stamp = 140;
    while stamp < 500 && !p.screen.view.take_online_cmds().contains(&OnlineCmd::Browse) {
        stamp += 6;
        p.frame(stamp, view(Some(BrowseNote::Net(BrowseWhy::All))), &[]);
    }
    assert!(stamp < 500, "browser refreshes automatically");
    p.frame(stamp + 1, view(None), &[]);
    p.frame(stamp + 150, view(Some(BrowseNote::NoAnswer)), &[]);
    assert_eq!(p.screen.view.tree().widget(title).text, failure);
}

/// Optional dev-store captures of the browser with the same answers as the assertions above.
fn browser_picture(p: &mut Play, name: &str) {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    let Some(dir) = std::env::var_os("MVS_BROWSER_SHOTS") else { return };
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
    ui.time = Some(p.screen.view.now());
    ui.draw(&gpu, &assets, &mut p.env.fonts, &p.out, &target).unwrap();
    let px = gpu.read_texture(&target).unwrap();
    mvs_render::image::write_png(&PathBuf::from(dir).join(name), w, h, &px).unwrap();
}

/// The lobby-code script up to the join (f0..f500): the PLAY screen's Join Lobby card, the browser with no app, the
/// room code box, the typed code and GO. The oracle's hooks: showModal f30, joinCardEnable f192 (the card enabled:
/// the page's client can join), joinSubmit f480 (GO).
#[test]
fn lobby_code_join_flow() {
    let Some(mut p) = Play::new(env(), "lobby-code") else { return };
    let click = |x: f64, y: f64| {
        [
            vec![MenuInput::MouseMove { x, y }],
            vec![MenuInput::MouseButton { button: 0, down: true }],
            vec![MenuInput::MouseButton { button: 0, down: false }],
        ]
    };
    let clicks = [(345u32, click(1302.0, 71.0)), (420, click(923.0, 576.0))];
    let code = "0f3a9c1e5b7d42a6b8e1c3d5f7a9b2c4";
    let typed: Vec<MenuInput> = code.chars().map(MenuInput::Char).collect();
    for n in 0..=500u32 {
        // (the PLAY screen's Join Lobby card, f252, opens the browser; its enabling follows online.can_join in the
        // match options track's code, so the browser is shown directly)
        if n == 256 {
            p.show("CustomGameBrowser", "customGames");
        }
        let mut input: Vec<MenuInput> = Vec::new();
        for (f, c) in &clicks {
            for (i, step) in c.iter().enumerate() {
                if n == f + 2 * i as u32 {
                    input.extend(step.iter().cloned());
                }
            }
        }
        if n == 438 {
            input.extend(typed.iter().cloned());
        }
        // joinSubmit: the box's GO
        if n == 479 {
            let (sc, e) = (&mut p.screen, &mut p.env);
            sc.with_cx(&mut e.run(), |cx| {
                let w = cx.view.manager.get_modal("joinLobby").expect("the code box is up");
                cx.visit::<mvs_ui::menu::widgets::dialogs::SetUsername, _>(w, |b, cx| b.press_go(cx));
            });
        }
        // (the net process's answer: no app; the oracle's came after its real-time wait, about f310)
        let browse = (n >= 310).then(|| BrowseAnswer { games: Vec::new(), why: BrowseNote::NoApp });
        let view = OnlineView { name: "Tester".into(), can_join: n >= 192, browse, ..OnlineView::default() };
        p.frame(n, view, &input);
    }
    p.finish("lobby-code-flow.native.menutape.zst");
}

/// Enter in the name box sends the typed name, as GO does (the commit read the box while its own controller ran: an
/// empty text, answered "taken" at once).
#[test]
fn name_box_enter_sends_the_name() {
    let Some(mut p) = Play::new(env(), "name-enter") else { return };
    p.frame(0, view(Vec::new(), true), &[]);
    p.show("UI_SetUsername", "chooseUsername");
    let key = |down| MenuInput::Key { key: "Enter", down, repeat: false, player: 0, keyboard: 0 };
    let mut sent = Vec::new();
    for n in 1..=80u32 {
        let input: Vec<MenuInput> = match n {
            20 | 50 => vec![key(true)],
            21 | 51 => vec![key(false)],
            35 => "Bugsy".chars().map(MenuInput::Char).collect(),
            _ => Vec::new(),
        };
        p.frame(n, view(Vec::new(), true), &input);
        sent.extend(p.screen.view.take_online_cmds());
    }
    let names: Vec<String> =
        sent.into_iter().filter_map(|c| if let OnlineCmd::SetName(n) = c { Some(n) } else { None }).collect();
    assert_eq!(names, ["Bugsy"]);
}
