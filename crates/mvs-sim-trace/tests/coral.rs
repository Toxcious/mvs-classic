//! Coral Cove (`crates/mvs-stage/fixtures/coral.json`, the port's own map): its sea's tide by the tick and with hazards
//! off, a fighter over the sandbar at high tide swims, bot matches play to their end with nobody inside an island, and
//! a bot match gives the same hashes run twice and with rollbacks; its hazards: a geyser launches a fighter over its
//! vent once in its burst, the raft floats, drifts and carries a fighter, the rip current pulls only outside on a
//! falling tide, and hazards off turns them all off. The layout's boxes are all given by hand, so the
//! match composes here as the game composes it. On the dev store; a tree without one says so and passes.

use std::sync::Arc;

use mvs_data::stage::StageSolidData;
use mvs_sim::ai::bt::BtBot;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::body::PlatformRef;
use mvs_sim::math::narrow;
use mvs_sim::rng::Rng;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::own_rules::{self, WaterStyle};
use mvs_sim::world::starts::big_match_starts_ok;
use mvs_sim::{InputState, Real, World};

fn layout() -> mvs_stage::Layout {
    mvs_stage::Layout::read(include_str!("../../mvs-stage/fixtures/coral.json")).expect("coral reads")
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

/// A bot's time in the sea over a match: the live ticks it swam and the most in a row; and the most live ticks in a
/// row it stayed within `STILL` of one place.
#[derive(Clone, Copy, Debug, Default)]
struct Swim {
    ticks: u32,
    longest: u32,
    run: u32,
    still: u32,
    still_run: u32,
    at: (Real, Real),
}

/// How near one place (cm, each way) a bot counts as standing still.
const STILL: Real = 60.0;

/// Plays the bot match to its end (panics past `limit` ticks), checking every tick that no live fighter stays
/// inside an island; the World at its end and each bot's time in the sea.
fn play(mut w: World, limit: u32) -> (World, Vec<Swim>) {
    let trees = w.bot_trees.clone().expect("the bots' trees");
    let n = w.players.len();
    let mut bots: Vec<BtBot> = (0..n).map(|i| BtBot::match_bot(70 + i32::try_from(i).unwrap(), &trees, 3)).collect();
    let mut inside = vec![0u32; n];
    let mut swim = vec![Swim::default(); n];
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
            let s = &mut swim[k];
            if own_rules::swimming(&w, f) {
                s.ticks += 1;
                s.run += 1;
                s.longest = s.longest.max(s.run);
            } else {
                s.run = 0;
            }
            let (x, y) = (b.x, b.y);
            if w.flow.match_started
                && w.fighter(f).life.dead <= 0.0
                && (x - s.at.0).abs() < STILL
                && (y - s.at.1).abs() < STILL
            {
                s.still_run += 1;
                s.still = s.still.max(s.still_run);
            } else {
                (s.still_run, s.at) = (0, (x, y));
            }
        }
        if w.flow.match_over {
            return (w, swim);
        }
    }
    panic!("the match did not end in {limit} ticks");
}

/// A 1v1, a 2v2 and a Free For All of four, Hard bots with hazards on, play to their end; somebody was hit or
/// knocked out. Each prints its ring-outs and its bots' time in the sea.
#[test]
fn bot_matches_play_to_their_end() {
    for (cast, style) in [
        (&["shaggy", "superman"][..], TeamStyle::OneVsOne),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::TwoVsTwo),
        (&["bugs", "shaggy", "superman", "taz"][..], TeamStyle::FreeForAll),
    ] {
        let mut s = setup(cast, style, true, true, true);
        if style == TeamStyle::TwoVsTwo {
            for (i, p) in s.players.iter_mut().enumerate() {
                p.team = Some(u8::try_from(i / 2).unwrap());
            }
        }
        let Some(w) = world(cast, &s) else { return };
        let (w, swim) = play(w, 90 * 60 + 3000);
        let hurt = w.players.iter().filter(|&&f| w.fighter(f).stats.damage > 0.0).count();
        let ring_outs: Vec<_> = w.players.iter().map(|&f| w.fighter(f).stats.ring_outs).collect();
        let kos: Vec<_> = w.players.iter().map(|&f| w.fighter(f).stats.kos).collect();
        let sea: Vec<_> = swim.iter().map(|s| format!("{}s (longest {}s)", s.ticks / 60, s.longest / 60)).collect();
        let still: Vec<_> = swim.iter().map(|s| s.still / 60).collect();
        eprintln!(
            "{style:?}: over at tick {}, ring-outs {ring_outs:?}, kos {kos:?}, in the sea {sea:?}, \
             most still {still:?} s",
            w.flow.tick
        );
        assert!(hurt > 0 || ring_outs.iter().any(|&k| k > 0), "{style:?}: nobody was hit");
    }
}

/// A bot in the sea between the main island and the sandbar swims out onto an island; a bot pushed toward
/// deep water off the sandbar's edge stops short of it (`ai::sea`).
#[test]
fn a_bot_in_the_sea_swims_to_an_island_and_keeps_off_deep_water() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, true, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let trees = w.bot_trees.clone().expect("the bots' trees");
    let mut bot = BtBot::match_bot(70, &trees, 3);
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let sand = sim_box(solid(&w, "Sandbar"));
    let shoulder = sim_box(solid(&w, "MainShoulderRight"));
    // (at low tide: the gap between the main island's right shoulder and the sandbar is open sea)
    float(&mut w, f, (shoulder.1 + sand.0) / 2.0, 0.0);
    let mut landed = None;
    for t in 0..600 {
        let i = bot.think(&mut w, f);
        w.step(&[i, InputState::default()]);
        w.events.clear();
        if mvs_sim::fighter::grounded(&w, f) && !own_rules::swimming(&w, f) {
            landed = Some(t);
            break;
        }
    }
    let b = &w.fighter(f).body;
    assert!(landed.is_some(), "still in the sea after 600 ticks at ({}, {})", b.x, b.y);
    let fl = &w.data.stage.floor;
    let main = box_of(&fl.center, &fl.half_extent);
    let on = [main, shoulder, sand].iter().any(|&(l, r, _, top)| b.x >= l && b.x <= r && b.y - half >= top - 1.0);
    assert!(on, "landed at ({}, {}) on no island", b.x, b.y);

    // (the steering alone: on the sandbar's far edge, pushed outward, the stick is let go)
    put(&mut w, f, sand.1 - 50.0, sand.3 + half + 5.0);
    for _ in 0..20 {
        idle(&mut w);
    }
    let mut i = InputState { x: 1.0, ..InputState::default() };
    if mvs_sim::fighter::grounded(&w, f) {
        mvs_sim::ai::sea::steer(&w, f, &mut i);
        assert_eq!(i.x, 0.0, "walks off into deep water");
        let mut back = InputState { x: -1.0, ..InputState::default() };
        mvs_sim::ai::sea::steer(&w, f, &mut back);
        assert_eq!(back.x, -1.0, "walking inland is left alone");
    } else {
        panic!("not standing on the sandbar at ({}, {})", w.fighter(f).body.x, w.fighter(f).body.y);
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
    const TICKS: u32 = 2400;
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
    // Loading an earlier snapshot leaves no field from the later sea or weather state behind.
    let book = mvs_sim_trace::Book::new(&w.data);
    let record = mvs_sim_trace::frame_of(&w, &book, &[], &[]);
    let mut restored = World::new(w.data.clone(), 57, &w.setup).unwrap();
    let loaded = mvs_sim_trace::load_frame(&mut restored, &book, &record.frame);
    assert!(!loaded.misses.iter().any(|k| k.contains("stageRun")), "{:?}", loaded.misses);
    assert_eq!(hash_of(&restored.stage_run), hash_of(&w.stage_run));
}

/// Steps a copy of `w` (no flow) to the next geyser's tell: its tick and its vent (sim x).
fn next_eruption(w: &World) -> (i32, Real) {
    let mut c = w.clone();
    for _ in 0..2000 {
        if let Some(g) = own_rules::geyser_at(&c, 0.0) {
            return (c.flow.tick - g.age as i32, g.x);
        }
        idle(&mut c);
    }
    panic!("no eruption in 2000 ticks");
}

/// Puts `f` at rest at (`x`, its middle at `y`).
fn put(w: &mut World, f: FighterId, x: Real, y: Real) {
    let b = &mut w.fighter_mut(f).body;
    (b.x, b.y) = (x, y);
    (b.prev_x, b.prev_y, b.vx, b.vy) = (x, y, 0.0, 0.0);
}

/// Puts `f` at rest at `x`, its middle `dy` over the sea's surface.
fn float(w: &mut World, f: FighterId, x: Real, dy: Real) {
    let y = level(w) + dy;
    put(w, f, x, y);
}

/// The fastest a fighter swimming idle rises on its own (the water's lift), with room.
const SWIM_RISE: Real = own_rules::WATER_RISE + 50.0;

/// A fighter floating over a vent: through the geyser's tell and before it nothing lifts him past the water's own
/// lift; in its burst he is launched, his feet over the main island's top at the peak; held back in the column, he is
/// not launched again by the same eruption, and the next eruption of the same vent launches him again.
#[test]
fn a_geyser_launches_a_fighter_over_it_once_in_its_burst() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let (t0, vx) = next_eruption(&w);
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    while w.flow.tick < t0 - 120 {
        idle(&mut w);
    }
    let surface = level(&w);
    put(&mut w, f, vx, surface);
    let burst = t0 + own_rules::GEYSER_TELL;
    while w.flow.tick < burst {
        idle(&mut w);
        let vy = w.fighter(f).body.vy;
        assert!(vy < SWIM_RISE, "tick {}: rises at {vy} before the burst", w.flow.tick);
    }
    let mut launched = None;
    while w.flow.tick < burst + own_rules::GEYSER_BURST {
        idle(&mut w);
        if w.fighter(f).body.vy > 2000.0 {
            launched = Some(w.flow.tick);
            break;
        }
    }
    let at = launched.expect("launched in the burst");
    let mut peak = Real::MIN;
    let probe = {
        let mut c = w.clone();
        for _ in 0..90 {
            idle(&mut c);
            peak = peak.max(c.fighter(f).body.y - half);
        }
        c
    };
    drop(probe);
    let top = narrow(w.data.stage.floor.top);
    assert!(peak > top, "the launch's peak {peak} is over the main island's top {top}");
    assert_eq!(w.fighter(f).stats.damage, 0.0, "no damage");
    assert!(!mvs_sim::fighter::in_hitstun(&w, f), "no hitstun");
    // held back in the column for the rest of the burst: no second launch
    while w.flow.tick < burst + own_rules::GEYSER_BURST + 4 {
        float(&mut w, f, vx, 0.0);
        idle(&mut w);
        let vy = w.fighter(f).body.vy;
        assert!(vy < SWIM_RISE, "tick {} (launched at {at}): launched again at {vy}", w.flow.tick);
    }
    // the next eruption of that vent launches him again
    let mut again = false;
    for _ in 0..12 {
        let (t1, x1) = next_eruption(&w);
        if x1 != vx {
            while w.flow.tick < t1 + own_rules::GEYSER_TELL + own_rules::GEYSER_BURST {
                idle(&mut w);
            }
            continue;
        }
        while w.flow.tick < t1 {
            idle(&mut w);
        }
        while w.flow.tick < t1 + own_rules::GEYSER_TELL + own_rules::GEYSER_BURST {
            if w.fighter(f).body.vy < 2000.0 {
                float(&mut w, f, vx, 0.0);
            }
            idle(&mut w);
            again |= w.fighter(f).body.vy > 2000.0;
        }
        break;
    }
    assert!(again, "the vent's next eruption launches him");
}

/// The raft's platform: its index in the stage's list.
fn raft(w: &World) -> usize {
    w.data.stage.platforms.iter().flatten().position(|p| p.name == "Raft").expect("the raft")
}

/// The raft rides the sea `freeboard` over its surface and drifts between the main island's right shoulder and the
/// sandbar, clear of both; a fighter let down on it stands on it and is carried across.
#[test]
fn the_raft_floats_drifts_and_carries_a_fighter() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let i = raft(&w);
    let d = w.data.stage.platforms.as_ref().unwrap()[i].drift.clone().expect("it drifts");
    let shoulder = sim_box(solid(&w, "MainShoulderRight"));
    let sand = sim_box(solid(&w, "Sandbar"));
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let p = w.stage.stage_platforms[i].clone();
    near(p.top, level(&w) + narrow(d.freeboard), "afloat at the start");
    put(&mut w, f, (p.left + p.right) / 2.0, p.top + half + 20.0);
    for _ in 0..40 {
        idle(&mut w);
    }
    let on = |w: &World| w.fighter(f).platforms.base == Some(PlatformRef::Stage(u32::try_from(i).unwrap()));
    assert!(on(&w), "stands on the raft");
    let x0 = w.fighter(f).body.x;
    #[allow(clippy::cast_possible_truncation, reason = "a whole number of ticks")]
    let period = (d.period * 60.0 + 0.5) as i32;
    let (mut lo, mut hi) = (Real::MAX, Real::MIN);
    while w.flow.tick < period / 2 {
        idle(&mut w);
        let p = &w.stage.stage_platforms[i];
        near(p.top, level(&w) + narrow(d.freeboard), &format!("afloat at tick {}", w.flow.tick));
        assert!(p.left > shoulder.1 && p.right < sand.0, "tick {}: clear of the islands", w.flow.tick);
        (lo, hi) = (lo.min(p.left), hi.max(p.right));
        assert!(on(&w), "tick {}: still on the raft", w.flow.tick);
    }
    let b = &w.fighter(f).body;
    let p = &w.stage.stage_platforms[i];
    assert!(b.x - x0 > 300.0, "carried from {x0} to {}", b.x);
    let over = b.y - half - p.top;
    assert!((0.0..3.0).contains(&over), "standing on its top (the movement's floor gap): {over}");
    assert!(hi - lo > 600.0, "it drifts across the channel: {lo} to {hi}");
}

/// The rip current: a swimmer past the islands' outer edges is pulled outward while the tide falls, not while it
/// rises; one between the islands is not pulled; and it is weaker than a swimmer's own top speed.
#[test]
fn the_rip_current_pulls_outside_on_a_falling_tide_only() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let Some(mut w) = world(&cast, &s) else { return };
    let (_, _, period) = tide(&w);
    let high = sim_box(solid(&w, "HighIsland"));
    let sand = sim_box(solid(&w, "Sandbar"));
    let f: FighterId = w.players[0];
    let half = mvs_sim::fighter::body::cap_half(&w, f);
    let run = |w: &mut World, at: i32, x: Real| -> Real {
        let mut c = w.clone();
        while c.flow.tick < at {
            idle(&mut c);
        }
        float(&mut c, f, x, -half * 0.5);
        for _ in 0..60 {
            idle(&mut c);
        }
        assert!(own_rules::swimming(&c, f), "swims");
        c.fighter(f).body.x - x
    };
    let rising = period / 4;
    let falling = 3 * period / 4;
    let (left, right) = (high.0 - 300.0, sand.1 + 300.0);
    let middle = -1950.0;
    let out_r = run(&mut w, falling, right);
    let out_l = run(&mut w, falling, left);
    assert!(out_r > 100.0 && out_l < -100.0, "pulled outward on the falling tide: {out_r}, {out_l}");
    let top = 0.65 * mvs_sim::fighter::max_walk(&w, f);
    assert!(out_r < top && -out_l < top, "weaker than a swimmer's own speed {top}: {out_r}, {out_l}");
    for (at, x, what) in [(rising, right, "rising, right"), (rising, left, "rising, left"), (falling, middle, "inside")]
    {
        let dx = run(&mut w, at, x);
        assert!(dx.abs() < 1.0, "{what}: moved {dx}");
    }
}

/// With hazards off a fighter floating over a vent is never launched, the raft stays where it is placed on the calm
/// sea, and no current pulls past the islands.
#[test]
fn hazards_off_turns_the_sea_hazards_off() {
    let cast = ["shaggy", "superman"];
    let s = setup(&cast, TeamStyle::OneVsOne, false, false, false);
    let Some(mut w) = world(&cast, &s) else { return };
    let on = setup(&cast, TeamStyle::OneVsOne, false, false, true);
    let (_, vx) = next_eruption(&world(&cast, &on).expect("the same store"));
    let (_, _, period) = tide(&w);
    let i = raft(&w);
    let p0 = w.stage.stage_platforms[i].clone();
    let f: FighterId = w.players[0];
    let g: FighterId = w.players[1];
    let half = mvs_sim::fighter::body::cap_half(&w, g);
    let far = sim_box(solid(&w, "Sandbar")).1 + 300.0;
    float(&mut w, f, vx, 0.0);
    float(&mut w, g, far, -half * 0.5);
    for _ in 0..period {
        idle(&mut w);
        assert!(own_rules::geyser_at(&w, 0.0).is_none(), "no geyser");
        assert!(w.fighter(f).body.vy < SWIM_RISE, "tick {}: launched", w.flow.tick);
        let p = &w.stage.stage_platforms[i];
        assert_eq!((p.left, p.top), (p0.left, p0.top), "tick {}: the raft moved", w.flow.tick);
        float(&mut w, f, vx, 0.0);
    }
    assert!((w.fighter(g).body.x - far).abs() < 1.0, "pulled to {}", w.fighter(g).body.x);
}
