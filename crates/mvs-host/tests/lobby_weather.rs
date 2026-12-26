//! (the port's own) A custom lobby's weather picks on the core: the leader's `lobby.setMaps` with its `weathers`
//! reaches every member's state, a member's is refused, and the started match's `match.start` carries the pick of the
//! map it starts on.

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
fn the_leaders_picks_reach_the_members_and_the_start() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 0 }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    // (a new lobby: every pick Default, none sent)
    assert!(b.state().get("mapWeathers").is_none(), "{}", b.state());

    // a member's set is refused
    let maps = json!(["map_a", "map_b"]);
    let rain = json!({ "time": "night", "sky": "rain" });
    let none = json!({ "time": "default", "sky": "default" });
    let weathers = json!([rain, { "sky": "snow" }]);
    say(&mut core, &b, json!({ "t": "lobby.setMaps", "maps": maps, "weathers": weathers }), 0.0);
    assert_eq!(b.state()["enabledMaps"], json!(["map_m011_largenoplat"]));

    // the leader's: a pick that does not read is Default (an earlier single pick's id too: the wire takes the pair
    // alone), a map that stays keeps its pick when none are sent
    let weathers = json!([rain, { "sky": "fog" }]);
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": maps, "weathers": weathers }), 0.0);
    assert_eq!(b.state()["enabledMaps"], maps);
    assert_eq!(b.state()["mapWeathers"], json!([rain, none]));
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_c", "map_a"] }), 0.0);
    assert_eq!(b.state()["mapWeathers"], json!([none, rain]));
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_a"], "weathers": ["rain"] }), 0.0);
    assert!(b.state().get("mapWeathers").is_none(), "{}", b.state());

    // sunset Thunder travels to the members as it is
    let thunder = json!({ "time": "sunset", "sky": "thunder" });
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_a"], "weathers": [thunder] }), 0.0);
    assert_eq!(b.state()["mapWeathers"], json!([thunder]));
    // one map, the secret Rave: the members' state and the start name it
    let rave = json!({ "time": "rave", "sky": "clear" });
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_a"], "weathers": [rave] }), 0.0);
    assert_eq!(b.state()["mapWeathers"], json!([rave]));
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    }
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "", "skin": "" }), 0.0);
    }
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.perks", "perks": [] }), 0.0);
    }
    for p in [&a, &b] {
        let start = p.of("match.start");
        assert_eq!(start.len(), 1, "a match.start");
        assert_eq!((&start[0]["map"], &start[0]["weather"]), (&json!("map_a"), &rave));
    }
}

#[test]
fn a_short_weathers_list_leaves_the_other_maps_their_picks() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    let (x, y, z) = (json!({ "sky": "rain" }), json!({ "sky": "snow" }), json!({ "time": "night" }));
    let none = json!({ "time": "default", "sky": "default" });
    let part = |v: &Value, k: &str| v[k].as_str().unwrap_or("default").to_string();
    let full = |v: &Value| json!({ "time": part(v, "time"), "sky": part(v, "sky") });
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_a", "map_b"], "weathers": [x, y] }), 0.0);
    assert_eq!(b.state()["mapWeathers"], json!([full(&x), full(&y)]));
    // A takes the one entry, B keeps its pick, the new C has none: the rules' own rule
    say(&mut core, &a, json!({ "t": "lobby.setMaps", "maps": ["map_a", "map_b", "map_c"], "weathers": [z] }), 0.0);
    assert_eq!(b.state()["mapWeathers"], json!([full(&z), full(&y), none]));
}

#[test]
fn a_default_pick_is_not_sent_at_the_start() {
    let mut core = core();
    let a = peer(&mut core, 0);
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 0 }), 0.0);
    say(
        &mut core,
        &a,
        json!({ "t": "lobby.addBot", "team": 1, "character": "shaggy", "skin": "", "difficulty": 4 }),
        0.0,
    );
    say(
        &mut core,
        &a,
        json!({ "t": "lobby.setMaps", "maps": ["map_a"], "weathers": [{ "time": "default", "sky": "default" }] }),
        0.0,
    );
    say(&mut core, &a, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    say(&mut core, &a, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }), 0.0);
    // (the bot's pick is locked when the pick's time is up)
    let later = 600_000.0;
    core.pump(later);
    say(&mut core, &a, json!({ "t": "pm.perks", "perks": [] }), later);
    let start = a.of("match.start");
    assert_eq!(start.len(), 1, "a match.start");
    assert!(start[0].get("weather").is_none(), "{}", start[0]);
}
