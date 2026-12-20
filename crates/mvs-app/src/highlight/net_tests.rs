//! The KO cam's keep online (`super::net`) on an in-memory network, and the keep's save cost with eight Expert bots.

use std::sync::Arc;

use mvs_data::GameData;
use mvs_net::link::{MatchLink, SimNet, Way, Ways};
use mvs_net::session::{Session, SessionConfig, SlotKind};
use mvs_protocol::match_wire::TICK_MS;
use mvs_protocol::weather::Weather;
use mvs_sim::ai::bt::BtBot;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::{InputState, World};

use super::keep::{EVERY, Keep};
use super::net::{SharedKeep, feed, take};
use super::show::{prepare, prepare_play};
use crate::replay::file::ReplayKind;
use crate::replay::play::{Played, think};
use crate::replay::record::{Begin, LineHooks, Recorder, record_line};

fn data_for(setup: &MatchSetup) -> Option<Arc<GameData>> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store; nothing checked");
        return None;
    };
    let keys = mvs_sim_trace::keys_of(setup);
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    Some(Arc::new(GameData::load(&store, &refs, mvs_sim_trace::TRACE_STAGE).expect("the gamedata kind")))
}

/// Shaggy, a human or a bot of a level.
fn player(bot: Option<f64>) -> MatchPlayer {
    MatchPlayer {
        character: Some("shaggy".to_owned()),
        bot: bot.is_some(),
        difficulty: bot.map(mvs_sim::math::real),
        ..MatchPlayer::default()
    }
}

fn begin(kind: ReplayKind, setup: &MatchSetup, seed: i32, me: usize) -> Begin {
    Begin {
        kind,
        setup: setup.clone(),
        seed,
        stage: mvs_sim_trace::TRACE_STAGE.to_owned(),
        map: None,
        weather: Weather::DEFAULT,
        me,
        names: Vec::new(),
        content: "test".to_owned(),
        data: std::env::temp_dir(),
    }
}

/// One game of the match: its World, session, bots, recording of the confirmed line, keep.
struct Game {
    w: World,
    s: Session,
    bots: Vec<Option<BtBot>>,
    line: LineHooks,
    rec: Recorder,
    keep: SharedKeep,
}

/// Two players and two Hard bots in two teams, a ring-out to win (one player walks off the stage after 25 s, the other
/// stands still), over a lossy, late network, and a watcher, the KO cam and the play of the match on:
/// every game's keep (fed by its session's confirmed line) has the same win, by a ring-out, and the same play of the
/// match, its pin and the pin's check; the KO cam's dry run on the game's own recording of the line (`show::prepare`)
/// passes its hash check, the re-run reaching the winning tick's World, and so does the play's (`prepare_play`).
#[test]
fn every_game_of_an_online_match_has_the_same_ko_cam() {
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player(None), player(None), player(Some(3.0)), player(Some(3.0))],
        rules: Some(Rules { knockouts_to_win: 1.0, duration: 600.0, stocks: false }),
        flow: true,
        ..MatchSetup::default()
    };
    let Some(data) = data_for(&setup) else { return };
    let seed = 23;
    let kinds = |me: usize| -> Vec<SlotKind> {
        (0..4)
            .map(|i| {
                if i >= 2 {
                    SlotKind::Bot
                } else if i == me {
                    SlotKind::Local
                } else {
                    SlotKind::Remote
                }
            })
            .collect()
    };
    let way = Way { latency: 3.0 * TICK_MS, jitter: 2.0 * TICK_MS, loss: 0.05, cut: false };
    let mut net = SimNet::new(4, &[0, 1], Ways { up: way, down: way }, 0.0, 13);
    assert!(net.add_watcher(0, Ways { up: way, down: way }, 0.0));
    let mut games: Vec<Game> = (0..3)
        .map(|me| {
            let mut w = World::new(data.clone(), seed, &setup).expect("binds");
            let bots = crate::run::match_bots(&mut w);
            let watcher = me == 2;
            let mut cfg = SessionConfig::new(kinds(if watcher { 4 } else { me }));
            cfg.watcher = 0;
            let mut s = Session::new(&w, cfg, 0.0).expect("a session");
            let line = record_line(&mut s, 4);
            // The results counter shares this hook. A rollback must never send a tick twice.
            let mut next = 0;
            let keep = feed(
                &mut s,
                true,
                Some(Box::new(move |tick, _| {
                    assert_eq!(tick, next);
                    next += 1;
                })),
            );
            // (Hard bots' combos are short: in a match this short the pick takes moments of 4 damage)
            *keep.borrow_mut() = Keep::with_least(4.0);
            let kind = if watcher { ReplayKind::Watch } else { ReplayKind::Online };
            let rec = Recorder::new(begin(kind, &setup, seed, if watcher { 4 } else { me }), &w).expect("recorded");
            Game { w, s, bots, line, rec, keep }
        })
        .collect();
    assert!(games[2].s.watching());
    // (to the shown part's end past the win, on every game)
    let done = |g: &Game| g.keep.borrow().win().is_some_and(|w| g.s.confirmed() > w.tick + 200);
    let mut frame = 0u32;
    while !games.iter().all(done) {
        assert!(frame < 60 * 60 * 5, "the match ends");
        let now = f64::from(frame) * TICK_MS;
        net.deliver_pumped(now);
        net.pump(now);
        for (slot, g) in games.iter_mut().enumerate() {
            let mut link = if slot == 2 { net.watch_link(0) } else { net.link(slot) };
            while let Some(b) = link.recv(now) {
                g.s.receive(&b, now);
            }
            let device = if slot == 0 && frame >= 1500 {
                InputState { x: mvs_sim::math::real(-1.0), ..NO_INPUT }
            } else {
                NO_INPUT
            };
            let _ = g.s.advance(&mut g.w, &mut g.bots, device, now);
            let out: Vec<Vec<u8>> = g.s.packets().collect();
            for p in out {
                link.send(&p, now);
            }
        }
        frame += 1;
    }
    let (mut wins, mut plays) = (Vec::new(), Vec::new());
    for (i, g) in games.into_iter().enumerate() {
        let keep = take(&g.keep);
        let win = keep.win().expect("won");
        assert!(win.ko.is_some(), "game {i}: won by a ring-out ({win:?})");
        assert!(keep.saves > 0);
        let file = g.rec.finish(&g.w, Some(g.line.line())).expect("a replay");
        let mut r = prepare(&file, &keep, 3000.0).unwrap_or_else(|e| panic!("game {i}: {e}"));
        let mut inputs = Vec::new();
        while r.playback.ticks() < r.ko {
            assert_eq!(r.playback.tick(&mut r.world, &mut r.bots, &mut inputs), Played::Stepped);
        }
        assert_eq!(mvs_sim::state::hash_of(&r.world), win.hash, "game {i}: the re-run is the match");
        eprintln!("game {i}: {win:?}, KO cam ticks {}..{}, {} saves", r.start, r.end, keep.saves);
        wins.push(win);
        // the play of the match (on too): every game the same moment, and its re-run the match where it has one
        let play = keep.play().map(|(m, p)| (m, p.kept.tick, p.check));
        assert!(play.is_some_and(|p| p.2.is_some()), "game {i}: a play of the match, its pin checked");
        let r = prepare_play(&file, &keep, 3000.0).unwrap_or_else(|e| panic!("game {i}: the play: {e}"));
        eprintln!("game {i}: the play {play:?}, ticks {}..{}", r.start, r.end);
        plays.push(play);
    }
    assert!(wins.windows(2).all(|w| w[0] == w[1]), "every game the same win: {wins:?}");
    assert!(plays.windows(2).all(|w| w[0] == w[1]), "every game the same play: {plays:?}");
}

/// (run by hand: `--ignored`) What a save of the keep costs offline with eight Expert bots (a 4v4).
#[test]
#[ignore = "a measure, not a check"]
fn keep_cost_eight_experts() {
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: (0..8).map(|_| player(Some(4.0))).collect(),
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 600.0, stocks: false }),
        flow: true,
        ..MatchSetup::default()
    };
    let Some(data) = data_for(&setup) else { return };
    let mut world = World::new(data.clone(), 9, &setup).expect("binds");
    let mut bots = crate::run::match_bots(&mut world);
    let mut keep = Keep::default();
    let mut inputs = vec![NO_INPUT; 8];
    let t0 = std::time::Instant::now();
    let (mut first, mut slips, mut worst) = (0.0, 0u32, 0.0f64);
    for k in 1..=60 * 60 {
        world.events.clear();
        inputs.fill(NO_INPUT);
        think(&mut world, &mut bots, &mut inputs, false);
        world.step(&inputs);
        let (saves, s0) = (keep.saves, keep.save_s);
        keep.after_step(k, &world, &bots);
        if keep.saves > saves {
            if k % EVERY != 0 {
                slips += 1;
            }
            if saves == 0 {
                first = keep.save_s;
            } else {
                worst = worst.max(keep.save_s - s0);
            }
        }
    }
    let all = t0.elapsed().as_secs_f64();
    assert!(keep.saves > 1, "saves to measure: {}", keep.saves);
    let rest = (keep.save_s - first) * 1e3 / f64::from(keep.saves - 1);
    eprintln!(
        "eight Expert bots: {} saves ({slips} slipped), the first (the ring made) {:.2} ms, then {rest:.3} ms a save \
         (worst {:.3} ms); {:.3} ms a tick in all",
        keep.saves,
        first * 1e3,
        worst * 1e3,
        all * 1e3 / 3600.0
    );
}
