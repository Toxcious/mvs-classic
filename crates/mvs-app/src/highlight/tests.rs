//! The highlights' keep, pick and dry runs on headless bot matches run as the match loop runs them.

use std::sync::Arc;

use mvs_data::GameData;
use mvs_protocol::weather::Weather;
use mvs_sim::World;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::world::custom_rules::ActiveRules;

use super::keep::{EVERY, Keep};
use super::pick::Pick;
use super::show::{LEAD, PLAY_LEAD, PLAY_SLOW, PLAY_TAIL, Rerun, SLOW, SLOW_AFTER, SLOW_BEFORE, play_speed, prepare};
use super::show::{prepare_play, speed};
use crate::replay::file::{ReplayFile, ReplayKind};
use crate::replay::play::{Played, think};
use crate::replay::record::{Begin, Recorder};

/// The store's data for `setup` on the trace stage; None (said) with no store.
fn data_for(setup: &MatchSetup) -> Option<Arc<GameData>> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store; nothing checked");
        return None;
    };
    let keys = mvs_sim_trace::keys_of(setup);
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    Some(Arc::new(GameData::load(&store, &refs, mvs_sim_trace::TRACE_STAGE).expect("the gamedata kind")))
}

/// A match as the match loop runs it with the KO cam on: the recorder's file to Travel's tick, the keep, the live
/// World's hash at the winning tick and its match_over_tick; each tick's events and the live World's hash after it
/// (index: the ticks stepped), up to the win.
struct Ran {
    file: ReplayFile,
    keep: Keep,
    hash: u64,
    over_tick: i32,
    events: Vec<Vec<mvs_sim::Event>>,
    hashes: Vec<u64>,
}

/// `players` bots of `level` (Shaggy each) under `rules`.
fn bots(players: usize, level: f64, rules: Rules) -> MatchSetup {
    let p = || MatchPlayer {
        character: Some("shaggy".to_owned()),
        bot: true,
        difficulty: Some(mvs_sim::math::real(level)),
        ..MatchPlayer::default()
    };
    MatchSetup {
        team_style: if players == 2 { TeamStyle::OneVsOne } else { TeamStyle::FreeForAll },
        players: (0..players).map(|_| p()).collect(),
        rules: Some(rules),
        flow: true,
        ..MatchSetup::default()
    }
}

fn run(data: &Arc<GameData>, setup: &MatchSetup, seed: i32) -> Ran {
    run_with(data, setup, seed, Keep::default(), ActiveRules::default())
}

/// `run` with this keep.
fn run_with(data: &Arc<GameData>, setup: &MatchSetup, seed: i32, keep: Keep, active: ActiveRules) -> Ran {
    let mut world = World::new(data.clone(), seed, setup).expect("binds");
    world.activate_rules(active).unwrap();
    let mut bots = crate::run::match_bots(&mut world);
    let begin = Begin {
        kind: ReplayKind::Custom,
        setup: setup.clone(),
        seed,
        stage: mvs_sim_trace::TRACE_STAGE.to_owned(),
        map: None,
        weather: Weather::DEFAULT,
        me: 0,
        names: Vec::new(),
        content: "test".to_owned(),
        data: std::env::temp_dir(),
    };
    let mut rec = Recorder::new(begin, &world).expect("recorded");
    // The test's rule has no approved entry in the local catalog. Keep the stream for
    // highlights without writing a file that would silently omit the rule.
    assert_eq!(rec.persists(), !world.custom_rules.is_active());
    let mut keep = keep;
    let mut inputs = vec![NO_INPUT; setup.players.len()];
    let mut hash = None;
    let (mut events, mut hashes) = (vec![Vec::new()], vec![mvs_sim::state::hash_of(&world)]);
    // (Travel is 7.2 s after the win: the file goes that far)
    loop {
        world.events.clear();
        inputs.fill(NO_INPUT);
        think(&mut world, &mut bots, &mut inputs, false);
        world.step(&inputs);
        rec.push(&inputs, &world);
        keep.after_step(rec.ticks(), &world, &bots);
        if hash.is_none() {
            events.push(world.events.clone());
            hashes.push(mvs_sim::state::hash_of(&world));
        }
        if world.flow.match_over && hash.is_none() {
            hash = Some(mvs_sim::state::hash_of(&world));
        }
        if world.flow.match_over && world.flow.tick - world.flow.match_over_tick >= 432 {
            break;
        }
        assert!(rec.ticks() < 60 * 60 * 10, "the match ends");
    }
    let over_tick = world.flow.match_over_tick;
    let file = rec.finish_for_highlights(&world, None).expect("a highlight stream");
    Ran { file, keep, hash: hash.expect("won"), over_tick, events, hashes }
}

/// A re-run shown from its start to its key step (the winning ring-out, the moment's last hit): the World it
/// reaches there.
fn shown_to_the_win(r: &mut Rerun) -> u64 {
    let mut inputs = Vec::new();
    while r.playback.ticks() < r.ko {
        assert_eq!(r.playback.tick(&mut r.world, &mut r.bots, &mut inputs), Played::Stepped);
    }
    mvs_sim::state::hash_of(&r.world)
}

/// A bot match's best combo, as the pick scores the whole match's events (the same moment the keep picked as it
/// ran), plays again from the state the keep pinned before it, after the ring has moved on: the dry run finds its
/// last hit, and the re-run shown from its start reaches the live World's hash at that hit.
#[test]
fn the_best_combo_plays_from_its_pinned_state() {
    let setup = bots(2, 3.0, Rules { knockouts_to_win: 3.0, duration: 600.0, stocks: false });
    let Some(data) = data_for(&setup) else { return };
    // (Hard bots' combos are short: 20 damage at most in this match, so the pick takes LEAST here)
    const LEAST: f64 = 12.0;
    let ran = run_with(&data, &setup, 17, Keep::with_least(LEAST), ActiveRules::default());
    let mut pick = Pick::with_least(LEAST);
    let mut changes = Vec::new();
    for (t, evs) in ran.events.iter().enumerate() {
        pick.note(u32::try_from(t).unwrap(), evs, &mut changes);
    }
    let best = pick.best().expect("a combo of the least damage");
    assert_eq!(ran.keep.pick().best(), Some(best));
    let (m, pinned) = ran.keep.play().expect("a state pinned before it");
    assert_eq!(m, best);
    assert!(pinned.kept.tick < m.first);
    let earliest = ran.keep.at_or_before(0).unwrap().tick;
    eprintln!(
        "best: fighter {} on {} ticks {}..{} ({} damage, ring-out {:?}), pinned at {}, the ring's earliest at {earliest}, \
         the win at {}; {} pins",
        m.hitter,
        m.victim,
        m.first,
        m.last,
        m.damage,
        m.ko,
        pinned.kept.tick,
        ran.keep.win().unwrap().tick,
        ran.keep.pins
    );
    assert!(earliest > pinned.kept.tick, "the ring has moved on past the moment");
    let mut r = prepare_play(&ran.file, &ran.keep, 3000.0).expect("a play of the match");
    assert_eq!((r.victim, r.hitter), (m.victim, Some(m.hitter)));
    assert_eq!(r.start, m.first.saturating_sub(PLAY_LEAD).max(pinned.kept.tick));
    assert_eq!((r.ko, r.end), (m.last, m.end() + PLAY_TAIL));
    assert_eq!(r.path.ko_tick, f64::from(m.last));
    assert_eq!(play_speed(r.start, r.ko), 1.0);
    assert_eq!(play_speed(r.ko - 1, r.ko), PLAY_SLOW);
    assert_eq!(play_speed(r.end, r.ko), 1.0);
    assert_eq!(shown_to_the_win(&mut r), ran.hashes[m.last as usize], "the re-run is the match");
    assert_eq!(r.playback.drifted, None);
    // (inputs that are not the match's: the re-run is dropped)
    let mut file = ran.file.clone();
    for run in &mut file.streams[0].runs {
        let mut v = mvs_net::codec::decode(&run.input);
        v.jump = !v.jump;
        run.input = mvs_net::codec::encode(&v);
    }
    let e = prepare_play(&file, &ran.keep, 3000.0).unwrap_err();
    assert!(e.contains("not the match") || e.contains("no hit") || e.contains("no ring-out"), "{e}");
}

/// A bot match won by a ring-out: the dry run finds the Ko at the match's match_over_tick, the shown part is the KO
/// cam's clock, and the re-run shown from its start reaches the live World's hash at the winning tick; a file
/// whose inputs are not the match's has none.
#[test]
fn a_ring_out_win_has_its_ko_cam() {
    let setup = bots(2, 3.0, Rules { knockouts_to_win: 1.0, duration: 600.0, stocks: false });
    let Some(data) = data_for(&setup) else { return };
    let mut ran = run(&data, &setup, 17);
    let win = ran.keep.win().expect("won");
    assert!(win.ko.is_some(), "won by a ring-out");
    assert_eq!(win.hash, ran.hash);
    let mut r = prepare(&ran.file, &ran.keep, 3000.0).expect("a KO cam");
    assert_eq!(r.path.ko_tick, f64::from(ran.over_tick), "the Ko at the match's match_over_tick");
    assert_eq!(r.ko, win.tick);
    assert_eq!(r.start, win.tick - SLOW_BEFORE - LEAD);
    assert_eq!(r.end, win.tick + SLOW_AFTER);
    assert_eq!(r.path.keys.len(), (r.end - r.start + 1) as usize, "a key a tick from the start");
    assert!(r.path.keys.iter().any(|k| k.hitter.is_some()), "the hitter followed");
    assert_eq!(r.path.game_dist, 3000.0);
    assert_eq!(speed(r.start, r.ko), 1.0);
    assert_eq!(speed(r.ko - SLOW_BEFORE, r.ko), SLOW);
    assert_eq!(speed(r.ko + SLOW_AFTER - 1, r.ko), SLOW);
    assert_eq!(shown_to_the_win(&mut r), ran.hash, "the re-run is the match");
    assert_eq!(r.playback.drifted, None);
    // (inputs that are not the match's: the re-run is dropped)
    for run in &mut ran.file.streams[0].runs {
        let mut v = mvs_net::codec::decode(&run.input);
        v.jump = !v.jump;
        run.input = mvs_net::codec::encode(&v);
    }
    // (the bot's recorded input is the slot's: the human-less file's stream 0 drives player 0)
    let e = prepare(&ran.file, &ran.keep, 3000.0).unwrap_err();
    assert!(e.contains("not the match") || e.contains("no ring-out"), "{e}");
}

/// A deterministic guest fault is part of the match. Both re-runs must reach
/// the same state even if the package cannot be resolved again for a saved replay.
#[test]
fn both_highlights_replay_the_live_rule_without_a_saved_copy() {
    use mvs_sim::world::custom_rules::{Definition, Effect, Kind};
    let setup = bots(2, 3.0, Rules { knockouts_to_win: 3.0, duration: 600.0, stocks: false });
    let Some(data) = data_for(&setup) else { return };
    let effect = Effect { warning: 30, fall: 12, radius: 90, damage: 8, knockback: 1600 };
    let kind = Kind::Mutator { interval: None, effects: vec![effect] };
    let bytes =
        wat::parse_str(r#"(module (memory (export "memory") 1 1) (func (export "tick") unreachable))"#).unwrap();
    let def = Definition::compile("trap", "Trap", "v1", &[], kind, Some(&bytes)).unwrap();
    let active = ActiveRules::new(vec![def]).unwrap();
    let ran = run_with(&data, &setup, 17, Keep::with_least(12.0), active);
    let mut ko = prepare(&ran.file, &ran.keep, 3000.0).expect("KO Cam");
    assert_eq!(shown_to_the_win(&mut ko), ran.hash);
    let mut play = prepare_play(&ran.file, &ran.keep, 3000.0).expect("Play of the Match");
    let last = ran.hashes[play.ko as usize];
    assert_eq!(shown_to_the_win(&mut play), last);
    for r in [ko, play] {
        assert_eq!(r.world.custom_rules.faults().count(), 1);
        assert_eq!(r.playback.drifted, None);
    }
}

/// A stock match's last ring-out has its KO cam too, in a three-player Free For All.
#[test]
fn a_stock_win_has_its_ko_cam() {
    let setup = bots(3, 3.0, Rules { knockouts_to_win: 1.0, duration: 600.0, stocks: true });
    let Some(data) = data_for(&setup) else { return };
    let ran = run(&data, &setup, 5);
    assert!(ran.keep.win().and_then(|w| w.ko).is_some(), "won by a ring-out");
    let mut r = prepare(&ran.file, &ran.keep, 3000.0).expect("a KO cam");
    assert_eq!(r.path.ko_tick, f64::from(ran.over_tick));
    assert_eq!(shown_to_the_win(&mut r), ran.hash);
}

/// A time up shows none (no match-winning ring-out).
#[test]
fn a_time_up_has_none() {
    let setup = bots(2, 0.0, Rules { knockouts_to_win: 99.0, duration: 15.0, stocks: false });
    let Some(data) = data_for(&setup) else { return };
    let ran = run(&data, &setup, 3);
    assert_eq!(ran.keep.win().expect("over").ko, None);
    assert!(prepare(&ran.file, &ran.keep, 3000.0).unwrap_err().contains("no ring-out"));
}

/// (run by hand: `--ignored`) What a save of the keep costs: four players, Hard bots and Expert bots.
#[test]
#[ignore = "a measure, not a check"]
fn keep_cost() {
    for level in [3.0, 4.0] {
        let setup = bots(4, level, Rules { knockouts_to_win: 99.0, duration: 600.0, stocks: false });
        let Some(data) = data_for(&setup) else { return };
        let mut world = World::new(data.clone(), 9, &setup).expect("binds");
        let mut bots = crate::run::match_bots(&mut world);
        let mut keep = Keep::default();
        let mut inputs = vec![NO_INPUT; 4];
        let t0 = std::time::Instant::now();
        let mut first = 0.0;
        for k in 1..=60 * 60 {
            world.events.clear();
            inputs.fill(NO_INPUT);
            think(&mut world, &mut bots, &mut inputs, false);
            world.step(&inputs);
            keep.after_step(k, &world, &bots);
            if k == super::keep::EVERY {
                first = keep.save_s;
            }
        }
        let all = t0.elapsed().as_secs_f64();
        let rest = (keep.save_s - first) * 1e3 / f64::from(keep.saves - 1);
        eprintln!(
            "four bots of level {level}: {} saves, the first (the ring made) {:.2} ms, then {rest:.3} ms a save; \
             {:.3} ms a tick in all",
            keep.saves,
            first * 1e3,
            all * 1e3 / 3600.0
        );
    }
}

/// With the play of the match off, the keep scores nothing and pins nothing.
#[test]
fn the_keep_picks_only_with_the_play_on() {
    let hit = mvs_sim::Event::ComboCounts {
        fighter: 1,
        juggler: 0,
        juggle_count: 1,
        juggle_damage: mvs_sim::math::real(40.0),
        hitstun_count: 1,
        hitstun_damage: mvs_sim::math::real(40.0),
    };
    let mut off = Keep::default();
    off.note_events(100, std::slice::from_ref(&hit));
    assert_eq!(off.pick().best(), None);
    let mut on = Keep::default();
    on.play = true;
    on.note_events(100, std::slice::from_ref(&hit));
    assert_eq!(on.pick().best().map(|m| m.damage), Some(40.0));
    // (no state kept yet: nothing to pin)
    assert!(on.play().is_none());
    assert_eq!(on.pins, 0);
}

/// A save keeps the pawns' controllers as they stand at its tick (a minion spawned or gone since the ring's first
/// save), in the ring and in a pinned state.
#[test]
fn a_save_keeps_the_pawns_controllers_of_its_tick() {
    use mvs_sim::world::pawns::PawnCtl;
    let setup = bots(2, 3.0, Rules { knockouts_to_win: 3.0, duration: 600.0, stocks: false });
    let Some(data) = data_for(&setup) else { return };
    let mut world = World::new(data, 17, &setup).expect("binds");
    let bots = crate::run::match_bots(&mut world);
    let mut keep = Keep::default();
    keep.play = true;
    let ctls = |k: &Keep, tick: u32| k.at_or_before(tick).map(|s| (s.tick, s.world.pawn_ctl.ctl.len()));
    keep.save_due(EVERY, &world, &bots);
    assert_eq!(ctls(&keep, EVERY), Some((EVERY, 0)));
    // (a pawn's controller made after the ring's slots were: the next save holds it)
    world.pawn_ctl.ctl.insert(world.players[1], PawnCtl::None);
    keep.save_due(2 * EVERY, &world, &bots);
    assert_eq!(ctls(&keep, 2 * EVERY), Some((2 * EVERY, 1)));
    assert_eq!(ctls(&keep, EVERY), Some((EVERY, 0)), "the earlier save is as it was");
    // (a moment pinned from the first save, then one from the second into the same pinned slot)
    let hit = |fighter: i32, damage: f64| mvs_sim::Event::ComboCounts {
        fighter,
        juggler: 1 - fighter,
        juggle_count: 1,
        juggle_damage: mvs_sim::math::real(damage),
        hitstun_count: 1,
        hitstun_damage: mvs_sim::math::real(damage),
    };
    let pinned = |k: &Keep| k.play().map(|(_, p)| (p.kept.tick, p.kept.world.pawn_ctl.ctl.len()));
    keep.note_events(EVERY + PLAY_LEAD + 1, &[hit(1, 40.0)]);
    assert_eq!(pinned(&keep), Some((EVERY, 0)));
    world.pawn_ctl.ctl.clear();
    keep.save_due(3 * EVERY, &world, &bots);
    assert_eq!(ctls(&keep, 3 * EVERY), Some((3 * EVERY, 0)), "a controller gone since is gone from the save");
    keep.note_events(2 * EVERY + PLAY_LEAD + 1, &[hit(0, 60.0)]);
    assert_eq!(pinned(&keep), Some((2 * EVERY, 1)), "the better moment's state, in the slot the first had");
    assert_eq!(keep.pins, 2);
}
