//! The referee's watchers (spectators): each takes every slot's ruled stream in order and the peers' checksums, one
//! added to a match under way is sent the streams from their start paced by its acknowledgements, a silent one is
//! dropped, and none changes a byte of what the peers are sent.

use std::collections::BTreeMap;

use mvs_protocol::match_wire::{
    ALL_TICKS, Checksum, INPUT_DELAY, InputHeader, MAX_SLOTS, MSG_CHECKSUM, MSG_RULED, TICK_MS, WatchAck, WireInput,
    input_packet, runs,
};
use mvs_protocol::referee::{
    ARCHIVE_TICK_BYTES, CATCH_UP_AHEAD, MAX_WATCHERS, Referee, RefereeOut, SlotNews, catch_up_packets,
};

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
    /// By watcher: the most packets one call sent it, the furthest a tick sent it was past its acknowledgement then,
    /// and the tick of the call by which it had every stream up to the peers' (None: never).
    most_packets: Vec<usize>,
    most_ahead: Vec<u32>,
    level_at: Vec<Option<i64>>,
    /// The bytes the referee's streams took at the end.
    stream_bytes: usize,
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
    run_joined(watchers, &vec![0; watchers.len()], ticks, frozen_from)
}

/// As `run`, each watcher added at its tick of `joins` (0: before the first).
fn run_joined(watchers: &[Option<u32>], joins: &[i64], ticks: i64, frozen_from: Option<i64>) -> Run {
    let mut r = Referee::new(SLOTS, &HUMANS, 0.0);
    r.keep_streams();
    for (w, _) in joins.iter().enumerate().take(watchers.len()).filter(|(_, j)| **j == 0) {
        assert!(r.add_watcher(w, 0.0));
    }
    let mut most_packets = vec![0; watchers.len()];
    let mut most_ahead = vec![0; watchers.len()];
    let mut level_at = vec![None; watchers.len()];
    let mut peers = vec![Streams::new(SLOTS); HUMANS.len()];
    let mut ws = vec![Streams::new(SLOTS); watchers.len()];
    // (by watcher: the acks it has, by tick)
    let mut ack_hist: Vec<Vec<[u32; MAX_SLOTS]>> = vec![Vec::new(); watchers.len()];
    let mut peers_sent = Vec::new();
    let (mut gone, mut kept_most) = (Vec::new(), 0);
    let mut seq = 0u8;
    for tick in 0..ticks {
        let now = tick as f64 * TICK_MS + 1.0;
        for (w, &j) in joins.iter().enumerate() {
            if j > 0 && j == tick {
                assert!(r.add_watcher(w, now), "a watcher joins a match under way");
            }
        }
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
            if tick < joins[w] {
                continue;
            }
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
        for w in 0..watchers.len() {
            let acks = ws[w].acks(&HUMANS);
            let sent: Vec<&Vec<u8>> = out.watchers.iter().filter(|(x, _)| *x == w).map(|(_, b)| b).collect();
            most_packets[w] = most_packets[w].max(sent.iter().filter(|b| b[0] == MSG_RULED).count());
            for b in sent.iter().filter(|b| b[0] == MSG_RULED) {
                for run in runs(b) {
                    let last = run.head.first + u32::from(run.head.count);
                    most_ahead[w] = most_ahead[w].max(last.saturating_sub(acks[usize::from(run.head.slot)]));
                }
            }
        }
        for (w, b) in &out.watchers {
            ws[*w].take(b);
        }
        for (w, at) in level_at.iter_mut().enumerate() {
            if at.is_none() && tick > joins[w] && HUMANS.iter().all(|&s| ws[w].next(s) + 2 >= peers[0].next(s)) {
                *at = Some(tick);
            }
        }
        gone.extend(out.gone.iter().map(|&w| (w, tick)));
        kept_most = kept_most.max(r.kept(0));
        peers_sent.push(out.peers);
    }
    Run {
        peers_sent,
        peers,
        watchers: ws,
        gone,
        kept_most,
        most_packets,
        most_ahead,
        level_at,
        stream_bytes: r.stream_bytes(),
    }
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

/// A watcher whose acknowledgements stop moving is never dropped for trailing (it sends: it is heard), while the
/// peers are sent the same and the live window is the peers' alone; one that never sends is dropped as silent at
/// RESUME_MS.
#[test]
fn a_slow_watcher_is_kept_and_never_delays_the_peers() {
    let none = run(&[], 1500, None);
    let slow = run(&[Some(0)], 1500, Some(100));
    assert_eq!(none.peers_sent, slow.peers_sent);
    assert!(slow.gone.is_empty(), "dropped: {:?}", slow.gone);
    assert_eq!(slow.kept_most, none.kept_most, "the live window is the peers'");
    // (one that never sends is dropped as silent at RESUME_MS)
    let deaf = run(&[None], 1300, None);
    assert_eq!(deaf.gone.len(), 1);
}

/// A watcher added at tick 1200 of a match is sent every slot's stream from INPUT_DELAY on, in order, and has it all
/// within a few dozen ticks; its bursts are paced by its acknowledgements: a burst of catch_up_packets at the most a
/// call, never more than CATCH_UP_AHEAD past what it has; one that acknowledges every 12th tick takes longer. The
/// peers are sent the same as with none.
#[test]
fn a_watcher_added_under_way_gets_the_streams_from_their_start() {
    let none = run(&[], 1800, None);
    let late = run_joined(&[Some(0), Some(12)], &[1200, 1200], 1800, None);
    assert_eq!(none.peers_sent, late.peers_sent);
    assert!(late.gone.is_empty(), "dropped: {:?}", late.gone);
    for (w, s) in late.watchers.iter().enumerate() {
        for &h in &HUMANS {
            let n = s.have[h].len().min(late.peers[0].have[h].len());
            assert!(n > 1790, "watcher {w} slot {h}: {n} ticks");
            assert_eq!(s.have[h][..n], late.peers[0].have[h][..n], "watcher {w} slot {h}");
        }
        assert!(late.most_packets[w] <= catch_up_packets(SLOTS), "watcher {w}: {} packets", late.most_packets[w]);
        assert!(late.most_ahead[w] <= CATCH_UP_AHEAD + 32, "watcher {w}: {} ahead", late.most_ahead[w]);
    }
    let (fast, slow) = (late.level_at[0].expect("level"), late.level_at[1].expect("level"));
    assert!(fast - 1200 < 60, "level at {fast}");
    assert!(slow > fast, "the slower acknowledgements: level at {slow}, {fast}");
    // (the whole streams of 1800 ticks of two slots, each input different: the archive a ruling a tick)
    assert!(late.stream_bytes <= 2 * (1800 + 4) * ARCHIVE_TICK_BYTES, "{} bytes", late.stream_bytes);
}

/// A watcher added early (tick 200, every stream under BEHIND_TICKS of it) is sent bursts from its first pump as one
/// added later, never every tick ruled at once.
#[test]
fn a_watcher_added_early_gets_bursts() {
    let late = run_joined(&[Some(0)], &[200], 600, None);
    assert!(late.most_packets[0] <= catch_up_packets(SLOTS), "{} packets", late.most_packets[0]);
    assert!(late.most_ahead[0] <= CATCH_UP_AHEAD + 32, "{} ahead", late.most_ahead[0]);
    assert!(late.level_at[0].expect("level") - 200 < 60);
}

/// A match over for its players (close) keeps sending a watcher that joined near its end the rest of the streams,
/// up to their ends; then it has watched them out.
#[test]
fn a_closed_match_sends_its_watchers_the_streams_to_their_ends() {
    let mut r = Referee::new(SLOTS, &HUMANS, 0.0);
    r.keep_streams();
    let mut w = Streams::new(SLOTS);
    let mut tick = 0u32;
    let mut out = Out::default();
    let step = |r: &mut Referee, tick: u32, out: &mut Out, w: &mut Streams| {
        let now = f64::from(tick) * TICK_MS + 1.0;
        if r.watching(0) {
            r.receive_watcher(0, &WatchAck { watcher: 0, acks: w.acks(&HUMANS) }.bytes(SLOTS), now, out);
        }
        r.pump(now, out);
        for (_, b) in out.watchers.drain(..) {
            w.take(&b);
        }
        out.peers.clear();
    };
    while tick < 1500 {
        let now = f64::from(tick) * TICK_MS + 1.0;
        if tick == 1450 {
            assert!(r.add_watcher(0, now));
        }
        for &s in &HUMANS {
            let t = tick + INPUT_DELAY + 1;
            let h = InputHeader { slot: s as u8, first: t, count: 1, stamp: 0, acks: [t; MAX_SLOTS], seq: tick as u8 };
            r.receive(s, &input_packet(&h, SLOTS, &[input(s, t)]), now, &mut out);
        }
        step(&mut r, tick, &mut out, &mut w);
        tick += 1;
    }
    r.close(f64::from(tick) * TICK_MS + 1.0);
    assert!(!r.watched_out(), "the watcher lacks most of the streams");
    let closed_at = tick;
    while !r.watched_out() && tick < closed_at + 600 {
        step(&mut r, tick, &mut out, &mut w);
        tick += 1;
    }
    assert!(r.watched_out(), "watched out by {tick}");
    assert!(tick - closed_at < 120, "in {} ticks", tick - closed_at);
    for &s in &HUMANS {
        assert!(w.have[s].len() >= 1490, "slot {s}: {} ticks", w.have[s].len());
    }
}

/// The kept streams' size, two slots of a 2-hour match: one input held for 30 ticks at a time is a run per 30 ticks;
/// every input different (a stick that jitters) a ruling a tick, never more; a match that keeps none (not
/// watchable) keeps its live window alone.
#[test]
fn the_kept_streams_take_the_smaller_of_runs_and_ticks() {
    let ticks = 2 * 3600 * 60;
    let window = 2 * 200 * ARCHIVE_TICK_BYTES;
    let held = kept_bytes(ticks, 30, true);
    let entry = std::mem::size_of::<(u32, Option<WireInput>)>();
    assert!(held <= (2 * ticks as usize / 30 + 4) * entry + window, "{held} bytes");
    let jitter = kept_bytes(ticks, 1, true);
    assert!(jitter <= 2 * ticks as usize * ARCHIVE_TICK_BYTES + window, "{jitter} bytes");
    eprintln!("2 hours, 2 slots: {held} bytes held 30 ticks, {jitter} bytes a change a tick");
    assert!(kept_bytes(ticks / 8, 1, false) <= window, "a match that keeps none");
}

/// The bytes a 2-slot referee keeps after `ticks` of inputs that change every `every` ticks.
fn kept_bytes(ticks: u32, every: u32, keep: bool) -> usize {
    let mut r = Referee::new(2, &[0, 1], 0.0);
    if keep {
        r.keep_streams();
    }
    let mut out = Out::default();
    for tick in 0..ticks {
        let now = f64::from(tick) * TICK_MS + 1.0;
        for s in 0..2 {
            let t = tick + INPUT_DELAY + 1;
            let mut i = [0u8; 22];
            i[..4].copy_from_slice(&(t / every).to_le_bytes());
            let h = InputHeader { slot: s as u8, first: t, count: 1, stamp: 0, acks: [t; MAX_SLOTS], seq: tick as u8 };
            r.receive(s, &input_packet(&h, 2, &[i]), now, &mut out);
        }
        if tick % 60 == 0 {
            r.pump(now, &mut out);
            out = Out::default();
        }
    }
    r.pump(f64::from(ticks) * TICK_MS + 1.0, &mut out);
    r.stream_bytes()
}

/// The watchers' limit and the calls' rules.
#[test]
fn add_and_remove_keep_their_limits() {
    let mut r = Referee::new(2, &[0, 1], 0.0);
    assert!(!r.add_watcher(0, 0.0), "a referee that keeps no streams takes no watcher");
    r.keep_streams();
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
    // (a match under way: its streams are kept whole, a watcher joins it all the same)
    for w in [0, 1, 3] {
        r.receive_watcher(w, &WatchAck { watcher: w as u8, acks: [100; MAX_SLOTS] }.bytes(2), 2100.0, &mut out);
    }
    r.pump(2100.0, &mut out);
    assert!(r.add_watcher(2, 2100.0), "a watcher joins a match under way");
    // (a player's packet of the watch-ack type is no input of its slot)
    let before = r.kept(0);
    r.receive(0, &WatchAck { watcher: 0, acks: [0; MAX_SLOTS] }.bytes(2), 2101.0, &mut out);
    assert_eq!(r.kept(0), before);
}
