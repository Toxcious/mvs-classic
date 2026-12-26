//! Custom lobby and matchmaking pickers offer exactly the admitted gameplay packages.
//! Needs the dev store; without one each test says so and passes.
#![cfg(feature = "custom-fighters")]

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::online::{NetPick, OnlineEvent, PreMatchEvent, PreMatchNet, QueueSetup, Registered};
use mvs_ui::menu::screens::lab_selectors::GridItemList;
use mvs_ui::menu::screens::pre_match::{self, setup::*, widget::PreMatch, widget::set_last_chosen};
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::text::{Fonts, GameText};

const EMBER: &str = "mod.example.ember";
const QUILL: &str = "mod.example.quill";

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
    let bundle = Arc::new(Bundle::load(&store, "menu").expect("the menu bundle"));
    Some(Env {
        fonts: Fonts::new(&store, &bundle).expect("the menu fonts"),
        text: Arc::new(GameText::load(&store).unwrap_or_default()),
        bundle,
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

struct Select {
    env: Env,
    s: MenuScreen,
    pm: mvs_ui::slate::WidgetId,
    t: f64,
    out: ElementList,
}

impl Select {
    /// The select of a 2 vs 2 with Ember and Quill installed, `fighters` offered.
    fn new(mut env: Env, net: PreMatchNet, fighters: &[&str]) -> Select {
        let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
        let mut s = MenuScreen::new(view, &mut env.run());
        let row = s.view.roster().iter().find(|r| r.fighter.as_deref() == Some("shaggy")).expect("Shaggy").clone();
        let info = s.view.fighters()["shaggy"].clone();
        let packages = [(EMBER, "Ember"), (QUILL, "Quill")].map(|(key, name)| {
            let (mut row, mut info) = (row.clone(), info.clone());
            row.slug = key.into();
            row.fighter = Some(key.into());
            row.display_name = name.into();
            row.portrait = key.into();
            info.slug = key.into();
            info.display_name = name.into();
            info.skins.truncate(2);
            for k in &mut info.skins {
                k.icon = key.into();
            }
            (row, info)
        });
        s.view.set_packages(packages.into());
        let player = |id: &str, name: &str, team: u8| PreMatchPlayer {
            account_id: id.into(),
            username: name.into(),
            team,
            ..PreMatchPlayer::default()
        };
        let setup = PreMatchSetup {
            players: vec![
                player("local", "Tester", 0),
                player("e1", "Rob", 1),
                player("ally", "MiddleName_22", 0),
                player("e2", "Ann", 1),
            ],
            team_style: 1,
            leader: true,
            net: Some(net),
            fighters: fighters.iter().map(|f| (*f).to_owned()).collect(),
            ..PreMatchSetup::default()
        };
        let pm = pre_match::show(&mut s, &mut env.run(), PreMatchStart { setup, lobby: None });
        pm.set_level(&mut s, false);
        let mut l = Select { env, s, pm: pm.widget, t: 1.0, out: ElementList::default() };
        l.frames(400);
        l
    }

    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            self.s.frame(&mut self.env.run(), &[], self.t, &mut self.out);
            self.s.view.session.online.events.clear();
            self.t += 1.0 / 60.0;
        }
    }

    fn send(&mut self, e: PreMatchEvent) {
        self.s.view.session.online.events = vec![OnlineEvent::PreMatch(e)];
        self.frames(30);
    }

    /// The custom fighters on the grid, and how many tiles hold a fighter.
    fn grid(&mut self) -> (Vec<String>, usize) {
        let grid = self.s.view.tree().find_in(self.pm, "CharacterGrid");
        let g = self.s.view.controller::<GridItemList>(grid).expect("the character grid");
        let keys: Vec<String> = g
            .items()
            .into_iter()
            .filter_map(|w| g.record(w)?.0?.roster().map(|r| r.fighter.clone().unwrap_or_default()))
            .collect();
        (keys.iter().filter(|k| mvs_data::is_package_key(k)).cloned().collect(), keys.len())
    }

    /// The names on the players' plates.
    fn plates(&self) -> Vec<String> {
        let t = self.s.view.tree();
        t.ids()
            .filter(|&w| t.user_class(w) == Some("UI_PM_PlayerInfo"))
            .map(|w| t.widget(t.find_in(w, "characterLabel")).text.clone())
            .collect()
    }

    fn modded(&self) -> bool {
        let tree = self.s.view.tree();
        let info = tree.find_in(self.pm, "UI_PM_StateInfo");
        tree.widget(tree.find_in(info, "ModeLabel")).text.contains("Modded")
    }

    fn state(&mut self) -> i32 {
        self.s.view.controller::<PreMatch>(self.pm).expect("the select").state
    }
}

fn pick(key: &str) -> NetPick {
    NetPick { character: key.into(), skin: String::new() }
}

#[test]
fn the_grid_offers_what_every_member_has() {
    let Some(env) = env() else { return };
    let mut l = Select::new(env, PreMatchNet { queue: None }, &[EMBER]);
    assert!(l.modded());
    let beta = l.s.view.roster().len();
    assert_eq!(l.grid(), (vec![EMBER.to_owned()], beta + 1));
    let mut l = Select::new(l.env, PreMatchNet { queue: None }, &[]);
    assert!(!l.modded());
    assert_eq!(l.grid(), (Vec::new(), beta));
    let queue = PreMatchNet { queue: Some(QueueSetup { modes: Vec::new(), party: None, resume: None }) };
    let mut l = Select::new(l.env, queue, &[EMBER]);
    assert!(l.modded());
    assert_eq!(l.grid(), (vec![EMBER.to_owned()], beta + 1), "same set for matchmaking");
    let ember = mvs_protocol::fighters::FighterRow { id: EMBER.into(), ..Default::default() };
    l.s.view.session.online.fighter_pool = mvs_ui::menu::online::FighterPool::Ready(vec![ember]);
    l.frames(2);
    let tree = l.s.view.tree();
    let info = tree.find_in(l.pm, "UI_PM_StateInfo");
    let b = tree.find_in(info, "Button_ChangeQueue");
    assert!(l.s.view.visible_in_hierarchy(b));
    assert_eq!(tree.widget(tree.find_in(b, "label")).text, mvs_ui::menu::custom_text::fighter_pool(1));
}

#[test]
fn a_found_queue_opponent_can_play_a_custom_fighter() {
    let Some(env) = env() else { return };
    let queue = PreMatchNet { queue: Some(QueueSetup { modes: Vec::new(), party: None, resume: None }) };
    let mut l = Select::new(env, queue, &[EMBER]);
    let reg = Registered {
        players: vec![
            PreMatchPlayer { account_id: "local".into(), username: "Tester".into(), ..PreMatchPlayer::default() },
            PreMatchPlayer {
                account_id: "e1".into(),
                username: "Rob".into(),
                character: Some(EMBER.to_owned()),
                team: 1,
                ..PreMatchPlayer::default()
            },
        ],
        me: 0,
        map: String::new(),
        team_style: 0,
        perks: None,
    };
    l.send(PreMatchEvent::AllRegistered(Box::new(reg)));
    assert!(l.plates().contains(&"EMBER".to_owned()), "{:?}", l.plates());
}

#[test]
fn another_players_custom_fighter_shows() {
    let Some(env) = env() else { return };
    let mut l = Select::new(env, PreMatchNet { queue: None }, &[EMBER]);
    l.send(PreMatchEvent::Previewed { account: "ally".into(), pick: pick(EMBER) });
    assert!(l.plates().contains(&"EMBER".to_owned()), "{:?}", l.plates());
    l.send(PreMatchEvent::Locked { account: "ally".into(), pick: pick(EMBER) });
    let picks = vec![pick("shaggy"), pick(EMBER), pick(EMBER), pick("shaggy")];
    l.send(PreMatchEvent::PlayersReady { picks, map: String::new() });
    l.frames(20 * 60);
    assert!(l.state() >= 6, "on to the perks: {}", l.state());
    let n = l.plates().iter().filter(|p| *p == "EMBER").count();
    assert!(n >= 2, "an opponent's and the ally's: {:?}", l.plates());
}

#[test]
fn a_last_chosen_fighter_that_is_not_offered_falls_back() {
    let Some(mut env) = env() else { return };
    for (offered, stays) in [(&[QUILL][..], true), (&[EMBER][..], false)] {
        set_last_chosen(&mut env.prefs, QUILL.into());
        let mut l = Select::new(env, PreMatchNet { queue: None }, offered);
        // nothing pressed: the 45 s run out and lock the fighter in focus
        l.frames(50 * 60);
        let shown = l.plates();
        assert_eq!(shown.contains(&"QUILL".to_owned()), stays, "{shown:?}");
        assert!(shown.iter().any(|p| !p.is_empty()), "a fighter is locked: {shown:?}");
        env = l.env;
    }
}

/// The select drawn to a PNG for a look (`FIGHTERS_LOOK=<folder>` cargo test --features custom-fighters --test
/// online_custom_fighters -- --ignored): the ally previews Ember, whose portrait is a made-up picture.
#[test]
#[ignore]
fn draw_the_online_select() {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    use mvs_ui::element::LabAtlas;
    let Some(mut env) = env() else { return };
    set_last_chosen(&mut env.prefs, EMBER.into());
    let dir = std::env::var("FIGHTERS_LOOK").unwrap_or_else(|_| ".".into());
    let mut l = Select::new(env, PreMatchNet { queue: None }, &[EMBER]);
    let n = 128u32;
    let mut px = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 64.0, y as f32 - 64.0);
            let d = (dx * dx + dy * dy).sqrt();
            px.extend(if d < 40.0 { [255, 190, 60, 255] } else { [200, 50 + (y / 2) as u8, 40, 255] });
        }
    }
    let atlas = Arc::new(LabAtlas::new([7; 32], [n, n], px).expect("an atlas"));
    l.out.lab_portraits = Arc::new([(EMBER.to_owned(), atlas)].into());
    l.send(PreMatchEvent::Previewed { account: "ally".into(), pick: pick(EMBER) });
    l.frames(60);
    let gpu = Gpu::new(None, false).unwrap();
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let assets = mvs_render::Assets::open(store, &gpu).unwrap();
    let [w, h] = [1920, 1080];
    let black = [40u8, 50, 90, 0xff].repeat((w * h) as usize);
    let desc = TexDesc {
        kind: TexKind::D2,
        size: [w, h, 1],
        mips: 1,
        format: DXGI_FORMAT_R8G8B8A8_UNORM,
        views: TexViews { srv: true, rtv: true, ..Default::default() },
    };
    let target = gpu.texture(&desc, &[Subresource { data: &black, row_pitch: w * 4, slice_pitch: 0 }]).unwrap();
    let mut ui = mvs_ui::element::Ui::new(&gpu, &assets).unwrap();
    ui.time = Some(l.t);
    ui.draw(&gpu, &assets, &mut l.env.fonts, &l.out, &target).unwrap();
    let px = gpu.read_texture(&target).unwrap();
    mvs_render::image::write_png(std::path::Path::new(&format!("{dir}/online_select.png")), w, h, &px).unwrap();
}
