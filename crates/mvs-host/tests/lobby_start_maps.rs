//! The maps a custom lobby's match draws from. The core has no map data: the leader's game sends with its
//! `lobby.startMatch` the enabled maps whose rotation holds the match (a Free For All, no 1 vs 1 map), and the core
//! draws only from those of them the lobby has enabled; a member cannot start, and a list with none enabled refuses
//! the start.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostRand, SessionKind, SystemRand};
use mvs_protocol::version::PROTOCOL;
use serde_json::{Value, json};

struct Peer {
    key: ConnKey,
    log: Arc<Mutex<PeerLog>>,
}

impl Peer {
    fn of(&self, t: &str) -> Vec<Value> {
        self.log.lock().expect("log").got.iter().filter(|m| m["t"] == t).cloned().collect()
    }
}

fn core() -> Core {
    let rand: Box<dyn HostRand> = Box::new(SystemRand);
    Core::new(
        HostOptions {
            kind: SessionKind::Custom,
            host: "p0".to_string(),
            name: None,
            lobby_id: Some("L1".to_string()),
            times: HOST_TIMES,
            referee: None,
            rand,
            log: Some(Box::new(|_| {})),
            paths: false,
            server: String::new(),
        },
        0.0,
    )
}

fn peer(core: &mut Core, n: usize) -> Peer {
    let (p, log) = MemoryPeer::new(&format!("p{n}"), "");
    let key = core.connect(Box::new(p), 0.0);
    let p = Peer { key, log };
    say(core, &p, json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{n}") }), 0.0);
    p
}

fn say(core: &mut Core, p: &Peer, m: Value, now: f64) {
    core.message(p.key, &m.to_string(), now);
}

#[test]
fn a_free_for_all_starts_only_on_the_maps_the_leaders_game_sends() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 1 }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    for _ in 0..2 {
        let bot = json!({ "t": "lobby.addBot", "team": 0, "character": "shaggy", "skin": "", "difficulty": 4 });
        say(&mut core, &a, bot, 0.0);
    }
    let maps = json!(["map_m011_small", "map_m011_largenoplat"]);
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": maps }), 0.0);
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    }
    // a member's start, and a leader's whose list holds no enabled map: refused
    say(&mut core, &b, json!({ "t": "lobby.startMatch", "maps": ["map_m011_largenoplat"] }), 0.0);
    assert_eq!(b.of("lobby.startFailed").len(), 1, "a member cannot start");
    say(&mut core, &a, json!({ "t": "lobby.startMatch", "maps": ["map_m009"] }), 0.0);
    assert_eq!(a.of("lobby.startFailed").len(), 1, "no enabled map sent");
    assert!(a.of("pm.begin").is_empty());
    // a start whose maps were judged for another shape (a 1 vs 1 or a big match; the lobby is a Free For All of
    // four), or whose shape does not read: refused
    let judged = |shape: Value| json!({ "t": "lobby.startMatch", "maps": ["map_m011_largenoplat"], "shape": shape });
    say(&mut core, &a, judged(json!({ "teamStyle": 0, "big": false })), 0.0);
    say(&mut core, &a, judged(json!({ "teamStyle": 2, "big": true })), 0.0);
    say(&mut core, &a, judged(json!("ffa")), 0.0);
    assert_eq!(a.of("lobby.startFailed").len(), 4, "three wrong shapes refused");
    assert!(a.of("pm.begin").is_empty());
    // the leader's game's list and the lobby's shape: Sky Arena alone, of the two enabled
    say(&mut core, &a, judged(json!({ "teamStyle": 2, "big": false })), 0.0);
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }), 0.0);
    }
    let later = 600_000.0;
    core.pump(later);
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.perks", "perks": [] }), later);
    }
    for p in [&a, &b] {
        let start = p.of("match.start");
        assert_eq!(start.len(), 1, "a match.start");
        assert_eq!(start[0]["map"], json!("map_m011_largenoplat"));
    }
}
