//! A match's referee: the one place that owns the match's tick clock and rules every human
//! slot's input stream. It runs in the hosting player's net thread or on a relay; it reads a packet's type, slot and
//! ticks and never what an input means ([`crate::match_wire`] has the packets). Sans-IO: the clock is passed in (ms
//! of a clock that only runs forward) and what it sends goes to a [`RefereeOut`].
//!
//! Deviation: the port's own netcode, the rule of DEADLINE and FAR_AHEAD; the build ran dedicated servers.

use std::collections::{BTreeMap, VecDeque};

use crate::match_wire::{
    ALL_TICKS, CHECKSUM_BYTES, CLOCK_MS, DEADLINE, FAR_AHEAD, INPUT_BYTES, INPUT_DELAY, InputHeader, MAX_PACKET,
    MAX_RUN, MAX_SLOTS, MSG_CHECKSUM, MSG_INPUT, MSG_WATCH_ACK, NO_END, NO_STAMP, RESUME_MS, RULED_HEADER, RUN_HEADER,
    RuledHeader, RunHeader, SILENT_MS, TICK_MS, WatchAck, WireInput, max_runs, packet_fits, packet_inputs,
};

/// Where a referee's packets go (`RefereeOptions.send` / `onSilent`).
pub trait RefereeOut {
    /// A packet to the peer of `slot`.
    fn send(&mut self, slot: usize, bytes: &[u8]);
    /// News of the peer of `slot` (see [`SlotNews`]), each once in its turn.
    fn news(&mut self, slot: usize, n: SlotNews);
    /// A packet to watcher `watcher` ([`Referee::add_watcher`]). An owner without watchers sends none.
    fn send_watcher(&mut self, watcher: usize, bytes: &[u8]) {
        let _ = (watcher, bytes);
    }
    /// The watcher sent nothing for RESUME_MS: the referee dropped it; its owner tells it and closes its link.
    fn watcher_gone(&mut self, watcher: usize) {
        let _ = watcher;
    }
}

/// The most watchers of a match: the build's spectator limit (`lobby_rules::MAX_SPECTATORS`).
pub const MAX_WATCHERS: usize = 4;

/// What a referee tells of a slot's peer. Deviation: the port's own rule; the build has no way back into a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotNews {
    /// It has sent nothing for SILENT_MS, or has taken nothing for that long (its acknowledgement of a stream in the
    /// match trails the ruled line by more than [`BEHIND_TICKS`]): its ticks go on being ruled as substitutions and
    /// the streams it lacks are kept for it; its owner tells the others.
    Away,
    /// An away peer sends again and has taken the streams up to BEHIND_TICKS of the ruled line.
    Back,
    /// It has sent nothing for RESUME_MS, or trails a stream by more than [`GONE_TICKS`]: its owner takes it out of
    /// the match. Nothing more is told of it.
    Gone,
}

/// The most ruled packets a burst sends to one peer catching up after it was away, in a match of up to four slots
/// (each holds a run of MAX_RUN inputs or more): at 8 a peer back from 19 s away (about 1140 ticks) has every stream
/// within a few round trips. A burst goes when the peer's acknowledgements moved since the last one, else once a
/// CLOCK_MS (a deaf peer is sent a burst a CLOCK_MS, not one a pump). Deviation: the port's own bound.
pub const CATCH_UP_PACKETS: usize = 8;

/// The most ruled packets a burst sends in a match of `slots` slots: [`CATCH_UP_PACKETS`] up to four slots (its run
/// budget, catch_up_packets x [`max_runs`], 64 as it always was), and in a bigger match a packet per run of a send:
/// the oldest run of each stream and as many of the gaps', as at four.
/// Deviation: the port's own bound.
pub const fn catch_up_packets(slots: usize) -> usize {
    if max_runs(slots) > CATCH_UP_PACKETS { max_runs(slots) } else { CATCH_UP_PACKETS }
}
/// A peer catching up is sent the ticks up to this many past what it has of a stream (a game keeps no more than 600
/// ticks that came ahead of its line, mvs-net session.rs EARLY_TICKS). Deviation: the port's own bound.
pub const CATCH_UP_AHEAD: u32 = 512;

/// A slot away for this many ticks is gone (`Math.ceil(RESUME_MS / TICK_MS)`). Deviation: the port's own rule.
pub const GONE_TICKS: u32 = 1200;
const _: () = assert!(GONE_TICKS as f64 >= RESUME_MS / TICK_MS && (GONE_TICKS - 1) as f64 <= RESUME_MS / TICK_MS);

/// A peer whose acknowledgement of a stream still in the match trails that stream's ruled line by more ticks than
/// this takes nothing the referee sends: it is away as one that sends nothing (`Math.ceil(SILENT_MS / TICK_MS)`).
/// Deviation: the port's own bound.
pub const BEHIND_TICKS: u32 = 300;
const _: () = assert!(BEHIND_TICKS as f64 >= SILENT_MS / TICK_MS && (BEHIND_TICKS - 1) as f64 <= SILENT_MS / TICK_MS);

/// A ruled tick not acknowledged by a peer is sent it again once this long (ms) has passed since it was last sent, while
/// no round trip of the peer's is known yet. Deviation: the port's own bound.
pub const RESEND_FIRST_MS: f64 = 200.0;
/// Added to a peer's resend timeout past its round trip and four times its spread: a peer acknowledges once a frame
/// (one tick), so its acknowledgement may wait that long past a packet's arrival. Deviation: the port's own bound.
pub const RESEND_MARGIN_MS: f64 = TICK_MS;

/// A ruled tick is sent a healthy peer again with the next ticks of its stream, while not acknowledged: a run starts this
/// many ticks before the first never sent, so one lost packet costs nothing (the peer's prediction limit is shorter than
/// a resend timeout's round trip). A peer losing packets (within [`LOSSY_MS`] of a resend timeout passing or a hole
/// in its own packets' sequence, or [`LOSSY_FIRST_MS`] of its first) is sent every tick it has not acknowledged (MAX_RUN at the
/// most) with the next ticks of the stream, as the oracle sent every peer at every pump: with eight streams a peer that
/// loses one packet in twenty loses two in a row of some stream about once a second, and each such pair would cost it a
/// resend timeout's wait. Deviation: the port's own rule.
pub const REPEAT_TICKS: u32 = 1;
/// How long (ms) a peer counts as losing packets after a resend timeout passed or a packet of its own went missing.
/// Deviation: the port's own bound.
pub const LOSSY_MS: f64 = 5000.0;
/// How long (ms) a peer counts as losing packets after its first input packet (and while none of its round trips is
/// known): nothing is known of its ways yet. Deviation: the port's own bound.
pub const LOSSY_FIRST_MS: f64 = 300.0;
/// An input packet's sequence byte this far past the last one's or more is taken as an older packet come late, not as
/// packets lost between them. Deviation: the port's own bound.
pub const SEQ_LATE: u8 = 128;

/// One tick of a stream as sent a reader: when it first and last went, and whether its acknowledgement is a round trip
/// sample (not when it went again past a resend timeout: which of its sends came back is not known).
#[derive(Clone, Copy, Debug)]
struct Went {
    first: f64,
    last: f64,
    sample: bool,
}

/// What a healthy reader was sent of one slot's ruled stream: each ruled tick goes soon after it is ruled and with its
/// stream's next ([`REPEAT_TICKS`]), and again only when the reader has not acknowledged it within its resend timeout
/// ([`Reader::resend_ms`]).
#[derive(Clone, Debug, Default)]
struct Paced {
    /// The first tick never sent.
    upto: u32,
    /// Per tick from `base` to `upto`: how it went.
    base: u32,
    sent: VecDeque<Went>,
    /// When a run carrying the stream's end last went (none: NEG_INFINITY).
    end_at: f64,
}

impl Paced {
    fn new(tick: u32) -> Paced {
        Paced { upto: tick, base: tick, sent: VecDeque::new(), end_at: f64::NEG_INFINITY }
    }

    /// Ticks before `from` forgotten (acknowledged or no longer kept).
    fn trim(&mut self, from: u32) {
        while self.base < from && self.sent.pop_front().is_some() {
            self.base += 1;
        }
        if self.sent.is_empty() || self.base > from {
            self.base = self.base.max(from);
        }
        if self.upto < self.base {
            (self.upto, self.base) = (self.base, self.base);
            self.sent.clear();
        }
    }

    /// Ticks `first .. first + count` sent at `now`; `sample`: their acknowledgement stays a round trip sample (a
    /// tick's first send or its repeat, not a resend past the timeout).
    fn mark(&mut self, first: u32, count: u32, now: f64, sample: bool) {
        for t in first..first + count {
            if t < self.base {
                continue;
            }
            let i = (t - self.base) as usize;
            if let Some(w) = self.sent.get_mut(i) {
                (w.last, w.sample) = (now, w.sample && sample);
            } else {
                while self.sent.len() < i {
                    self.sent.push_back(Went { first: now, last: now, sample: false });
                }
                self.sent.push_back(Went { first: now, last: now, sample });
            }
        }
        self.upto = self.upto.max(first + count);
    }

    /// How tick `t` went.
    fn went(&self, t: u32) -> Option<Went> {
        t.checked_sub(self.base).and_then(|i| self.sent.get(i as usize)).copied()
    }
}

/// One human slot's stream as ruled.
#[derive(Clone, Debug)]
struct Slot {
    slot: usize,
    /// The first tick not ruled yet.
    next: u32,
    /// The first tick of the ruled stream's live window (the oldest some peer still in the match has not
    /// acknowledged).
    base: u32,
    /// Ticks base .. next - 1: the input as its peer sent it, `None` a substitution.
    ruled: VecDeque<Option<WireInput>>,
    /// Ticks INPUT_DELAY .. base - 1 ([`Archive`]).
    archive: Archive,
    /// Inputs that came for ticks from next on, by tick.
    pending: BTreeMap<u32, WireInput>,
    /// The tick its stream ends at (its player left), NO_END.
    end: u32,
}

/// A slot's ruled ticks before its live window, kept for a watcher that joins a watchable match under way
/// ([`Referee::keep_streams`]), which runs it from tick 0. Run-length while that is the smaller (a stick held still,
/// no input), one ruling a tick once the runs would take more (a stick that jitters changes its float32 axes every
/// tick): at most [`ARCHIVE_TICK_BYTES`] a tick, ~10 MB a slot for a 2 hour match.
/// Deviation: the port's own; the build's spectators joined at the match's start.
#[derive(Clone, Debug)]
enum Archive {
    /// Not kept: a match no watcher can join.
    Off,
    /// Each entry the tick a ruling starts at and the ruling, which holds up to the next entry's tick (the last's up
    /// to the live window).
    Runs(Vec<(u32, Option<WireInput>)>),
    /// The ruling of each tick from INPUT_DELAY on.
    Raw(Vec<Option<WireInput>>),
}

/// The bytes of a run of [`Archive::Runs`] and of a tick of [`Archive::Raw`].
const ARCHIVE_RUN_BYTES: usize = std::mem::size_of::<(u32, Option<WireInput>)>();
pub const ARCHIVE_TICK_BYTES: usize = std::mem::size_of::<Option<WireInput>>();
/// How often (ticks) [`Archive::Runs`] is judged against [`Archive::Raw`]: ten seconds of a match.
const ARCHIVE_JUDGE: usize = 600;

impl Archive {
    fn at(&self, t: u32) -> Option<Option<&WireInput>> {
        match self {
            Archive::Off => None,
            Archive::Runs(v) => {
                let i = v.partition_point(|e| e.0 <= t).checked_sub(1)?;
                Some(v[i].1.as_ref())
            }
            Archive::Raw(v) => v.get(t.checked_sub(INPUT_DELAY)? as usize).map(Option::as_ref),
        }
    }

    /// Tick `t` (the next after what it holds) ruled `i`.
    fn push(&mut self, t: u32, i: Option<WireInput>) {
        match self {
            Archive::Off => {}
            Archive::Runs(v) => {
                if v.last().is_none_or(|e| e.1 != i) {
                    v.push((t, i));
                }
                // (the runs take more than the ticks would, judged every ARCHIVE_JUDGE ticks: the ticks from here on)
                let ticks = (t + 1 - INPUT_DELAY) as usize;
                if ticks.is_multiple_of(ARCHIVE_JUDGE) && v.len() * ARCHIVE_RUN_BYTES > ticks * ARCHIVE_TICK_BYTES {
                    let mut raw = Vec::with_capacity(ticks);
                    for (k, e) in v.iter().enumerate() {
                        let upto = v.get(k + 1).map_or(t + 1, |n| n.0);
                        raw.extend(std::iter::repeat_n(e.1, (upto - e.0) as usize));
                    }
                    *self = Archive::Raw(raw);
                }
            }
            Archive::Raw(v) => v.push(i),
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Archive::Off => 0,
            Archive::Runs(v) => v.len() * ARCHIVE_RUN_BYTES,
            Archive::Raw(v) => v.len() * ARCHIVE_TICK_BYTES,
        }
    }
}

impl Slot {
    /// Ruled tick `t` (None: not ruled yet, before INPUT_DELAY, or before the live window of a match that keeps no
    /// archive); the inner None a substitution.
    fn ruled_at(&self, t: u32) -> Option<Option<&WireInput>> {
        if t >= self.next || t < INPUT_DELAY {
            return None;
        }
        if t >= self.base {
            return self.ruled.get((t - self.base) as usize).map(Option::as_ref);
        }
        self.archive.at(t)
    }

    /// The live window's ticks before `from` into the archive.
    fn keep_before(&mut self, from: u32) {
        while self.base < from {
            let Some(i) = self.ruled.pop_front() else { break };
            self.archive.push(self.base, i);
            self.base += 1;
        }
    }
}

/// A reader of the ruled streams: a human slot's peer, or a watcher. What it has, what it was sent and how its way
/// goes.
#[derive(Clone, Debug)]
struct Reader {
    /// What it has of each slot's ruled stream, by slot of the match.
    acks: Vec<u32>,
    /// Its newest clock stamp (-1: none yet; a watcher sends none) and when that came.
    stamp: i64,
    stamp_at: f64,
    /// The sequence byte of its newest input packet.
    seq: u8,
    /// When it was last heard from, when it was last sent a packet.
    heard: f64,
    sent_at: f64,
    /// Away (a peer: told away) and not back yet.
    away: bool,
    /// Told gone: no more news of it, and nothing more is kept for it.
    gone: bool,
    /// Was away and still lacks more than two runs of a stream: it is sent bursts of up to catch_up_packets.
    catch_up: bool,
    /// Catching up: per slot the tick its runs of the last burst reached.
    pushed: Vec<u32>,
    /// When its last burst went, and its acknowledgements then.
    burst_at: f64,
    burst_acks: Vec<u32>,
    /// What it was sent of each slot's ruled stream, by slot of the match.
    paced: Vec<Paced>,
    /// Its round trip (ms; NaN: not known yet) and its spread, from the ticks it acknowledged that were sent once.
    srtt: f64,
    rttvar: f64,
    /// Until when it counts as losing packets ([`LOSSY_MS`]).
    lossy_until: f64,
}

/// Where a reader's packets go.
#[derive(Clone, Copy, Debug)]
enum To {
    /// The peer of a slot.
    Peer(usize),
    /// A watcher.
    Watcher(usize),
}

fn put(out: &mut dyn RefereeOut, to: To, bytes: &[u8]) {
    match to {
        To::Peer(s) => out.send(s, bytes),
        To::Watcher(w) => out.send_watcher(w, bytes),
    }
}

/// `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 { f + 1.0 } else { f }
}

/// One match's referee (`Referee`).
#[derive(Clone, Debug)]
pub struct Referee {
    slots: Vec<Slot>,
    /// The peer of each of `slots`, by the same index.
    peers: Vec<Reader>,
    /// By watcher index ([`MAX_WATCHERS`]): the watchers.
    watchers: Vec<Option<Reader>>,
    /// The index in `slots` of each slot's, by slot of the match: its length is the match's slot count.
    by_slot: Vec<Option<usize>>,
    /// A tick was ruled since the last pump.
    fresh: bool,
    /// The match's tick 0, in ms of the caller's clock.
    tick0: f64,
    /// Its streams are kept whole ([`Referee::keep_streams`]): watchers can be added.
    keep: bool,
}

impl Reader {
    /// A reader of a match of `n` slots that has nothing yet, heard from at `heard`.
    fn new(n: usize, heard: f64) -> Reader {
        Reader {
            acks: vec![INPUT_DELAY; n],
            stamp: -1,
            seq: 0,
            stamp_at: 0.0,
            heard,
            sent_at: f64::NEG_INFINITY,
            away: false,
            gone: false,
            catch_up: false,
            pushed: vec![0; n],
            burst_at: f64::NEG_INFINITY,
            burst_acks: vec![INPUT_DELAY; n],
            paced: vec![Paced::new(INPUT_DELAY); n],
            srtt: f64::NAN,
            lossy_until: f64::NEG_INFINITY,
            rttvar: 0.0,
        }
    }

    /// A round trip sample (ms) into its smoothed round trip and spread (RFC 6298's gains).
    fn round_trip(&mut self, ms: f64) {
        if self.srtt.is_nan() {
            (self.srtt, self.rttvar) = (ms, ms / 2.0);
        } else {
            self.rttvar = 0.75 * self.rttvar + 0.25 * (self.srtt - ms).abs();
            self.srtt = 0.875 * self.srtt + 0.125 * ms;
        }
    }

    /// Its acknowledgements of a packet (`ack` by slot of the match): each only goes forward, ALL_TICKS the whole
    /// stream of a slot that left; the newest send of a tick it now acknowledges that went once is its round trip's
    /// sample.
    fn take_acks(&mut self, slots: &[Slot], ack: impl Fn(usize) -> u32, now: f64) {
        let mut newest: Option<f64> = None;
        for y in slots {
            let (ys, a) = (y.slot, ack(y.slot));
            let most = if a == ALL_TICKS && y.end != NO_END { ALL_TICKS } else { a.min(y.next) };
            if most > self.acks[ys] {
                self.acks[ys] = most;
                if most != ALL_TICKS
                    && let Some(w) = self.paced[ys].went(most - 1).filter(|w| w.sample)
                {
                    newest = Some(newest.map_or(w.first, |n: f64| n.max(w.first)));
                }
            }
        }
        if let Some(at) = newest {
            self.round_trip(now - at);
        }
    }

    /// Whether its acknowledgement of a stream still in the match trails its ruled line by more than `ticks`.
    fn behind(&self, slots: &[Slot], ticks: u32) -> bool {
        slots.iter().any(|y| y.end == NO_END && i64::from(y.next) - i64::from(self.acks[y.slot]) > i64::from(ticks))
    }

    /// Whether it counts as losing packets at `now`.
    fn losing(&self, now: f64) -> bool {
        now < self.lossy_until || self.srtt.is_nan()
    }

    /// Its resend timeout (ms): its round trip, four times its spread (a tick at the least) and
    /// [`RESEND_MARGIN_MS`]; [`RESEND_FIRST_MS`] while no round trip is known.
    fn resend_ms(&self) -> f64 {
        if self.srtt.is_nan() {
            RESEND_FIRST_MS
        } else {
            self.srtt + (4.0 * self.rttvar).max(TICK_MS) + RESEND_MARGIN_MS
        }
    }

    /// Whether a pump sends it a packet now: an away reader on the CLOCK_MS beat, and a burst when it is heard from
    /// and its acknowledgements moved (not at each newly ruled tick, which it is not taking); a healthy one every pump,
    /// which sends it what was ruled since and what its resend timeout let go.
    fn due(&self, fresh: bool, now: f64) -> bool {
        let due = if self.away {
            now - self.heard < CLOCK_MS && self.acks != self.burst_acks
        } else {
            !self.catch_up || fresh
        };
        due || now - self.sent_at >= CLOCK_MS
    }
}

/// The ruled streams as a pump sends them: the referee's slots, the match's slot count and its tick 0.
struct Lines<'a> {
    slots: &'a [Slot],
    n: usize,
    tick0: f64,
}

impl Referee {
    /// `new Referee({ humans, tick0 })`: the match's slot count `slots` (its bots' among them: the length of its
    /// peers' input headers; [`MAX_SLOTS`] at the most, more is taken as that), the human slots of the match (bots are
    /// not ruled: every peer thinks them alike; a slot past the match's or named twice is passed over) and the match's
    /// tick 0 in ms of the clock every later call passes.
    pub fn new(slots: usize, humans: &[usize], tick0: f64) -> Referee {
        let n = slots.min(MAX_SLOTS);
        let mut r = Referee {
            slots: Vec::new(),
            peers: Vec::new(),
            watchers: vec![None; MAX_WATCHERS],
            by_slot: vec![None; n],
            fresh: false,
            tick0,
            keep: false,
        };
        for &s in humans {
            if s >= n || r.by_slot[s].is_some() {
                continue;
            }
            // Nothing is read from a device for the first ticks: they are empty inputs on every peer, and not ruled.
            r.by_slot[s] = Some(r.slots.len());
            r.slots.push(Slot {
                slot: s,
                next: INPUT_DELAY,
                base: INPUT_DELAY,
                ruled: VecDeque::new(),
                archive: Archive::Off,
                pending: BTreeMap::new(),
                end: NO_END,
            });
            r.peers.push(Reader::new(n, tick0));
        }
        r
    }

    /// (the port's own) The match is watchable (a lobby's): every slot's whole ruled stream is kept from here on, so
    /// that a watcher can join it under way ([`Referee::add_watcher`]). Called before tick 0; a referee that keeps
    /// none takes no watcher.
    pub fn keep_streams(&mut self) {
        for y in &mut self.slots {
            if matches!(y.archive, Archive::Off) {
                y.archive = Archive::Runs(Vec::new());
            }
        }
        self.keep = true;
    }

    /// (the port's own) Every human's stream ends at its ruled line (the match is over for its players): what is
    /// ruled stays for the watchers, which the pump goes on sending it until each has it ([`Referee::watched_out`]).
    pub fn close(&mut self, now: f64) {
        for y in 0..self.by_slot.len() {
            self.left(y, now);
        }
    }

    /// (the port's own) No watcher lacks any of a stream that has ended: every watcher has had every ended stream to
    /// its end (none watching: true).
    pub fn watched_out(&self) -> bool {
        self.watchers.iter().flatten().all(|x| self.slots.iter().all(|y| y.end == NO_END || x.acks[y.slot] >= y.end))
    }

    /// The match's slot count (what its packets are checked against: [`packet_fits`]).
    pub fn match_slots(&self) -> usize {
        self.by_slot.len()
    }

    /// `receive`: a packet from the peer of `slot` (the link vouches for the sender; a packet that names another slot
    /// is dropped). A checksum is passed on to the others at once, and to every watcher.
    pub fn receive(&mut self, slot: usize, bytes: &[u8], now: f64, out: &mut dyn RefereeOut) {
        let Some(xi) = self.by_slot.get(slot).copied().flatten() else { return };
        let n = self.match_slots();
        if self.slots[xi].end != NO_END
            || !packet_fits(bytes, n)
            || bytes[0] == MSG_WATCH_ACK
            || usize::from(bytes[1]) != slot
        {
            return;
        }
        self.peers[xi].heard = now;
        if bytes[0] == MSG_CHECKSUM {
            // (passed on unchanged to the others)
            for (yi, y) in self.slots.iter().enumerate() {
                if yi != xi && y.end == NO_END {
                    out.send(y.slot, &bytes[..CHECKSUM_BYTES]);
                }
            }
            for (w, r) in self.watchers.iter().enumerate() {
                if r.is_some() {
                    out.send_watcher(w, &bytes[..CHECKSUM_BYTES]);
                }
            }
            return;
        }
        if bytes[0] != MSG_INPUT {
            return;
        }
        let Some(h) = InputHeader::read(bytes, n) else { return };
        let x = &mut self.peers[xi];
        // (a peer first heard from counts as losing packets a while: nothing is known of its ways yet)
        if x.stamp < 0 {
            x.lossy_until = now + LOSSY_FIRST_MS;
        } else {
            // (a hole in its packets' sequence: its way up lost one, this one's way down most likely loses too; one
            // that comes late is no news and leaves the newest as it was)
            let past = h.seq.wrapping_sub(x.seq);
            if past > 1 && past < SEQ_LATE {
                x.lossy_until = now + LOSSY_MS;
            }
        }
        if x.stamp < 0 || h.seq.wrapping_sub(x.seq) < SEQ_LATE {
            x.seq = h.seq;
        }
        x.stamp = i64::from(h.stamp);
        x.stamp_at = now;
        x.take_acks(&self.slots, |s| h.acks[s], now);
        // (heard from and taking again: back, and told away once more if it stops again)
        let x = &self.peers[xi];
        if x.away && !x.gone && !x.behind(&self.slots, BEHIND_TICKS) {
            self.peers[xi].away = false;
            out.news(slot, SlotNews::Back);
        }
        // Lateness is judged by the clock at the input's arrival: what came due meanwhile is ruled first.
        let tick = self.tick(now);
        self.due(xi, tick);
        for (k, i) in packet_inputs(bytes, n).iter().enumerate() {
            let t = i64::from(h.first) + k as i64;
            let x = &mut self.slots[xi];
            // (already ruled: it came too late, or twice; or far ahead of the clock)
            if t < i64::from(x.next) || t > tick + i64::from(FAR_AHEAD) {
                continue;
            }
            let Ok(t) = u32::try_from(t) else { continue };
            x.pending.entry(t).or_insert(*i);
        }
        self.take(xi);
    }

    /// `pump`: rules the ticks that came due and sends each peer and watcher what it lacks; called at least every
    /// TICK_MS (a late call rules what came due meanwhile). The peers are sent before the watchers.
    pub fn pump(&mut self, now: f64, out: &mut dyn RefereeOut) {
        let tick = self.tick(now);
        for xi in 0..self.slots.len() {
            self.due(xi, tick);
            let x = &self.peers[xi];
            if self.slots[xi].end != NO_END || x.gone {
                continue;
            }
            let quiet = now - x.heard;
            if quiet >= RESUME_MS || x.behind(&self.slots, GONE_TICKS) {
                let x = &mut self.peers[xi];
                (x.gone, x.away, x.catch_up) = (true, false, false);
                out.news(self.slots[xi].slot, SlotNews::Gone);
            } else if !x.away && (quiet >= SILENT_MS || x.behind(&self.slots, BEHIND_TICKS)) {
                let x = &mut self.peers[xi];
                (x.away, x.catch_up) = (true, true);
                out.news(self.slots[xi].slot, SlotNews::Away);
            }
        }
        // Deviation: the port's own rule. A watcher, as a peer, is away (sent bursts to catch up, nobody told) when it
        // has sent nothing for SILENT_MS or trails a stream by more than BEHIND_TICKS (one that joined a match under
        // way at once), and dropped (its owner closes its link) at RESUME_MS. It is never dropped for trailing: the
        // whole streams are kept, and it holds back nothing of the peers'.
        for w in 0..self.watchers.len() {
            let Some(x) = &self.watchers[w] else { continue };
            let quiet = now - x.heard;
            if quiet >= RESUME_MS {
                self.watchers[w] = None;
                out.watcher_gone(w);
            } else if !x.away && (quiet >= SILENT_MS || x.behind(&self.slots, BEHIND_TICKS)) {
                let x = self.watchers[w].as_mut().expect("a watcher");
                (x.away, x.catch_up) = (true, true);
            }
        }
        let lines = Lines { slots: &self.slots, n: self.by_slot.len(), tick0: self.tick0 };
        for (xi, x) in self.peers.iter_mut().enumerate() {
            // Deviation: a gone peer is sent nothing, not even the CLOCK_MS beat (the referee's own rule before paced
            // sends sent it one): the referee gave it up, its owner tells the match it left, and a packet to it would
            // be read by no session.
            if lines.slots[xi].end == NO_END && !x.gone && x.due(self.fresh, now) {
                lines.send_to(x, To::Peer(lines.slots[xi].slot), now, out);
            }
        }
        for (w, x) in self.watchers.iter_mut().enumerate() {
            if let Some(x) = x.as_mut().filter(|x| x.due(self.fresh, now)) {
                lines.send_to(x, To::Watcher(w), now, out);
            }
        }
        self.fresh = false;
        self.forget();
    }

    /// `left`: the slot's player left: its stream ends at the ruled line, empty inputs from there on, for every peer
    /// alike. It sends nothing; the next pump tells the others.
    pub fn left(&mut self, slot: usize, now: f64) {
        let Some(xi) = self.by_slot.get(slot).copied().flatten() else { return };
        if self.slots[xi].end != NO_END {
            return;
        }
        let tick = self.tick(now);
        self.due(xi, tick);
        let x = &mut self.slots[xi];
        x.end = x.next;
        x.pending.clear();
        self.fresh = true;
        // (its peer gets nothing more, and what it has not acknowledged is kept for it no more)
        self.forget();
    }

    /// A watcher (a spectator: it sends no input and is never ruled) takes every slot's ruled stream from tick
    /// [`INPUT_DELAY`] on, paced as a healthy peer's, and the peers' checksums. False when the referee keeps no
    /// streams ([`Referee::keep_streams`]), [`MAX_WATCHERS`] watch or `watcher` already does (a `watcher` of
    /// [`MAX_WATCHERS`] or more). Its acknowledgements never hold back what the peers are sent.
    /// Deviation: the port's own spectating; the build's spectators were clients of its dedicated server, and joined
    /// at the match's start. A watcher added to a match under way is sent the whole streams from INPUT_DELAY on in
    /// bursts, as a peer back from away ([`CATCH_UP_PACKETS`], paced by its acknowledgements), and runs the match
    /// from tick 0.
    pub fn add_watcher(&mut self, watcher: usize, now: f64) -> bool {
        if !self.keep || self.watchers.get(watcher).is_none_or(Option::is_some) {
            return false;
        }
        let mut x = Reader::new(self.match_slots(), now.max(self.tick0));
        // (one added under way lacks the streams from their start: bursts from its first pump, as a peer back from
        // away, never every tick ruled at once)
        if self.slots.iter().any(|y| y.next > INPUT_DELAY) {
            (x.away, x.catch_up) = (true, true);
        }
        self.watchers[watcher] = Some(x);
        true
    }

    /// A packet from `watcher` (its [`crate::match_wire::MSG_WATCH_ACK`]; anything else is dropped, and one that names
    /// another watcher).
    pub fn receive_watcher(&mut self, watcher: usize, bytes: &[u8], now: f64, out: &mut dyn RefereeOut) {
        let _ = out;
        if let Some(ack) = WatchAck::read(bytes, self.match_slots())
            && usize::from(ack.watcher) == watcher
        {
            self.take_watch_ack(watcher, &ack, now);
        }
    }

    /// A ticket's relay seats spectators in arrival order. The packet names the lobby's index, which may differ.
    /// Only the sender's seat on this relay (`watcher`) gets its acknowledgements.
    pub fn receive_ticket_watcher(&mut self, watcher: usize, bytes: &[u8], now: f64) {
        if let Some(ack) = WatchAck::read(bytes, self.match_slots())
            && usize::from(ack.watcher) < MAX_WATCHERS
        {
            self.take_watch_ack(watcher, &ack, now);
        }
    }

    fn take_watch_ack(&mut self, watcher: usize, ack: &WatchAck, now: f64) {
        let Some(x) = self.watchers.get_mut(watcher).and_then(Option::as_mut) else { return };
        x.heard = now;
        x.take_acks(&self.slots, |s| ack.acks[s], now);
        if x.away && !x.behind(&self.slots, BEHIND_TICKS) {
            x.away = false;
        }
    }

    /// The watcher left (or its link is gone): nothing more is sent it.
    pub fn remove_watcher(&mut self, watcher: usize) {
        if let Some(w) = self.watchers.get_mut(watcher) {
            *w = None;
        }
        self.forget();
    }

    /// Whether `watcher` watches (added and not removed nor dropped).
    pub fn watching(&self, watcher: usize) -> bool {
        self.watchers.get(watcher).is_some_and(Option::is_some)
    }

    /// `tick`: the referee's tick of the match at `now` (below 0 before tick 0).
    pub fn tick(&self, now: f64) -> i64 {
        // (Math.floor of a finite ms count: far inside i64)
        #[allow(clippy::cast_possible_truncation, reason = "a floored ms count of the match's clock")]
        let t = ((now - self.tick0) / TICK_MS).floor() as i64;
        t
    }

    // The slot's ticks whose deadline has passed: the inputs that are in, substitutions for the rest.
    fn due(&mut self, xi: usize, tick: i64) {
        self.take(xi);
        while self.slots[xi].end == NO_END && i64::from(self.slots[xi].next) < tick - i64::from(DEADLINE) {
            let x = &mut self.slots[xi];
            let i = x.pending.remove(&x.next);
            x.ruled.push_back(i);
            x.next += 1;
            self.fresh = true;
            self.take(xi);
        }
    }

    // The inputs that are in from the slot's next tick on, in order.
    fn take(&mut self, xi: usize) {
        let x = &mut self.slots[xi];
        while x.end == NO_END {
            let Some(i) = x.pending.remove(&x.next) else { break };
            x.ruled.push_back(Some(i));
            x.next += 1;
            self.fresh = true;
        }
    }

    /// Whether the referee counts the slot's peer as losing packets at `now` (its sends carry more again; for
    /// readouts and tests).
    pub fn losing(&self, slot: usize, now: f64) -> bool {
        self.by_slot.get(slot).copied().flatten().is_some_and(|i| self.peers[i].losing(now))
    }

    /// `kept`: the ticks of the slot's ruled stream's live window (for readouts and tests).
    pub fn kept(&self, slot: usize) -> usize {
        self.by_slot.get(slot).copied().flatten().map_or(0, |i| self.slots[i].ruled.len())
    }

    /// The bytes the ruled streams take, the live windows and the archives behind them (for readouts and tests).
    pub fn stream_bytes(&self) -> usize {
        self.slots.iter().map(|y| y.archive.bytes() + y.ruled.len() * ARCHIVE_TICK_BYTES).sum()
    }

    // Of each slot's ruled stream the live window keeps what some peer still in the match has not acknowledged, for
    // an away peer too (it may come back); not for a gone one (its owner takes it out). What is before it goes to the
    // archive: the whole stream is kept for a watcher.
    fn forget(&mut self) {
        for yi in 0..self.slots.len() {
            let mut least = self.slots[yi].next;
            let ys = self.slots[yi].slot;
            for xi in 0..self.slots.len() {
                if self.slots[xi].end == NO_END && !self.peers[xi].gone {
                    least = least.min(self.peers[xi].acks[ys]);
                }
            }
            self.slots[yi].keep_before(least);
        }
    }
}

impl Lines<'_> {
    // A reader's packets: per slot the oldest ticks it lacks (MAX_RUN of them) and the newest, with the slot's end; the
    // header's clock and the echo of the reader's stamp in each. They go in as few packets as hold them: max_runs runs
    // and MAX_PACKET bytes each at the most. An away reader not heard from within CLOCK_MS gets one
    // packet of the oldest runs alone. A reader catching up after it was away (heard from again within CLOCK_MS) gets
    // no newest of a stream it lacks more of: a burst (catch_up_packets) of the ticks after the oldest when its
    // acknowledgements moved since the last burst or CLOCK_MS has passed, the oldest runs alone between bursts.
    fn send_to(&self, x: &mut Reader, to: To, now: f64, out: &mut dyn RefereeOut) {
        if !x.away && !x.catch_up {
            self.send_paced(x, to, now, out);
            return;
        }
        // (slot index, first tick, count)
        let mut runs: Vec<(usize, u32, u32)> = Vec::new();
        // (per slot index: the first tick after its oldest run, its next)
        let mut gaps: Vec<(usize, u32, u32)> = Vec::new();
        let max_run = MAX_RUN as u32;
        let max_runs = max_runs(self.n);
        let burst_packets = catch_up_packets(self.n);
        let unheard = x.away && now - x.heard >= CLOCK_MS;
        let catching = x.catch_up && !x.gone && !unheard;
        let burst = catching && (x.acks != x.burst_acks || now - x.burst_at >= CLOCK_MS);
        // (it lacks more than two runs of a stream)
        let mut far = false;
        for (yi, y) in self.slots.iter().enumerate() {
            let a = x.acks[y.slot];
            if a == ALL_TICKS {
                continue;
            }
            let from = a;
            if from >= y.next && y.end == NO_END {
                continue;
            }
            let count = max_run.min(y.next.saturating_sub(from));
            runs.push((yi, from, count));
            if y.next - from > max_run {
                far |= y.next - from > 2 * max_run;
                let newest = (from + max_run).max(y.next - max_run);
                if (catching || unheard) && newest > from + max_run {
                    if burst {
                        gaps.push((yi, from + max_run, y.next));
                    }
                } else if !unheard {
                    runs.push((yi, newest, y.next - newest));
                }
            }
        }
        if x.catch_up && !x.away && !far {
            x.catch_up = false;
        }
        let mut most = if unheard { 1 } else { usize::MAX };
        let regular = runs.len();
        if !gaps.is_empty() {
            x.burst_at = now;
            x.burst_acks.clone_from(&x.acks);
            // (the gaps' runs, a run of each slot in turn, each slot's from where the last pump's stopped (none came
            // back yet) up to CATCH_UP_AHEAD ticks past what the reader has, then from the gap's start again; a packet
            // holds max_runs runs at the most)
            most = burst_packets;
            let mut at: Vec<(usize, u32, u32)> = gaps
                .iter()
                .map(|&(yi, lo, newest)| {
                    let hi = newest.min(lo - max_run + CATCH_UP_AHEAD);
                    let p = x.pushed[self.slots[yi].slot];
                    (yi, if p > lo && p < hi { p } else { lo }, hi)
                })
                .collect();
            while at.iter().any(|g| g.1 < g.2) && runs.len() < burst_packets * max_runs {
                for g in &mut at {
                    if g.1 < g.2 {
                        let count = max_run.min(g.2 - g.1);
                        runs.push((g.0, g.1, count));
                        g.1 += count;
                    }
                }
            }
        }
        self.send_runs(x, to, now, &runs, regular, most, out);
        // (what went counts as sent, as resent: no round trip sample, and a resend only past the timeout)
        for &(yi, first, count) in &runs {
            let y = &self.slots[yi];
            let from = x.acks[y.slot];
            let p = &mut x.paced[y.slot];
            p.trim(from);
            p.mark(first, count, now, false);
            if y.end != NO_END {
                p.end_at = now;
            }
        }
    }

    // A healthy reader's packets: per slot what was ruled since it was last sent that stream (MAX_RUN ticks a run, from
    // REPEAT_TICKS before it; for a reader losing packets from the oldest it has not acknowledged, MAX_RUN ticks back
    // at the most), and the oldest ticks it has not acknowledged when they were last sent [`Reader::resend_ms`] ago or
    // more (one run); a stream that ended, a run with its end when the end has not gone or went that long ago. A packet
    // that goes to a reader losing packets also carries, of each stream with nothing new, the ticks first sent it
    // within the last tick. Nothing to send: a packet of no runs once CLOCK_MS has passed since the last (the clock and
    // the stamp's echo). Every carrier's owner pumps after each packet it takes and on its beat: a ruled tick goes out
    // at the pump that ruled it.
    fn send_paced(&self, x: &mut Reader, to: To, now: f64, out: &mut dyn RefereeOut) {
        let max_run = MAX_RUN as u32;
        let resend = x.resend_ms();
        let losing = x.losing(now);
        let mut lossy = false;
        let mut runs: Vec<(usize, u32, u32)> = Vec::new();
        // (the runs that ride on a packet that goes anyway)
        let mut riders: Vec<(usize, u32, u32)> = Vec::new();
        for (yi, y) in self.slots.iter().enumerate() {
            let (ys, next, end) = (y.slot, y.next, y.end);
            let a = x.acks[ys];
            if a == ALL_TICKS {
                continue;
            }
            let from = a;
            let p = &mut x.paced[ys];
            p.trim(from);
            let had = runs.len();
            // (the oldest it lacks, sent long enough ago)
            let mut resent = from;
            if from < p.upto && p.went(from).is_none_or(|w| now - w.last >= resend) {
                let count = max_run.min(p.upto - from);
                runs.push((yi, from, count));
                p.mark(from, count, now, false);
                resent = from + count;
                // (a tick sent before and not acknowledged in time: lost, or its acknowledgement was)
                if p.went(from).is_some_and(|w| w.first < now) {
                    lossy = true;
                }
            }
            // (what was ruled since, from the last ticks sent before it that are not acknowledged nor resent now)
            let mut start = if losing {
                resent.max(next.saturating_sub(max_run)).min(p.upto)
            } else {
                p.upto.saturating_sub(REPEAT_TICKS).max(resent)
            };
            // (a reader losing packets: with no new tick of the stream, the ticks first sent it within the last tick
            // go again in each packet, so a lost one comes with the next packet of any stream)
            let mut window = p.upto;
            while losing && window > resent && p.went(window - 1).is_some_and(|w| now - w.first < TICK_MS) {
                window -= 1;
            }
            if p.upto >= next && window < p.upto {
                riders.push((yi, window, p.upto - window));
            }
            while start < next && p.upto < next {
                let count = max_run.min(next - start);
                runs.push((yi, start, count));
                p.mark(start, count, now, true);
                start += count;
            }
            if end != NO_END {
                if runs.len() == had && now - p.end_at >= resend {
                    runs.push((yi, from, max_run.min(next.saturating_sub(from))));
                }
                if runs.len() > had {
                    p.end_at = now;
                }
            }
        }
        if lossy {
            x.lossy_until = now + LOSSY_MS;
        }
        if !runs.is_empty() {
            for &(yi, first, count) in &riders {
                x.paced[self.slots[yi].slot].mark(first, count, now, true);
            }
            runs.extend(riders);
        }
        if runs.is_empty() && now - x.sent_at < CLOCK_MS {
            return;
        }
        let regular = runs.len();
        self.send_runs(x, to, now, &runs, regular, usize::MAX, out);
    }

    // The runs as packets to the reader: as few as hold them, max_runs runs and MAX_PACKET bytes each at the most,
    // `most` packets at the most; the runs from `regular` on are a burst's (`pushed`).
    #[allow(clippy::too_many_arguments, reason = "the reader, its way and the runs of one send")]
    fn send_runs(
        &self,
        x: &mut Reader,
        to: To,
        now: f64,
        runs: &[(usize, u32, u32)],
        regular: usize,
        most: usize,
        out: &mut dyn RefereeOut,
    ) {
        let max_runs = max_runs(self.n);
        let mut packets = 0;
        let mut pushed = x.pushed.clone();
        let mut msg = vec![0u8; MAX_PACKET];
        // (held NO_STAMP: no stamp of the reader's has come yet; a watcher's never does)
        #[allow(clippy::cast_possible_truncation, reason = "Math.round of the referee's ms clock into an i32 field")]
        let clock = js_round(now - self.tick0) as i32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0 ..= NO_STAMP - 1")]
        let held =
            if x.stamp < 0 { NO_STAMP } else { js_round(now - x.stamp_at).clamp(0.0, f64::from(NO_STAMP - 1)) as u16 };
        RuledHeader { runs: 0, clock, stamp: u32::try_from(x.stamp).unwrap_or(u32::MAX), held }.write(&mut msg);
        let (mut at, mut n) = (RULED_HEADER, 0u8);
        for r in 0..=runs.len() {
            let run = runs.get(r);
            let (mut inputs, mut mask) = (0usize, 0u32);
            if let Some(&(yi, first, count)) = run {
                let y = &self.slots[yi];
                for k in 0..count {
                    if y.ruled_at(first + k).is_some_and(|i| i.is_some()) {
                        inputs += 1;
                    } else {
                        mask |= 1 << k;
                    }
                }
            }
            // (the packet so far, when it is the last or the next run does not fit in it)
            if run.is_none() || at + RUN_HEADER + inputs * INPUT_BYTES > MAX_PACKET || usize::from(n) == max_runs {
                msg[1] = n;
                put(out, to, &msg[..at]);
                at = RULED_HEADER;
                n = 0;
                packets += 1;
            }
            let Some(&(yi, first, count)) = run else { break };
            if packets == most {
                break;
            }
            let y = &self.slots[yi];
            RunHeader { slot: y.slot as u8, first, count: count as u8, mask, end: y.end }.write(&mut msg[at..]);
            at += RUN_HEADER;
            for k in 0..count {
                if let Some(Some(i)) = y.ruled_at(first + k) {
                    msg[at..at + INPUT_BYTES].copy_from_slice(i);
                    at += INPUT_BYTES;
                }
            }
            n += 1;
            if r >= regular {
                pushed[y.slot] = first + count;
            }
        }
        if regular < runs.len() {
            x.pushed = pushed;
        }
        x.sent_at = now;
    }
}
