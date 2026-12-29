//! Frostfall Village (`crates/mvs-stage/fixtures/frost.json`, the port's own map): the map composes over its base with
//! its still, icy pond on the right; a fighter stands on the pond's ice; one let go in the water under the ice swims,
//! and the water is only the pond's (a fighter beside it, low as the surface, is never wet); bot matches play to their
//! end with nobody inside a solid, and a bot match gives the same hashes run twice and with rollbacks; the big
//! matches have their starts. The winter hazards (`mvs_sim::world::winter`): a fast fall cracks the ice and a second
//! breaks it, a spike cracks it, it refreezes once nobody is in it, a fighter inside the whole slab is dry; an icicle
//! hits once and grows back, no two shaking together; the blizzard's tell pushes nothing and its gust pushes; the
//! sleigh's present drops, lands and opens into an item with items on and never comes with them off; with hazards
//! off, and before GO, none of them. The layout's boxes are all given by hand, so the match composes here as the game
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
use mvs_sim::world::winter::{self, IcicleState};
use mvs_sim::{InputState, Real, World};

fn layout() -> mvs_stage::Layout {
    mvs_stage::Layout::read(include_str!("../../mvs-stage/fixtures/frost.json")).expect("frost reads")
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
    // (a 1v1, then a Free For All of two, with items: long enough for the blizzard, icicles and a sleigh's present)
    for style in [TeamStyle::OneVsOne, TeamStyle::FreeForAll] {
        same_twice_and_with_rollbacks(style);
    }
}

fn same_twice_and_with_rollbacks(style: TeamStyle) {
    const TICKS: u32 = 4800;
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, style, true, true);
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
    // Loading an earlier snapshot leaves no field from the later sea or weather state behind.
    let book = mvs_sim_trace::Book::new(&w.data);
    let record = mvs_sim_trace::frame_of(&w, &book, &[], &[]);
    let mut restored = World::new(w.data.clone(), 57, &w.setup).unwrap();
    let loaded = mvs_sim_trace::load_frame(&mut restored, &book, &record.frame);
    assert!(!loaded.misses.iter().any(|k| k.contains("stageRun")), "{:?}", loaded.misses);
    assert_eq!(hash_of(&restored.stage_run), hash_of(&w.stage_run));
}

// ---- the winter hazards (`mvs_sim::world::winter`)

fn setup_h(cast: &[&str], style: TeamStyle, flow: bool, hazards: bool) -> MatchSetup {
    MatchSetup { allow_hazards: hazards, ..setup(cast, style, false, flow) }
}

/// The ice's solid is on (whole).
fn ice_on(w: &World) -> bool {
    let i = w.data.stage.solids.iter().flatten().position(|s| s.name == "PondIce").expect("the ice");
    w.stage_run.as_ref().expect("a stage run").solids[i].enabled
}

/// Drops `f` from `up` over the ice's top at `x`, holding down (a fast fall) or not, until it lands (or 240 ticks);
/// the World's other players idle. Its fastest fall.
fn drop_on_ice(w: &mut World, f: FighterId, x: Real, up: Real, fast: bool) -> Real {
    let ice = sim_box(solid(w, "PondIce"));
    let half = mvs_sim::fighter::body::cap_half(w, f);
    let k = w.players.iter().position(|&p| p == f).expect("a player");
    put(w, f, x, ice.3 + half + up);
    mvs_sim::fighter::set_grounded(w, f, false);
    let (mut lo, mut air): (Real, bool) = (0.0, false);
    for t in 0..240 {
        let mut ins = vec![InputState::default(); w.players.len()];
        if fast && t > 3 {
            ins[k].y = -1.0;
        }
        w.step(&ins);
        w.events.clear();
        lo = lo.min(w.fighter(f).body.vy);
        let g = mvs_sim::fighter::grounded(w, f);
        if g && air {
            break;
        }
        air |= !g;
    }
    assert!(air, "it fell");
    lo
}

/// A plain fall onto the ice does not crack it; a fast fall cracks it once (one landing, one crack, however long
/// the fighter stands there); a second fast fall breaks it: its solid goes off and the fighter on it drops into the
/// water and swims.
#[test]
fn a_hard_landing_cracks_the_ice_and_a_second_breaks_it() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let f: FighterId = w.players[0];
    let x = (ice.0 + ice.1) / 2.0;
    let plain = drop_on_ice(&mut w, f, x, 900.0, false);
    let p = winter::pond_ice_at(&w, 0.0).expect("the ice");
    assert_eq!((p.cracks, p.refreeze), (0, None), "a plain fall cracks nothing");
    let fast = drop_on_ice(&mut w, f, x - 200.0, 900.0, true);
    assert!(-fast >= winter::ICE_HARD_FALL, "a fast fall lands at {fast}");
    assert_eq!(plain, fast, "a plain fall from as high lands as fast");
    for _ in 0..30 {
        idle(&mut w);
    }
    let p = winter::pond_ice_at(&w, 0.0).expect("the ice");
    assert_eq!(p.cracks, 1, "one crack");
    assert!((p.crack_x[0] - (x - 200.0)).abs() < 30.0, "the crack at {} where it landed", p.crack_x[0]);
    assert!(ice_on(&w) && p.refreeze.is_none(), "still whole");
    drop_on_ice(&mut w, f, x + 200.0, 900.0, true);
    let p = winter::pond_ice_at(&w, 0.0).expect("the ice");
    assert_eq!(p.cracks, 2);
    assert!(!ice_on(&w) && p.refreeze == Some(0.0), "broken");
    let mut swam = false;
    for _ in 0..90 {
        idle(&mut w);
        swam |= own_rules::swimming(&w, f);
    }
    assert!(swam && w.fighter(f).body.wet, "dropped into the water and swims");
    assert!(w.fighter(f).body.y < ice.3, "under the ice's top");
}

/// A knocked-down fighter (in hitstun) landing fast on the ice cracks it.
#[test]
fn a_knock_down_onto_the_ice_cracks_it() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    put(&mut w, f, (ice.0 + ice.1) / 2.0, ice.3 + half + 300.0);
    let p = mvs_sim::combat::HitPacket {
        damage: Some(5.0),
        base_knock_back: Some(2500.0),
        knock_back_scaling: Some(2.0),
        hit_pause_time: Some(0.0),
        hit_stun_mult: Some(1.0),
        ignore_facing: Some(true),
        attack_id: Some(0),
        ..mvs_sim::combat::HitPacket::default()
    };
    let at = mvs_sim::fighter::moves::V2 { x: w.fighter(f).body.x, y: w.fighter(f).body.y };
    let down = mvs_sim::fighter::moves::V2 { x: 0.0, y: -1.0 };
    let dealer = mvs_sim::actors::ActorRef::Fighter(w.players[1]);
    let cls = w.lit("Frost_Icicle");
    mvs_sim::combat::hits::apply_level_hit(&mut w, dealer, cls, f, &p, at, down, &[]);
    assert!(mvs_sim::fighter::in_hitstun(&w, f), "in hitstun");
    let mut cracked = false;
    for _ in 0..60 {
        idle(&mut w);
        cracked |= winter::pond_ice_at(&w, 0.0).is_some_and(|p| p.cracks > 0);
    }
    assert!(cracked, "a spike onto the ice cracks it");
}

/// The broken ice refreezes `ICE_REFREEZE` ticks after its break, never on a fighter inside its box: it waits until
/// none is.
#[test]
fn the_broken_ice_refreezes_once_nobody_is_in_it() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let sq = square(&w);
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let x = (ice.0 + ice.1) / 2.0;
    drop_on_ice(&mut w, f, x - 200.0, 900.0, true);
    drop_on_ice(&mut w, f, x + 200.0, 900.0, true);
    assert!(!ice_on(&w), "broken");
    let broke = w.flow.tick;
    let half = mvs_sim::fighter::body::cap_half(&w, g);
    let level = own_rules::water_at(&w, 0.0).expect("the pond").level;
    // (one fighter on the square, the other held in the hole past the refreeze's time)
    put(&mut w, f, sq.0 + 300.0, sq.3 + half + 2.0);
    while w.flow.tick < broke + winter::ICE_REFREEZE + 60 {
        put(&mut w, g, x, level);
        idle(&mut w);
        assert!(!ice_on(&w), "tick {}: refroze on a fighter in it", w.flow.tick);
    }
    assert_eq!(winter::pond_ice_at(&w, 0.0).expect("the ice").refreeze, Some(1.0));
    put(&mut w, g, sq.0 + 600.0, sq.3 + half + 2.0);
    idle(&mut w);
    assert!(ice_on(&w), "refroze once nobody was in it");
    let p = winter::pond_ice_at(&w, 0.0).expect("the ice");
    assert_eq!((p.cracks, p.refreeze), (0, None), "whole again");
}

/// The broken ice does not close over a fighter standing on the pond's floor (it would be shut in under it).
#[test]
fn the_broken_ice_waits_for_a_fighter_on_the_pond_floor() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let floor = sim_box(solid(&w, "PondFloor"));
    let sq = square(&w);
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let x = (ice.0 + ice.1) / 2.0;
    drop_on_ice(&mut w, f, x - 200.0, 900.0, true);
    drop_on_ice(&mut w, f, x + 200.0, 900.0, true);
    assert!(!ice_on(&w), "broken");
    let broke = w.flow.tick;
    let half = mvs_sim::fighter::body::cap_half(&w, g);
    put(&mut w, f, sq.0 + 300.0, sq.3 + half + 2.0);
    while w.flow.tick < broke + winter::ICE_REFREEZE + 60 {
        put(&mut w, g, x, floor.3 + half + 2.0);
        idle(&mut w);
        assert!(!ice_on(&w), "tick {}: refroze over a fighter on the floor", w.flow.tick);
    }
}

/// While the ice is whole, a fighter pushed into the slab is not in the water; with it broken the same place is.
#[test]
fn a_fighter_inside_the_whole_ice_is_dry() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let f: FighterId = w.players[0];
    let wa = own_rules::water_at(&w, 0.0).expect("the pond");
    put(&mut w, f, (ice.0 + ice.1) / 2.0, (ice.2 + ice.3) / 2.0);
    assert!(wa.level > w.fighter(f).body.y - mvs_sim::fighter::body::cap_half(&w, f), "its feet under the surface");
    assert_eq!(own_rules::water_depth(&w, f), 0.0, "dry in the slab");
    assert_eq!(own_rules::immersed(&w, f, &wa), 0.0);
    let i = w.data.stage.solids.iter().flatten().position(|s| s.name == "PondIce").expect("the ice");
    mvs_sim::world::stage::stage_solid_enable(&mut w, u32::try_from(i).unwrap(), false);
    assert!(own_rules::water_depth(&w, f) > 0.0, "wet with the ice gone");
}

/// The icicles: each shakes first at its own tick (no two together); one that falls on a fighter standing under it
/// hits it once (`ICICLE_HIT`'s damage), shatters, and grows back over `ICICLE_REGROW`.
#[test]
fn an_icicle_hits_once_and_grows_back() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let sq = square(&w);
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let n = winter::icicles_at(&w, 0.0).len();
    assert!((6..=9).contains(&n), "{n} icicles");
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    put(&mut w, g, -1000.0, sq.3 + half + 2.0);
    let mut first = vec![None; n];
    let note = |w: &World, first: &mut Vec<Option<i32>>| {
        for (k, i) in winter::icicles_at(w, 0.0).iter().enumerate() {
            if matches!(i.state, IcicleState::Shaking { age } if age == 0.0) && first[k].is_none() {
                first[k] = Some(w.flow.tick);
            }
        }
    };
    let k = loop {
        idle(&mut w);
        note(&w, &mut first);
        if let Some(k) = first.iter().position(Option::is_some) {
            break k;
        }
        assert!(w.flow.tick < 3000, "no icicle shook");
    };
    let x = winter::icicles_at(&w, 0.0)[k].x;
    let half_f = mvs_sim::fighter::body::cap_half(&w, f);
    put(&mut w, f, x + 10.0, sq.3 + half_f + 2.0);
    let d0 = w.fighter(f).stats.damage;
    let shattered = loop {
        idle(&mut w);
        note(&w, &mut first);
        let i = winter::icicles_at(&w, 0.0)[k];
        if let IcicleState::Shattered { .. } = i.state {
            break w.flow.tick;
        }
        assert!(w.flow.tick < first[k].unwrap() + 200, "the icicle never landed");
    };
    let d1 = w.fighter(f).stats.damage;
    assert!((d1 - d0 - winter::ICICLE_HIT[0]).abs() < 0.01, "hit for {}", d1 - d0);
    let mut grown = 0.0;
    loop {
        idle(&mut w);
        note(&w, &mut first);
        let i = winter::icicles_at(&w, 0.0)[k];
        match i.state {
            IcicleState::Hanging { grown: gr } => {
                assert!(gr >= grown, "it grows");
                grown = gr;
                if gr >= 1.0 {
                    break;
                }
            }
            IcicleState::Shattered { .. } => {}
            other => panic!("tick {}: {other:?} before it grew back", w.flow.tick),
        }
        assert!(w.fighter(f).stats.damage - d1 < 3.0, "hit again");
        put(&mut w, f, -1200.0, sq.3 + half_f + 2.0);
    }
    let took = w.flow.tick - shattered;
    let (lo, hi) = winter::ICICLE_REGROW;
    assert!(took >= lo + winter::ICICLE_SHATTER - 1 && took <= hi + winter::ICICLE_SHATTER + 1, "grew back in {took}");
    // (the others' first tells, each its own tick)
    put(&mut w, f, -1000.0, sq.3 + half_f + 2.0);
    while first.iter().any(Option::is_none) && w.flow.tick < 3000 {
        idle(&mut w);
        note(&w, &mut first);
    }
    let mut ticks: Vec<i32> = first.iter().map(|t| t.expect("every icicle shook")).collect();
    ticks.sort_unstable();
    ticks.dedup();
    assert_eq!(ticks.len(), n, "two icicles shook together: {first:?}");
}

/// The blizzard: its tell pushes nothing; its gust pushes a fighter standing on the square its way.
#[test]
fn the_blizzard_pushes_and_its_tell_does_not() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let sq = square(&w);
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let stand = |w: &mut World| {
        put(w, f, -1000.0, sq.3 + half + 2.0);
        put(w, g, -2100.0, sq.3 + half + 2.0);
    };
    stand(&mut w);
    while winter::blizzard_at(&w, 0.0).is_none() {
        idle(&mut w);
        if w.flow.tick % 300 == 0 {
            stand(&mut w);
        }
        assert!(w.flow.tick < 2400, "no blizzard");
    }
    let start = w.flow.tick;
    assert!((1190..=2110).contains(&start), "the first at {start}");
    stand(&mut w);
    for _ in 0..10 {
        idle(&mut w);
    }
    let x0 = w.fighter(f).body.x;
    while winter::blizzard_at(&w, 0.0).expect("blowing").tell {
        idle(&mut w);
        assert!((w.fighter(f).body.x - x0).abs() < 0.5, "tick {}: the tell pushed", w.flow.tick);
    }
    let b = winter::blizzard_at(&w, 0.0).expect("blowing");
    for _ in 0..20 {
        idle(&mut w);
    }
    let moved = (w.fighter(f).body.x - x0) * b.dir;
    assert!(moved > 100.0, "pushed {moved} its way");
}

/// Plays `w` idle until its present opens (or `limit` ticks); the present's place and the item it opened into.
fn until_present_opens(w: &mut World, limit: i32) -> Option<((Real, Real), mvs_sim::actors::ItemId)> {
    let mut seen = None;
    while w.flow.tick < limit {
        idle(w);
        match winter::present_at(w, 0.0) {
            Some((x, y, _)) => seen = Some((x, y)),
            None if seen.is_some() => {
                let (x, y) = seen.expect("seen");
                let it = w.actors.items.iter().find(|(_, i)| !i.dead && i.age <= 1 && (i.x - x).abs() < 1.0);
                return Some(((x, y), it.expect("an item where the present opened").0));
            }
            None => {}
        }
    }
    None
}

/// With items on (a Free For All), the sleigh's present drops half-way, falls onto the first top under it, lies,
/// and opens into an item there; the sleigh's next crossing waits on nothing unopened.
#[test]
fn a_present_drops_lands_and_opens_into_an_item() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::FreeForAll, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let (f, g): (FighterId, FighterId) = (w.players[0], w.players[1]);
    let sq = square(&w);
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    put(&mut w, f, -1000.0, sq.3 + half + 2.0);
    put(&mut w, g, -1100.0, sq.3 + half + 2.0);
    while winter::present_at(&w, 0.0).is_none() {
        idle(&mut w);
        assert!(w.flow.tick < 3000, "no present");
    }
    let sl = winter::sleigh_at(&w, 0.0).expect("the sleigh in sight");
    assert!(sl.dropped && sl.age > 0.0, "dropped as it crossed");
    let (x, y0, _) = winter::present_at(&w, 0.0).expect("the present");
    assert!((x - sl.x).abs() < 40.0 && y0 > sq.3 + 500.0, "from the sleigh");
    let ((px, py), it) = until_present_opens(&mut w, 3600).expect("it opened");
    assert!(py < y0 - 500.0, "it fell to {py}");
    let item = w.actors.items.get(it).expect("the item");
    let cls = w.names.str(item.cls).to_owned();
    eprintln!("the present at ({px}, {py}) opened into {cls}");
}

/// With items off (a 1v1 with no item mutator), the sleigh flies by and drops nothing.
#[test]
fn with_items_off_the_sleigh_drops_nothing() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let mut crossed = false;
    while w.flow.tick < 3000 {
        idle(&mut w);
        assert!(winter::present_at(&w, 0.0).is_none(), "a present with items off");
        crossed |= winter::sleigh_at(&w, 0.0).is_some_and(|s| s.dropped);
    }
    assert!(crossed, "the sleigh crossed");
}

/// The Hazards switch off: the ice never cracks, no icicle falls (they all hang full grown), no blizzard, no sleigh;
/// with it on, nothing comes before GO.
#[test]
fn hazards_off_and_before_go_none_of_them() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::FreeForAll, false, false);
    let Some(mut w) = world(&cast, &s) else { return };
    let ice = sim_box(solid(&w, "PondIce"));
    let f: FighterId = w.players[0];
    drop_on_ice(&mut w, f, (ice.0 + ice.1) / 2.0 - 200.0, 900.0, true);
    drop_on_ice(&mut w, f, (ice.0 + ice.1) / 2.0 + 200.0, 900.0, true);
    let still = |w: &World| {
        assert!(winter::blizzard_at(w, 0.0).is_none() && winter::sleigh_at(w, 0.0).is_none());
        assert!(winter::present_at(w, 0.0).is_none());
        let hanging = winter::icicles_at(w, 0.0).iter().all(|i| i.state == IcicleState::Hanging { grown: 1.0 });
        assert!(hanging && !winter::icicles_at(w, 0.0).is_empty(), "tick {}: an icicle moved", w.flow.tick);
    };
    while w.flow.tick < 3000 {
        idle(&mut w);
        still(&w);
        assert!(ice_on(&w) && winter::pond_ice_at(&w, 0.0).is_none(), "the ice");
    }
    let s = setup_h(&cast, TeamStyle::FreeForAll, true, true);
    let Some(mut w) = world(&cast, &s) else { return };
    while !w.flow.match_started {
        idle(&mut w);
        still(&w);
        assert!(winter::pond_ice_at(&w, 0.0).is_some_and(|p| p.cracks == 0), "whole before GO");
        assert!(w.flow.tick < 1200, "no GO");
    }
}

// ---- the bots on the winter hazards (`mvs_sim::ai::winter`, `ai::sea`)

/// What a sweep's bot did over its match: live ticks standing on the cracked ice, swimming, and standing under an
/// icicle's tell or fall.
#[derive(Clone, Copy, Debug, Default)]
struct Shun {
    cracked: u32,
    wet: u32,
    under: u32,
}

/// `f` stands under an icicle shaking or falling over its feet (within the icicle's half width and its radius).
fn under_an_icicle(w: &World, f: FighterId) -> bool {
    let b = &w.fighter(f).body;
    let feet = b.y - mvs_sim::fighter::body::cap_half(w, f);
    let reach = winter::ICICLE_HALF + mvs_sim::fighter::body::cap_radius(w, f);
    mvs_sim::fighter::grounded(w, f)
        && winter::icicles_at(w, 0.0).iter().any(|c| {
            let over = match c.state {
                IcicleState::Shaking { .. } => c.root > feet,
                IcicleState::Falling { tip } => tip > feet,
                _ => false,
            };
            over && (b.x - c.x).abs() < reach
        })
}

/// The sweep's rules: a custom game's own (three knockouts to win in seven minutes, as Arcade's).
const SWEEP_RULES: Rules = Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false };

/// The most ticks a sweep's bot may swim over its match.
const MOST_WET: u32 = 1200;

/// A sweep's match at its end: whether a side reached its knockouts (not the clock), the tick, each bot's knockouts
/// and its `Shun`, and the live ticks the ice lay cracked.
struct Swept {
    by_kos: bool,
    tick: i32,
    kos: Vec<i32>,
    shun: Vec<Shun>,
    cracked_ticks: u32,
}

/// Plays a bot match of `seed` (the World's; the bots' seeds are made from it) to its end.
fn sweep_match(cast: &[&str], style: TeamStyle, seed: i32) -> Option<Swept> {
    let s = MatchSetup { rules: Some(SWEEP_RULES), ..setup(cast, style, true, true) };
    let data = data(cast)?;
    let mut w = World::new(data.clone(), seed, &s).expect("binds");
    w.bot_trees = Some(Arc::new(data.bot_trees.clone()));
    let trees = w.bot_trees.clone().expect("the bots' trees");
    let base = seed * 10;
    let mut bots: Vec<BtBot> =
        (0..cast.len()).map(|i| BtBot::match_bot(base + i32::try_from(i).unwrap(), &trees, 3)).collect();
    let mut shun = vec![Shun::default(); cast.len()];
    let mut cracked_ticks = 0;
    #[allow(clippy::cast_possible_truncation, reason = "a whole number of seconds")]
    let clock = SWEEP_RULES.duration as i32 * 60;
    for _ in 0..clock + 3000 {
        let players = w.players.clone();
        let ins: Vec<_> = bots.iter_mut().zip(&players).map(|(b, &f)| b.think(&mut w, f)).collect();
        w.step(&ins);
        w.events.clear();
        let cracked = winter::pond_ice_at(&w, 0.0).filter(|p| p.cracks >= 1 && p.refreeze.is_none());
        cracked_ticks += u32::from(cracked.is_some() && w.flow.match_started);
        for (k, &f) in players.iter().enumerate() {
            if w.fighter(f).life.dead > 0.0 || !w.flow.match_started {
                continue;
            }
            let b = &w.fighter(f).body;
            let feet = b.y - mvs_sim::fighter::body::cap_half(&w, f);
            if let Some(p) = cracked
                && mvs_sim::fighter::grounded(&w, f)
                && b.x >= p.left
                && b.x <= p.right
                && (feet - p.top).abs() < 8.0
            {
                shun[k].cracked += 1;
            }
            shun[k].wet += u32::from(own_rules::swimming(&w, f));
            shun[k].under += u32::from(under_an_icicle(&w, f));
        }
        if w.flow.match_over {
            let by_kos = w.flow.tick < w.flow.match_start_tick + clock;
            let kos = w.players.iter().map(|&f| w.fighter(f).stats.kos).collect();
            return Some(Swept { by_kos, tick: w.flow.tick, kos, shun, cracked_ticks });
        }
    }
    panic!("{style:?} seed {seed}: the match did not end");
}

/// A sweep of Hard bot matches with hazards on at a custom game's rules (two 1v1s, a 2v2 and a Free For All of four,
/// three seeds each): at least half of the 1v1s and 2v2s end by knockouts, not by the clock, and every Free For All
/// (which plays to its clock) has its knockouts: the bots still fight with the steering on. No bot swims for long.
/// Each match prints its end and its bots' ticks; the sweep its sums and the share of the ticks the ice lay cracked
/// that the bots stood on it.
#[test]
fn a_sweep_of_bot_matches_ends_by_knockouts() {
    let (mut by_kos, mut n, mut all_kos) = (0, 0, 0);
    let mut sum = Shun::default();
    let mut cracked_ticks = 0;
    for (cast, style) in [
        (&["shaggy", "superman"][..], TeamStyle::OneVsOne),
        (&["bugs", "taz"][..], TeamStyle::OneVsOne),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::TwoVsTwo),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::FreeForAll),
    ] {
        for seed in [57, 58, 59] {
            let Some(m) = sweep_match(cast, style, seed) else { return };
            eprintln!(
                "{style:?} {cast:?} seed {seed}: by kos {} at tick {}, kos {:?}, {:?}",
                m.by_kos, m.tick, m.kos, m.shun
            );
            let kos = m.kos.iter().sum::<i32>();
            if style == TeamStyle::FreeForAll {
                assert!(kos >= 6, "{style:?} seed {seed}: {kos} knockouts");
            } else {
                by_kos += u32::from(m.by_kos);
                n += 1;
            }
            all_kos += kos;
            cracked_ticks += m.cracked_ticks * u32::try_from(cast.len()).unwrap();
            for b in &m.shun {
                assert!(b.wet <= MOST_WET, "{style:?} seed {seed}: swam {} ticks", b.wet);
                (sum.cracked, sum.wet, sum.under) = (sum.cracked + b.cracked, sum.wet + b.wet, sum.under + b.under);
            }
        }
    }
    eprintln!(
        "{by_kos} of {n} 1v1s and 2v2s by knockouts, {all_kos} knockouts; ticks under an icicle {}, swimming {}, on \
         the cracked ice {} ({:.3} of the bots' ticks while it lay cracked)",
        sum.under,
        sum.wet,
        sum.cracked,
        f64::from(sum.cracked) / f64::from(cracked_ticks.max(1)),
    );
    assert!(by_kos * 2 >= n, "only {by_kos} of {n} 1v1s and 2v2s ended by knockouts");
}

/// A bot standing idle on the cracked ice walks off it the nearer way, one chasing over it is let be, and none fast
/// falls onto it; the square's far edge (no water past it) stops nobody; one under a shaking icicle steps out from under
/// it to the side with ground and one walking toward it stops short; with the ice whole the input is left alone.
#[test]
fn a_bot_keeps_off_the_cracked_ice_and_from_under_an_icicle() {
    let cast = ["shaggy", "superman"];
    let s = setup_h(&cast, TeamStyle::OneVsOne, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let f: FighterId = w.players[0];
    let g: FighterId = w.players[1];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let sq = square(&w);
    let ice = sim_box(solid(&w, "PondIce"));
    let steer = |w: &World, i: &mut InputState| {
        mvs_sim::ai::sea::steer(w, f, i);
        mvs_sim::ai::winter::steer(w, f, i);
    };
    put(&mut w, g, -1000.0, sq.3 + half + 2.0);
    // (whole: left alone; then one fast fall cracks it)
    let near_right = ice.1 - 300.0;
    drop_on_ice(&mut w, f, near_right, 20.0, false);
    for _ in 0..10 {
        idle(&mut w);
    }
    assert!(mvs_sim::fighter::grounded(&w, f), "stands on the ice");
    let mut i = InputState { x: -1.0, ..InputState::default() };
    steer(&w, &mut i);
    assert_eq!(i.x, -1.0, "the whole ice: left alone");
    drop_on_ice(&mut w, f, near_right, 900.0, true);
    assert!(winter::pond_ice_at(&w, 0.0).is_some_and(|p| p.cracks == 1), "cracked");
    for _ in 0..10 {
        idle(&mut w);
    }
    let mut i = InputState::default();
    steer(&w, &mut i);
    assert_eq!(i.x, 1.0, "walks off to the bank, the nearer end");
    let mut chase = InputState { x: -1.0, ..InputState::default() };
    steer(&w, &mut chase);
    assert_eq!(chase.x, -1.0, "a chase over it is left alone");
    let mut atk = InputState { attack: true, ..InputState::default() };
    steer(&w, &mut atk);
    assert_eq!(atk.x, 0.0, "an attack's tick is left alone");
    // (over it in the air: no fast fall)
    put(&mut w, f, near_right, ice.3 + half + 300.0);
    mvs_sim::fighter::set_grounded(&mut w, f, false);
    let mut down = InputState { y: -1.0, ..InputState::default() };
    steer(&w, &mut down);
    assert_eq!(down.y, 0.0, "fast falls onto the cracked ice");
    // (the square's far left edge has no water past it: walking off it is left alone)
    put(&mut w, f, sq.0 + 60.0, sq.3 + half + 2.0);
    for _ in 0..10 {
        idle(&mut w);
    }
    let mut i = InputState { x: -1.0, ..InputState::default() };
    steer(&w, &mut i);
    assert_eq!(i.x, -1.0, "no water past the square's left edge");

    // (an icicle's tell: the bot under it steps out, one walking toward it stops)
    let k = loop {
        put(&mut w, f, -1000.0, sq.3 + half + 2.0);
        idle(&mut w);
        let shaking = winter::icicles_at(&w, 0.0).iter().position(|c| matches!(c.state, IcicleState::Shaking { .. }));
        if let Some(k) = shaking {
            break k;
        }
        assert!(w.flow.tick < 4000, "no icicle shook");
    };
    let c = winter::icicles_at(&w, 0.0)[k];
    put(&mut w, f, c.x + 5.0, sq.3 + half + 2.0);
    idle(&mut w);
    let mut i = InputState::default();
    steer(&w, &mut i);
    assert_eq!(i.x, 1.0, "steps out to the nearer side");
    put(&mut w, f, c.x - 120.0, sq.3 + half + 2.0);
    idle(&mut w);
    let mut i = InputState { x: 1.0, ..InputState::default() };
    steer(&w, &mut i);
    assert_eq!(i.x, 0.0, "walks in under it");
    let mut away = InputState { x: -1.0, ..InputState::default() };
    steer(&w, &mut away);
    assert_eq!(away.x, -1.0, "walking away is left alone");
}
