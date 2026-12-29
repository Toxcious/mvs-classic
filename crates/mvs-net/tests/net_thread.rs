//! The net service on its own thread (`service::spawn`) over real sockets on 127.0.0.1: two players to their match's
//! go on a relay and on a LAN host, each page read by a thread that blocks on it. The thread takes what a page posts
//! and what its links bring as they come, not at its next timer, and sleeps while there is nothing.

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use mvs_net::service::api::{
    DirectOptions, LanOptions, NetEvent, NetRequest, OnlineBackends, RelayOptions, SessionTarget,
};
use mvs_net::service::{NetHandle, PagePort, ServiceOptions, spawn};
use mvs_protocol::match_wire::{INPUT_BYTES, InputHeader, MAX_SLOTS, RuledHeader, input_header};
use mvs_protocol::version::PROTOCOL;
use mvs_relay::server::{Options, start_relay};

#[path = "common/port.rs"]
mod port;
use port::free_port;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Relay,
    Lan,
}

/// A relay on 127.0.0.1 on a thread of its own (it runs to the test's end): its address.
fn relay() -> String {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        let local = tokio::task::LocalSet::new();
        rt.block_on(local.run_until(async move {
            let r = start_relay(Options { host: "127.0.0.1".into(), port: 0, ..Options::default() }).expect("a relay");
            let _ = tx.send(r.port);
            loop {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        }));
    });
    let port = rx.recv_timeout(Duration::from_secs(10)).expect("the relay's port");
    format!("127.0.0.1:{port}")
}

/// A folder for the players' keys, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("mvs-net-thread-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&p).expect("a folder");
        Dir(p)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Events = Arc<Mutex<Vec<(Instant, NetEvent)>>>;

/// The end of a page its requests go in by.
type Requests = mvs_net::wake::WakeSender<NetRequest>;

/// One player: its service's thread, its page's requests, the page's events as its reading thread took them.
struct P {
    net: NetHandle,
    tx: Requests,
    events: Events,
    name: String,
}

/// A page whose events a thread takes as they come.
fn read(net: &NetHandle) -> (Requests, Events) {
    let PagePort { tx, rx } = net.page();
    let events = Events::default();
    let out = events.clone();
    std::thread::spawn(move || {
        while let Ok(e) = rx.recv() {
            let at = Instant::now();
            out.lock().expect("the events").push((at, e));
        }
    });
    (tx, events)
}

impl P {
    fn new(dir: &Dir, name: &str, relay: Option<&str>, discovery: u16) -> P {
        let net = spawn(ServiceOptions { discovery_port: Some(discovery), ..ServiceOptions::default() });
        let key_file = dir.0.join(format!("{name}.test"));
        let direct = DirectOptions { key_file, product: "test".into(), version: "0".into(), loopback: true };
        let backends = OnlineBackends {
            relay: relay.map(|address| RelayOptions {
                address: address.to_string(),
                key_file: direct.key_file.clone(),
                product: "test".into(),
                version: "0".into(),
                host_key: None,
                pin: None,
                faults: Default::default(),
            }),
            epic: None,
            lan: relay.is_none().then(|| LanOptions { direct: direct.clone(), port: free_port() }),
            allow_direct: true,
            default_relay: None,
            match_servers: None,
            known_relays: Vec::new(),
        };
        net.backends(backends, direct);
        let end = Instant::now() + Duration::from_secs(10);
        while !net.state().iter().any(|s| s.online) {
            assert!(Instant::now() < end, "signed in: {:?}", net.state());
            std::thread::sleep(Duration::from_millis(5));
        }
        let (tx, events) = read(&net);
        P { net, tx, events, name: name.to_string() }
    }

    fn post(&self, m: NetRequest) {
        self.tx.send(m).expect("the service takes it");
    }

    fn say(&self, t: &str, mut m: Value) {
        if t == "hello" {
            m["proto"] = json!(PROTOCOL);
            m["app"] = json!("test");
            m["name"] = json!(self.name);
        }
        if t == "lobby.enter" || t == "lobby.join" {
            m["compat"] = json!("ctest.1");
        }
        m["t"] = json!(t);
        self.post(NetRequest::Msg(m.to_string()));
    }

    /// What `of` takes from the first event it takes something from, waited for (at most 10 s).
    fn until<T>(&self, what: &str, of: impl Fn(&NetEvent) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(t) = self.events.lock().expect("the events").iter().find_map(|(_, e)| of(e)) {
                return t;
            }
            assert!(Instant::now() < end, "{}, in time: {what}: {:?}", self.name, self.events.lock());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn msg(&self, t: &str, test: impl Fn(&Value) -> bool) -> Value {
        self.until(t, |e| match e {
            NetEvent::Msg(x) => serde_json::from_str::<Value>(x).ok().filter(|m| m["t"] == t && test(m)),
            _ => None,
        })
    }
}

fn loadout(i: usize) -> Value {
    let badges: Vec<Value> =
        (0..3).map(|k| json!({ "slug": format!("st_{k}"), "asset": format!("ST_{k}"), "count": k })).collect();
    json!({
        "taunts": ["Taunt_A", "Taunt_B", "Emote", ""],
        "ringOut": format!("ROV_{i}"),
        "banner": { "slug": "banner", "asset": "BD" },
        "badges": badges,
        "icon": { "slug": "icon", "asset": "PI" },
    })
}

/// Two players with a match on, their pages' packets on their way to its referee: each one's slot.
fn to_the_go(dir: &Dir, on: On) -> ([P; 2], [u8; 2]) {
    let address = (on == On::Relay).then(relay);
    let discovery = UdpSocket::bind("127.0.0.1:0").expect("a port").local_addr().expect("an address").port();
    let ps = ["host", "guest"].map(|n| P::new(dir, n, address.as_deref(), discovery));
    ps[0].post(NetRequest::Open(SessionTarget::Host));
    ps[0].msg("server", |_| true);
    let code = ps[0].until("the code", |e| match e {
        NetEvent::Opened { code, .. } => Some(code.clone()),
        _ => None,
    });
    ps[0].say("hello", json!({}));
    ps[0].msg("welcome", |_| true);
    ps[0].say("lobby.enter", json!({}));
    ps[0].msg("lobby.state", |_| true);
    ps[1].post(NetRequest::Open(SessionTarget::Join(code.clone())));
    ps[1].msg("server", |_| true);
    ps[1].say("hello", json!({}));
    ps[1].msg("welcome", |_| true);
    ps[1].say("lobby.join", json!({ "lobby": code }));
    ps[1].msg("lobby.state", |m| m["ev"] == "started");
    ps[0].say("lobby.setTeamStyle", json!({ "style": 0 }));
    ps[0].say("lobby.setMaps", json!({ "maps": ["map_a"] }));
    let maps = ps[1].msg("lobby.state", |m| m["ev"] == "enabledMaps");
    ps[1].say("lobby.setReady", json!({ "on": true, "revision": maps["data"]["revision"] }));
    std::thread::sleep(Duration::from_millis(300));
    ps[0].say("lobby.startMatch", json!({}));
    for (i, p) in ps.iter().enumerate() {
        p.msg("pm.begin", |_| true);
        p.say("pm.lock", json!({ "character": "shaggy", "skin": "", "loadout": loadout(i) }));
    }
    for p in &ps {
        p.msg("pm.all", |_| true);
        p.say("pm.perks", json!({ "perks": [] }));
    }
    let slots = [0, 1].map(|i| {
        let slot = ps[i].msg("match.start", |_| true)["slot"].as_u64().expect("a slot");
        ps[i].say("match.loaded", json!({}));
        u8::try_from(slot).expect("a slot")
    });
    for (p, slot) in ps.iter().zip(slots) {
        let go = p.msg("match.go", |_| true);
        let peers = go["peers"].as_array().expect("peers").iter().map(|x| x.as_str().unwrap_or("").into()).collect();
        let referee = go["referee"].as_str().expect("a referee").to_string();
        p.post(NetRequest::Match { peers, slot: u32::from(slot), referee });
    }
    (ps, slots)
}

/// An input packet of a 1v1's `slot` at `tick` with one input, acknowledging every ruled tick.
fn input(slot: u8, tick: u32, stamp: u32) -> Vec<u8> {
    let n = 2;
    let mut p = vec![0u8; input_header(n) + INPUT_BYTES];
    InputHeader { slot, first: tick, count: 1, stamp, acks: [0xffff_fff0; MAX_SLOTS], seq: 0 }.write(&mut p, n);
    p
}

/// The median, the 95th percentile and the most of `v` (ms).
fn spread(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v.get(((v.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(f64::NAN);
    format!("median {:.2}, p95 {:.2}, max {:.2} ms ({} packets)", at(0.5), at(0.95), at(1.0), v.len())
}

/// A service with nothing signed in has no timer: each request is answered by its wake alone, many in a row (one
/// lost wake and the next answer never comes), and with none its thread does not run at all.
#[test]
fn a_request_wakes_the_thread_and_nothing_else_does() {
    let net = spawn(ServiceOptions::default());
    let page = net.page();
    let wait = Duration::from_secs(30);
    let status = page.rx.recv_timeout(wait).expect("the page's first event");
    assert!(matches!(status, NetEvent::Status { online: false, .. }), "{status:?}");
    let start = Instant::now();
    for n in 0..500 {
        page.tx.send(NetRequest::Browse { id: n }).expect("the service takes it");
        let e = page.rx.recv_timeout(wait).expect("the browse's answer");
        assert!(matches!(e, NetEvent::Browsed { id, .. } if id == n), "{e:?}");
    }
    // (each at a 16 ms beat: 8 s)
    let took = start.elapsed();
    assert!(took < Duration::from_secs(4), "500 answers in {took:?}");
    std::thread::sleep(Duration::from_millis(100));
    let turns = net.turns();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(net.turns(), turns, "no turn with nothing to do");
    // the quit wakes it too
    let start = Instant::now();
    net.quit();
    assert!(start.elapsed() < Duration::from_secs(10), "the quit took {:?}", start.elapsed());
}

/// On a relay and on a LAN host: a match's packets go and come, a thread with a lobby open and nothing said in it
/// turns at its timers alone, and a page its game drops ends its session, for the others too.
#[test]
fn packets_go_and_come_and_a_dropped_page_ends_its_session() {
    for on in [On::Relay, On::Lan] {
        let dir = Dir::new(&format!("{on:?}"));
        let ([host, guest], slots) = to_the_go(&dir, on);
        for (p, slot) in [(&host, slots[0]), (&guest, slots[1])] {
            p.post(NetRequest::Send(input(slot, 2, 7)));
            p.until("its stamp in a ruled packet", |e| match e {
                NetEvent::Packets { packets, .. } => {
                    packets.iter().filter_map(|b| RuledHeader::read(b)).any(|r| r.stamp == 7).then_some(())
                }
                _ => None,
            });
        }
        for p in [&host, &guest] {
            p.post(NetRequest::MatchEnd);
            p.say("match.leave", json!({}));
        }
        std::thread::sleep(Duration::from_secs(1));
        let a = [host.net.turns(), guest.net.turns()];
        std::thread::sleep(Duration::from_secs(2));
        let turns = [host.net.turns() - a[0], guest.net.turns() - a[1]];
        assert!(turns.iter().all(|&t| t < 60), "{on:?}: turns in 2 s in the lobby {turns:?}");
        let P { net: _net, tx, .. } = host;
        drop(tx);
        guest.until("the host's session over", |e| matches!(e, NetEvent::Closed(_)).then_some(()));
    }
}

/// Not a check: the packets' round trip in a match at 60 packets a second from each page (its wait at the referee
/// taken out, which is whole ms, so one trip reads up to 1 ms off), and each thread's turns a second in the match, in
/// the lobby and with none open.
#[test]
#[ignore = "a measure, run alone"]
fn round_trips_and_turns() {
    const SECS: f64 = 15.0;
    let turns = |ps: &[P; 2]| [0, 1].map(|i| ps[i].net.turns());
    let per_s = |a: [u64; 2], b: [u64; 2], s: f64| [0, 1].map(|i| ((b[i] - a[i]) as f64 / s).round());
    let idle = |ps: &[P; 2]| {
        let a = turns(ps);
        std::thread::sleep(Duration::from_secs(5));
        per_s(a, turns(ps), 5.0)
    };
    for on in [On::Relay, On::Lan] {
        let dir = Dir::new(&format!("measure-{on:?}"));
        let base = Instant::now();
        let (ps, slots) = to_the_go(&dir, on);
        let a = turns(&ps);
        let start = Instant::now();
        let mut n = 0u32;
        while start.elapsed().as_secs_f64() < SECS {
            for (p, slot) in ps.iter().zip(slots) {
                let stamp = u32::try_from(base.elapsed().as_micros()).expect("a short run");
                p.post(NetRequest::Send(input(slot, 2 + n, stamp)));
                // (the second page's 3 ms later: not both on one wake)
                std::thread::sleep(Duration::from_millis(3));
            }
            n += 1;
            let next = start + Duration::from_secs_f64(f64::from(n) / 60.0);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        let in_match = per_s(a, turns(&ps), SECS);
        let mut seen = std::collections::BTreeSet::new();
        let mut trips = Vec::new();
        for (who, p) in ps.iter().enumerate() {
            for (at, e) in p.events.lock().expect("the events").iter() {
                let NetEvent::Packets { packets, .. } = e else { continue };
                for r in packets.iter().filter_map(|b| RuledHeader::read(b)) {
                    if r.stamp != 0 && seen.insert((who, r.stamp)) {
                        let us = at.duration_since(base).as_secs_f64() * 1e6 - f64::from(r.stamp);
                        trips.push(us / 1000.0 - f64::from(r.held));
                    }
                }
            }
        }
        println!("{on:?}: round trip {}", spread(trips));
        for p in &ps {
            p.post(NetRequest::MatchEnd);
            p.say("match.leave", json!({}));
        }
        std::thread::sleep(Duration::from_secs(1));
        let lobby = idle(&ps);
        for p in &ps {
            p.post(NetRequest::Close);
        }
        std::thread::sleep(Duration::from_secs(8));
        println!("{on:?}: turns a second, each thread: match {in_match:?}, lobby {lobby:?}, none {:?}", idle(&ps));
    }
}
