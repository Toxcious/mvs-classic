//! Custom lobby and matchmaking pickers offer exactly the admitted gameplay packages.
//! Needs the dev store; without one each test says so and passes.
#![cfg(feature = "custom-fighters")]

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::custom_text;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::online::{
    NetPick, OnlineCmd, OnlineEvent, PartyRole, PreMatchCmd, PreMatchEvent, PreMatchNet, PreMatchView, QueueResume,
    QueueSetup, Registered,
};
use mvs_ui::menu::screens::lab_selectors::{GridItemList, TileEvent};
use mvs_ui::menu::screens::pre_match::{
    self,
    child_widgets::{PMConfirm, PMPlayerInfo},
    setup::*,
    widget::{PreMatch, last_chosen, set_last_chosen},
};
use mvs_ui::menu::widgets::perks::PerksEquipper;
use mvs_ui::menu::{MenuExit, MenuScreen, MenuView, NoSound};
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
    pm: pre_match::PreMatchScreen,
    t: f64,
    out: ElementList,
}

impl Select {
    /// The select of a 2 vs 2 with Ember and Quill installed, `fighters` offered.
    fn new(env: Env, net: PreMatchNet, fighters: &[&str]) -> Select {
        Self::open(env, net, fighters, false)
    }

    fn open(mut env: Env, net: PreMatchNet, fighters: &[&str], repick: bool) -> Select {
        let view = MenuView::new(env.bundle.clone(), env.text.clone(), [1920, 1080]);
        let mut s = MenuScreen::new(view, &mut env.run());
        let row = s.view.roster().iter().find(|r| r.fighter.as_deref() == Some("shaggy")).expect("Shaggy").clone();
        let info = s.view.fighters()["shaggy"].clone();
        let packages = [(EMBER, "Ember"), (QUILL, "Quill")].map(|(key, name)| {
            let (mut row, mut info) = (row.clone(), info.clone());
            row.slug = key.into();
            row.fighter = Some(key.into());
            row.variant_base = (key == QUILL).then(|| "shaggy".to_owned());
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
        if net.queue.as_ref().is_some_and(|q| q.resume.is_some()) {
            s.view.session.online.pre_match = Some(Box::new(PreMatchView { searching: true, registered: None }));
        }
        let setup = PreMatchSetup {
            players: if net.queue.is_some() {
                vec![player("local", "Tester", 0)]
            } else {
                vec![
                    player("local", "Tester", 0),
                    player("e1", "Rob", 1),
                    player("ally", "MiddleName_22", 0),
                    player("e2", "Ann", 1),
                ]
            },
            team_style: 1,
            leader: net.queue.is_none() && !repick,
            net: Some(net),
            fighters: fighters.iter().map(|f| (*f).to_owned()).collect(),
            repick,
            ..PreMatchSetup::default()
        };
        let pm = pre_match::show(&mut s, &mut env.run(), PreMatchStart { setup, lobby: None });
        pm.set_level(&mut s, false);
        let mut l = Select { env, s, pm, t: 1.0, out: ElementList::default() };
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

    fn back(&mut self) {
        for down in [true, false] {
            let input = MenuInput::Key { key: "Escape", down, repeat: false, player: 0, keyboard: 0 };
            let exit = self.s.frame(&mut self.env.run(), &[input], self.t, &mut self.out);
            assert!(exit.is_none(), "Back left the picker");
            self.t += 1.0 / 60.0;
        }
        self.frames(45);
    }

    fn label(&self, name: &str) -> &str {
        let t = self.s.view.tree();
        let info = t.find_in(self.pm.widget, "UI_PM_StateInfo");
        &t.widget(t.find_in(info, name)).text
    }

    /// The screen can preview a pick while the player decides. Read the actual commitments separately.
    fn actions(&mut self) -> Vec<PreMatchCmd> {
        self.s
            .view
            .take_online_cmds()
            .into_iter()
            .filter_map(|cmd| match cmd {
                OnlineCmd::PreMatch(PreMatchCmd::ScreenUp | PreMatchCmd::LocalPreview(_)) => None,
                OnlineCmd::PreMatch(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    fn choose(&mut self, key: &str, hint: &str) {
        let grid = self.s.view.tree().find_in(self.pm.widget, "CharacterGrid");
        let g = self.s.view.controller::<GridItemList>(grid).expect("the character grid");
        let tile = g
            .items()
            .into_iter()
            .find_map(|item| {
                let (data, locked) = g.record(item)?;
                (data.as_ref()?.roster()?.fighter.as_deref() == Some(key)).then_some(TileEvent {
                    item,
                    player: 0,
                    data,
                    locked,
                })
            })
            .expect("offered fighter");
        assert!(!tile.locked);
        let select = g.selected_event.clone();
        self.s.with_cx(&mut self.env.run(), |cx| select.fire(cx, &(tile, false)));
        self.frames(30);
        assert_eq!(self.state(), 2);
        assert_eq!(self.label("stateExtraInfoLabel"), hint);
    }

    fn click(&mut self) {
        let confirm = self.s.view.tree().find_in(self.pm.widget, "UI_PM_ConfirmP0");
        let click = self.s.view.controller::<PMConfirm>(confirm).expect("confirm").click_event.clone();
        self.s.with_cx(&mut self.env.run(), |cx| click.fire(cx, &()));
        self.frames(30);
    }

    /// The ordinary one-pick path: an original fighter in the queue, or any offered fighter outside it.
    fn confirm(&mut self, key: &str) {
        self.choose(key, "");
        self.click();
        let mut expected = vec![PreMatchCmd::LocalLocked(pick(key))];
        if self.pm.setup().net.as_ref().unwrap().queue.is_some() {
            expected.push(PreMatchCmd::StartMatchmaking);
        }
        assert_eq!(self.actions(), expected);
    }

    fn primary(&mut self, key: &str) {
        self.choose(key, custom_text::SHARED_PICK);
        self.click();
        assert_eq!(self.state(), 1);
        assert_eq!(self.label("stateLabel"), custom_text::CHOOSE_BACKUP.to_uppercase());
        assert_eq!(self.label("stateExtraInfoLabel"), custom_text::BACKUP_HINT);
        assert_eq!(self.grid(), (Vec::new(), self.s.view.roster().len()));
        assert_eq!(self.actions(), []);
    }

    /// Pick a non-default skin on the backup so losing that part of the ticket is observable.
    fn backup(&mut self, primary: &str) -> NetPick {
        self.choose("shaggy", custom_text::BACKUP_HINT);
        let t = self.s.view.tree();
        let list = t.find_in(t.find_in(self.pm.widget, "UI_PM_SkinSelectorP0"), "skinList");
        let g = self.s.view.controller::<GridItemList>(list).expect("the skin list");
        let (tile, skin) = g
            .items()
            .into_iter()
            .find_map(|item| {
                let (data, locked) = g.record(item)?;
                let skin = &data.as_ref()?.skin()?.skin;
                if locked || skin.is_default {
                    return None;
                }
                let name = skin.name.clone();
                Some((TileEvent { item, player: 0, data, locked }, name))
            })
            .expect("another skin");
        let select = g.selected_event.clone();
        self.s.with_cx(&mut self.env.run(), |cx| select.fire(cx, &(tile, false)));
        self.frames(10);
        assert_eq!(self.actions(), []);
        self.click();
        let backup = NetPick { character: "shaggy".into(), skin };
        assert_eq!(
            self.actions(),
            [
                PreMatchCmd::QueueLocked { primary: pick(primary), backup: backup.clone() },
                PreMatchCmd::StartMatchmaking,
            ]
        );
        let queue = self.pm.setup().net.as_ref().unwrap().queue.as_ref().unwrap();
        if queue.party == Some(PartyRole::Member) {
            assert_eq!(self.state(), 4, "waiting for the leader");
        } else {
            assert_eq!(last_chosen(&self.env.prefs).as_deref(), Some(primary));
        }
        self.send(PreMatchEvent::MatchmakingStarted);
        assert_eq!(self.state(), 5);
        self.assert_local(primary);
        backup
    }

    /// The custom fighters on the grid, and how many tiles hold a fighter.
    fn grid(&mut self) -> (Vec<String>, usize) {
        let grid = self.s.view.tree().find_in(self.pm.widget, "CharacterGrid");
        let g = self.s.view.controller::<GridItemList>(grid).expect("the character grid");
        let keys: Vec<String> = g
            .items()
            .into_iter()
            .filter_map(|w| g.record(w)?.0?.roster().map(|r| r.fighter.clone().unwrap_or_default()))
            .collect();
        (keys.iter().filter(|k| mvs_data::is_package_key(k)).cloned().collect(), keys.len())
    }

    fn assert_local(&mut self, key: &str) {
        let w = self.s.view.tree().find_in(self.pm.widget, "UI_PM_PlayerInfo_0");
        let p = self.s.view.controller::<PMPlayerInfo>(w).expect("the local plate");
        assert_eq!(p.character.as_ref().and_then(|c| c.fighter.as_deref()), Some(key));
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
        let info = tree.find_in(self.pm.widget, "UI_PM_StateInfo");
        tree.widget(tree.find_in(info, "ModeLabel")).text.contains("Modded")
    }

    fn state(&mut self) -> i32 {
        self.s.view.controller::<PreMatch>(self.pm.widget).expect("the select").state
    }
}

fn queue(party: Option<PartyRole>, resume: Option<QueueResume>) -> PreMatchNet {
    PreMatchNet { queue: Some(QueueSetup { modes: Vec::new(), party, resume }) }
}

fn pick(key: &str) -> NetPick {
    NetPick { character: key.into(), skin: String::new() }
}

#[test]
fn the_grid_offers_what_every_member_has() {
    let Some(env) = env() else { return };
    let mut l = Select::new(env, PreMatchNet { queue: None }, &[EMBER]);
    assert!(!l.modded(), "offering a custom fighter alone leaves the mode unchanged");
    let beta = l.s.view.roster().len();
    assert_eq!(l.grid(), (vec![EMBER.to_owned()], beta + 1));
    let mut l = Select::new(l.env, PreMatchNet { queue: None }, &[]);
    assert!(!l.modded());
    assert_eq!(l.grid(), (Vec::new(), beta));
    let mut l = Select::new(l.env, queue(None, None), &[EMBER]);
    assert!(!l.modded());
    assert_eq!(l.grid(), (vec![EMBER.to_owned()], beta + 1), "local offers before matchmaking");
    let ember = mvs_protocol::fighters::FighterRow { id: EMBER.into(), ..Default::default() };
    l.s.view.session.online.fighter_pool = mvs_ui::menu::online::FighterPool::Ready(vec![ember]);
    l.frames(2);
    let tree = l.s.view.tree();
    let info = tree.find_in(l.pm.widget, "UI_PM_StateInfo");
    let b = tree.find_in(info, "Button_ChangeQueue");
    assert!(!l.s.view.visible_in_hierarchy(b));
}

#[test]
fn the_backup_can_be_taken_back_and_must_be_confirmed_each_search() {
    let Some(env) = env() else { return };
    let mut l = Select::new(env, queue(None, None), &[EMBER, QUILL]);
    l.primary(EMBER);
    l.choose("shaggy", custom_text::BACKUP_HINT);
    l.back();
    assert_eq!(l.state(), 1);
    assert_eq!(l.grid(), (Vec::new(), l.s.view.roster().len()));
    l.back();
    assert_eq!(l.state(), 1);
    assert_eq!(l.grid().0, [EMBER, QUILL]);
    l.assert_local(EMBER);
    assert_eq!(l.actions(), []);

    l.primary(EMBER);
    l.backup(EMBER);
    l.back();
    assert_eq!(l.actions(), [PreMatchCmd::LocalUnlocked, PreMatchCmd::CancelMatchmaking]);
    l.send(PreMatchEvent::MatchmakingCancel);
    l.primary(EMBER);
    // Even past the ordinary selection timeout, no saved or automatic backup may start a search.
    l.frames(50 * 60);
    assert_eq!(l.state(), 1);
    assert_eq!(l.actions(), []);
}

#[test]
fn the_registered_pick_drives_the_local_plate_perks_and_match_after_a_queue_or_lab_return() {
    let Some(mut env) = env() else { return };
    // Quill is a variant. It must keep its own identity when shared, even though its backup is its base.
    for (party, resume, shared) in [(None, false, true), (Some(PartyRole::Member), false, false), (None, true, false)] {
        set_last_chosen(&mut env.prefs, EMBER.into());
        let mut l = Select::new(env, queue(party, None), &[EMBER, QUILL]);
        l.primary(QUILL);
        let backup = l.backup(QUILL);
        let primary = pick(QUILL);
        if resume {
            let from_lab = QueueResume { start: 0.0, pick: Some(primary.clone()) };
            l = Select::new(l.env, queue(None, Some(from_lab)), &[EMBER, QUILL]);
            assert_eq!(l.state(), 5);
            l.assert_local(QUILL);
            let cmds = l.s.view.take_online_cmds();
            assert_eq!(cmds, [OnlineCmd::PreMatch(PreMatchCmd::ScreenUp)]);
        }

        let resolved = if shared { primary } else { backup };
        let reg = Registered {
            players: vec![
                PreMatchPlayer {
                    account_id: "e1".into(),
                    username: "Rob".into(),
                    character: Some("batman".to_owned()),
                    ..PreMatchPlayer::default()
                },
                PreMatchPlayer {
                    account_id: "local".into(),
                    username: "Tester".into(),
                    character: Some(resolved.character.clone()),
                    skin: resolved.skin.clone(),
                    team: 1,
                    ..PreMatchPlayer::default()
                },
            ],
            me: 1,
            map: "map_base".into(),
            team_style: 0,
            perks: None,
        };
        l.send(PreMatchEvent::AllRegistered(Box::new(reg)));
        l.assert_local(&resolved.character);
        assert_eq!(l.modded(), shared);
        let hint = if shared {
            String::new()
        } else {
            let hero = l.s.view.roster().iter().find(|r| r.fighter.as_deref() == Some("shaggy")).unwrap();
            custom_text::backup_selected(&hero.display_name)
        };
        assert_eq!(l.label("stateExtraInfoLabel"), hint);
        assert_eq!(l.actions(), []);
        l.frames(12 * 60);
        assert_eq!(l.state(), 6);
        let w = l.s.view.tree().find_in(l.pm.widget, "UI_Perks_Equipper_P0");
        let perks = l.s.view.controller::<PerksEquipper>(w).expect("the local perks");
        assert_eq!(perks.character.as_ref(), Some(&resolved.character));

        l.send(PreMatchEvent::AllLockedPerks { perks: vec![vec![String::new(); 4]; 2] });
        // The locks, reveal, loadout exit and clash take 2 + 7 + 1 + 3 seconds after Ready.
        l.frames(15 * 60);
        let starts: Vec<_> = l
            .actions()
            .into_iter()
            .filter_map(|c| match c {
                PreMatchCmd::StartMatch(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(starts, [resolved]);
        assert_eq!(last_chosen(&l.env.prefs).as_deref(), Some(QUILL));
        env = l.env;
    }
}

#[test]
fn the_four_revealed_cards_show_team_and_fighter_positions() {
    use mvs_protocol::{
        online::QueueMode,
        standings::{Card, Query, Rank, Reply},
    };
    let Some(env) = env() else { return };
    let mut l = Select::new(env, queue(None, None), &[]);
    l.s.view.session.online.connected = true;
    l.confirm("shaggy");
    l.send(PreMatchEvent::MatchmakingStarted);
    assert!(!l.s.view.take_online_cmds().iter().any(|c| matches!(c, OnlineCmd::Standings(..))));
    l.pm.set_level(&mut l.s, true);
    l.s.view.session.online.found_mode = Some(QueueMode::TwoVTwo);
    let players = ["local", "e1", "ally", "e2"]
        .into_iter()
        .enumerate()
        .map(|(i, id)| PreMatchPlayer {
            account_id: id.into(),
            username: id.into(),
            team: (i % 2) as u8,
            character: Some(["shaggy", "batman", "morty", "velma"][i].into()),
            net_cosmetics: Some(mvs_protocol::online::PlayerCosmetics {
                badges: ["stat_tracking_bundle_wins", "classic_rank_overall", "classic_rank_fighter"]
                    .into_iter()
                    .take([3, 1, 2, 0][i])
                    .map(|slug| mvs_protocol::online::BadgeRef { slug: slug.into(), ..Default::default() })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    l.send(PreMatchEvent::AllRegistered(Box::new(Registered {
        players,
        me: 0,
        team_style: 1,
        map: "map_base".into(),
        perks: None,
    })));
    let mut count = 0;
    for _ in 0..12 {
        l.frames(60);
        for c in l.s.view.take_online_cmds() {
            if let OnlineCmd::Standings(ticket, Query::Cards { ids, fighter }) = c {
                let card = Card {
                    id: ids[0].clone(),
                    modes: [
                        Rank::default(),
                        Rank { rank: if fighter.is_empty() { 12345 } else { 6 }, games: 20, elo: 1005 },
                    ],
                };
                Arc::make_mut(&mut l.s.view.session.online.standings)
                    .push_back((ticket, Some(Reply::Cards(vec![card]))));
                count += 1;
            }
        }
    }
    assert_eq!(count, 3);
    let tree = l.s.view.tree();
    let mut counts = Vec::new();
    for i in 0..4 {
        let banner = tree.find_in(l.pm.widget, &format!("UI_PM_PlayerInfo_{i}"));
        assert_ne!(tree.widget(banner).vis, mvs_ui::slate::Vis::Collapsed);
        let column = tree.find_in(banner, "StatBadgeSizeBox");
        let badges = &tree.widget(column).children;
        assert_eq!(badges.len(), 3);
        let n = badges.iter().filter(|&&w| tree.widget(w).vis != mvs_ui::slate::Vis::Collapsed).count();
        counts.push(n);
        for (j, name, value) in [(1, "OverallPosition", "#12345"), (2, "FighterPosition", "#6")] {
            let label = tree.find_opt(badges[j], name);
            assert_eq!(label.map(|id| tree.widget(id).text.as_str()), (j < n).then_some(value));
        }
    }
    counts.sort_unstable();
    assert_eq!(counts, [0, 1, 2, 3]);
}

#[test]
fn a_found_queue_opponent_can_play_a_custom_fighter() {
    let Some(env) = env() else { return };
    let mut l = Select::new(env, queue(None, None), &[EMBER]);
    l.confirm("shaggy");
    l.send(PreMatchEvent::MatchmakingStarted);
    let reg = Registered {
        players: vec![
            PreMatchPlayer {
                account_id: "local".into(),
                username: "Tester".into(),
                character: Some("shaggy".into()),
                ..PreMatchPlayer::default()
            },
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
    assert!(l.modded());
}

#[test]
fn a_missing_pick_reopens_the_shared_roster_and_requires_confirmation() {
    let Some(mut env) = env() else { return };
    set_last_chosen(&mut env.prefs, QUILL.into());
    let mut l = Select::new(env, queue(None, None), &[EMBER, QUILL]);
    assert_eq!(l.grid().0.len(), 2);
    l.primary(QUILL);
    l.backup(QUILL);
    // Only a legacy ticket without a backup still asks everyone to pick again.
    l.s.view.session.online.events.push(OnlineEvent::PreMatch(PreMatchEvent::Repick));
    let exit = l.s.frame(&mut l.env.run(), &[], l.t, &mut l.out);
    let Some(MenuExit::OpenLevel { level, .. }) = exit else { panic!("expected a new picker") };
    assert_eq!(level, "PreMatch");
    let end = l.pm.take_end(&mut l.s, &mut l.env.run(), &level);
    assert!(matches!(end, PreMatchEnd::Match { picks, .. } if picks.is_empty()));
    assert!(!l.s.view.take_online_cmds().iter().any(|c| matches!(c, OnlineCmd::PreMatch(PreMatchCmd::Kick))));

    let mut shared = Select::open(l.env, PreMatchNet { queue: None }, &[EMBER], true);
    assert_eq!(shared.grid().0, [EMBER]);
    let tree = shared.s.view.tree();
    let info = tree.find_in(shared.pm.widget, "UI_PM_StateInfo");
    let hint = tree.find_in(info, "stateExtraInfoLabel");
    assert_eq!(tree.widget(hint).text, custom_text::PICK_AGAIN);
    assert!(shared.s.view.visible_in_hierarchy(hint));
    shared.send(PreMatchEvent::Previewed { account: "ally".into(), pick: pick(QUILL) });
    assert!(!shared.plates().contains(&"QUILL".to_owned()));
    shared.frames(50 * 60);
    let cmds = shared.s.view.take_online_cmds();
    assert!(
        !cmds.iter().any(|c| matches!(
            c,
            OnlineCmd::PreMatch(
                PreMatchCmd::LocalLocked(_) | PreMatchCmd::QueueLocked { .. } | PreMatchCmd::StartMatchmaking
            )
        )),
        "no automatic lock or new search: {cmds:?}"
    );
    assert!(
        !cmds.iter().any(|c| matches!(c,
            OnlineCmd::PreMatch(PreMatchCmd::LocalPreview(p)) if p.character == QUILL
        )),
        "the saved fighter wasn't shared: {cmds:?}"
    );
    shared.confirm(EMBER);
}

#[test]
fn shared_picks_label_the_match_by_what_is_played() {
    let Some(mut env) = env() else { return };
    for (map, mine, modded) in
        [("map_base", "shaggy", false), ("map_stage_landing", "shaggy", true), ("map_base", EMBER, true)]
    {
        let mut l = Select::open(env, PreMatchNet { queue: None }, &[EMBER], true);
        assert!(!l.modded());
        l.confirm(mine);
        let mut picks = vec![pick("shaggy"); 4];
        picks[0] = pick(mine);
        l.send(PreMatchEvent::PlayersReady { picks, map: map.into() });
        assert_eq!(l.modded(), modded);
        env = l.env;
    }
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
    assert!(l.modded());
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
/// Set FIGHTERS_REPICK_LOOK to the output folder instead to show the shared picker after Quill was unavailable.
#[test]
#[ignore]
fn draw_the_online_select() {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    use mvs_ui::element::LabAtlas;
    let Some(mut env) = env() else { return };
    let repick = std::env::var("FIGHTERS_REPICK_LOOK").ok();
    let (dir, filename, last) = match &repick {
        Some(dir) => (dir.clone(), "shared_picker.png", QUILL),
        None => (std::env::var("FIGHTERS_LOOK").unwrap_or_else(|_| ".".into()), "online_select.png", EMBER),
    };
    set_last_chosen(&mut env.prefs, last.into());
    let mut l = Select::open(env, PreMatchNet { queue: None }, &[EMBER], repick.is_some());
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
    mvs_render::image::write_png(&std::path::Path::new(&dir).join(filename), w, h, &px).unwrap();
}
