//! (the port's own) A custom lobby's highlights on the core: the leader's KO cam option reaches every game's
//! `match.start` (the players' and a spectator's), and the next match does not start while a member is not back in
//! the lobby (its KO cam still showing after its match's end): the leader's start is refused until that member's
//! lobby screen is up and ready again.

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

/// The lobby's pre-match played through to its match.start (every pick and perk sent).
fn pre_match(core: &mut Core, players: &[&Peer], now: f64) {
    for p in players {
        say(core, p, json!({ "t": "pm.lock", "character": "", "skin": "" }), now);
    }
    for p in players {
        say(core, p, json!({ "t": "pm.perks", "perks": [] }), now);
    }
}

#[test]
fn the_ko_cam_reaches_every_start_and_the_next_waits_for_every_member() {
    let mut core = core();
    let (a, b, s) = (peer(&mut core, 0), peer(&mut core, 1), peer(&mut core, 2));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 0 }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.invite", "id": "p2", "spectator": true }), 0.0);
    say(&mut core, &s, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    // a member's option is refused (a new lobby's KO cam is on); the leader's taken
    say(&mut core, &b, json!({ "t": "lobby.setOption", "key": "koCam", "value": false }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setOption", "key": "playOfMatch", "value": false }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setOption", "key": "koZoom", "value": true }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.setOption", "key": "koZoom", "value": false }), 0.0);
    let physics = mvs_mutators::Physics { gravity: 50, jump: 125, ..Default::default() };
    say(&mut core, &a, json!({ "t": "lobby.setOption", "key": "physics", "value": physics }), 0.0);
    for p in [&a, &b, &s] {
        say(&mut core, p, common::ready(&p.log), 0.0);
    }
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    pre_match(&mut core, &[&a, &b], 0.0);
    let want = json!({ "koCam": true, "play": false });
    for p in [&a, &b, &s] {
        let start = p.of("match.start");
        assert_eq!(start.len(), 1, "a match.start");
        assert_eq!(start[0]["highlights"], want, "{}", start[0]);
        assert_eq!(start[0]["setup"]["koZoom"], true);
        assert_eq!(start[0]["setup"]["physics"], json!(physics));
    }

    // the match's end: the leader is back in the lobby and ready at once, the member still shows its KO cam
    let end = 10_000.0;
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "match.result", "team": 0 }), end);
        say(&mut core, p, json!({ "t": "match.leave" }), end);
    }
    say(&mut core, &s, json!({ "t": "match.leave" }), end);
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), end);
    say(&mut core, &a, common::ready(&a.log), end);
    say(&mut core, &s, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), end);
    say(&mut core, &s, common::ready(&s.log), end);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), end);
    assert_eq!(a.of("lobby.startFailed").len(), 1, "the member is not back: no start");
    assert_eq!(a.of("pm.begin").len(), 1);

    // the member back and ready: the next match starts, with the option still on
    let back = end + 9000.0;
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), back);
    say(&mut core, &b, common::ready(&b.log), back);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), back);
    assert_eq!(a.of("pm.begin").len(), 2, "{:?}", a.of("lobby.startFailed"));
    pre_match(&mut core, &[&a, &b], back);
    for p in [&a, &b, &s] {
        let start = p.of("match.start");
        assert_eq!(start.len(), 2, "a second match.start");
        assert_eq!(start[1]["highlights"], want, "{}", start[1]);
        assert_eq!(start[1]["setup"]["koZoom"], true);
    }
}

#[test]
fn a_lobby_with_neither_option_sends_no_highlights() {
    let mut core = core();
    let a = peer(&mut core, 0);
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    // (a new lobby starts with the KO cam on)
    say(&mut core, &a, json!({ "t": "lobby.setOption", "key": "koCam", "value": false }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 0 }), 0.0);
    say(
        &mut core,
        &a,
        json!({ "t": "lobby.addBot", "team": 1, "character": "shaggy", "skin": "", "difficulty": 4 }),
        0.0,
    );
    say(&mut core, &a, common::ready(&a.log), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    say(&mut core, &a, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }), 0.0);
    let later = 600_000.0;
    core.pump(later);
    say(&mut core, &a, json!({ "t": "pm.perks", "perks": [] }), later);
    let start = a.of("match.start");
    assert_eq!(start.len(), 1, "a match.start");
    assert!(start[0]["setup"].get("koZoom").is_none());
    assert!(start[0].get("highlights").is_none(), "{}", start[0]);
}
