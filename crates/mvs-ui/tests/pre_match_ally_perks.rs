//! The online pre-match's perks. In 2 vs 2 (the port's own message pm.perkPreview) the perk page's slots go out while
//! the local player picks, a team-mate's previewed slots fill the ally preview before its lock, a click on one of
//! them equips it on the local page, and from the reveal
//! on every player's perk slots take the local cursor, including large free-for-all lineups. Without the dev store
//! each test says so and passes.

use std::cell::RefCell;
use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::{MenuInput, Pointer};
use mvs_ui::menu::online::{NetPick, OnlineCmd, OnlineEvent, PreMatchCmd, PreMatchEvent, PreMatchNet};
use mvs_ui::menu::screens::pre_match::{self, setup::*, widget::PreMatch};
use mvs_ui::menu::widgets::perks::{PerkItem, PerksEquipper, PerksLoadout};
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::text::{Fonts, GameText};

const CHOOSING_PERKS: i32 = 6;
const PERKS_CONFIRMED: i32 = 7;
const REVEALING_PERKS: i32 = 8;

fn player(id: &str, team: u8, is_bot: bool) -> PreMatchPlayer {
    PreMatchPlayer {
        account_id: id.into(),
        username: id.into(),
        team,
        is_bot,
        character: is_bot.then(|| "shaggy".into()),
        ..PreMatchPlayer::default()
    }
}

/// The test's one frame.
type Frame<'a> = dyn FnMut(&mut MenuScreen, &mut MenuRun<'_>, Vec<PreMatchEvent>, &mut Vec<PreMatchCmd>) + 'a;

/// The four slots of a loadout widget as ids ('' an empty one).
fn slots(s: &mut MenuScreen, root: mvs_ui::slate::WidgetId, name: &str) -> Vec<String> {
    let lo = s.view.tree().find_in(root, name);
    s.view
        .controller::<PerksLoadout>(lo)
        .expect("a loadout")
        .perks()
        .iter()
        .map(|p| p.as_ref().map(|p| p.id.clone()).unwrap_or_default())
        .collect()
}

/// The centre of the ally preview's tile `name` at tape frame `frame`.
fn ally_tile(s: &MenuScreen, frame: u32, name: &str) -> [f64; 2] {
    let tape = s.view.tape_frame(frame);
    let suffix = format!("/{name}");
    let w = tape
        .roots
        .iter()
        .flat_map(|r| r.widgets.iter())
        .find(|w| w.path.contains("UI_Perks_LoadoutAllyPreview/") && w.path.ends_with(&suffix))
        .expect("the ally preview's tile");
    let [a, b, c, d, e, f] = w.matrix;
    let [x, y] = [w.size[0] / 2.0, w.size[1] / 2.0];
    [a * x + c * y + e, b * x + d * y + f]
}

#[test]
fn an_allys_previewed_perks_show_and_every_perk_is_hoverable_at_the_reveal() {
    check_preview(0, false, 1);
}

#[test]
fn a_local_lock_crossing_the_deadline_reveals_the_servers_accepted_perks() {
    check_preview(3, true, 1);
}

#[test]
fn a_fifth_free_for_all_player_reveals_a_fighter_and_an_inspectable_perk() {
    check_preview(0, false, 2);
}

fn check_preview(me: usize, lock_first: bool, team_style: u8) {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return;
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
    let mut setup = PreMatchSetup {
        players: if team_style == 2 {
            (0..5).map(|i| player(&format!("p{i}"), i, false)).collect()
        } else {
            vec![player("local", 0, false), player("e1", 1, true), player("ally", 0, false), player("e2", 1, true)]
        },
        team_style,
        me,
        leader: me == 0,
        net: Some(PreMatchNet { queue: None }),
        ..PreMatchSetup::default()
    };
    setup.players.swap(0, me);
    let count = setup.players.len();
    let pm = pre_match::show(&mut s, &mut run, PreMatchStart { setup, lobby: None });
    pm.set_level(&mut s, false);
    let mut t = 1.0;
    let mouse: RefCell<Vec<MenuInput>> = RefCell::default();
    let mut cmds: Vec<PreMatchCmd> = Vec::new();
    let mut frame =
        |s: &mut MenuScreen, run: &mut MenuRun<'_>, events: Vec<PreMatchEvent>, cmds: &mut Vec<PreMatchCmd>| {
            s.view.session.online.events = events.into_iter().map(OnlineEvent::PreMatch).collect();
            let input = mouse.take();
            run.pointer.begin_frame();
            run.pointer.window_moves(&input);
            s.frame(run, &input, t, &mut ElementList::default());
            s.view.session.online.events.clear();
            cmds.extend(s.view.take_online_cmds().into_iter().filter_map(|c| match c {
                OnlineCmd::PreMatch(p) => Some(p),
                _ => None,
            }));
            t += 1.0 / 60.0;
        };
    let state = |s: &mut MenuScreen| s.view.controller::<PreMatch>(pm.widget).map(|p| p.state);
    for _ in 0..60 {
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
    }
    // the server's pm.all: every pick locked, on to the perks
    let pick = || NetPick { character: "shaggy".into(), skin: String::new() };
    let ready = PreMatchEvent::PlayersReady { picks: vec![pick(); count], map: String::new() };
    frame(&mut s, &mut run, vec![ready], &mut cmds);
    if team_style == 2 {
        // Team 4 is a fighter. A readiness signal alone must not disclose a perk.
        let early = PreMatchEvent::ReadyPerks { account: "p4".into() };
        frame(&mut s, &mut run, vec![early], &mut cmds);
        for _ in 0..6 * 60 {
            frame(&mut s, &mut run, vec![], &mut cmds);
        }
        assert_eq!(state(&mut s), Some(CHOOSING_PERKS));
        let tape = s.view.tape_frame(0);
        let fifth = || tape.roots.iter().flat_map(|r| &r.widgets).filter(|w| w.path.contains("/LineupCard#4/"));
        assert!(fifth().any(|w| w.path.ends_with("/LineupPose/Icon") && w.tex.is_some()), "fifth pick");
        assert_eq!(
            fifth().filter(|w| w.path.rsplit('/').next().is_some_and(|n| n.starts_with("LineupDiamond"))).count(),
            4
        );
        let choices: Vec<_> = s
            .view
            .bundle
            .menu
            .as_ref()
            .unwrap()
            .perks
            .iter()
            .filter(|(_, p)| p.category != 3 && p.icon.is_some() && !p.name.is_empty())
            .take(2)
            .map(|(id, p)| (id.clone(), p.name.clone()))
            .collect();
        assert_eq!(choices.len(), 2);
        let mut perks = vec![vec![String::new(); 4]; count];
        for (i, (id, _)) in choices.iter().enumerate() {
            perks[i + 3][1] = id.clone();
        }
        frame(&mut s, &mut run, vec![PreMatchEvent::AllLockedPerks { perks }], &mut cmds);
        for _ in 0..3 * 60 {
            frame(&mut s, &mut run, vec![], &mut cmds);
        }
        assert_eq!(state(&mut s), Some(REVEALING_PERKS));
        let tape = s.view.tape_frame(0);
        // The two bottom cards sit on opposite sides of the viewport. The imported tip opens
        // beside each diamond and moving directly to another perk must retire the previous one.
        for (i, (_, name)) in choices.iter().enumerate() {
            let path = format!("/LineupCard#{}/UI_Interactor", i + 3);
            let target =
                tape.roots.iter().flat_map(|r| &r.widgets).find(|w| w.path.ends_with(&path)).expect("a revealed perk");
            let [a, b, c, d, e, f] = target.matrix;
            let [x, y] = target.size.map(|v| v / 2.);
            let (x, y) = (a * x + c * y + e, b * x + d * y + f);
            for dx in [-3., 0.] {
                mouse.borrow_mut().push(MenuInput::MouseMove { x: x + dx, y });
                frame(&mut s, &mut run, vec![], &mut cmds);
                frame(&mut s, &mut run, vec![], &mut cmds);
            }
            let hovered = s.view.tape_frame(0);
            let mut widgets = hovered.roots.iter().flat_map(|r| &r.widgets);
            let mut tips = widgets.clone().filter(|w| w.path.ends_with("/UI_TooltipPerk_v2"));
            let tip = tips.next().expect("the same perk popover as two vs two");
            assert!(tips.next().is_none());
            assert!(widgets.any(|w| w.path.contains("/UI_TooltipPerk_v2/") && w.text.as_ref() == Some(name)));
            let [a, _, _, d, left, top] = tip.matrix;
            let right = left + a * tip.size[0];
            let bottom = top + d * tip.size[1];
            assert!(left >= 0. && top >= 0. && right <= 1920. && bottom <= 1080., "{tip:?}");
            let gap = if x < 960. { left - x } else { x - right };
            assert!((0.0..80.).contains(&gap), "the popover should sit beside the perk at {x}, got {left}..{right}");
        }
        mouse.borrow_mut().push(MenuInput::MouseMove { x: 24., y: 1000. });
        frame(&mut s, &mut run, vec![], &mut cmds);
        frame(&mut s, &mut run, vec![], &mut cmds);
        assert!(
            s.view.tape_frame(0).roots.iter().flat_map(|r| &r.widgets).all(|w| !w.path.ends_with("/UI_TooltipPerk_v2"))
        );
        return;
    }
    // The ally saw the perk page first. Keep its three general perks across our face-off.
    let menu = s.view.bundle.menu.as_ref().expect("the menu data");
    let mut ally: Vec<String> = menu
        .perks
        .iter()
        .filter(|(_, p)| p.category != 3 && !p.stacked.is_empty())
        .take(3)
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(ally.len(), 3, "stackable perks in the store");
    ally.insert(0, String::new());
    let preview = |perks| PreMatchEvent::PerksPreviewed { account: "ally".into(), perks };
    frame(&mut s, &mut run, vec![preview(ally.clone())], &mut cmds);
    assert_ne!(state(&mut s), Some(CHOOSING_PERKS), "before our page opens");
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"), ally, "early preview");
    let mut n = 0;
    while !cmds.iter().any(|c| matches!(c, PreMatchCmd::PerksPreviewed(_))) && n < 30 * 60 {
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
        n += 1;
    }
    assert_eq!(state(&mut s), Some(CHOOSING_PERKS), "the perk page");
    let Some(PreMatchCmd::PerksPreviewed(mine)) =
        cmds.iter().find(|c| matches!(c, PreMatchCmd::PerksPreviewed(_))).cloned()
    else {
        panic!("the page's slots went out: {cmds:?}")
    };
    let eq = s.view.tree().find_in(pm.widget, "UI_Perks_Equipper_P0");
    assert_eq!(mine, slots(&mut s, eq, "UI_Perks_Loadout"), "the page's four slots");
    assert_eq!(mine.len(), 4);

    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"), ally, "on page entry");
    let empty = vec![String::new(); 4];
    frame(&mut s, &mut run, vec![preview(empty.clone())], &mut cmds);
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"), empty, "ally cleared");
    frame(&mut s, &mut run, vec![preview(ally.clone())], &mut cmds);
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"), ally, "the ally preview");
    // an opponent's (never sent by the server) changes nothing
    let other = PreMatchEvent::PerksPreviewed { account: "e1".into(), perks: vec![String::new(); 4] };
    frame(&mut s, &mut run, vec![other], &mut cmds);
    assert_eq!(
        slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"),
        ally,
        "an opponent's preview is not the ally's"
    );

    // a click on the ally's perks equips them on the page, and the new slots go out; a perk already equipped and an
    // empty slot change nothing
    for _ in 0..120 {
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
    }
    let click = |s: &mut MenuScreen, run: &mut MenuRun<'_>, frame: &mut Frame<'_>, cmds: &mut _, name: &str| {
        let [x, y] = ally_tile(s, 0, name);
        for i in [
            MenuInput::MouseMove { x: x - 3.0, y },
            MenuInput::MouseMove { x, y },
            MenuInput::MouseButton { button: 0, down: true },
            MenuInput::MouseButton { button: 0, down: false },
        ] {
            mouse.borrow_mut().push(i);
            frame(s, run, Vec::new(), cmds);
            frame(s, run, Vec::new(), cmds);
        }
        // the tile's flight
        for _ in 0..60 {
            frame(s, run, Vec::new(), cmds);
        }
    };
    let before = slots(&mut s, eq, "UI_Perks_Loadout");
    assert!(before.iter().all(String::is_empty), "nothing saved: {before:?}");
    cmds.clear();
    click(&mut s, &mut run, &mut frame, &mut cmds, "perkCommon2");
    let one = slots(&mut s, eq, "UI_Perks_Loadout");
    assert_eq!(one, [String::new(), ally[2].clone(), String::new(), String::new()], "the first general slot");
    assert!(
        cmds.iter().any(|c| matches!(c, PreMatchCmd::PerksPreviewed(p) if *p == one)),
        "the new slots went out: {cmds:?}"
    );
    click(&mut s, &mut run, &mut frame, &mut cmds, "perkCommon2");
    click(&mut s, &mut run, &mut frame, &mut cmds, "perkSignature");
    assert_eq!(slots(&mut s, eq, "UI_Perks_Loadout"), one, "equipped already, and an empty slot");
    click(&mut s, &mut run, &mut frame, &mut cmds, "perkCommon1");
    let two = slots(&mut s, eq, "UI_Perks_Loadout");
    assert_eq!(two, [String::new(), ally[2].clone(), ally[1].clone(), String::new()], "the next slot");
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutAllyPreview"), ally, "the ally's own stay");

    // The server started with an earlier preview, either before Ready or while the lock was in flight.
    if lock_first {
        s.with_cx(&mut run, |cx| {
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.ready(cx, false)).expect("the perk page");
        });
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
        assert_eq!(state(&mut s), Some(PERKS_CONFIRMED));
        assert!(cmds.iter().any(|c| matches!(c, PreMatchCmd::PerksLocked(p) if *p == two)));
    }
    let accepted = if lock_first { one } else { mine };
    let mut perks = vec![accepted.clone(), Vec::new(), ally.clone(), Vec::new()];
    perks.swap(0, me);
    let start = PreMatchEvent::AllLockedPerks { perks };
    frame(&mut s, &mut run, vec![start], &mut cmds);
    let mut n = 0;
    while state(&mut s) != Some(REVEALING_PERKS) && n < 10 * 60 {
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
        n += 1;
    }
    assert_eq!(state(&mut s), Some(REVEALING_PERKS), "the reveal");
    for _ in 0..30 {
        frame(&mut s, &mut run, Vec::new(), &mut cmds);
    }
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutP0"), accepted, "this match");
    assert_eq!(slots(&mut s, pm.widget, "UI_Perks_LoadoutP2"), ally, "ally's reveal");
    let remembered: Vec<_> = two.into_iter().map(|id| Some(id).filter(|s| !s.is_empty())).collect();
    assert_eq!(run.prefs.perks.get("shaggy"), Some(&remembered), "next match");
    let card = s.view.tree().find_in(pm.widget, "UI_Perks_LoadoutP2");
    for (name, stacked) in [("perkCommon1", false), ("perkCommon2", lock_first)] {
        let item = s.view.tree().find_in(card, name);
        assert_eq!(s.view.controller::<PerkItem>(item).expect("ally perk").is_stacked(), stacked, "{name}");
    }
    // every loadout's slots take the local player's cursor and focus, in the screen's context, as the local one's
    let own = s.view.tree().find_in(pm.widget, "UI_Perks_LoadoutP0");
    let context = |lo| {
        ["perkSignature", "perkCommon1", "perkCommon2", "perkCommon3"]
            .map(|n| {
                let it = s.view.tree().find_in(lo, n);
                let i = s.view.tree().find_in(it, "UI_Interactor");
                let st = s.view.manager.interactor(i).expect("an interactor");
                (st.player_index, st.context.clone())
            })
            .to_vec()
    };
    let mine_ctx = context(own);
    assert!(mine_ctx.iter().all(|c| c.0 == 0 && !c.1.is_empty()), "{mine_ctx:?}");
    for name in ["UI_Perks_LoadoutP1", "UI_Perks_LoadoutP2", "UI_Perks_LoadoutP3"] {
        let lo = s.view.tree().find_in(pm.widget, name);
        assert_eq!(context(lo), mine_ctx, "{name}'s slots hover as the local loadout's");
    }
}
