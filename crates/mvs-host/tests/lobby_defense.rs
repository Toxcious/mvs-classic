//! The custom lobby's match timer and Defense options on the core: the leader's `lobby.setOption` for `parry` and
//! `dodge` reaches every member's state; a member's is refused, and so is a value that is no setting of the row
//! (the wrong type, a count or refill outside the lists).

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
    fn state(&self) -> Value {
        let log = self.log.lock().expect("log");
        let last = log.got.iter().rev().find(|m| m["t"] == "lobby.state").expect("a lobby state");
        last["data"].clone()
    }

    fn options(&self) -> Value {
        self.state()["options"].clone()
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

fn set(core: &mut Core, p: &Peer, key: &str, value: Value) {
    say(core, p, json!({ "t": "lobby.setOption", "key": key, "value": value }), 0.0);
}

#[test]
fn gameplay_changes_require_a_new_ready_vote_but_invalid_edits_and_repeats_do_not() {
    use mvs_mutators::Physics;
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    let ready = common::ready(&b.log);
    say(&mut core, &b, ready.clone(), 0.0);
    let p = Physics { gravity: 50, size: 125, ..Physics::default() };
    set(&mut core, &b, "physics", json!(p));
    set(&mut core, &a, "physics", json!(Physics { size: 0, ..p }));
    set(&mut core, &a, "invitedOnly", json!(true));
    assert!(a.options().get("physics").is_none());
    assert_eq!(a.state()["ready"], json!(["p0", "p1"]));
    set(&mut core, &a, "physics", json!(p));
    assert_eq!(b.options()["physics"], json!(p));
    assert_eq!(b.state()["ready"], json!(["p0"]));
    say(&mut core, &a, json!({"t":"lobby.startMatch"}), 0.0);
    assert!(!b.log.lock().unwrap().got.iter().any(|m| m["t"] == "pm.begin"));
    // Neither a late Ready nor a missing revision can approve the replacement.
    say(&mut core, &b, ready.clone(), 0.0);
    say(&mut core, &b, json!({"t":"lobby.setReady", "on":true}), 0.0);
    assert_eq!(b.state()["ready"], json!(["p0"]));
    say(&mut core, &b, common::ready(&b.log), 0.0);
    set(&mut core, &a, "physics", json!(p));
    set(&mut core, &a, "koCam", json!(false));
    set(&mut core, &a, "koZoom", json!(true));
    assert_eq!(a.state()["ready"], json!(["p0", "p1"]));
    say(&mut core, &b, json!({"t":"lobby.setReady","on":false,"revision":ready["revision"]}), 0.0);
    assert_eq!(b.state()["ready"], json!(["p0"]));
    say(&mut core, &b, common::ready(&b.log), 0.0);
    set(&mut core, &a, "physics", json!(Physics::default()));
    assert!(b.options().get("physics").is_none());
    assert_eq!(b.state()["ready"], json!(["p0"]));

    // An edit sent before a team swap cannot be applied to another player.
    let scoped = p.with_scope(6, 1, Physics { jump: 125, ..p });
    let mut edit = json!({"t":"lobby.setOption","key":"physics","value":scoped,"slots":["p1","p0"]});
    say(&mut core, &a, edit.clone(), 0.0);
    assert!(a.options().get("physics").is_none());
    edit["slots"] = json!(["p0", "p1"]);
    say(&mut core, &a, edit, 0.0);
    assert_eq!(b.options()["physics"], json!(scoped));
}

#[test]
fn the_host_keeps_a_clock_for_score_only_free_for_all() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    let time = |sec: u32| json!({ "t": "lobby.setMatchDuration", "sec": sec });

    say(&mut core, &a, time(0), 0.0);
    assert_eq!(b.state()["matchDuration"], 0);
    say(&mut core, &a, json!({ "t": "lobby.setTeamStyle", "style": 1 }), 0.0);
    assert_eq!(b.state()["teamStyle"], 1);
    assert_eq!(b.state()["matchDuration"], 420);
    say(&mut core, &a, time(300), 0.0);
    say(&mut core, &b, time(120), 0.0);
    say(&mut core, &a, time(0), 0.0);
    assert_eq!(a.state()["matchDuration"], 300);
    assert_eq!(b.state()["matchDuration"], 300);

    set(&mut core, &a, "stocks", json!(true));
    say(&mut core, &a, time(0), 0.0);
    assert_eq!(b.state()["matchDuration"], 0);
    set(&mut core, &a, "stocks", json!(false));
    assert_eq!(a.state()["matchDuration"], 420);
    assert_eq!(b.state()["matchDuration"], 420);
}

#[test]
fn the_leaders_parry_and_dodge_reach_the_members_and_bad_values_are_refused() {
    let mut core = core();
    let (a, b) = (peer(&mut core, 0), peer(&mut core, 1));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    let o = b.options();
    assert!(o.get("parry").is_none() && o.get("dodge").is_none(), "the defaults are left off the state: {o}");

    // a member's change is refused
    set(&mut core, &b, "parry", json!(true));
    set(&mut core, &b, "dodge", json!({ "on": true, "count": 6, "recharge": 2, "onHits": true, "steady": true }));
    let o = b.options();
    assert!(o.get("parry").is_none() && o.get("dodge").is_none(), "a member's change: {o}");

    // values that are no setting of the row
    set(&mut core, &a, "parry", json!(1));
    set(&mut core, &a, "dodge", json!(true));
    set(&mut core, &a, "dodge", json!({ "on": true, "count": 7, "recharge": 2, "onHits": false, "steady": false }));
    set(&mut core, &a, "dodge", json!({ "on": true, "count": 6, "recharge": 5, "onHits": false, "steady": false }));
    set(&mut core, &a, "dodge", json!({ "on": true, "count": 600, "recharge": 2, "onHits": false, "steady": false }));
    set(&mut core, &a, "dodge", json!({ "on": true, "count": 6 }));
    let o = b.options();
    assert!(o.get("parry").is_none() && o.get("dodge").is_none(), "refused values: {o}");

    // the leader's reach every member
    let custom = json!({ "on": true, "count": 6, "recharge": 2, "onHits": true, "steady": true });
    set(&mut core, &a, "parry", json!(true));
    set(&mut core, &a, "dodge", custom.clone());
    let o = b.options();
    assert_eq!((&o["parry"], &o["dodge"]), (&json!(true), &custom), "the leader's: {o}");

    // the switch back on Beta keeps the rows' choices
    let beta = json!({ "on": false, "count": 6, "recharge": 2, "onHits": true, "steady": true });
    set(&mut core, &a, "dodge", beta.clone());
    assert_eq!(b.options()["dodge"], beta);
}
