//! Coral Cove (`crates/mvs-stage/layouts/coral.json`, the port's own map): its sea's tide by the tick and with hazards
//! off, a fighter over the sandbar at high tide swims, bot matches play to their end with nobody inside an island, and
//! a bot match gives the same hashes run twice and with rollbacks. The layout's boxes are all given by hand, so the
//! match composes here as the game composes it. On the dev store; a tree without one says so and passes.

use std::sync::Arc;

use mvs_data::stage::StageSolidData;
use mvs_sim::ai::bt::BtBot;
use mvs_sim::fighter::FighterId;
use mvs_sim::math::narrow;
use mvs_sim::rng::Rng;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::own_rules::{self, WaterStyle};
use mvs_sim::world::starts::big_match_starts_ok;
use mvs_sim::{InputState, Real, World};

fn layout() -> mvs_stage::Layout {
    mvs_stage::Layout::read(include_str!("../../mvs-stage/layouts/coral.json")).expect("coral reads")
}

/// The match's data: the characters' and the base stage's from the dev store, the layout over them.
fn data(cast: &[&str]) -> Option<Arc<mvs_data::GameData>> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no dev store; nothing checked");
        return None;
    };
    let l = layout();
    let mut data = mvs_data::GameData::load(&store, cast, &l.base).expect("the gamedata kind loads");
    mvs_stage::apply(&mut data, &l, &|_| None).expect("composes with no mesh bounds");
    assert_eq!(data.stage.name, "Custom_coral");
    Some(Arc::new(data))
}

fn setup(cast: &[&str], style: TeamStyle, bots: bool, flow: bool, hazards: bool) -> MatchSetup {
    let player = |c: &str| MatchPlayer {
        bot: bots,
        difficulty: Some(3.0),
        character: Some(c.to_owned()),
        ..MatchPlayer::default()
    };
    MatchSetup {
        team_style: style,
        players: cast.iter().map(|c| player(c)).collect(),
        rules: Some(Rules { knockouts_to_win: 2.0, duration: 90.0, stocks: false }),
        flow,
        allow_hazards: hazards,
        ..MatchSetup::default()
    }
}

fn world(cast: &[&str], s: &MatchSetup) -> Option<World> {
    let data = data(cast)?;
    let mut w = World::new(data.clone(), 57, s).expect("binds");
    if s.players.iter().any(|p| p.bot) {
        w.bot_trees = Some(Arc::new(data.bot_trees.clone()));
    }
    Some(w)
}

fn idle(w: &mut World) {
    let none = vec![InputState::default(); w.players.len()];
    w.step(&none);
    w.events.clear();
}

/// The sea's numbers: low, high, the period in ticks.
fn tide(w: &World) -> (Real, Real, i32) {
    let sea = w.data.stage.sea.as_ref().expect("the map's sea");
    #[allow(clippy::cast_possible_truncation, reason = "a whole number of ticks")]
    let period = (sea.period * 60.0 + 0.5) as i32;
    (narrow(sea.low), narrow(sea.high), period)
}

fn level(w: &World) -> Real {
    own_rules::water_at(w, 0.0).expect("the sea is always there").level
}

fn near(a: Real, b: Real, what: &str) {
    assert!((a - b).abs() < 0.01, "{what}: {a} against {b}");
}

/// With hazards on the sea starts at low tide, is halfway at a quarter of its period, at high tide at half of it and
/// halfway again at three quarters; with hazards off it stays halfway. Always the tropical water, always settled.
#[test]
fn the_tide_rises_and_falls_with_hazards_and_stays_halfway_without() {
    let cast = ["shaggy", "superman"];
    for hazards in [true, false] {
        let s = setup(&cast, TeamStyle::OneVsOne, false, false, hazards);
        let Some(mut w) = world(&cast, &s) else { return };
        let (low, high, period) = tide(&w);
        assert!(period > 2 && low < high);
        let mid = low + (high - low) * 0.5;
        let wa = own_rules::water_at(&w, 0.0).expect("on");
        assert_eq!((wa.style, wa.risen), (WaterStyle::Tropical, 1.0));
        let marks = [(0, low), (period / 4, mid), (period / 2, high), (3 * period / 4, mid), (period, low)];
        for (at, want) in marks {
            while w.flow.tick < at {
                idle(&mut w);
            }
            assert_eq!(w.flow.tick, at);
            near(level(&w), if hazards { want } else { mid }, &format!("hazards {hazards}, tick {at}"));
        }
    }
}

/// The solids' boxes in sim terms: (left, right, bottom, top).
fn sim_box(s: &StageSolidData) -> (Real, Real, Real, Real) {
    box_of(&s.center, &s.half_extent)
}

/// A UE box (centre, half extent) in sim terms: (left, right, bottom, top).
fn box_of(c: &[f64], h: &[f64]) -> (Real, Real, Real, Real) {
    (narrow(-(c[1] + h[1])), narrow(-(c[1] - h[1])), narrow(c[2] - h[2]), narrow(c[2] + h[2]))
}

fn solid<'a>(w: &'a World, name: &str) -> &'a StageSolidData {
    w.data.stage.solids.iter().flatten().find(|s| s.name == name).expect("the solid")
}

/// At high tide the sandbar is under water and the main island's middle dry; at low tide the sandbar is dry. A
/// fighter let go over the drowned sandbar floats in the sea off its top and swims.
#[test]
fn a_fighter_over_the_sandbar_at_high_tide_swims() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let (low, high, period) = tide(&w);
    let sand = sim_box(solid(&w, "Sandbar"));
    let main_top = narrow(w.data.stage.floor.top);
    assert!(low < sand.3, "the low tide leaves the sandbar dry");
    assert!(high > sand.3 + 200.0, "the high tide drowns the sandbar");
    assert!(high < main_top, "the main island's middle stays dry");
    for n in ["MainShoulderLeft", "MainShoulderRight"] {
        let top = sim_box(solid(&w, n)).3;
        assert!(low < top && high > top, "{n}: dry at low tide, under at high tide");
    }
    while w.flow.tick < period / 2 - 60 {
        idle(&mut w);
    }
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    {
        let b = &mut w.fighter_mut(f).body;
        b.x = (sand.0 + sand.1) / 2.0;
        b.y = sand.3 + half + 120.0;
        (b.prev_x, b.prev_y, b.vx, b.vy) = (b.x, b.y, 0.0, 0.0);
    }
    let mut swam = 0;
    for _ in 0..120 {
        idle(&mut w);
        if own_rules::swimming(&w, f) {
            swam += 1;
        }
    }
    let b = &w.fighter(f).body;
    assert!(swam >= 100, "swam {swam} of 120 ticks");
    assert!(own_rules::swimming(&w, f), "swims at the end");
    assert!(b.y - half > sand.3 + 1.0, "floats off the sandbar: feet {} over its top {}", b.y - half, sand.3);
    assert!((sand.0..=sand.1).contains(&b.x), "still over the sandbar");
}

/// The solid or the main island (the floor box) the centre of `f` is inside of (5 in from its sides), if any.
fn inside_an_island(w: &World, f: FighterId) -> Option<String> {
    let b = &w.fighter(f).body;
    let fl = &w.data.stage.floor;
    let floor = ("MainIsland".to_owned(), box_of(&fl.center, &fl.half_extent));
    let solids = w.data.stage.solids.iter().flatten().map(|s| (s.name.clone(), sim_box(s)));
    std::iter::once(floor).chain(solids).find_map(|(name, (l, r, bot, top))| {
        let m = 5.0;
        (b.x > l + m && b.x < r - m && b.y > bot + m && b.y < top - m).then_some(name)
    })
}

/// The most ticks in a row a live fighter's centre may be inside an island: a throw or a carry may hold one there a
/// moment, as on any stage; one stuck there stays.
const MOST_INSIDE: u32 = 30;

/// Plays the bot match to its end (panics past `limit` ticks), checking every tick that no live fighter stays
/// inside an island; the World at its end.
fn play(mut w: World, limit: u32) -> World {
    let trees = w.bot_trees.clone().expect("the bots' trees");
    let n = w.players.len();
    let mut bots: Vec<BtBot> = (0..n).map(|i| BtBot::match_bot(70 + i32::try_from(i).unwrap(), &trees, 3)).collect();
    let mut inside = vec![0u32; n];
    for t in 0..limit {
        let players = w.players.clone();
        let ins: Vec<_> = bots.iter_mut().zip(&players).map(|(b, &f)| b.think(&mut w, f)).collect();
        w.step(&ins);
        w.events.clear();
        for (k, &f) in players.iter().enumerate() {
            let island = (w.fighter(f).life.dead <= 0.0).then(|| inside_an_island(&w, f)).flatten();
            inside[k] = if island.is_some() { inside[k] + 1 } else { 0 };
            let b = &w.fighter(f).body;
            assert!(inside[k] <= MOST_INSIDE, "tick {t}: fighter {k} stuck inside {island:?} at ({}, {})", b.x, b.y);
        }
        if w.flow.match_over {
            return w;
        }
    }
    panic!("the match did not end in {limit} ticks");
}

/// A 1v1 and a Free For All of four, Hard bots, play to their end; somebody was hit or knocked out.
#[test]
fn bot_matches_play_to_their_end() {
    for (cast, style) in [
        (&["shaggy", "superman"][..], TeamStyle::OneVsOne),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::FreeForAll),
    ] {
        let s = setup(cast, style, true, true, true);
        let Some(w) = world(cast, &s) else { return };
        let w = play(w, 90 * 60 + 3000);
        let hurt = w.players.iter().filter(|&&f| w.fighter(f).stats.damage > 0.0).count();
        let ring_outs: Vec<_> = w.players.iter().map(|&f| w.fighter(f).stats.ring_outs).collect();
        eprintln!("{style:?}: over at tick {}, ring-outs {ring_outs:?}", w.flow.tick);
        assert!(hurt > 0 || ring_outs.iter().any(|&k| k > 0), "{style:?}: nobody was hit");
    }
}

/// The map has a start and a respawn for every big match a lobby can make.
#[test]
fn the_big_matches_have_their_starts() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let Some(w) = world(&cast, &s) else { return };
    for style in [TeamStyle::TwoVsTwo, TeamStyle::FreeForAll] {
        assert!(big_match_starts_ok(&w.data.stage, style), "{style:?}");
    }
}

/// A bot match's first `TICKS`: run twice straight it hashes the same every tick; a third run that now and then goes
/// 1 to 12 steps ahead on other inputs and loads back hashes as the straight run every tick.
#[test]
fn a_bot_match_is_the_same_twice_and_with_rollbacks() {
    const TICKS: u32 = 1800;
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, true, true, true);
    let Some(w0) = world(&cast, &s) else { return };
    let trees = w0.bot_trees.clone().expect("the bots' trees");
    let bots = || -> Vec<BtBot> { (0..2).map(|i| BtBot::match_bot(70 + i, &trees, 3)).collect() };
    let think = |w: &mut World, bots: &mut Vec<BtBot>| -> Vec<InputState> {
        let players = w.players.clone();
        bots.iter_mut().zip(players).map(|(b, f)| b.think(w, f)).collect()
    };
    let straight = |mut w: World| -> Vec<u64> {
        let mut b = bots();
        (0..TICKS)
            .map(|_| {
                let ins = think(&mut w, &mut b);
                w.step(&ins);
                w.events.clear();
                hash_of(&w)
            })
            .collect()
    };
    let first = straight(w0.clone());
    assert_eq!(first, straight(w0.clone()), "a second run");

    let mut w = w0;
    let mut b = bots();
    let mut ring = SnapshotRing::new(1, &w);
    let mut r = Rng::new(5);
    let mut rolls = 0;
    for (t, want) in first.iter().enumerate() {
        let tick = u32::try_from(t).expect("a tick");
        if r.int(6.0) == 0.0 {
            ring.save(tick, &w);
            let h0 = hash_of(&w);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a draw of 0..12")]
            let steps = 1 + r.int(12.0) as usize;
            w.predicted = true;
            for _ in 0..steps {
                let ins: Vec<InputState> = (0..2)
                    .map(|_| InputState {
                        x: r.next() * 2.0 - 1.0,
                        jump: r.int(4.0) == 0.0,
                        attack: r.int(3.0) == 0.0,
                        ..InputState::default()
                    })
                    .collect();
                w.step(&ins);
                w.events.clear();
            }
            w.predicted = false;
            assert!(ring.load(tick, &mut w));
            assert_eq!(hash_of(&w), h0, "tick {t}: the loaded state differs from the saved one");
            rolls += 1;
        }
        let ins = think(&mut w, &mut b);
        w.step(&ins);
        w.events.clear();
        assert_eq!(hash_of(&w), *want, "tick {t}: the hash differs from the straight run's");
    }
    assert!(rolls > 100, "{rolls} rollbacks");
}
