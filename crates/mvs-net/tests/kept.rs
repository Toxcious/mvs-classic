//! (the port's own) The confirmed line's kept states and events (`Session::on_kept`, `Session::on_confirmed_events`)
//! over a lossy in-memory network, two players and a watcher, with a bot and without one (a match with no bot takes
//! the predicted line where it held, `holds`): on every game the states kept are the confirmed line's (a reference
//! World stepped on the ruled streams) at every multiple of the hook's ticks and at the match's end (a time up), each
//! tick's events are the reference's, once and in order, and a kept World and its bots run on to the reference's.

use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use common::Masher;
use mvs_net::link::{MatchLink, SimNet, Way, Ways};
use mvs_net::session::{CHECKSUM_EVERY, Session, SessionConfig, SlotKind};
use mvs_protocol::match_wire::TICK_MS;
use mvs_sim::ai::bt::BtBot;
use mvs_sim::input::NO_INPUT;
use mvs_sim::{Event, InputState, World};

/// The ticks between the kept states asked for.
const EVERY: u32 = CHECKSUM_EVERY;
/// The kept state run on from, and how far.
const RUN_FROM: u32 = 600;
const RUN_ON: u32 = 150;

/// What one game's hooks saw: each kept state's ticks, hash and whether its match was over (one kept whole: the one at
/// RUN_FROM), each confirmed tick's events, each tick's ruled inputs.
#[derive(Default)]
struct Seen {
    kept: Vec<(u32, u64, bool)>,
    whole: Option<(World, Vec<Option<BtBot>>)>,
    events: Vec<(u32, Vec<Event>)>,
    ruled: Vec<Vec<InputState>>,
}

type Shared = Rc<RefCell<Seen>>;

fn watch(s: &mut Session) -> Shared {
    let seen = Shared::default();
    let k = seen.clone();
    s.on_kept(
        EVERY,
        Box::new(move |ticks, w, bots| {
            let mut k = k.borrow_mut();
            k.kept.push((ticks, mvs_sim::state::hash_of(w), w.flow.match_over));
            if ticks == RUN_FROM {
                let mut w = w.clone();
                w.events.clear();
                k.whole = Some((w, bots.to_vec()));
            }
        }),
    );
    let k = seen.clone();
    s.on_confirmed_events(Box::new(move |t, events| k.borrow_mut().events.push((t, events.to_vec()))));
    let k = seen.clone();
    s.on_ruled(Box::new(move |t, ins| {
        let mut k = k.borrow_mut();
        assert_eq!(k.ruled.len(), t as usize, "each ruled tick once, in order");
        k.ruled.push(ins.to_vec());
    }));
    seen
}

/// The reference World and bots stepped on `ruled` (the bots thinking again, as the sessions' do) from `from` ticks
/// on (`at` the state there) to `to`: each tick's events and the kept states (ticks, hash, over) at EVERY and at the
/// match's end.
#[allow(clippy::type_complexity, reason = "a test's tuple")]
fn reference(
    mut w: World,
    mut bots: Vec<Option<BtBot>>,
    ruled: &[Vec<InputState>],
    from: u32,
    to: u32,
) -> (Vec<(u32, Vec<Event>)>, Vec<(u32, u64, bool)>, World) {
    let (mut events, mut kept) = (Vec::new(), Vec::new());
    let mut over = w.flow.match_over;
    for k in from..to {
        let mut ins = ruled[k as usize].clone();
        for (s, b) in bots.iter_mut().enumerate() {
            if let Some(b) = b {
                let me = w.players[s];
                ins[s] = b.think(&mut w, me);
                assert!(mvs_net::codec::same_input(&ins[s], &ruled[k as usize][s]), "tick {k}: the bot's thought");
            }
        }
        w.step(&ins);
        events.push((k, w.events.clone()));
        let end = w.flow.match_over && !over;
        over = w.flow.match_over;
        if (k + 1) % EVERY == 0 || end {
            kept.push((k + 1, mvs_sim::state::hash_of(&w), w.flow.match_over));
        }
        w.events.clear();
    }
    (events, kept, w)
}

#[allow(clippy::too_many_lines, reason = "the check's one run, in its order")]
fn check(bot: bool) {
    let Some(data) = common::data() else { return };
    let mut v = common::versus(3, Some(common::HARD));
    v["rules"]["duration"] = serde_json::json!(25);
    if !bot {
        v["players"][1]["bot"] = serde_json::json!(false);
    }
    let setup = common::setup(&v);
    let slots = setup.players.len();
    let humans: Vec<usize> = (0..slots).filter(|&s| !setup.players[s].bot).collect();
    let way = Way { latency: 3.0 * TICK_MS, jitter: 2.0 * TICK_MS, loss: 0.05, cut: false };
    let mut net = SimNet::new(slots, &humans, Ways { up: way, down: way }, 0.0, 11);
    assert!(net.add_watcher(0, Ways { up: way, down: Way { latency: 5.0 * TICK_MS, ..way } }, 0.0));
    let kinds = |me: usize| -> Vec<SlotKind> {
        (0..slots)
            .map(|s| {
                if setup.players[s].bot {
                    SlotKind::Bot
                } else if s == me {
                    SlotKind::Local
                } else {
                    SlotKind::Remote
                }
            })
            .collect()
    };
    struct Game {
        w: World,
        s: Session,
        bots: Vec<Option<BtBot>>,
        m: Masher,
        seen: Shared,
    }
    let game = |me: usize, watcher: bool| {
        let w = common::world(&data, &setup);
        let cfg = SessionConfig { watcher: 0, ..SessionConfig::new(kinds(if watcher { slots } else { me })) };
        let mut s = Session::new(&w, cfg, 0.0).expect("a session");
        let seen = watch(&mut s);
        let bots = common::bots_on_workers(&w);
        Game { w, s, bots, m: Masher::new(70 + i32::try_from(me).unwrap()), seen }
    };
    let mut players: Vec<(usize, Game)> = humans.iter().map(|&h| (h, game(h, false))).collect();
    let mut watcher = game(slots, true);
    assert!(watcher.s.watching());
    const FRAMES: u32 = 2400;
    for frame in 0..FRAMES {
        let now = f64::from(frame) * TICK_MS;
        net.deliver_pumped(now);
        net.pump(now);
        for (slot, g) in &mut players {
            while let Some(b) = net.link(*slot).recv(now) {
                g.s.receive(&b, now);
            }
            let input = g.m.at(g.s.frame() as usize);
            let _ = g.s.advance(&mut g.w, &mut g.bots, input, now);
            let out: Vec<Vec<u8>> = g.s.packets().collect();
            for p in out {
                net.link(*slot).send(&p, now);
            }
        }
        while let Some(b) = net.watch_link(0).recv(now) {
            watcher.s.receive(&b, now);
        }
        let _ = watcher.s.advance(&mut watcher.w, &mut watcher.bots, NO_INPUT, now);
        let out: Vec<Vec<u8>> = watcher.s.packets().collect();
        for p in out {
            net.watch_link(0).send(&p, now);
        }
    }
    // the reference: the longest ruled line of the games, stepped from tick 0
    let all: Vec<&Game> = players.iter().map(|(_, g)| g).chain([&watcher]).collect();
    let ruled = all.iter().map(|g| g.seen.borrow().ruled.clone()).max_by_key(Vec::len).expect("a game");
    let n = u32::try_from(ruled.len()).unwrap();
    assert!(n > RUN_FROM + RUN_ON, "the confirmed line ran {n} ticks");
    let w0 = common::world(&data, &setup);
    let b0 = common::bots(&w0);
    let (events, kept, _) = reference(w0, b0, &ruled, 0, n);
    assert!(kept.iter().any(|k| k.2), "the match ended (its time up) within {n} ticks");
    for (i, g) in all.iter().enumerate() {
        let seen = g.seen.borrow();
        let c = g.s.confirmed();
        assert_eq!(seen.ruled.len(), c as usize, "game {i}: the ruled ticks");
        assert_eq!(seen.ruled[..], ruled[..c as usize], "game {i}: the ruled line is the others'");
        assert_eq!(seen.events.len(), c as usize, "game {i}: every confirmed tick's events, once");
        for (got, want) in seen.events.iter().zip(&events) {
            assert_eq!(got, want, "game {i}: tick {}'s events", want.0);
        }
        let want: Vec<_> = kept.iter().filter(|k| k.0 <= c).copied().collect();
        assert_eq!(seen.kept, want, "game {i}: the kept states");
        // a kept World and its bots, run on: the reference's state there
        let (w, bots) = seen.whole.clone().expect("the state at RUN_FROM kept");
        let (_, _, end) = reference(w, bots, &ruled, RUN_FROM, RUN_FROM + RUN_ON);
        let want = kept.iter().find(|k| k.0 == RUN_FROM + RUN_ON).expect("a kept tick there");
        assert_eq!(mvs_sim::state::hash_of(&end), want.1, "game {i}: the kept state run on");
        let st = g.s.stats();
        eprintln!(
            "game {i}: confirmed {c}, {} kept, {} rollbacks, {} ticks again",
            seen.kept.len(),
            st.rollbacks,
            st.resimulated
        );
        assert_eq!(g.s.desync(), None);
    }
}

#[test]
fn every_games_kept_states_and_events_are_the_confirmed_lines_with_a_bot() {
    check(true);
}

#[test]
fn every_games_kept_states_and_events_are_the_confirmed_lines_with_no_bot() {
    check(false);
}
