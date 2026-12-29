//! A match's path end to end (online plan v4 section 5): an mvs-relay on 127.0.0.1 running the real host cores (the
//! relay server's, which measure), each player a net service signed in to it by its own relay client, under 50 ms
//! of delay each way (a round trip over `path::NEAR_MS`), and to Epic by a memory backend (5 ms each way). The core
//! sends path.peers, the games ping each other and report, pm.path names a player, the match goes through that
//! player's app: its referee rules both ways over Epic, tells the core who went silent, is told who left and the
//! end. Held Epic delivery stands for the referee's app cut off: back within RESUME_MS it rules on; past it the
//! match ends on every page. Near players and a player without Epic are never measured: the relay referees.
//! A spectator is sent such a match's streams over Epic to their ends, from its start or joined late; one without
//! Epic leaves the match to the relay, or does not join one that a player's app referees.
//! Real sockets and the wall clock, but for the 20 s far players wait in the queue, which the relay's clock skips.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use indexmap::IndexSet;
use serde_json::{Value, json};

use mvs_net::backend::memory::{MemoryBackend, MemoryNet, MemoryNetOptions};
use mvs_net::backend::{Ask, Backend, BackendEvent, BackendKind, Channel, Listed, Presence, RelayMode};
use mvs_net::link::relay::key::RelayKey;
use mvs_net::link::relay::{ClientOptions, NetFaults, RelayClient};
use mvs_net::service::api::{DirectOptions, NetEvent, NetRequest, SessionTarget};
use mvs_net::service::page::PageId;
use mvs_net::service::{NetService, ServiceConfig, ServiceOptions};
use mvs_protocol::match_server::{OPEN_WAIT_MS, is_ticket};
use mvs_protocol::match_wire::{
    INPUT_BYTES, INPUT_DELAY, MAX_SLOTS, MSG_INPUT, MSG_RULED, NO_END, RESUME_MS, SILENT_MS, WatchAck, input_header,
    runs,
};
use mvs_protocol::pairing::PAIR_ANY_AFTER_MS;
use mvs_protocol::relay_wire::is_host_id;
use mvs_protocol::version::PROTOCOL;
use mvs_relay::server::{Options, start_relay};

/// A relay on 127.0.0.1 on a thread of its own (it runs to the test's end): its address.
fn relay() -> String {
    let (address, stop) = relay_to_stop();
    std::mem::forget(stop);
    address
}

/// A relay as [`relay`]'s, gone (its connections cut, nothing said) once the sender is used or dropped.
fn relay_to_stop() -> (String, mpsc::Sender<()>) {
    relay_on(None)
}

/// Milliseconds a relay's clock is ahead of the wall's: a wait on that clock alone passes at once.
type Skip = Arc<AtomicU32>;

/// A relay as [`relay_to_stop`]'s, its clock `skip` ahead when one is given.
fn relay_on(skip: Option<Skip>) -> (String, mpsc::Sender<()>) {
    let (tx, rx) = mpsc::channel();
    let (stop, stopped) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        let local = tokio::task::LocalSet::new();
        rt.block_on(local.run_until(async move {
            let mut o = Options { host: "127.0.0.1".into(), ..Options::default() };
            if let Some(skip) = skip {
                let t0 = Instant::now();
                o.now = Some(Rc::new(move || ms(t0) + f64::from(skip.load(Ordering::SeqCst))));
                // (a link is not silent for the time skipped)
                o.limits.silent_ms += PAIR_ANY_AFTER_MS;
            }
            let r = start_relay(o).expect("a relay");
            let _ = tx.send(r.port);
            while stopped.try_recv() == Err(mpsc::TryRecvError::Empty) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }));
    });
    let port = rx.recv_timeout(Duration::from_secs(10)).expect("the relay's port");
    (format!("127.0.0.1:{port}"), stop)
}

/// A way to `to` (TCP alone) that takes `delay` each way and, once frozen, takes everything and passes nothing on: its
/// address.
fn way_to(to: &str, delay: Duration, frozen: &Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address").to_string();
    let (to, frozen) = (to.to_string(), frozen.clone());
    std::thread::spawn(move || {
        for c in listener.incoming().map_while(Result::ok) {
            let Ok(s) = TcpStream::connect(&to) else { continue };
            pass_on(c.try_clone().expect("a socket"), s.try_clone().expect("a socket"), delay, frozen.clone());
            pass_on(s, c, delay, frozen.clone());
        }
    });
    address
}

/// One direction of a way: what `from` says goes to `to`, `delay` later.
fn pass_on(mut from: TcpStream, mut to: TcpStream, delay: Duration, frozen: Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel::<(Instant, Vec<u8>)>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            if !frozen.load(Ordering::SeqCst) && tx.send((Instant::now() + delay, buf[..n].to_vec())).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        for (at, bytes) in rx {
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            if to.write_all(&bytes).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    });
}

/// A memory Epic backend whose delivery can be held both ways: while held, nothing it is sent goes and nothing for
/// it is taken (it waits on the net, taken in a burst after). While muted, what it is sent is dropped and what comes
/// for it is taken.
struct Holdable {
    b: MemoryBackend,
    held: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
}

impl Backend for Holdable {
    fn me(&self) -> &str {
        self.b.me()
    }
    fn kind(&self) -> BackendKind {
        self.b.kind()
    }
    fn create_lobby(&mut self, bucket: &str, max: u32, listed: Option<Listed>) -> Ask {
        self.b.create_lobby(bucket, max, listed)
    }
    fn host_lobby(&mut self, bucket: &str, max: u32, listed: Option<Listed>) -> Option<Ask> {
        self.b.host_lobby(bucket, max, listed)
    }
    fn search_lobbies(&mut self, bucket: &str, limit: u32, full: bool) -> Ask {
        self.b.search_lobbies(bucket, limit, full)
    }
    fn set_listed(&mut self, id: &str, listed: Option<Listed>) -> Ask {
        self.b.set_listed(id, listed)
    }
    fn join_lobby(&mut self, id: &str) -> Ask {
        self.b.join_lobby(id)
    }
    fn leave_lobby(&mut self, id: &str) -> Ask {
        self.b.leave_lobby(id)
    }
    fn kick(&mut self, lobby: &str, member: &str) {
        self.b.kick(lobby, member);
    }
    fn send(&mut self, to: &str, channel: Channel, bytes: &[u8]) -> bool {
        if self.held.load(Ordering::SeqCst) || self.muted.load(Ordering::SeqCst) {
            return true;
        }
        self.b.send(to, channel, bytes)
    }
    fn close_peer(&mut self, peer: &str) {
        self.b.close_peer(peer);
    }
    fn relayed(&self, peer: &str) -> Option<bool> {
        self.b.relayed(peer)
    }
    fn linked_peers(&self) -> Vec<String> {
        self.b.linked_peers()
    }
    fn set_relay_mode(&mut self, mode: RelayMode) -> Result<(), String> {
        self.b.set_relay_mode(mode)
    }
    fn set_accept(&mut self, ids: IndexSet<String>) {
        self.b.set_accept(ids);
    }
    fn invite(&mut self, to: &str, payload: &str) -> Ask {
        self.b.invite(to, payload)
    }
    fn presence(&mut self) -> Option<&mut dyn Presence> {
        self.b.presence()
    }
    fn poll(&mut self, now: f64) -> Option<BackendEvent> {
        if self.held.load(Ordering::SeqCst) {
            return None;
        }
        self.b.poll(now)
    }
    fn next_due(&self) -> Option<f64> {
        self.b.next_due()
    }
    fn shutdown(&mut self) -> Ask {
        self.b.shutdown()
    }
}

/// A spectator's game: the ruled ticks it has of the match's two streams, acknowledged every 50 ms (as its session
/// does each step).
struct Watch {
    index: u8,
    /// The page's events looked at.
    seen: usize,
    /// By slot, the next tick it lacks, and its stream's end.
    have: [u32; 2],
    end: [u32; 2],
    acked: f64,
}

impl Watch {
    fn new(index: u8) -> Watch {
        Watch { index, seen: 0, have: [INPUT_DELAY; 2], end: [NO_END; 2], acked: 0.0 }
    }

    /// The new packets taken: true when its acknowledgements are due.
    fn take(&mut self, events: &[NetEvent], now: f64) -> bool {
        for e in &events[self.seen..] {
            let NetEvent::Packets { packets, .. } = e else { continue };
            for run in packets.iter().filter(|b| b[0] == MSG_RULED).flat_map(|b| runs(b)) {
                let s = usize::from(run.head.slot);
                if run.head.first <= self.have[s] {
                    self.have[s] = self.have[s].max(run.head.first + u32::from(run.head.count));
                }
                self.end[s] = self.end[s].min(run.head.end);
            }
        }
        self.seen = events.len();
        let due = now - self.acked >= 50.0;
        if due {
            self.acked = now;
        }
        due
    }

    fn ack(&self) -> Vec<u8> {
        let mut ack = WatchAck { watcher: self.index, ..WatchAck::default() };
        ack.acks[..2].copy_from_slice(&self.have);
        ack.bytes(2)
    }

    /// The slot's stream had to its end, when that has come.
    fn whole(&self, s: usize) -> bool {
        self.end[s] == NO_END || self.have[s] >= self.end[s]
    }
}

/// One player: its service, its page, the page's events, the messages taken, its ids, its Epic hold, its log.
struct P {
    svc: NetService,
    page: PageId,
    me: String,
    epic: Option<String>,
    name: String,
    events: Vec<NetEvent>,
    taken: Vec<bool>,
    held: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<String>>>,
    /// A spectator given its match.
    watch: Option<Watch>,
    /// Its relay's, where the queue's wait is to be skipped.
    skip: Option<Skip>,
}

impl P {
    /// A player on the relay (`delay_ms` each way) and, with `epic`, on the memory Epic as that id.
    fn new(address: &str, net: &MemoryNet, name: &str, epic: Option<&str>, delay_ms: f64, epoch: Instant) -> P {
        P::listing(address, &[], net, name, epic, delay_ms, epoch)
    }
    /// [`P::new`] with a list of the servers its matches may be played on, each near it.
    fn listing(
        address: &str,
        servers: &[&str],
        net: &MemoryNet,
        name: &str,
        epic: Option<&str>,
        delay_ms: f64,
        epoch: Instant,
    ) -> P {
        let now = ms(epoch);
        let log = Arc::new(Mutex::new(Vec::new()));
        let lines = log.clone();
        let sink: Box<dyn FnMut(&str) + Send> = Box::new(move |l: &str| {
            lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(l.to_string());
        });
        let mut svc = NetService::new(ServiceOptions { epoch, log: Some(sink), ..ServiceOptions::default() }, now);
        // (the player's one key, as every relay link of the program has it)
        let key_file = key_file();
        let key = RelayKey::load(&key_file).expect("a key");
        let direct = DirectOptions { key_file, product: "mvs-test".into(), version: "0".into(), loopback: true };
        svc.set_direct(Some(direct));
        let match_servers = (!servers.is_empty()).then(|| servers.iter().map(|s| (*s).to_string()).collect());
        svc.configure(ServiceConfig { relay: Some(address.to_string()), match_servers, ..Default::default() }, now);
        let mut o = ClientOptions::new("mvs-test 0", epoch);
        o.faults = NetFaults { delay_ms, ..NetFaults::default() };
        let c = RelayClient::connect(address, &key, &o).expect("signed in to the relay");
        let me = Backend::me(&c).to_string();
        svc.start_backend(BackendKind::Relay, Box::new(c), now);
        let held = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        if let Some(id) = epic {
            let b = Holdable { b: net.player(Some(id), BackendKind::Epic), held: held.clone(), muted: muted.clone() };
            svc.start_backend(BackendKind::Epic, Box::new(b), now);
        }
        let page = svc.open_page(now);
        P {
            svc,
            page,
            me,
            epic: epic.map(str::to_string),
            name: name.to_string(),
            events: Vec::new(),
            taken: Vec::new(),
            held,
            muted,
            log,
            watch: None,
            skip: None,
        }
    }
    fn post(&mut self, m: NetRequest, epoch: Instant) {
        self.svc.take(self.page, m, ms(epoch));
    }
    fn say(&mut self, t: &str, body: Value, epoch: Instant) {
        let mut m = body;
        if t == "hello" {
            m["proto"] = json!(PROTOCOL);
            m["app"] = json!("test");
            m["name"] = json!(self.name);
        }
        if t == "lobby.enter" || t == "lobby.join" {
            m["compat"] = json!("ctest.1");
        }
        m["t"] = json!(t);
        self.post(NetRequest::Msg(m.to_string()), epoch);
    }
    fn msgs(&self) -> Vec<(usize, Value)> {
        self.events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                NetEvent::Msg(t) => serde_json::from_str(t).ok().map(|v| (i, v)),
                _ => None,
            })
            .collect()
    }
    fn has(&self, t: &str, test: impl Fn(&Value) -> bool) -> bool {
        self.msgs().iter().any(|(i, m)| !self.taken.get(*i).copied().unwrap_or(false) && m["t"] == t && test(m))
    }
    fn next(&mut self, t: &str) -> Value {
        let (i, m) = self
            .msgs()
            .into_iter()
            .find(|(i, m)| !self.taken.get(*i).copied().unwrap_or(false) && m["t"] == t)
            .unwrap_or_else(|| panic!("no {t} message"));
        if self.taken.len() <= i {
            self.taken.resize(i + 1, false);
        }
        self.taken[i] = true;
        m
    }
    fn packets(&self) -> usize {
        self.events.iter().filter(|e| matches!(e, NetEvent::Packets { .. })).count()
    }
    fn logged(&self, part: &str) -> bool {
        self.log.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|l| l.contains(part))
    }
}

/// A key file of a player's own in the temp folder.
fn key_file() -> std::path::PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("mvs-path-referee-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir.join(format!("{}.key", N.fetch_add(1, Ordering::SeqCst)))
}

fn ms(epoch: Instant) -> f64 {
    epoch.elapsed().as_secs_f64() * 1000.0
}

/// Pumps every player (and the memory Epic) for `ms` of wall time.
fn pump(ps: &mut [P], net: &MemoryNet, epoch: Instant, for_ms: f64) {
    let end = ms(epoch) + for_ms;
    while ms(epoch) < end {
        step(ps, net, epoch);
    }
}

fn step(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    net.pump(ms(epoch));
    for p in ps.iter_mut() {
        let now = ms(epoch);
        p.svc.pump(now);
        let page = p.page;
        p.events.extend(p.svc.events(page));
        if let Some(w) = p.watch.as_mut()
            && w.take(&p.events, now)
        {
            let ack = w.ack();
            p.svc.take(page, NetRequest::Send(ack), now);
        }
    }
    std::thread::sleep(Duration::from_millis(1));
}

/// Pumps until `cond` (at most `within` ms).
fn until(ps: &mut [P], net: &MemoryNet, epoch: Instant, within: f64, what: &str, cond: impl Fn(&[P]) -> bool) {
    let end = ms(epoch) + within;
    while !cond(ps) {
        assert!(ms(epoch) < end, "in time: {what}: {:?} / {:?}", ps[0].msgs(), ps[1].msgs());
        step(ps, net, epoch);
    }
}

/// An input packet of `slot` at `tick` acknowledging every ruled tick (netproc_relay.rs input).
/// (its matches are 1v1s: two slots)
fn input(slot: u8, tick: u32, mark: u8) -> Vec<u8> {
    let n = 2;
    let mut p = vec![0u8; input_header(n) + INPUT_BYTES];
    p[0] = MSG_INPUT;
    p[1] = slot;
    p[2..6].copy_from_slice(&tick.to_le_bytes());
    for k in 0..n {
        p[11 + 4 * k..15 + 4 * k].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
    }
    p[6] = 1;
    let last = p.len() - 1;
    p[last] = mark;
    p
}

/// Two players: far from the relay (50 ms each way) unless `near`, the second on Epic unless `no_epic`.
fn two(near: bool, no_epic: bool) -> (Vec<P>, MemoryNet, Instant) {
    let skip = Skip::default();
    let (address, stop) = relay_on(Some(skip.clone()));
    std::mem::forget(stop);
    let epoch = Instant::now();
    let net = MemoryNet::new(MemoryNetOptions { delay_ms: 5.0, ..Default::default() }, ms(epoch));
    let delay = if near { 0.0 } else { 50.0 };
    let mut ps = vec![
        P::new(&address, &net, "Velma", Some("e0"), delay, epoch),
        P::new(&address, &net, "Fred", (!no_epic).then_some("e1"), delay, epoch),
    ];
    ps.iter_mut().for_each(|p| p.skip = Some(skip.clone()));
    // (the hello carries the round trip to the relay: measured first)
    pump(&mut ps, &net, epoch, 2500.0);
    (ps, net, epoch)
}

fn open_queue(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    for p in ps.iter_mut() {
        p.post(NetRequest::Open(SessionTarget::Queue), epoch);
    }
    until(ps, net, epoch, 5000.0, "server", |ps| ps.iter().all(|p| p.has("server", |_| true)));
    for p in ps.iter_mut() {
        p.say("hello", json!({}), epoch);
    }
    until(ps, net, epoch, 5000.0, "welcome", |ps| ps.iter().all(|p| p.has("welcome", |_| true)));
}

/// Both players into one 1v1 of the relay's queue, to its queue.found.
fn queue_to_pm(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    open_queue(ps, net, epoch);
    for (i, p) in ps.iter_mut().enumerate() {
        let draw = 7919 * (u32::try_from(i).expect("a player") + 1);
        let join = json!({ "modes": ["1v1"], "character": "shaggy", "skin": "", "compat": "ctest.1", "draw": draw });
        p.say("queue.join", join, epoch);
    }
    // (players far from every server: anyone goes with anyone from 20 s, which pass once both wait. Players near one
    // are found at once, and a skip after that would end the waits of their pre-match)
    if let Some(skip) = ps[0].skip.clone() {
        until(ps, net, epoch, 5000.0, "both in the queue", |ps| ps.iter().all(|p| p.has("queue.state", |_| true)));
        assert!(!ps.iter().any(|p| p.has("queue.found", |_| true)), "found before the wait skipped");
        skip.store(PAIR_ANY_AFTER_MS as u32, Ordering::SeqCst);
    }
    until(ps, net, epoch, 25000.0, "queue.found", |ps| ps.iter().all(|p| p.has("queue.found", |_| true)));
}

/// A custom lobby of the first player's on the relay, the second in it by its code, to its pm.begin.
fn custom_to_pm(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    custom_lobby(ps, net, epoch);
    start(ps, net, epoch);
}

/// A custom lobby of the first player's on the relay, the second in it by its code: the code.
fn custom_lobby(ps: &mut [P], net: &MemoryNet, epoch: Instant) -> String {
    lobby_with_fighters(ps, net, epoch, [json!([]), json!([])])
}

fn lobby_with_fighters(ps: &mut [P], net: &MemoryNet, epoch: Instant, fighters: [Value; 2]) -> String {
    ps[0].post(NetRequest::Open(SessionTarget::Host), epoch);
    until(ps, net, epoch, 5000.0, "the host's server message", |ps| ps[0].has("server", |_| true));
    let code = ps[0]
        .events
        .iter()
        .find_map(|e| match e {
            NetEvent::Opened { code, .. } => Some(code.clone()),
            _ => None,
        })
        .expect("opened");
    ps[0].say("hello", json!({}), epoch);
    until(ps, net, epoch, 5000.0, "welcome", |ps| ps[0].has("welcome", |_| true));
    ps[0].say("lobby.enter", json!({ "fighters": fighters[0] }), epoch);
    until(ps, net, epoch, 5000.0, "the host's lobby.state", |ps| ps[0].has("lobby.state", |_| true));
    ps[1].post(NetRequest::Open(SessionTarget::Join(code.clone())), epoch);
    until(ps, net, epoch, 5000.0, "the guest's server message", |ps| ps[1].has("server", |_| true));
    ps[1].say("hello", json!({}), epoch);
    until(ps, net, epoch, 5000.0, "the guest's welcome", |ps| ps[1].has("welcome", |_| true));
    ps[1].say("lobby.join", json!({ "lobby": &code, "fighters": fighters[1] }), epoch);
    until(ps, net, epoch, 5000.0, "the guest in the lobby", |ps| ps[1].has("lobby.state", |m| m["ev"] == "started"));
    let g = ps[1].me.clone();
    until(ps, net, epoch, 5000.0, "the guest in the core's lobby", |ps| {
        ps[0].msgs().iter().any(|(_, m)| m["t"] == "lobby.state" && m["data"].to_string().contains(&g))
    });
    ps[0].say("lobby.setTeamStyle", json!({ "style": 0 }), epoch);
    ps[0].say("lobby.setMaps", json!({ "maps": ["map_a"] }), epoch);
    until(ps, net, epoch, 5000.0, "the current stage selection", |ps| {
        ps[1].has("lobby.state", |m| m["ev"] == "enabledMaps")
    });
    code
}

/// Player `w` into the lobby of `code` as a spectator, invited by the first player.
fn spectate(ps: &mut [P], w: usize, code: &str, net: &MemoryNet, epoch: Instant) {
    let me = ps[w].me.clone();
    ps[0].say("lobby.invite", json!({ "id": &me, "spectator": true }), epoch);
    ps[w].post(NetRequest::Open(SessionTarget::Join(code.to_string())), epoch);
    until(ps, net, epoch, 5000.0, "the spectator's server message", |ps| ps[w].has("server", |_| true));
    ps[w].say("hello", json!({}), epoch);
    until(ps, net, epoch, 5000.0, "the spectator's welcome", |ps| ps[w].has("welcome", |_| true));
    ps[w].say("lobby.join", json!({ "lobby": code }), epoch);
    until(ps, net, epoch, 5000.0, "the spectator in the lobby", |ps| {
        let spectates =
            |m: &Value| m["t"] == "lobby.state" && m["data"]["spectators"].to_string().contains(me.as_str());
        ps[0].msgs().iter().any(|(_, m)| spectates(m))
    });
}

/// The lobby's match started: each page's pm.begin.
fn start(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    // Only the second player votes. Any further links watch and may still be joining.
    let (_, maps) = ps[1].msgs().into_iter().rev().find(|(_, m)| m["t"] == "lobby.state").unwrap();
    ps[1].say("lobby.setReady", json!({ "on": true, "revision": maps["data"]["revision"] }), epoch);
    pump(ps, net, epoch, 100.0);
    ps[0].say("lobby.startMatch", json!({}), epoch);
    until(ps, net, epoch, 5000.0, "pm.begin", |ps| ps.iter().all(|p| p.has("pm.begin", |_| true)));
}

/// The match from its pre-match (a custom lobby's pm.begin, a queue's found) to its go, each page given the match:
/// each player's slot and the go's referee. The pages past the first two are the match's spectators.
fn pm_to_go(ps: &mut [P], net: &MemoryNet, epoch: Instant, queue: bool) -> (Vec<u8>, String) {
    if !queue {
        for (i, p) in ps.iter_mut().take(2).enumerate() {
            p.next("pm.begin");
            let loadout = json!({ "taunts": ["", "", "", ""], "ringOut": format!("ROV_{i}") });
            p.say("pm.lock", json!({ "character": "shaggy", "skin": "", "loadout": loadout }), epoch);
        }
        until(ps, net, epoch, 10000.0, "pm.all", |ps| ps[..2].iter().all(|p| p.has("pm.all", |_| true)));
    }
    for p in ps.iter_mut().take(2) {
        p.say("pm.perks", json!({ "perks": [] }), epoch);
    }
    until(ps, net, epoch, 30000.0, "match.start", |ps| ps.iter().all(|p| p.has("match.start", |_| true)));
    let starts: Vec<Value> = ps.iter_mut().map(|p| p.next("match.start")).collect();
    for p in ps.iter_mut() {
        p.say("match.loaded", json!({}), epoch);
    }
    until(ps, net, epoch, 5000.0, "match.go", |ps| ps.iter().all(|p| p.has("match.go", |_| true)));
    let gos: Vec<Value> = ps.iter_mut().map(|p| p.next("match.go")).collect();
    let slots: Vec<u8> =
        starts.iter().map(|s| u8::try_from(s["slot"].as_u64().expect("a slot")).expect("a slot")).collect();
    let referee = gos[0]["referee"].as_str().expect("a referee").to_string();
    assert!(gos.iter().all(|x| x["referee"] == referee.as_str()), "one referee for both: {gos:?}");
    for (i, p) in ps.iter_mut().enumerate() {
        let peers =
            gos[i]["peers"].as_array().expect("peers").iter().map(|x| x.as_str().unwrap_or("").to_string()).collect();
        p.post(NetRequest::Match { peers, slot: u32::from(slots[i]), referee: referee.clone() }, epoch);
        if i >= 2 {
            let index = starts[i]["watcher"].as_u64().expect("a watcher's index");
            p.watch = Some(Watch::new(u8::try_from(index).expect("a watcher's index")));
        }
    }
    (slots[..2].to_vec(), referee)
}

/// Spectator `w`, joined to the match under way: its level loaded, its go, its page given the match.
fn watch_late(ps: &mut [P], w: usize, net: &MemoryNet, epoch: Instant) {
    until(ps, net, epoch, 5000.0, "the spectator's match.start", |ps| ps[w].has("match.start", |_| true));
    let index = ps[w].next("match.start")["watcher"].as_u64().expect("a watcher's index");
    ps[w].say("match.loaded", json!({}), epoch);
    until(ps, net, epoch, 5000.0, "the spectator's match.go", |ps| ps[w].has("match.go", |_| true));
    let go = ps[w].next("match.go");
    let peers = go["peers"].as_array().expect("peers").iter().map(|x| x.as_str().unwrap_or("").to_string()).collect();
    let referee = go["referee"].as_str().expect("a referee").to_string();
    ps[w].post(NetRequest::Match { peers, slot: u32::try_from(MAX_SLOTS).expect("slots"), referee }, epoch);
    ps[w].watch = Some(Watch::new(u8::try_from(index).expect("a watcher's index")));
}

/// The match to its end, both players' results and leaves: spectator `w` is told the match is over and has every
/// ruled tick the players had, of both streams (ticks past `past`).
fn watched_to_the_end(ps: &mut [P], w: usize, past: u32, net: &MemoryNet, epoch: Instant) {
    for p in ps.iter_mut().take(2) {
        p.say("match.result", json!({ "team": 0 }), epoch);
        p.say("match.leave", json!({}), epoch);
        p.post(NetRequest::MatchEnd, epoch);
    }
    until(ps, net, epoch, 5000.0, "the spectator told the end", |ps| ps[w].has("match.left", |m| m["slot"] == -1));
    let players = [&ps[0], &ps[1]].map(|p| {
        let mut had = Watch::new(0);
        had.take(&p.events, 0.0);
        had.have
    });
    // (a watcher with every ruled tick may be let go before its streams' end marks reach it: the core's word that the
    // match is over stands for them)
    until(ps, net, epoch, 5000.0, "both streams whole", |ps| {
        let watch = ps[w].watch.as_ref().expect("watching");
        (0..2).all(|s| watch.whole(s) && players.iter().all(|had| watch.have[s] >= had[s]))
    });
    let have = ps[w].watch.as_ref().expect("watching").have;
    assert!(have.iter().all(|&t| t > past), "the whole match ({past}): {have:?}");
}

/// The go's referee is the relay's (a core's match id).
fn relays(referee: &str) -> bool {
    referee.rsplit_once(".m").is_some_and(|(h, n)| is_host_id(h) && n.parse::<u32>().is_ok())
}

/// Both pages got pm.path naming a player (its slot), with a round trip for each.
fn path_names_a_player(ps: &[P]) -> i64 {
    let paths: Vec<Value> =
        ps.iter().filter_map(|p| p.msgs().into_iter().map(|(_, m)| m).find(|m| m["t"] == "pm.path")).collect();
    assert_eq!(paths.len(), 2, "pm.path to both pages");
    let r = paths[0]["referee"].as_i64().expect("a referee slot");
    assert!(r >= 0 && paths[1]["referee"] == r, "pm.path names a player: {paths:?}");
    r
}

/// The referee's player's index: the one whose Epic id the go names.
fn referee_of(ps: &[P], referee: &str) -> usize {
    ps.iter()
        .position(|p| p.epic.as_deref() == Some(referee))
        .unwrap_or_else(|| panic!("the go names a player's Epic id: {referee}"))
}

/// Both pages send an input every 100 ms for `rounds` rounds (`silent` sends none), from `tick`.
fn play(
    ps: &mut [P],
    net: &MemoryNet,
    epoch: Instant,
    slots: &[u8],
    tick: &mut u32,
    rounds: u32,
    silent: Option<usize>,
) {
    for _ in 0..rounds {
        for (i, p) in ps.iter_mut().take(slots.len()).enumerate() {
            if Some(i) != silent {
                p.post(NetRequest::Send(input(slots[i], *tick, 1)), epoch);
            }
        }
        *tick += 6;
        pump(ps, net, epoch, 100.0);
    }
}

/// `play`'s rounds (one every 100 ms) to the first step after which `cond` holds, at most `within` ms: whether it did.
/// `cond` is looked at after every step, not every round.
fn play_until(
    ps: &mut [P],
    net: &MemoryNet,
    epoch: Instant,
    slots: &[u8],
    tick: &mut u32,
    within: f64,
    cond: impl Fn(&[P]) -> bool,
) -> bool {
    let end = ms(epoch) + within;
    let mut round = ms(epoch);
    while !cond(ps) {
        if ms(epoch) >= end {
            return false;
        }
        if ms(epoch) >= round {
            for (i, p) in ps.iter_mut().enumerate() {
                p.post(NetRequest::Send(input(slots[i], *tick, 1)), epoch);
            }
            *tick += 6;
            round += 100.0;
        }
        step(ps, net, epoch);
    }
    true
}

#[test]
fn a_far_queue_match_goes_through_a_players_app() {
    let (mut ps, net, epoch) = two(false, false);
    queue_to_pm(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 3000.0, "path.peers", |ps| ps.iter().all(|p| p.logged("path: measuring")));
    assert!(ps.iter().all(|p| p.logged("path: measuring 1 peers")), "both games measure: path.peers came");
    // (the reports go once each has PATH_PONGS answers: pm.path before the lock's end)
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    path_names_a_player(&ps);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, true);
    let r = referee_of(&ps, &referee);
    assert!(ps[r].logged("path: this app referees match"), "the referee's game told the go");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    assert!(
        ps.iter().all(|p| p.packets() > 0),
        "the referee app rules both ways: {} / {}",
        ps[0].packets(),
        ps[1].packets()
    );
    // (the other leaves: the referee told it left)
    let o = 1 - r;
    ps[o].say("match.leave", json!({}), epoch);
    ps[o].post(NetRequest::MatchEnd, epoch);
    until(&mut ps, &net, epoch, 5000.0, "ref.left", |ps| ps[r].logged("left match"));
    // (a leaver ends no match: the referee's own game ends it, its result then its leave, the core's last peer)
    ps[r].say("match.result", json!({ "team": 0 }), epoch);
    ps[r].say("match.leave", json!({}), epoch);
    until(&mut ps, &net, epoch, 5000.0, "ref.end", |ps| ps[r].logged("over"));
    ps[r].post(NetRequest::MatchEnd, epoch);
    pump(&mut ps, &net, epoch, 1500.0);
    assert!(net.links().is_empty(), "the path's links let go: {:?}", net.links());
}

#[test]
fn a_far_custom_match_tells_a_silent_human_away_then_gone() {
    let (mut ps, net, epoch) = two(false, false);
    custom_to_pm(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    path_names_a_player(&ps);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    let r = referee_of(&ps, &referee);
    let o = 1 - r;
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    assert!(ps.iter().all(|p| p.packets() > 0), "ruled both ways");
    // (the other human falls silent: away at SILENT_MS, gone at RESUME_MS, as the relay's referee tells them)
    let away = |m: &Value| m["slot"] == u64::from(slots[o]) && m["away"] == true;
    let rounds = ((SILENT_MS + 1500.0) / 100.0) as u32;
    play(&mut ps, &net, epoch, &slots, &mut tick, rounds, Some(o));
    assert!(ps[r].has("match.away", away), "the silent human told away to the referee's page");
    let rounds = ((RESUME_MS - SILENT_MS + 1000.0) / 100.0) as u32;
    play(&mut ps, &net, epoch, &slots, &mut tick, rounds, Some(o));
    let left = |m: &Value| m["slot"] == u64::from(slots[o]);
    assert!(ps[r].has("match.left", left), "the silent human gone: the core takes it out");
}

#[test]
fn the_referee_app_cut_off_and_back_rules_on() {
    let (mut ps, net, epoch) = two(false, false);
    custom_to_pm(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    let r = referee_of(&ps, &referee);
    let o = 1 - r;
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    ps[r].held.store(true, Ordering::SeqCst);
    play(&mut ps, &net, epoch, &slots, &mut tick, 100, None);
    ps[r].held.store(false, Ordering::SeqCst);
    let before = ps[o].packets();
    play(&mut ps, &net, epoch, &slots, &mut tick, 30, None);
    let away = |m: &Value| m["slot"] == u64::from(slots[o]) && m["away"] == true;
    let back = |m: &Value| m["slot"] == u64::from(slots[o]) && m["away"] == false;
    assert!(ps[r].has("match.away", away) && ps[r].has("match.away", back), "away and back");
    assert!(ps[o].packets() > before, "ruled again after the hold");
    assert!(!ps.iter().any(|p| p.has("match.left", |_| true)), "no one taken out");
    assert!(!ps[o].logged("lost"), "no ref.lost within RESUME_MS");
}

#[test]
fn the_referee_app_cut_off_past_resume_ends_the_match() {
    let (mut ps, net, epoch) = two(false, false);
    custom_to_pm(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    let r = referee_of(&ps, &referee);
    let o = 1 - r;
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    ps[r].held.store(true, Ordering::SeqCst);
    play(&mut ps, &net, epoch, &slots, &mut tick, 210, None);
    assert!(ps[o].logged("lost"), "the other human's game tells the core the referee is lost");
    ps[r].held.store(false, Ordering::SeqCst);
    play(&mut ps, &net, epoch, &slots, &mut tick, 10, None);
    assert!(ps.iter().all(|p| p.has("match.left", |_| true)), "the match ends on every page");
}

/// Decision 2's case: the referee app up but ruling nothing out (the others' packets taken, none sent): no ruled
/// packet comes to the other human for RESUME_MS, its ref.lost goes, and that ends the match.
#[test]
fn a_referee_app_that_sends_nothing_is_lost() {
    let (mut ps, net, epoch) = two(false, false);
    custom_to_pm(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    let r = referee_of(&ps, &referee);
    let o = 1 - r;
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    ps[r].muted.store(true, Ordering::SeqCst);
    // (looked at after every step: the ref.lost's own match.left is back from the core a round trip after it, which a
    // look every few rounds, late on a slow machine, took for an end that came first)
    let lost = play_until(&mut ps, &net, epoch, &slots, &mut tick, RESUME_MS + 10000.0, |ps| {
        if ps[o].logged("lost") {
            return true;
        }
        assert!(!ps.iter().any(|p| p.has("match.left", |_| true)), "nothing ended the match before the ref.lost");
        false
    });
    assert!(lost, "a ref.lost within RESUME_MS and 10 s");
    play(&mut ps, &net, epoch, &slots, &mut tick, 20, None);
    // (the ref.lost takes the referee's slot out; the referee app, which heard the other human all along, gave no one
    // gone)
    let the_referee = |m: &Value| m["slot"] == u64::from(slots[r]);
    assert!(ps.iter().all(|p| p.has("match.left", the_referee)), "the ref.lost ends the match on every page");
    let the_other = |m: &Value| m["slot"] == u64::from(slots[o]);
    assert!(!ps.iter().any(|p| p.has("match.left", the_other)), "the other human is not taken out");
}

#[test]
fn near_players_are_never_measured() {
    let (mut ps, net, epoch) = two(true, false);
    custom_to_pm(&mut ps, &net, epoch);
    let (_, referee) = pm_to_go(&mut ps, &net, epoch, false);
    assert!(!ps.iter().any(|p| p.logged("path: measuring")), "no path.peers");
    assert!(relays(&referee), "the relay referees: {referee}");
    assert!(
        ps.iter().all(|p| p.msgs().iter().any(|(_, m)| m["t"] == "pm.path" && m["referee"] == -1)),
        "pm.path names the relay"
    );
}

#[test]
fn a_player_without_epic_gives_the_relay() {
    let (mut ps, net, epoch) = two(false, true);
    queue_to_pm(&mut ps, &net, epoch);
    let (_, referee) = pm_to_go(&mut ps, &net, epoch, true);
    assert!(!ps.iter().any(|p| p.logged("path: measuring")), "no path.peers");
    assert!(relays(&referee), "the relay referees: {referee}");
}

/// `two` and a spectator of this Epic id, in the first player's lobby, its match begun.
fn watched(epic: Option<&str>) -> (Vec<P>, MemoryNet, Instant) {
    let address = relay();
    let epoch = Instant::now();
    let net = MemoryNet::new(MemoryNetOptions { delay_ms: 5.0, ..Default::default() }, ms(epoch));
    let mut ps = vec![
        P::new(&address, &net, "Velma", Some("e0"), 50.0, epoch),
        P::new(&address, &net, "Fred", Some("e1"), 50.0, epoch),
        P::new(&address, &net, "Shaggy", epic, 50.0, epoch),
    ];
    pump(&mut ps, &net, epoch, 2500.0);
    let code = custom_lobby(&mut ps, &net, epoch);
    spectate(&mut ps, 2, &code, &net, epoch);
    start(&mut ps, &net, epoch);
    (ps, net, epoch)
}

#[test]
fn a_spectator_is_sent_an_apps_match_over_epic_to_its_end() {
    let (mut ps, net, epoch) = watched(Some("e2"));
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps[..2].iter().all(|p| p.has("pm.path", |_| true)));
    path_names_a_player(&ps);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    referee_of(&ps[..2], &referee);
    assert!(ps[..2].iter().all(|p| p.logged("path: measuring 1 peers")), "each player measures the other alone");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 20, None);
    let have = ps[2].watch.as_ref().expect("watching").have;
    assert!(have.iter().all(|&t| t > 30), "the streams reach the spectator as they are ruled: {have:?}");
    let to_it: Vec<(String, bool)> = net.links().into_iter().filter(|(k, _)| k.contains("e2")).collect();
    assert_eq!(to_it.iter().map(|(_, relayed)| *relayed).collect::<Vec<_>>(), [true], "the referee alone: {to_it:?}");
    // (its link cut a while: it goes on from where it was)
    ps[2].held.store(true, Ordering::SeqCst);
    play(&mut ps, &net, epoch, &slots, &mut tick, 60, None);
    let cut = ps[2].watch.as_ref().expect("watching").have;
    ps[2].held.store(false, Ordering::SeqCst);
    play(&mut ps, &net, epoch, &slots, &mut tick, 30, None);
    let have = ps[2].watch.as_ref().expect("watching").have;
    assert!((0..2).all(|s| have[s] > cut[s] + 300), "caught up after the cut: {cut:?} {have:?}");
    watched_to_the_end(&mut ps, 2, 300, &net, epoch);
    assert!(!ps.iter().any(|p| p.has("match.away", |_| true)), "the spectator holds no one up");
    ps[2].say("match.leave", json!({}), epoch);
    ps[2].post(NetRequest::MatchEnd, epoch);
    ps[2].watch = None;
    pump(&mut ps, &net, epoch, 1500.0);
    assert!(net.links().is_empty(), "the path's links let go: {:?}", net.links());
}

#[test]
fn a_spectator_without_epic_is_sent_the_match_by_the_relay() {
    let (mut ps, net, epoch) = watched(None);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    assert!(relays(&referee), "the relay referees: {referee}");
    assert!(!ps.iter().any(|p| p.logged("path: measuring")), "no path.peers");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 20, None);
    watched_to_the_end(&mut ps, 2, 30, &net, epoch);
}

#[test]
fn a_late_spectator_is_sent_an_apps_match_from_its_start() {
    let address = relay();
    let epoch = Instant::now();
    let net = MemoryNet::new(MemoryNetOptions { delay_ms: 5.0, ..Default::default() }, ms(epoch));
    let mut ps = vec![
        P::new(&address, &net, "Velma", Some("e0"), 50.0, epoch),
        P::new(&address, &net, "Fred", Some("e1"), 50.0, epoch),
    ];
    pump(&mut ps, &net, epoch, 2500.0);
    let code = custom_lobby(&mut ps, &net, epoch);
    start(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, 6000.0, "pm.path", |ps| ps.iter().all(|p| p.has("pm.path", |_| true)));
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    referee_of(&ps, &referee);
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 20, None);
    // (one without Epic, then one on Epic: the first waits for the next match)
    ps.push(P::new(&address, &net, "Daphne", None, 50.0, epoch));
    ps.push(P::new(&address, &net, "Shaggy", Some("e2"), 50.0, epoch));
    spectate(&mut ps, 2, &code, &net, epoch);
    spectate(&mut ps, 3, &code, &net, epoch);
    watch_late(&mut ps, 3, &net, epoch);
    play(&mut ps, &net, epoch, &slots, &mut tick, 30, None);
    let have = ps[3].watch.as_ref().expect("watching").have;
    assert!(have.iter().all(|&t| t > 150), "the streams from their start: {have:?}");
    assert!(!ps[2].has("match.start", |_| true), "a spectator without Epic is not joined");
    watched_to_the_end(&mut ps, 3, 150, &net, epoch);
}

/// The go's referee is a match server's (its match's ticket).
fn on_a_server(referee: &str) -> bool {
    referee.strip_suffix(".m1").is_some_and(is_ticket)
}

/// Players far from the relay their lobby is on, and a second server near them all (`near`: its address), each with
/// both in its list, and with Epic where `epic` says.
fn with_a_server(near: &str, epic: &[bool]) -> (Vec<P>, MemoryNet, Instant) {
    with_a_server_and_epic(near, epic, 50.0, 5.0)
}

/// [`with_a_server`] with a round trip of `main_ms` to the main server and Epic's links `epic_ms` long each way.
fn with_a_server_and_epic(near: &str, epic: &[bool], main_ms: f64, epic_ms: f64) -> (Vec<P>, MemoryNet, Instant) {
    let main = relay();
    let epoch = Instant::now();
    let net = MemoryNet::new(MemoryNetOptions { delay_ms: epic_ms, ..Default::default() }, ms(epoch));
    let names = ["Velma", "Fred", "Daphne"];
    let mut ps: Vec<P> = (epic.iter().enumerate())
        .map(|(i, &on)| {
            let id = format!("e{i}");
            P::listing(&main, &[&main, near], &net, names[i], on.then_some(id.as_str()), main_ms, epoch)
        })
        .collect();
    pump(&mut ps, &net, epoch, 2500.0);
    until(&mut ps, &net, epoch, 5000.0, "both servers found", |ps| {
        ps.iter().all(|p| p.svc.match_servers().1.len() == 2)
    });
    (ps, net, epoch)
}

/// Every page got a pm.path that names a server.
fn path_names_a_server(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    until(ps, net, epoch, 6000.0, "pm.path to a server", |ps| ps.iter().all(|p| p.has("pm.path", named)));
}

fn named(m: &Value) -> bool {
    m["referee"] == -1 && m["server"].is_string()
}

/// The main server agrees on mods. A separate relay only needs the same format for tickets and inputs.
/// Set MVS_TEST_MATCH_42_PORT to exercise a running 0.5.0 binary. Accept only a loopback port and verify
/// its reported versions and identity, so neither a newer binary nor a fallback to the main can pass.
fn format_two_secondary(check: fn(&str, &str)) {
    use mvs_net::link::relay::{RelayProbe, probe_relay};
    use mvs_protocol::version::MATCH_FORMAT;
    // The two tests would exceed a single 0.5.0 server's four connections per address.
    static EXTERNAL: Mutex<()> = Mutex::new(());
    let _guard;
    let (near, expected) = match std::env::var("MVS_TEST_MATCH_42_PORT") {
        Ok(port) => {
            _guard = EXTERNAL.lock().unwrap();
            let port = port.parse::<u16>().expect("a numeric loopback port");
            assert_ne!(port, 0);
            (format!("127.0.0.1:{port}"), 42)
        }
        Err(std::env::VarError::NotPresent) => (relay(), PROTOCOL),
        Err(e) => panic!("cannot read the secondary port: {e}"),
    };
    let probe = probe_relay(&near, &ClientOptions::new("mvs-test 0", Instant::now()));
    let RelayProbe::Found { relay: server, proto, matches, .. } = probe else { panic!("secondary: {probe:?}") };
    assert_eq!(proto, Some(expected));
    assert_eq!(matches, Some(MATCH_FORMAT));
    assert_eq!(MATCH_FORMAT, 2);
    eprintln!("host protocol {PROTOCOL}, secondary protocol {expected}, match format {MATCH_FORMAT}");
    check(&near, &server);
}

#[test]
fn a_modded_queue_match_uses_a_format_two_secondary() {
    format_two_secondary(modded_queue_match);
}

fn modded_queue_match(near: &str, server: &str) {
    let (mut ps, net, epoch) = with_a_server(near, &[false, false]);
    open_queue(&mut ps, &net, epoch);
    let hero = "mod.test.hero";
    let bridge = json!({"map":"map_stage_bridge", "revision":"a".repeat(64)});
    for (i, p) in ps.iter_mut().enumerate() {
        assert!(p.has("server", |m| m["proto"] == PROTOCOL));
        // These draws select the bridge from one stock map and two shared stages.
        let draw = [7919, 15838][i];
        let join = json!({
            "modes":["1v1"], "character":hero, "skin":"", "compat":"ctest.1", "draw":draw,
            "fighters":[{"id":hero, "play":"b".repeat(64), "name":"Hero", "version":1}],
            "stock":[1,1,1,1],
            "stages":[
                {"map":bridge["map"], "revision":bridge["revision"], "modes":["1v1"]},
                {"map":"map_stage_tower", "revision":"c".repeat(64), "modes":["1v1"]}
            ]
        });
        p.say("queue.join", join, epoch);
    }
    until(&mut ps, &net, epoch, 25000.0, "queue.found", |ps| ps.iter().all(|p| p.has("queue.found", |_| true)));
    path_names_a_server(&mut ps, &net, epoch);
    for p in &mut ps {
        let found = p.next("queue.found");
        assert_eq!(found["fighters"][0]["id"], hero);
        assert_eq!(found["stages"][0], bridge);
        assert!(p.has("pm.path", |m| m["server"] == server));
    }
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, true);
    assert!(on_a_server(&referee));
    for p in &ps {
        assert_eq!(p.svc.match_servers().0, 1);
        let (_, start) = p.msgs().into_iter().find(|(_, m)| m["t"] == "match.start").unwrap();
        assert_eq!(start["content"]["stage"], bridge);
        assert_eq!(start["map"], bridge["map"]);
        for i in 0..2 {
            assert_eq!(start["setup"]["players"][i]["character"], hero);
        }
    }

    let mut tick = 12;
    play(&mut ps, &net, epoch, &slots, &mut tick, 10, None);
    for (i, p) in ps.iter().enumerate() {
        let peer = slots[1 - i];
        let delivered = p.events.iter().any(|e| {
            let NetEvent::Packets { packets, .. } = e else { return false };
            packets
                .iter()
                .filter(|b| b.first() == Some(&MSG_RULED))
                .flat_map(|b| runs(b))
                .any(|run| run.head.slot == peer && run.inputs.iter().any(|input| input[INPUT_BYTES - 1] == 1))
        });
        assert!(delivered, "no ruled input from slot {peer}");
    }
    eprintln!("both peers received the other slot's ruled input on the shared stage");
    leave_server(&mut ps, &net, epoch, &slots);
}

/// A match on a second server from its queue to its end: refereed there, its news of a player that leaves passed on to
/// the core, the places there given up after.
#[test]
fn a_far_queue_match_is_played_on_a_near_server() {
    let (mut ps, net, epoch) = with_a_server(&relay(), &[true, true]);
    queue_to_pm(&mut ps, &net, epoch);
    path_names_a_server(&mut ps, &net, epoch);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, true);
    assert!(on_a_server(&referee), "the second server referees: {referee}");
    assert!(ps.iter().all(|p| p.svc.match_servers().0 == 1), "each player has its place there");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 10, None);
    assert!(ps.iter().all(|p| p.packets() > 5), "ruled both ways: {} / {}", ps[0].packets(), ps[1].packets());
    leave_server(&mut ps, &net, epoch, &slots);
}

fn leave_server(ps: &mut [P], net: &MemoryNet, epoch: Instant, slots: &[u8]) {
    ps[1].say("match.leave", json!({}), epoch);
    ps[1].post(NetRequest::MatchEnd, epoch);
    let gone = |m: &Value| m["slot"] == u64::from(slots[1]);
    until(ps, net, epoch, 5000.0, "the leaver told", |ps| ps[0].has("match.left", gone));
    ps[0].say("match.result", json!({ "team": 0 }), epoch);
    ps[0].say("match.leave", json!({}), epoch);
    ps[0].post(NetRequest::MatchEnd, epoch);
    until(ps, net, epoch, 3000.0, "the places given up", |ps| ps.iter().all(|p| p.svc.match_servers().0 == 0));
}

/// A player that falls silent on the second server: its news make the core tell it away, then gone.
#[test]
fn a_silent_player_on_a_server_is_told_away_then_gone() {
    let (mut ps, net, epoch) = with_a_server(&relay(), &[false, false]);
    custom_to_pm(&mut ps, &net, epoch);
    path_names_a_server(&mut ps, &net, epoch);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    assert!(on_a_server(&referee), "the second server referees: {referee}");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    let away = |m: &Value| m["slot"] == u64::from(slots[1]) && m["away"] == true;
    play(&mut ps, &net, epoch, &slots, &mut tick, ((SILENT_MS + 1500.0) / 100.0) as u32, Some(1));
    assert!(ps[0].has("match.away", away), "the silent player told away");
    let left = |m: &Value| m["slot"] == u64::from(slots[1]);
    play(&mut ps, &net, epoch, &slots, &mut tick, ((RESUME_MS - SILENT_MS + 1500.0) / 100.0) as u32, Some(1));
    assert!(ps[0].has("match.left", left), "the silent player gone");
}

/// The second way of a match whose first server took no one: the lobby's own server (a pm.path with no `server`).
fn falls_to_the_lobbys_server(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    path_names_a_server(ps, net, epoch);
    until(ps, net, epoch, OPEN_WAIT_MS + 3000.0, "the next way", |ps| {
        ps.iter().all(|p| p.has("pm.path", |m| m["referee"] == -1 && m["server"].is_null()))
    });
    let (slots, referee) = pm_to_go(ps, net, epoch, false);
    assert!(relays(&referee), "the lobby's server referees: {referee}");
    let mut tick = 2;
    play(ps, net, epoch, &slots, &mut tick, 5, None);
    assert!(ps.iter().all(|p| p.packets() > 0), "ruled both ways");
    assert!(ps.iter().all(|p| p.svc.match_servers().0 == 0), "no place is kept on the first");
}

/// A server gone since it was measured is passed over.
#[test]
fn a_server_that_is_gone_gives_the_next_way() {
    let (near, stop) = relay_to_stop();
    let (mut ps, net, epoch) = with_a_server(&near, &[true, true]);
    drop(stop);
    pump(&mut ps, &net, epoch, 200.0);
    custom_to_pm(&mut ps, &net, epoch);
    falls_to_the_lobbys_server(&mut ps, &net, epoch);
    assert!(ps.iter().any(|p| p.logged("match server: no place")), "a player could not reach it");
}

/// A server that takes the players' links and answers nothing is given up after OPEN_WAIT_MS.
#[test]
fn a_server_that_does_not_answer_gives_the_next_way() {
    let frozen = Arc::new(AtomicBool::new(false));
    let near = way_to(&relay(), Duration::ZERO, &frozen);
    let (mut ps, net, epoch) = with_a_server(&near, &[false, false]);
    frozen.store(true, Ordering::SeqCst);
    custom_to_pm(&mut ps, &net, epoch);
    falls_to_the_lobbys_server(&mut ps, &net, epoch);
}

/// The next way is a player's app: the links to it, measured before the server was taken, still stand when the server
/// fails.
#[test]
fn a_server_that_does_not_answer_gives_a_players_app() {
    let frozen = Arc::new(AtomicBool::new(false));
    // (a round trip past NEAR_MS, so Epic is measured, and Epic a little longer)
    let near = way_to(&relay(), Duration::from_millis(32), &frozen);
    let (mut ps, net, epoch) = with_a_server_and_epic(&near, &[true, true], 200.0, 75.0);
    frozen.store(true, Ordering::SeqCst);
    custom_to_pm(&mut ps, &net, epoch);
    path_names_a_server(&mut ps, &net, epoch);
    until(&mut ps, &net, epoch, OPEN_WAIT_MS + 3000.0, "pm.path to a player", |ps| {
        ps.iter().all(|p| p.has("pm.path", |m| m["referee"].as_i64().is_some_and(|r| r >= 0)))
    });
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    referee_of(&ps, &referee);
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 10, None);
    assert!(ps.iter().all(|p| p.packets() > 0), "ruled both ways: {} / {}", ps[0].packets(), ps[1].packets());
}

/// A server that goes down in the match ends it on every page.
#[test]
fn a_server_lost_in_the_match_ends_it() {
    let (near, stop) = relay_to_stop();
    let (mut ps, net, epoch) = with_a_server(&near, &[false, false]);
    custom_to_pm(&mut ps, &net, epoch);
    let (slots, referee) = pm_to_go(&mut ps, &net, epoch, false);
    assert!(on_a_server(&referee), "the second server referees: {referee}");
    let mut tick = 2;
    play(&mut ps, &net, epoch, &slots, &mut tick, 5, None);
    drop(stop);
    let over = play_until(&mut ps, &net, epoch, &slots, &mut tick, RESUME_MS + 10000.0, |ps| {
        ps.iter().all(|p| p.has("match.left", |_| true))
    });
    assert!(over, "the match ends on every page");
}

/// The spectator lacks a fighter both players can pick. Once they lock original fighters
/// the spectator must get both streams, including when a 0.5.0 server carries the match.
#[test]
fn a_shared_lobby_spectator_uses_a_format_two_secondary() {
    format_two_secondary(|near, server| {
        let (mut ps, net, epoch) = with_a_server(near, &[false, false, false]);
        let fighter = |id: &str| json!({"id":id, "name":"Hero", "play":"b".repeat(64), "version":1});
        let shared = fighter("mod.test.hero");
        let lists = [json!([shared]), json!([shared, fighter("mod.test.extra")])];
        let code = lobby_with_fighters(&mut ps[..2], &net, epoch, lists);
        spectate(&mut ps, 2, &code, &net, epoch);
        start(&mut ps[..2], &net, epoch);
        until(&mut ps, &net, epoch, 6000.0, "chosen match server", |ps| {
            ps[..2].iter().all(|p| p.has("pm.path", |m| m["server"] == server))
        });
        for p in &ps[..2] {
            assert!(p.has("pm.begin", |m| m["fighters"] == json!([shared])));
        }
        assert!(!ps[2].has("pm.begin", |_| true));
        watch_secondary(&mut ps, &net, epoch);
        let begin = ps[2].next("pm.begin");
        assert!(begin["watcher"].is_number() && begin["fighters"].is_null());
    });
}

/// A spectator is sent a match on the second server to its end.
#[test]
fn a_spectator_is_sent_a_servers_match_to_its_end() {
    let (mut ps, net, epoch) = with_a_server(&relay(), &[false, false, false]);
    let code = custom_lobby(&mut ps[..2], &net, epoch);
    spectate(&mut ps, 2, &code, &net, epoch);
    start(&mut ps, &net, epoch);
    watch_secondary(&mut ps, &net, epoch);
}

fn watch_secondary(ps: &mut [P], net: &MemoryNet, epoch: Instant) {
    let (slots, referee) = pm_to_go(ps, net, epoch, false);
    assert!(on_a_server(&referee), "the second server referees: {referee}");
    let mut tick = 2;
    play(ps, net, epoch, &slots, &mut tick, 20, None);
    watched_to_the_end(ps, 2, 60, net, epoch);
    ps[2].say("match.leave", json!({}), epoch);
    ps[2].post(NetRequest::MatchEnd, epoch);
    ps[2].watch = None;
    until(ps, net, epoch, 3000.0, "the places given up", |ps| ps.iter().all(|p| p.svc.match_servers().0 == 0));
}
