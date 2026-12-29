//! (the port's own) A custom lobby's name on the core: the leader's `lobby.setName` reaches every member's state
//! and the public listing as its `title`; a member's is refused, a name with a word of the bad-words list is not
//! taken, and an empty one clears it.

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

    fn state(&self) -> Value {
        self.of("lobby.state").last().expect("a lobby state")["data"].clone()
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
fn the_leaders_name_reaches_the_members_and_the_listing() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    assert!(b.state().get("name").is_none(), "unset: not sent, as an older core's lobby");
    assert_eq!(b.state()["options"]["public"], true);
    assert_eq!(b.state()["options"]["invitedOnly"], false);
    let listing = |core: &mut Core| {
        core.take_events().into_iter().rev().find_map(|e| match e {
            mvs_host::HostEvent::Listing(t) => t,
            _ => None,
        })
    };
    let first = listing(&mut core).expect("a public lobby is listed");
    assert!(!first.contains("title"), "no name: the listing an older game wrote: {first}");

    say(&mut core, &b, json!({ "t": "lobby.setName", "name": "Mine" }), 0.0);
    assert!(b.state().get("name").is_none(), "a member's name is refused");

    say(&mut core, &a, json!({ "t": "lobby.setName", "name": "  Night   Brawl " }), 0.0);
    assert_eq!(b.state()["name"], "Night Brawl");
    assert_eq!(a.state()["name"], "Night Brawl");
    assert!(listing(&mut core).expect("listed").contains(r#""title":"Night Brawl""#));

    say(&mut core, &a, json!({ "t": "lobby.setName", "name": "fuck you all" }), 0.0);
    assert_eq!(b.state()["name"], "Night Brawl", "a refused name leaves the name");
    say(&mut core, &a, json!({ "t": "lobby.setName", "name": "x".repeat(60) }), 0.0);
    assert_eq!(b.state()["name"].as_str().expect("name").len(), 24);

    say(&mut core, &a, json!({ "t": "lobby.setName", "name": "" }), 0.0);
    assert!(b.state().get("name").is_none(), "an empty name clears it");
    assert!(!listing(&mut core).expect("listed").contains("title"));
}
