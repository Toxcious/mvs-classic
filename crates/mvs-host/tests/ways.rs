//! A match on another server (`mvs_protocol::match_server`): which server is taken, the seats asked for (srv.open), the
//! go that waits for them and carries the secret, a server that fails before and during the load, the server's signed
//! news, and a server every player lost.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{MemoryPeer, PeerLog};
use ed25519_dalek::SigningKey;
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, MatchReferee, RefereeStart, SessionKind, SystemRand};
use mvs_protocol::match_server::{OPEN_WAIT_MS, SignedNews, ticket_of};
use mvs_protocol::messages::RefNewsWire;
use mvs_protocol::relay_wire::key_id;
use mvs_protocol::version::PROTOCOL;
use serde_json::{Value, json};

/// The core's referee's calls as text.
struct TestReferee(Arc<Mutex<Vec<String>>>);

impl MatchReferee for TestReferee {
    fn start(&mut self, m: &RefereeStart, _now: f64) -> String {
        self.0.lock().unwrap().push(format!("start {}", m.match_id));
        "relay.m1".to_string()
    }

    fn left(&mut self, match_id: u32, slot: u32) {
        self.0.lock().unwrap().push(format!("left {match_id} {slot}"));
    }

    fn end(&mut self, match_id: u32) {
        self.0.lock().unwrap().push(format!("end {match_id}"));
    }
}

struct Player {
    key: ConnKey,
    log: Arc<Mutex<PeerLog>>,
}

impl Player {
    fn of(&self, t: &str) -> Vec<Value> {
        self.log.lock().unwrap().got.iter().filter(|m| m["t"] == t).cloned().collect()
    }

    fn last(&self, t: &str) -> Value {
        self.of(t).pop().unwrap_or(Value::Null)
    }
}

fn key(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

/// The id of server `n`: 1 the core's own.
fn server(n: u8) -> String {
    key_id(key(n).verifying_key().as_bytes())
}

/// The core on server 1 and two players of its open queue.
struct Run {
    core: Core,
    now: f64,
    calls: Arc<Mutex<Vec<String>>>,
    a: Player,
    b: Player,
}

impl Run {
    /// Two players whose hello names these servers and round trips (None: an older game), 200 ms from the core's own.
    fn new(a: Option<&[(u8, u32)]>, b: Option<&[(u8, u32)]>, epic: bool) -> Run {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut core = Core::new(
            HostOptions {
                kind: SessionKind::OpenQueue,
                host: String::new(),
                name: None,
                lobby_id: Some("L1".to_string()),
                times: HOST_TIMES,
                referee: Some(Box::new(TestReferee(calls.clone()))),
                rand: Box::new(SystemRand),
                log: Some(Box::new(|_| {})),
                paths: true,
                server: server(1),
            },
            0.0,
        );
        let mut player = |n: usize, servers: Option<&[(u8, u32)]>| {
            let (peer, log) = MemoryPeer::new(&format!("p{n}"), "");
            let key = core.connect(Box::new(peer), 0.0);
            let mut hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("P{n}"), "rtt": 200 });
            if let Some(s) = servers {
                hello["servers"] = s.iter().map(|&(n, ms)| json!({ "id": server(n), "ms": ms })).collect();
            }
            if epic {
                hello["epic"] = json!(format!("e{n}"));
            }
            core.message(key, &hello.to_string(), 0.0);
            let join = json!({ "t": "queue.join", "modes": ["1v1"], "character": "", "skin": "", "compat": "c1" });
            core.message(key, &join.to_string(), 0.0);
            Player { key, log }
        };
        let (a, b) = (player(0, a), player(1, b));
        Run { core, now: 0.0, calls, a, b }
    }

    fn send(&mut self, who: usize, m: &Value) {
        let k = if who == 0 { self.a.key } else { self.b.key };
        self.core.message(k, &m.to_string(), self.now);
    }

    fn both(&mut self, m: &Value) {
        self.send(0, m);
        self.send(1, m);
    }

    fn wait(&mut self, ms: f64) {
        self.now += ms;
        self.core.pump(self.now);
    }

    /// The ticket of the last srv.open, the same for both.
    fn ticket(&self) -> String {
        let t = self.a.last("srv.open")["match"]["ticket"].as_str().unwrap().to_string();
        assert_eq!(self.b.last("srv.open")["match"]["ticket"], json!(t));
        t
    }

    fn load(&mut self) {
        self.both(&json!({ "t": "pm.perks", "perks": [] }));
        self.both(&json!({ "t": "match.loaded" }));
    }

    /// A match on server 2, going.
    fn going() -> (Run, String) {
        let mut r = Run::new(Some(&[(1, 150), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
        let t = r.ticket();
        r.both(&json!({ "t": "srv.ready", "ticket": t }));
        r.load();
        assert_eq!(r.a.of("match.go").len(), 1);
        (r, t)
    }
}

#[test]
fn the_nearest_shared_server_takes_the_match() {
    // (server 3 is nearer to the first player, who alone allows it)
    let mut r = Run::new(Some(&[(1, 150), (3, 5), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
    let path = r.b.last("pm.path");
    assert_eq!((&path["referee"], &path["server"]), (&json!(-1), &json!(server(2))));
    assert_eq!(path["ms"], json!([20, 30]));
    let open = r.b.last("srv.open");
    assert_eq!(open["server"], json!(server(2)));
    assert_eq!(open["match"]["slots"], json!(2));
    assert_eq!(open["match"]["humans"], json!([{ "slot": 0, "id": "p0" }, { "slot": 1, "id": "p1" }]));
    let t = r.ticket();
    r.load();
    // (loaded, but one seat is missing)
    r.send(0, &json!({ "t": "srv.ready", "ticket": t }));
    assert!(r.a.of("match.go").is_empty());
    r.send(1, &json!({ "t": "srv.ready", "ticket": t }));
    let go = r.a.last("match.go");
    assert_eq!(go["referee"], json!(format!("{t}.m1")));
    assert_eq!(ticket_of(go["secret"].as_str().unwrap()), Some(t), "the go carries what the ticket was made of");
    assert!(r.calls.lock().unwrap().is_empty(), "the core's own referee is not asked");
    // (the seats' wait is over: nothing changes later)
    r.wait(OPEN_WAIT_MS + 1.0);
    assert_eq!(r.a.of("pm.path").len(), 1);
}

#[test]
fn an_older_game_keeps_the_match_here() {
    let mut r = Run::new(Some(&[(1, 150), (2, 20)]), None, false);
    // (200 ms apart through it: anyone, from 20 s)
    r.wait(20_000.0);
    assert_eq!(r.a.last("pm.path").get("server"), None);
    assert!(r.a.of("srv.open").is_empty());
    r.load();
    assert_eq!(r.a.last("match.go")["referee"], json!("relay.m1"));
    assert_eq!(r.a.last("match.go").get("secret"), None);
}

#[test]
fn players_who_share_no_way_never_meet() {
    let mut r = Run::new(Some(&[(2, 20)]), Some(&[(3, 20)]), false);
    r.wait(120_000.0);
    assert!(r.a.of("queue.found").is_empty() && r.b.of("queue.found").is_empty());
    assert_eq!(r.a.last("queue.state")["on"], json!(true), "each could meet somebody else");
    // (the second one turns on the first one's server)
    r.send(1, &json!({ "t": "srv.list", "servers": [{ "id": server(3), "ms": 20 }, { "id": server(2), "ms": 30 }] }));
    r.wait(250.0);
    assert_eq!(r.a.last("pm.path")["server"], json!(server(2)));
}

#[test]
fn an_epic_sign_in_after_the_hello_counts() {
    let mut r = Run::new(Some(&[(2, 20)]), Some(&[(3, 20)]), false);
    for (n, s) in [(0, 2), (1, 3)] {
        assert!(r.a.of("queue.found").is_empty());
        let epic = format!("e{n}");
        r.send(n, &json!({ "t": "srv.list", "servers": [{ "id": server(s), "ms": 20 }], "epic": epic }));
    }
    // (far apart as far as their round trips tell: anyone, from 20 s)
    r.wait(20_000.0);
    assert_eq!(r.a.of("queue.found").len(), 1);
    assert_eq!(r.a.of("path.peers").len(), 1);
}

#[test]
fn a_player_with_no_way_at_all_is_told() {
    let mut r = Run::new(Some(&[]), Some(&[(2, 20)]), false);
    r.wait(14_750.0);
    assert_eq!(r.a.last("queue.state")["on"], json!(true));
    r.wait(250.0);
    let off = r.a.last("queue.state");
    assert_eq!((&off["on"], &off["why"]), (&json!(false), &json!("noServer")));
    assert_eq!(r.b.last("queue.state")["on"], json!(true));
}

#[test]
fn players_who_share_no_server_are_measured_over_epic() {
    let mut r = Run::new(Some(&[(2, 20)]), Some(&[(3, 20)]), true);
    // (200 ms from the core both: their guess over Epic is allowed from 16.75 s)
    r.wait(16_750.0);
    assert_eq!(r.a.of("path.peers").len(), 1);
    r.send(0, &json!({ "t": "path.report", "relay": 20, "peers": [{ "slot": 1, "rtt": 90 }] }));
    r.send(1, &json!({ "t": "path.report", "relay": 20, "peers": [{ "slot": 0, "rtt": 90 }] }));
    assert_eq!(r.a.last("pm.path")["referee"], json!(0));
}

#[test]
fn a_server_that_fails_gives_way_to_the_next() {
    let mut r = Run::new(Some(&[(1, 150), (2, 20), (3, 50)]), Some(&[(1, 150), (2, 30), (3, 50)]), false);
    let first = r.ticket();
    r.send(0, &json!({ "t": "srv.ready", "ticket": first }));
    r.send(1, &json!({ "t": "srv.failed", "ticket": first, "why": "full" }));
    assert_eq!(r.a.last("srv.end")["ticket"], json!(first));
    assert_eq!(r.a.last("pm.path")["server"], json!(server(3)));
    let second = r.ticket();
    assert_ne!(first, second);
    // (word of the one given up changes nothing)
    r.send(1, &json!({ "t": "srv.failed", "ticket": first, "why": "" }));
    r.both(&json!({ "t": "srv.ready", "ticket": first }));
    assert_eq!(r.a.of("srv.open").len(), 2);
    // nobody gets a seat there: this server, while the players wait at the gate
    r.load();
    assert!(r.a.of("match.go").is_empty());
    r.wait(OPEN_WAIT_MS + 1.0);
    let go = r.a.last("match.go");
    assert_eq!((&go["referee"], go.get("secret")), (&json!("relay.m1"), None));
    assert_eq!(r.calls.lock().unwrap().len(), 1);
}

#[test]
fn a_ticket_is_only_its_players_to_answer() {
    let mut r = Run::new(Some(&[(1, 150), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
    let t = r.ticket();
    let (peer, _log) = MemoryPeer::new("p9", "");
    let k = r.core.connect(Box::new(peer), 0.0);
    r.core.message(k, &json!({ "t": "hello", "proto": PROTOCOL, "name": "X" }).to_string(), 0.0);
    r.core.message(k, &json!({ "t": "srv.failed", "ticket": t }).to_string(), 0.0);
    assert_eq!(r.a.of("srv.open").len(), 1);
}

#[test]
fn the_servers_signed_news_count_once() {
    let (mut r, t) = Run::going();
    let news = |k: u8, n, slot, news| json!({ "t": "srv.news", "news": SignedNews::sign(&key(k), &t, n, slot, news) });
    // (another server's signature, and news with a word changed)
    r.send(0, &news(3, 1, 1, RefNewsWire::Gone));
    let mut forged = news(2, 1, 1, RefNewsWire::Away);
    forged["news"]["news"] = json!("gone");
    r.send(0, &forged);
    assert!(r.a.of("match.away").is_empty() && r.a.of("match.left").is_empty());
    r.send(0, &news(2, 1, 1, RefNewsWire::Away));
    assert_eq!(r.a.of("match.away").len(), 1);
    r.send(0, &news(2, 2, 1, RefNewsWire::Back));
    assert_eq!(r.a.last("match.away")["away"], json!(false));
    // (the first again, late, from the other player: old)
    r.send(1, &news(2, 1, 1, RefNewsWire::Away));
    assert_eq!(r.a.of("match.away").len(), 2);
    r.send(0, &news(2, 3, 1, RefNewsWire::Gone));
    assert_eq!(r.a.last("match.left")["slot"], json!(1));
}

#[test]
fn a_server_all_players_lost_ends_the_match() {
    let (mut r, t) = Run::going();
    r.send(0, &json!({ "t": "srv.lost", "ticket": t }));
    assert!(r.a.of("match.left").is_empty(), "one alone is the server's to rule out");
    r.send(1, &json!({ "t": "srv.lost", "ticket": t }));
    for p in [&r.a, &r.b] {
        assert_eq!(p.last("match.left")["slot"], json!(-1));
        assert_eq!(p.last("srv.end")["ticket"], json!(t));
    }
    assert!(r.calls.lock().unwrap().is_empty());
}

/// A server lost after every seat was taken, in the pre-match or while the levels load: the match goes elsewhere.
#[test]
fn a_server_lost_before_the_go_gives_way_to_the_next() {
    for loading in [false, true] {
        let mut r = Run::new(Some(&[(1, 150), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
        let t = r.ticket();
        r.both(&json!({ "t": "srv.ready", "ticket": t }));
        if loading {
            r.both(&json!({ "t": "pm.perks", "perks": [] }));
            r.send(0, &json!({ "t": "match.loaded" }));
        }
        r.send(0, &json!({ "t": "srv.lost", "ticket": t }));
        assert_eq!(r.b.last("srv.end")["ticket"], json!(t));
        r.send(1, &json!({ "t": "srv.lost", "ticket": t }));
        r.load();
        assert_eq!(r.a.last("match.go")["referee"], json!("relay.m1"));
        assert!(r.a.of("match.left").is_empty());
    }
}

/// A player who leaves while the levels load gives its seat up, though the others play on.
#[test]
fn a_leaver_is_told_to_give_its_seat_up() {
    let mut r = Run::new(Some(&[(1, 150), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
    let t = r.ticket();
    r.both(&json!({ "t": "srv.ready", "ticket": t }));
    r.both(&json!({ "t": "pm.perks", "perks": [] }));
    r.send(0, &json!({ "t": "match.leave" }));
    assert_eq!(r.a.last("srv.end")["ticket"], json!(t));
}

#[test]
fn a_player_who_quits_before_the_match_lets_the_seats_go() {
    let mut r = Run::new(Some(&[(1, 150), (2, 20)]), Some(&[(1, 150), (2, 30)]), false);
    let t = r.ticket();
    r.send(0, &json!({ "t": "pm.leave" }));
    for p in [&r.a, &r.b] {
        assert_eq!(p.last("srv.end")["ticket"], json!(t));
    }
    r.wait(OPEN_WAIT_MS + 1.0);
    assert_eq!(r.b.of("srv.open").len(), 1);
}
