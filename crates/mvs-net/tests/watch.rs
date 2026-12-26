//! A watcher (a spectator) of an online match over the in-memory network: two players' sessions on their mashers and
//! two bots, one watcher's session on the same referee, and the watcher's World the players' at every state hash; a
//! watcher that joins the match under way runs it from tick 0 and catches up. Without a store nothing is checked.

use crate::common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use common::{HARD, Masher, bots, data, setup, versus, world};
use mvs_net::link::{MatchLink, SimNet, Way, Ways};
use mvs_net::session::{CHECKSUM_EVERY, Session, SessionConfig, SlotKind, WATCH_DELAY};
use mvs_protocol::match_wire::{DEADLINE, MSG_WATCH_ACK, TICK_MS};
use mvs_sim::input::NO_INPUT;

type Sums = Rc<RefCell<BTreeMap<u32, u32>>>;

fn hashes(s: &mut Session) -> Sums {
    let got: Sums = Rc::new(RefCell::new(BTreeMap::new()));
    let g = got.clone();
    s.on_checksum(Box::new(move |t, v, _| {
        g.borrow_mut().insert(t, v);
    }));
    got
}

/// The watcher's state hash of every 60th tick equals the players', to the end of a short match, with no rollback; it
/// sends nothing but its acknowledgements and trails the players by about WATCH_DELAY past the deadline.
#[test]
fn a_watchers_world_is_the_players_to_the_end() {
    watched_to_the_end(None, None, None, None);
}

/// One player leaves the match at tick 600, and the watcher hears nothing for 6 s (past SILENT_MS: the referee sends
/// it bursts to catch up): its hashes are still the staying player's, to the end.
#[test]
fn a_watcher_that_goes_silent_and_a_slot_that_leaves_keep_the_hashes_equal() {
    watched_to_the_end(Some(600), Some(500..860), None, None);
}

/// The watcher joins at tick 1200 (the referee adds it then, its session starts at tick 0 then): it is sent the
/// streams from their start, catches up within a few seconds, shows none of it (catching up), and its hashes are the
/// players' from tick 60 to the end.
#[test]
fn a_watcher_that_joins_under_way_catches_up_with_the_players_hashes() {
    watched_to_the_end(None, None, Some(1200), None);
}

/// The watcher joins at tick 1900 and every player leaves at 1920, while it catches up: it still runs the streams to
/// their ends, its hashes the players' to there.
#[test]
fn a_watcher_that_joins_near_the_end_runs_the_match_to_where_the_players_left() {
    watched_to_the_end(None, None, Some(1900), Some(1920));
}

fn watched_to_the_end(
    leave_at: Option<u32>,
    silent: Option<std::ops::Range<u32>>,
    join_at: Option<u32>,
    over_at: Option<u32>,
) {
    let Some(data) = data() else { return };
    let setup = setup(&versus(4, Some(HARD)));
    let slots = setup.players.len();
    let humans: Vec<usize> = setup.players.iter().enumerate().filter(|(_, p)| !p.bot).map(|(i, _)| i).collect();
    let way = Way { latency: 2.0 * TICK_MS, jitter: TICK_MS, loss: 0.02, cut: false };
    let ways = Ways { up: way, down: way };
    let mut net = SimNet::new(slots, &humans, ways, 0.0, 5);
    let watch_ways = Ways { up: way, down: Way { latency: 4.0 * TICK_MS, ..way } };
    if join_at.is_none() {
        assert!(net.add_watcher(0, watch_ways, 0.0));
    }
    let kinds = |me: Option<usize>| -> Vec<SlotKind> {
        (0..slots)
            .map(|i| {
                if setup.players[i].bot {
                    SlotKind::Bot
                } else if Some(i) == me {
                    SlotKind::Local
                } else {
                    SlotKind::Remote
                }
            })
            .collect()
    };
    struct End {
        s: Session,
        w: mvs_sim::World,
        b: Vec<Option<mvs_sim::ai::bt::BtBot>>,
        sums: Sums,
        m: Masher,
    }
    let mut ends: Vec<End> = humans
        .iter()
        .map(|&h| {
            let w = world(&data, &setup);
            let mut s = Session::new(&w, SessionConfig::new(kinds(Some(h))), 0.0).expect("a session");
            let sums = hashes(&mut s);
            let b = bots(&w);
            End { s, w, b, sums, m: Masher::new(40 + i32::try_from(h).unwrap()) }
        })
        .collect();
    let mut ww = world(&data, &setup);
    let mut wb = bots(&ww);
    let cfg = SessionConfig { watcher: 0, ..SessionConfig::new(kinds(None)) };
    let mut ws = Session::new(&ww, cfg, 0.0).expect("a watcher's session");
    assert!(ws.watching());
    let watcher_sums = hashes(&mut ws);
    let ticks: u32 = if join_at.is_some() { 2400 } else { 1500 };
    // (a late watcher's frames catching up, and the events they gave)
    let (mut catching, mut caught_at, mut heard) = (0u32, None, 0usize);
    for frame in 0..ticks {
        let now = f64::from(frame) * TICK_MS;
        if join_at == Some(frame) {
            assert!(net.add_watcher(0, watch_ways, now), "the referee adds a watcher under way");
            ww = world(&data, &setup);
            wb = bots(&ww);
            let cfg = SessionConfig { watcher: 0, ..SessionConfig::new(kinds(None)) };
            ws = Session::new(&ww, cfg, now).expect("a watcher's session");
            ws.join_late();
            watcher_sums.borrow_mut().clear();
            let s = watcher_sums.clone();
            ws.on_checksum(Box::new(move |t, v, _| {
                s.borrow_mut().insert(t, v);
            }));
        }
        net.deliver_pumped(now);
        net.pump(now);
        if leave_at == Some(frame) {
            net.left(humans[1], now);
        }
        if over_at == Some(frame) {
            for &h in &humans {
                net.left(h, now);
            }
        }
        for (i, (e, &h)) in ends.iter_mut().zip(&humans).enumerate() {
            if (i == 1 && leave_at.is_some_and(|t| frame >= t)) || over_at.is_some_and(|t| frame >= t) {
                continue;
            }
            while let Some(b) = net.link(h).recv(now) {
                e.s.receive(&b, now);
            }
            let input = e.m.at(e.s.frame() as usize);
            e.s.advance(&mut e.w, &mut e.b, input, now);
            let out: Vec<Vec<u8>> = e.s.packets().collect();
            for p in out {
                net.link(h).send(&p, now);
            }
        }
        if silent.as_ref().is_some_and(|r| r.contains(&frame)) || join_at.is_some_and(|j| frame < j) {
            continue;
        }
        while let Some(b) = net.watch_link(0).recv(now) {
            ws.receive(&b, now);
        }
        let adv = ws.advance(&mut ww, &mut wb, NO_INPUT, now);
        if adv.catching_up {
            catching += 1;
            assert!(ws.catching_up().is_some());
        } else if catching > 0 && caught_at.is_none() {
            caught_at = Some(frame);
        } else if caught_at.is_some() {
            heard += adv.events.len();
        }
        let out: Vec<Vec<u8>> = ws.packets().collect();
        for p in out {
            assert_eq!(p[0], MSG_WATCH_ACK, "a watcher sends its acknowledgements alone");
            net.watch_link(0).send(&p, now);
        }
    }
    assert!(net.watchers_gone().is_empty(), "the watcher kept up");
    if let Some(j) = join_at {
        let at = caught_at.expect("the late watcher caught up");
        eprintln!(
            "late watcher: joined at {j}, caught up at {at} ({catching} frames catching up), {heard} events after"
        );
        assert!(at - j < 300, "caught up at {at}");
        assert!(heard > 0, "the match is shown once caught up");
    }
    let st = ws.stats();
    assert_eq!((st.rollbacks, st.resimulated), (0, 0), "a watcher never goes back");
    let end = over_at.unwrap_or(ticks);
    let behind = i64::from(ends[0].s.confirmed()) - i64::from(ws.confirmed());
    eprintln!("watcher: {} ticks, {behind} behind the players' confirmed line, {st:?}", ws.confirmed());
    assert!(ws.confirmed() > end - DEADLINE - WATCH_DELAY - 20, "the watcher ran to {}", ws.confirmed());
    if over_at.is_none() {
        assert!(behind >= i64::from(WATCH_DELAY / 2), "a watcher trails the match");
    }
    let mine = watcher_sums.borrow();
    let mut compared = 0;
    // (players that left have no hash of a tick past their line)
    let theirs = |t: &u32| over_at.is_none() || ends[0].sums.borrow().contains_key(t);
    for (t, v) in mine.iter().filter(|(t, _)| *t % (2 * CHECKSUM_EVERY) == 0 && theirs(t)) {
        for e in ends.iter().take(if leave_at.is_some() { 1 } else { 2 }) {
            assert_eq!(e.sums.borrow().get(t), Some(v), "tick {t}: the watcher's hash against a player's");
        }
        compared += 1;
    }
    assert!(compared >= (end / 60 - 3) as usize, "{compared} hashes compared");
    for e in ends.iter().take(if leave_at.is_some() { 1 } else { 2 }) {
        assert_eq!(e.s.desync(), None);
    }
    assert_eq!(ws.desync(), None);
}
