//! The online 2 vs 2 pre-match's perks (the port's own message pm.perkPreview): the perk page's slots go out while
//! the local player picks, a team-mate's previewed slots fill the ally preview before its lock, a click on one of
//! them equips it on the local page, and from the reveal
//! on every player's perk slots take the local cursor (their tooltips on hover). Needs the dev store; without one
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
use mvs_ui::menu::widgets::perks::PerksLoadout;
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::text::{Fonts, GameText};

const CHOOSING_PERKS: i32 = 6;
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
    let setup = PreMatchSetup {
        players: vec![
            player("local", 0, false),
            player("e1", 1, true),
            player("ally", 0, false),
            player("e2", 1, true),
        ],
        team_style: 1,
        leader: true,
        net: Some(PreMatchNet { queue: None }),
        ..PreMatchSetup::default()
    };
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
    let ready = PreMatchEvent::PlayersReady { picks: vec![pick(); 4], map: String::new() };
    frame(&mut s, &mut run, vec![ready], &mut cmds);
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

    // the ally's preview fills the ally preview, slot by slot: three perks of the game, none a signature one, behind
    // an empty signature slot (the loadout's ValidatedPerkOrdering keeps that order)
    let menu = s.view.bundle.menu.as_ref().expect("the menu data");
    let mut ally: Vec<String> =
        menu.perks.iter().filter(|(_, p)| p.category != 3).take(3).map(|(k, _)| k.clone()).collect();
    assert_eq!(ally.len(), 3, "perks in the store");
    ally.insert(0, String::new());
    let preview = PreMatchEvent::PerksPreviewed { account: "ally".into(), perks: ally.clone() };
    frame(&mut s, &mut run, vec![preview], &mut cmds);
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

    // match.start: every lock in; on to the reveal
    let start = PreMatchEvent::AllLockedPerks { perks: vec![mine.clone(), Vec::new(), ally.clone(), Vec::new()] };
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
