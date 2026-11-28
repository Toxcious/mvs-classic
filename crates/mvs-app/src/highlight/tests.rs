//! The KO cam's keep and dry run on headless bot matches run as the match loop runs them.

use std::sync::Arc;

use mvs_data::GameData;
use mvs_protocol::weather::Weather;
use mvs_sim::World;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};

use super::keep::Keep;
use super::show::{LEAD, Rerun, SLOW, SLOW_AFTER, SLOW_BEFORE, prepare, speed};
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
/// World's hash at the winning tick and its match_over_tick.
struct Ran {
    file: ReplayFile,
    keep: Keep,
    hash: u64,
    over_tick: i32,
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
    let mut world = World::new(data.clone(), seed, setup).expect("binds");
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
    let mut keep = Keep::default();
    let mut inputs = vec![NO_INPUT; setup.players.len()];
    let mut hash = None;
    // (Travel is 7.2 s after the win: the file goes that far)
    loop {
        world.events.clear();
        inputs.fill(NO_INPUT);
        think(&mut world, &mut bots, &mut inputs, false);
        world.step(&inputs);
        rec.push(&inputs, &world);
        keep.after_step(rec.ticks(), &world, &bots);
        if world.flow.match_over && hash.is_none() {
            hash = Some(mvs_sim::state::hash_of(&world));
        }
        if world.flow.match_over && world.flow.tick - world.flow.match_over_tick >= 432 {
            break;
        }
        assert!(rec.ticks() < 60 * 60 * 10, "the match ends");
    }
    let over_tick = world.flow.match_over_tick;
    let file = rec.finish(&world, None).expect("a replay");
    Ran { file, keep, hash: hash.expect("won"), over_tick }
}

/// A re-run shown from its start to the winning step: the World it reaches there.
fn shown_to_the_win(r: &mut Rerun) -> u64 {
    let mut inputs = Vec::new();
    while r.playback.ticks() < r.ko {
        assert_eq!(r.playback.tick(&mut r.world, &mut r.bots, &mut inputs), Played::Stepped);
    }
    mvs_sim::state::hash_of(&r.world)
}

/// A bot match won by a ring-out: the dry run finds the Ko at the match's match_over_tick, the shown part is D2's,
/// and the re-run shown from its start reaches the live World's hash at the winning tick; a file whose inputs are
/// not the match's has none.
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

/// A time up shows none (D3).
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
