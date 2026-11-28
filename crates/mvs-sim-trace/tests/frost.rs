//! Frostfall Village (`crates/mvs-stage/layouts/frost.json`, the port's own map): the map composes over its base with
//! its still, icy pond on the right; a fighter stands on the pond's ice; one let go in the water under the ice swims,
//! and the water is only the pond's (a fighter beside it, low as the surface, is never wet); bot matches play to their
//! end with nobody inside a solid, and a bot match gives the same hashes run twice and with rollbacks; the big
//! matches have their starts. The layout's boxes are all given by hand, so the match composes here as the game
//! composes it. On the dev store; a tree without one says so and passes.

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
    mvs_stage::Layout::read(include_str!("../../mvs-stage/layouts/frost.json")).expect("frost reads")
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
    assert_eq!(data.stage.name, "Custom_frost");
    Some(Arc::new(data))
}

fn setup(cast: &[&str], style: TeamStyle, bots: bool, flow: bool) -> MatchSetup {
    let player = |c: &str| MatchPlayer {
        bot: bots,
        difficulty: Some(3.0),
        character: Some(c.to_owned()),
        ..MatchPlayer::default()
    };
    let mut s = MatchSetup {
        team_style: style,
        players: cast.iter().map(|c| player(c)).collect(),
        rules: Some(Rules { knockouts_to_win: 2.0, duration: 90.0, stocks: false }),
        flow,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    if style == TeamStyle::TwoVsTwo {
        for (i, p) in s.players.iter_mut().enumerate() {
            p.team = Some(u8::try_from(i / 2).unwrap());
        }
    }
    s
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

/// A UE box (centre, half extent) in sim terms: (left, right, bottom, top).
fn box_of(c: &[f64], h: &[f64]) -> (Real, Real, Real, Real) {
    (narrow(-(c[1] + h[1])), narrow(-(c[1] - h[1])), narrow(c[2] - h[2]), narrow(c[2] + h[2]))
}

fn sim_box(s: &StageSolidData) -> (Real, Real, Real, Real) {
    box_of(&s.center, &s.half_extent)
}

fn solid<'a>(w: &'a World, name: &str) -> &'a StageSolidData {
    w.data.stage.solids.iter().flatten().find(|s| s.name == name).expect("the solid")
}

/// The square, the main floor: (left, right, bottom, top).
fn square(w: &World) -> (Real, Real, Real, Real) {
    let fl = &w.data.stage.floor;
    box_of(&fl.center, &fl.half_extent)
}

/// Puts `f` at rest at (`x`, its middle at `y`).
fn put(w: &mut World, f: FighterId, x: Real, y: Real) {
    let b = &mut w.fighter_mut(f).body;
    (b.x, b.y) = (x, y);
    (b.prev_x, b.prev_y, b.vx, b.vy) = (x, y, 0.0, 0.0);
}

/// The pond: icy water whose surface stays put with hazards on (no tide) just under the ice's top, over the pond's
/// span alone (from the square's right side to the bank), with the pond's own floor deep under it.
#[test]
fn the_map_composes_with_its_still_icy_pond() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let bed = sim_box(solid(&w, "PondFloor"));
    let bank = sim_box(solid(&w, "PondBank"));
    let sq = square(&w);
    let wa = own_rules::water_at(&w, 0.0).expect("the pond is always there");
    assert_eq!(wa.style, WaterStyle::Ice);
    assert_eq!((wa.left, wa.right), (ice.0, ice.1), "the water spans the ice");
    assert_eq!((wa.left, wa.right), (sq.1, bank.0), "from the square's right side to the bank");
    assert!(ice.3 >= wa.level && ice.3 - wa.level <= 40.0, "the ice's top {} over the surface {}", ice.3, wa.level);
    assert!(bed.3 < wa.level - 200.0 && bed.0 <= wa.left && bed.1 >= wa.right, "the pond's own floor");
    assert!(sq.3 > wa.level && bank.3 > wa.level, "the square and the bank stand over the water");
    assert!(!wa.covers(sq.0 + 10.0) && !wa.covers(sq.1 - 10.0) && wa.covers((wa.left + wa.right) / 2.0));
    for _ in 0..600 {
        idle(&mut w);
        let now = own_rules::water_at(&w, 0.0).expect("on");
        assert_eq!(now.level, wa.level, "tick {}: the pond is still", w.flow.tick);
    }
}

/// A fighter let down on the ice stands on it, dry.
#[test]
fn a_fighter_stands_on_the_ice() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    put(&mut w, f, (ice.0 + ice.1) / 2.0, ice.3 + half + 60.0);
    for _ in 0..60 {
        idle(&mut w);
        assert!(!w.fighter(f).body.wet && !own_rules::swimming(&w, f), "tick {}: in the water", w.flow.tick);
    }
    let b = &w.fighter(f).body;
    assert!(mvs_sim::fighter::grounded(&w, f), "stands");
    let over = b.y - half - ice.3;
    assert!((0.0..3.0).contains(&over), "on the ice's top: feet {over} over it");
}

/// A fighter let go in the water under the ice swims there (the water lifts him up against the ice); a fighter
/// falling past the square's left side and one standing on the square's right end, as low as the surface or lower,
/// are never wet.
#[test]
fn the_pond_s_water_is_under_the_ice_only() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let bed = sim_box(solid(&w, "PondFloor"));
    let sq = square(&w);
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let level = own_rules::water_at(&w, 0.0).expect("on").level;
    let y = ice.2 - half - 40.0;
    assert!(y - half > bed.3, "room under the ice");
    put(&mut w, f, (ice.0 + ice.1) / 2.0, y);
    put(&mut w, g, sq.0 - 300.0, level);
    let mut swam = 0;
    for _ in 0..120 {
        idle(&mut w);
        if own_rules::swimming(&w, f) {
            swam += 1;
        }
        assert!(!w.fighter(g).body.wet, "tick {}: wet off the square's left side", w.flow.tick);
    }
    let b = &w.fighter(f).body;
    assert!(swam >= 100, "swam {swam} of 120 ticks");
    assert!(own_rules::swimming(&w, f) && b.wet, "swims at the end");
    assert!(b.y + half <= ice.2 + 1.0, "under the ice: top {} against its bottom {}", b.y + half, ice.2);
    assert!((ice.0..=ice.1).contains(&b.x), "still in the pond");

    // (on the square's right end, a step from the pond)
    let Some(mut w) = world(&cast, &s) else { return };
    put(&mut w, g, sq.1 - 30.0, sq.3 + half + 5.0);
    for _ in 0..60 {
        idle(&mut w);
        assert!(!w.fighter(g).body.wet && own_rules::water_depth(&w, g) == 0.0, "wet on the square");
    }
}

/// The solid or the square (the floor box) the centre of `f` is inside of (5 in from its sides), if any.
fn inside_a_solid(w: &World, f: FighterId) -> Option<String> {
    let b = &w.fighter(f).body;
    let floor = ("Square".to_owned(), square(w));
    let solids = w.data.stage.solids.iter().flatten().map(|s| (s.name.clone(), sim_box(s)));
    std::iter::once(floor).chain(solids).find_map(|(name, (l, r, bot, top))| {
        let m = 5.0;
        (b.x > l + m && b.x < r - m && b.y > bot + m && b.y < top - m).then_some(name)
    })
}

/// The most ticks in a row a live fighter's centre may be inside a solid: a throw or a carry may hold one there a
/// moment, as on any stage; one stuck there stays.
const MOST_INSIDE: u32 = 30;

/// Plays the bot match to its end (panics past `limit` ticks), checking every tick that no live fighter stays
/// inside a solid; the World at its end and each bot's ticks in the water.
fn play(mut w: World, limit: u32) -> (World, Vec<u32>) {
    let trees = w.bot_trees.clone().expect("the bots' trees");
    let n = w.players.len();
    let mut bots: Vec<BtBot> = (0..n).map(|i| BtBot::match_bot(70 + i32::try_from(i).unwrap(), &trees, 3)).collect();
    let mut inside = vec![0u32; n];
    let mut wet = vec![0u32; n];
    for t in 0..limit {
        let players = w.players.clone();
        let ins: Vec<_> = bots.iter_mut().zip(&players).map(|(b, &f)| b.think(&mut w, f)).collect();
        w.step(&ins);
        w.events.clear();
        for (k, &f) in players.iter().enumerate() {
            let solid = (w.fighter(f).life.dead <= 0.0).then(|| inside_a_solid(&w, f)).flatten();
            inside[k] = if solid.is_some() { inside[k] + 1 } else { 0 };
            let b = &w.fighter(f).body;
            assert!(inside[k] <= MOST_INSIDE, "tick {t}: fighter {k} stuck inside {solid:?} at ({}, {})", b.x, b.y);
            if own_rules::swimming(&w, f) {
                wet[k] += 1;
            }
        }
        if w.flow.match_over {
            return (w, wet);
        }
    }
    panic!("the match did not end in {limit} ticks");
}

/// A 1v1, a 2v2 and a Free For All of four, Hard bots with hazards on, play to their end; somebody was hit or
/// knocked out. Each prints its ring-outs and its bots' time in the water.
#[test]
fn bot_matches_play_to_their_end() {
    for (cast, style) in [
        (&["shaggy", "superman"][..], TeamStyle::OneVsOne),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::TwoVsTwo),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::FreeForAll),
    ] {
        let s = setup(cast, style, true, true);
        let Some(w) = world(cast, &s) else { return };
        let (w, wet) = play(w, 90 * 60 + 3000);
        let hurt = w.players.iter().filter(|&&f| w.fighter(f).stats.damage > 0.0).count();
        let ring_outs: Vec<_> = w.players.iter().map(|&f| w.fighter(f).stats.ring_outs).collect();
        let kos: Vec<_> = w.players.iter().map(|&f| w.fighter(f).stats.kos).collect();
        eprintln!(
            "{style:?}: over at tick {}, ring-outs {ring_outs:?}, kos {kos:?}, ticks in the water {wet:?}",
            w.flow.tick
        );
        assert!(hurt > 0 || ring_outs.iter().any(|&k| k > 0), "{style:?}: nobody was hit");
    }
}

/// The map has a start and a respawn for every big match a lobby can make.
#[test]
fn the_big_matches_have_their_starts() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false);
    let Some(w) = world(&cast, &s) else { return };
    for style in [TeamStyle::TwoVsTwo, TeamStyle::FreeForAll] {
        assert!(big_match_starts_ok(&w.data.stage, style), "{style:?}");
    }
}

/// A bot match's first `TICKS`: run twice straight it hashes the same every tick; a third run that now and then goes
/// 1 to 12 steps ahead on other inputs and loads back hashes as the straight run every tick.
#[test]
fn a_bot_match_is_the_same_twice_and_with_rollbacks() {
    const TICKS: u32 = 2400;
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, true, true);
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
