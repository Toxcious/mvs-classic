//! The referee's watchers (spectators): each takes every slot's ruled stream in order and the peers' checksums, a
//! slow one is dropped, and none changes a byte of what the peers are sent.

use std::collections::BTreeMap;

use mvs_protocol::match_wire::{
    ALL_TICKS, Checksum, INPUT_DELAY, InputHeader, MAX_SLOTS, MSG_CHECKSUM, MSG_RULED, TICK_MS, WatchAck, WireInput,
    input_packet, runs,
};
use mvs_protocol::referee::{GONE_TICKS, MAX_WATCHERS, Referee, RefereeOut, SlotNews};

/// What one call of the referee sent: to the peers by slot, to the watchers by index, and the watchers dropped.
#[derive(Default)]
struct Out {
    peers: Vec<(usize, Vec<u8>)>,
    watchers: Vec<(usize, Vec<u8>)>,
    gone: Vec<usize>,
    news: Vec<(usize, SlotNews)>,
}

impl RefereeOut for Out {
    fn send(&mut self, slot: usize, bytes: &[u8]) {
        self.peers.push((slot, bytes.to_vec()));
    }
    fn news(&mut self, slot: usize, n: SlotNews) {
        self.news.push((slot, n));
    }
    fn send_watcher(&mut self, watcher: usize, bytes: &[u8]) {
        self.watchers.push((watcher, bytes.to_vec()));
    }
    fn watcher_gone(&mut self, watcher: usize) {
        self.gone.push(watcher);
    }
}

/// A reader's side of the streams: by slot the ticks it has in order (None a substitution), and what came ahead.
#[derive(Default, Clone)]
struct Streams {
    have: Vec<Vec<Option<WireInput>>>,
    early: Vec<BTreeMap<u32, Option<WireInput>>>,
    /// Ticks that came past the first it lacked (ahead of the line).
    gaps: usize,
    checksums: Vec<Checksum>,
}

impl Streams {
    fn new(n: usize) -> Streams {
        Streams { have: vec![Vec::new(); n], early: vec![BTreeMap::new(); n], ..Streams::default() }
    }

    /// The first tick of a slot's stream it lacks.
    fn next(&self, s: usize) -> u32 {
        INPUT_DELAY + u32::try_from(self.have[s].len()).unwrap()
    }

    fn take(&mut self, b: &[u8]) {
        if b[0] == MSG_CHECKSUM {
            self.checksums.push(Checksum::read(b).expect("a checksum"));
            return;
        }
        assert_eq!(b[0], MSG_RULED);
        for run in runs(b) {
            let s = usize::from(run.head.slot);
            let mut at = 0;
            for k in 0..u32::from(run.head.count) {
                let t = run.head.first + k;
                let i = if (run.head.mask >> k) & 1 == 1 {
                    None
                } else {
                    at += 1;
                    Some(run.inputs[at - 1])
                };
                if t > self.next(s) && !self.early[s].contains_key(&t) {
                    self.gaps += 1;
                }
                if t >= self.next(s) {
                    self.early[s].entry(t).or_insert(i);
                }
            }
            while let Some(i) = {
                let t = self.next(s);
                self.early[s].remove(&t)
            } {
                self.have[s].push(i);
            }
        }
    }

    fn acks(&self, humans: &[usize]) -> [u32; MAX_SLOTS] {
        let mut a = [0; MAX_SLOTS];
        for &s in humans {
            a[s] = self.next(s);
        }
        a
    }
}

/// A match of two human slots (and a bot's, slot 2) whose peers send an input a tick with their acknowledgements, on
/// perfect ways, and send a checksum every 30 ticks; `watchers` its watchers, each acknowledging what it has after
/// `ack_lag` ticks (None: never sends). Runs `ticks` ticks: what the peers were sent, by call, and the watchers'
/// streams and drops.
struct Run {
    peers_sent: Vec<Vec<(usize, Vec<u8>)>>,
    peers: Vec<Streams>,
    watchers: Vec<Streams>,
    gone: Vec<(usize, i64)>,
    kept_most: usize,
    kept_end: usize,
}

const SLOTS: usize = 3;
const HUMANS: [usize; 2] = [0, 1];

fn input(slot: usize, t: u32) -> WireInput {
    let mut i = [0u8; 22];
    i[0] = u8::try_from(slot).unwrap();
    i[1..5].copy_from_slice(&t.to_le_bytes());
    i
}

fn run(watchers: &[Option<u32>], ticks: i64, frozen_from: Option<i64>) -> Run {
    let mut r = Referee::new(SLOTS, &HUMANS, 0.0);
    for w in 0..watchers.len() {
        assert!(r.add_watcher(w, 0.0));
    }
    let mut peers = vec![Streams::new(SLOTS); HUMANS.len()];
    let mut ws = vec![Streams::new(SLOTS); watchers.len()];
    // (by watcher: the acks it has, by tick)
    let mut ack_hist: Vec<Vec<[u32; MAX_SLOTS]>> = vec![Vec::new(); watchers.len()];
    let mut peers_sent = Vec::new();
    let (mut gone, mut kept_most) = (Vec::new(), 0);
    let mut seq = 0u8;
    for tick in 0..ticks {
        let now = tick as f64 * TICK_MS + 1.0;
        let mut out = Out::default();
        for (p, &s) in HUMANS.iter().enumerate() {
            let t = u32::try_from(tick).unwrap() + INPUT_DELAY + 1;
            let h =
                InputHeader { slot: s as u8, first: t, count: 1, stamp: now as u32, acks: peers[p].acks(&HUMANS), seq };
            r.receive(s, &input_packet(&h, SLOTS, &[input(s, t)]), now, &mut out);
            if tick % 30 == 29 {
                let c = Checksum { slot: s as u8, ticks: u32::try_from(tick).unwrap(), value: 7 + s as u32 };
                r.receive(s, &c.bytes(), now, &mut out);
            }
        }
        seq = seq.wrapping_add(1);
        for (w, lag) in watchers.iter().enumerate() {
            ack_hist[w].push(ws[w].acks(&HUMANS));
            let Some(lag) = lag else { continue };
            let at = ack_hist[w].len().saturating_sub(1 + *lag as usize);
            let mut acks = ack_hist[w][at];
            if frozen_from.is_some_and(|f| tick >= f) {
                acks = [INPUT_DELAY; MAX_SLOTS];
            }
            r.receive_watcher(w, &WatchAck { watcher: w as u8, acks }.bytes(SLOTS), now, &mut out);
        }
        r.pump(now, &mut out);
        for &(s, ref b) in &out.peers {
            if b[0] == MSG_RULED || b[0] == MSG_CHECKSUM {
                peers[s].take(b);
            }
        }
        for (w, b) in &out.watchers {
            ws[*w].take(b);
        }
        gone.extend(out.gone.iter().map(|&w| (w, tick)));
        kept_most = kept_most.max(r.kept(0));
        peers_sent.push(out.peers);
    }
    Run { peers_sent, peers, watchers: ws, gone, kept_most, kept_end: r.kept(0) }
}

/// A watcher on a perfect way gets every ruled tick of every slot, in order, the same as the peers have, and every
/// checksum of the peers.
#[test]
fn a_watcher_gets_every_ruled_tick_of_every_slot_in_order() {
    let r = run(&[Some(0), Some(3)], 600, None);
    for w in &r.watchers {
        // (as a healthy peer: the ticks come in the same order, a tick that rides ahead of the stream's line too)
        assert_eq!(w.gaps, r.peers[0].gaps, "the order a healthy peer gets them in");
        for &s in &HUMANS {
            assert!(w.have[s].len() > 590, "slot {s}: {} ticks", w.have[s].len());
            let n = w.have[s].len().min(r.peers[0].have[s].len());
            assert_eq!(w.have[s][..n], r.peers[0].have[s][..n], "slot {s}");
            // (tick INPUT_DELAY had no input sent: substituted)
            assert!(w.have[s][1..].iter().all(Option::is_some), "slot {s}: every input came in time");
        }
        assert_eq!(w.have[2].len(), 0, "a bot's slot is not ruled");
        assert_eq!(w.checksums.len(), 2 * 20);
    }
}

/// A watcher never changes a byte the peers are sent: one that keeps up, one that lags and one that never answers.
#[test]
fn watchers_change_nothing_the_peers_are_sent() {
    let none = run(&[], 900, None);
    let some = run(&[Some(0), Some(20), None], 900, None);
    assert_eq!(none.peers_sent, some.peers_sent);
}

/// A watcher whose acknowledgements stop moving is dropped once it trails a stream by more than GONE_TICKS, while
/// the peers are sent the same; the streams were kept for it up to then, and are trimmed at once after.
#[test]
fn a_slow_watcher_is_dropped_and_never_delays_the_peers() {
    let none = run(&[], 1500, None);
    let slow = run(&[Some(0)], 1500, Some(100));
    assert_eq!(none.peers_sent, slow.peers_sent);
    assert_eq!(slow.gone.len(), 1);
    let (w, at) = slow.gone[0];
    assert_eq!(w, 0);
    // (it trailed from tick 100 on: dropped at GONE_TICKS behind, give or take the input delay)
    assert!((at - 100 - i64::from(GONE_TICKS)).abs() <= 10, "dropped at {at}");
    assert!(slow.kept_most <= GONE_TICKS as usize + 10, "kept {}", slow.kept_most);
    assert!(slow.kept_end <= none.kept_most + 1, "kept {} after the drop", slow.kept_end);
    // (one that never sends is dropped as silent at RESUME_MS)
    let deaf = run(&[None], 1300, None);
    assert_eq!(deaf.gone.len(), 1);
}

/// The watchers' limit and the calls' rules.
#[test]
fn add_and_remove_keep_their_limits() {
    let mut r = Referee::new(2, &[0, 1], 0.0);
    for w in 0..MAX_WATCHERS {
        assert!(r.add_watcher(w, 0.0));
    }
    assert!(!r.add_watcher(MAX_WATCHERS, 0.0), "past the limit");
    assert!(!r.add_watcher(1, 0.0), "twice");
    r.remove_watcher(1);
    assert!(!r.watching(1));
    assert!(r.add_watcher(1, 0.0));
    r.remove_watcher(2);
    // (a removed watcher is sent nothing; a packet from it is dropped)
    let mut out = Out::default();
    r.receive_watcher(2, &WatchAck { watcher: 2, acks: [ALL_TICKS; MAX_SLOTS] }.bytes(2), 1.0, &mut out);
    for tick in 0..120 {
        let now = f64::from(tick) * TICK_MS + 1.0;
        for s in 0..2 {
            let t = u32::try_from(tick).unwrap() + INPUT_DELAY + 1;
            let acks = [t; MAX_SLOTS];
            let h = InputHeader { slot: s as u8, first: t, count: 1, stamp: 0, acks, seq: tick as u8 };
            r.receive(s, &input_packet(&h, 2, &[input(s, t)]), now, &mut out);
        }
        r.pump(now, &mut out);
    }
    assert!(out.watchers.iter().all(|(w, _)| *w != 2));
    assert!(out.watchers.iter().any(|(w, _)| *w == 3));
    // (a watch ack naming another watcher, or of another match's slots, is dropped: watcher 0 never acknowledged)
    r.receive_watcher(0, &WatchAck { watcher: 1, acks: [50; MAX_SLOTS] }.bytes(2), 2100.0, &mut out);
    r.receive_watcher(0, &WatchAck { watcher: 0, acks: [50; MAX_SLOTS] }.bytes(3), 2100.0, &mut out);
    // (a match under way: its streams from INPUT_DELAY are no longer all kept once every watcher acknowledged them)
    for w in [0, 1, 3] {
        r.receive_watcher(w, &WatchAck { watcher: w as u8, acks: [100; MAX_SLOTS] }.bytes(2), 2100.0, &mut out);
    }
    r.pump(2100.0, &mut out);
    assert!(!r.add_watcher(2, 2100.0), "a watcher joins at the start");
    // (a player's packet of the watch-ack type is no input of its slot)
    let before = r.kept(0);
    r.receive(0, &WatchAck { watcher: 0, acks: [0; MAX_SLOTS] }.bytes(2), 2101.0, &mut out);
    assert_eq!(r.kept(0), before);
}
