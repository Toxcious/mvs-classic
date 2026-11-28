//! A watcher (a spectator) of an online match over the in-memory network: two players' sessions on their mashers and
//! two bots, one watcher's session on the same referee, and the watcher's World the players' at every state hash.
//! Without a store nothing is checked.

mod common;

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
    watched_to_the_end(None, None);
}

/// One player leaves the match at tick 600, and the watcher hears nothing for 6 s (past SILENT_MS: the referee sends
/// it bursts to catch up): its hashes are still the staying player's, to the end.
#[test]
fn a_watcher_that_goes_silent_and_a_slot_that_leaves_keep_the_hashes_equal() {
    watched_to_the_end(Some(600), Some(500..860));
}

fn watched_to_the_end(leave_at: Option<u32>, silent: Option<std::ops::Range<u32>>) {
    let Some(data) = data() else { return };
    let setup = setup(&versus(4, Some(HARD)));
    let slots = setup.players.len();
    let humans: Vec<usize> = setup.players.iter().enumerate().filter(|(_, p)| !p.bot).map(|(i, _)| i).collect();
    let way = Way { latency: 2.0 * TICK_MS, jitter: TICK_MS, loss: 0.02, cut: false };
    let ways = Ways { up: way, down: way };
    let mut net = SimNet::new(slots, &humans, ways, 0.0, 5);
    assert!(net.add_watcher(0, Ways { up: way, down: Way { latency: 4.0 * TICK_MS, ..way } }, 0.0));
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
    const TICKS: u32 = 1500;
    for frame in 0..TICKS {
        let now = f64::from(frame) * TICK_MS;
        net.deliver_pumped(now);
        net.pump(now);
        if leave_at == Some(frame) {
            net.left(humans[1], now);
        }
        for (i, (e, &h)) in ends.iter_mut().zip(&humans).enumerate() {
            if i == 1 && leave_at.is_some_and(|t| frame >= t) {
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
        if silent.as_ref().is_some_and(|r| r.contains(&frame)) {
            continue;
        }
        while let Some(b) = net.watch_link(0).recv(now) {
            ws.receive(&b, now);
        }
        ws.advance(&mut ww, &mut wb, NO_INPUT, now);
        let out: Vec<Vec<u8>> = ws.packets().collect();
        for p in out {
            assert_eq!(p[0], MSG_WATCH_ACK, "a watcher sends its acknowledgements alone");
            net.watch_link(0).send(&p, now);
        }
    }
    assert!(net.watchers_gone().is_empty(), "the watcher kept up");
    let st = ws.stats();
    assert_eq!((st.rollbacks, st.resimulated), (0, 0), "a watcher never goes back");
    let behind = ends[0].s.confirmed() - ws.confirmed();
    eprintln!("watcher: {} ticks, {behind} behind the players' confirmed line, {st:?}", ws.confirmed());
    assert!(ws.confirmed() > TICKS - DEADLINE - WATCH_DELAY - 20, "the watcher ran to {}", ws.confirmed());
    assert!(behind >= WATCH_DELAY / 2, "a watcher trails the match");
    let mine = watcher_sums.borrow();
    let mut compared = 0;
    for (t, v) in mine.iter().filter(|(t, _)| *t % (2 * CHECKSUM_EVERY) == 0) {
        for e in ends.iter().take(if leave_at.is_some() { 1 } else { 2 }) {
            assert_eq!(e.sums.borrow().get(t), Some(v), "tick {t}: the watcher's hash against a player's");
        }
        compared += 1;
    }
    assert!(compared >= (TICKS / 60 - 2) as usize, "{compared} hashes compared");
    for e in ends.iter().take(if leave_at.is_some() { 1 } else { 2 }) {
        assert_eq!(e.s.desync(), None);
    }
    assert_eq!(ws.desync(), None);
}
