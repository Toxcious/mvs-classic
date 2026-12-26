//! A custom lobby with two spectators on the core: an invite as a spectator lands its joiner in the spectators, a
//! player moves to them and back, the start waits for no spectator, the pre-match and the match start name each
//! spectator by its watcher index (no slot), the match's go reaches them and its referee is told them, a spectator's
//! leave reaches the referee, and the match's record has no spectator in it. The lobby's leader as a spectator: its
//! leave ends the match, but not once a result is in.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostRand, MatchReferee, RefereeStart, SessionKind, SystemRand};
use mvs_protocol::match_wire::MAX_SLOTS;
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

/// The referee's calls as text.
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<String>>>);

struct TestReferee(Calls);

impl MatchReferee for TestReferee {
    fn start(&mut self, m: &RefereeStart, _now: f64) -> String {
        let ids: Vec<&str> = m.humans.iter().map(|h| h.id.as_str()).collect();
        let line = format!("start {} {} watchers {}", m.match_id, ids.join(" "), m.watchers.join(" "));
        self.0.0.lock().expect("calls").push(line);
        format!("ref.m{}", m.match_id)
    }

    fn left(&mut self, match_id: u32, slot: u32) {
        self.0.0.lock().expect("calls").push(format!("left {match_id} {slot}"));
    }

    fn end(&mut self, match_id: u32) {
        self.0.0.lock().expect("calls").push(format!("end {match_id}"));
    }

    fn watcher_left(&mut self, match_id: u32, watcher: u32) {
        self.0.0.lock().expect("calls").push(format!("watcher left {match_id} {watcher}"));
    }

    fn watcher_joined(&mut self, match_id: u32, watcher: u32, id: &str) {
        self.0.0.lock().expect("calls").push(format!("watcher joined {match_id} {watcher} {id}"));
    }
}

fn core(calls: &Calls) -> Core {
    let rand: Box<dyn HostRand> = Box::new(SystemRand);
    Core::new(
        HostOptions {
            kind: SessionKind::Custom,
            host: "p0".to_string(),
            name: None,
            lobby_id: Some("L1".to_string()),
            times: HOST_TIMES,
            referee: Some(Box::new(TestReferee(calls.clone()))),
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

fn ids(v: &Value) -> Vec<String> {
    v.as_array().expect("rows").iter().map(|p| p["accountId"].as_str().expect("an id").to_string()).collect()
}

#[test]
fn two_spectators_watch_a_lobby_match() {
    let calls = Calls::default();
    let mut core = core(&calls);
    let (a, b, s1, s2) = (peer(&mut core, 0), peer(&mut core, 1), peer(&mut core, 2), peer(&mut core, 3));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    // an invite as a spectator: the join lands in the spectators
    say(&mut core, &a, json!({ "t": "lobby.invite", "id": "p2", "spectator": true }), 0.0);
    say(&mut core, &s1, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    assert_eq!(ids(&a.state()["spectators"]), ["p2"]);
    // a player joins the spectators, and back; then by a move of its own
    say(&mut core, &s2, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    assert!(ids(&a.state()["spectators"]) == ["p2"], "an invite without spectator: a player");
    say(&mut core, &s2, json!({ "t": "lobby.joinSpectators" }), 0.0);
    assert_eq!(ids(&a.state()["spectators"]), ["p2", "p3"]);
    say(&mut core, &s2, json!({ "t": "lobby.joinPlayers" }), 0.0);
    assert_eq!(ids(&a.state()["spectators"]), ["p2"]);
    say(&mut core, &s2, json!({ "t": "lobby.joinSpectators" }), 0.0);
    let st = a.state();
    assert_eq!(ids(&st["spectators"]), ["p2", "p3"]);
    let players: Vec<String> = st["teams"].as_array().unwrap().iter().flat_map(ids).collect();
    assert_eq!(players, ["p0", "p1"]);

    // a spectator is not waited for: the players ready start it, s1 ready or not
    say(&mut core, &s1, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(a.of("lobby.startFailed").len(), 1, "a player not ready");
    say(&mut core, &b, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    assert!(!a.state()["ready"].as_array().unwrap().contains(&json!("p3")), "s2 is not ready");
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    let no_slot = json!(MAX_SLOTS);
    for (i, s) in [&s1, &s2].into_iter().enumerate() {
        let begin = &s.of("pm.begin")[0];
        assert_eq!((&begin["me"], &begin["watcher"]), (&no_slot, &json!(i)), "{begin}");
    }
    assert!(a.of("pm.begin")[0].get("watcher").is_none());
    // a spectator's pick and perks are not taken; the players' start the match
    say(&mut core, &s1, json!({ "t": "pm.lock", "character": "", "skin": "" }), 0.0);
    say(&mut core, &s1, json!({ "t": "pm.perks", "perks": [] }), 0.0);
    // the spectators see every player's preview, lock, the reveal with the lobby's map, and the perks' ready marks
    say(&mut core, &a, json!({ "t": "pm.preview", "character": "", "skin": "" }), 0.0);
    for s in [&s1, &s2] {
        assert_eq!(s.of("pm.preview").len(), 1, "a preview of a player of the other team too");
    }
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "", "skin": "" }), 0.0);
    }
    for s in [&s1, &s2] {
        assert_eq!(s.of("pm.locked").len(), 2, "both players' locks");
        assert_eq!(s.of("pm.all").len(), 1);
        assert_eq!(s.of("pm.all")[0]["map"], s.of("pm.begin")[0]["map"], "the lobby's map from the begin");
    }
    assert!(s1.of("pm.ready").is_empty() && a.of("pm.ready").is_empty(), "no perk of a spectator counted");
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.perks", "perks": [] }), 0.0);
    }
    assert_eq!(s1.of("pm.ready").len(), 2, "the players' perks, not the spectator's");
    let spectators =
        json!([{ "accountId": "p2", "username": "Player2" }, { "accountId": "p3", "username": "Player3" }]);
    for (slot, p) in [&a, &b].into_iter().enumerate() {
        let start = &p.of("match.start")[0];
        assert_eq!((&start["slot"], start.get("watcher")), (&json!(slot), None));
        assert_eq!(start["setup"]["spectators"], spectators);
        assert_eq!(start["setup"]["players"].as_array().unwrap().len(), 2, "a spectator has no slot");
    }
    for (i, s) in [&s1, &s2].into_iter().enumerate() {
        let start = &s.of("match.start")[0];
        assert_eq!((&start["slot"], &start["watcher"]), (&no_slot, &json!(i)), "{start}");
        assert_eq!(start["setup"]["spectators"], spectators);
        assert!(start.get("local").is_none());
    }

    // the go: the referee is told the spectators by watcher index, and they get the go
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "match.loaded" }), 0.0);
    }
    assert_eq!(calls.0.lock().unwrap().clone(), ["start 1 p0 p1 watchers p2 p3"]);
    for p in [&a, &b, &s1, &s2] {
        let go = p.of("match.go");
        assert_eq!(go.len(), 1);
        assert_eq!(go[0]["referee"], "ref.m1");
    }
    // a spectator's chat reaches everyone as all chat
    say(&mut core, &s1, json!({ "t": "chat", "text": "hi", "all": false }), 0.0);
    for p in [&a, &b, &s2] {
        assert_eq!(p.of("chat").last().map(|c| c["to"].clone()), Some(json!("all")), "{:?}", p.of("chat"));
    }
    // a spectator leaves: the referee is told its watcher index
    say(&mut core, &s1, json!({ "t": "match.leave" }), 0.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher left 1 0");
    // the players' results: the record has the players only, and goes to them alone
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "match.result", "team": 0 }), 10_000.0);
        say(&mut core, p, json!({ "t": "match.leave" }), 10_000.0);
    }
    let record = &a.of("match.record")[0]["record"];
    let in_it: Vec<&str> = record["players"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(in_it, ["p0", "p1"]);
    assert!(s1.of("match.record").is_empty() && s2.of("match.record").is_empty());
    // the last player out: the match is over for the spectator still watching
    let left = s2.of("match.left");
    assert_eq!(left.last().map(|m| m["slot"].clone()), Some(json!(-1)), "{left:?}");
}

#[test]
fn a_full_spectator_block_refuses_and_a_spectator_is_kicked() {
    let calls = Calls::default();
    let mut core = core(&calls);
    let a = peer(&mut core, 0);
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    let mut ps = Vec::new();
    for n in 1..=5 {
        say(&mut core, &a, json!({ "t": "lobby.invite", "id": format!("p{n}"), "spectator": true }), 0.0);
        let p = peer(&mut core, n);
        say(&mut core, &p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
        ps.push(p);
    }
    assert_eq!(ids(&a.state()["spectators"]), ["p1", "p2", "p3", "p4"]);
    assert_eq!(ps[4].of("lobby.error").last().map(|e| e["why"].clone()), Some(json!("lobby_full")));
    say(&mut core, &a, json!({ "t": "lobby.kickPlayer", "id": "p2" }), 0.0);
    assert_eq!(ids(&a.state()["spectators"]), ["p1", "p3", "p4"]);
    assert_eq!(ps[1].of("lobby.kicked").len(), 1);
    // a promoted spectator leads
    say(&mut core, &a, json!({ "t": "lobby.promoteNewLeader", "id": "p1" }), 0.0);
    assert_eq!(a.state()["leaderId"], "p1");
}

/// (the port's own) Spectators that join a lobby's match under way: a new member invited as a spectator and a member
/// who moves to the spectators each take the first free watcher index, get the match's pm.begin and match.start as a
/// spectator's, and once their level is loaded the referee is told them and their go has no time ahead. A spectator
/// that left the match is not joined to it again.
#[test]
fn a_spectator_joins_a_match_under_way() {
    let calls = Calls::default();
    let mut core = core(&calls);
    let (a, b, s1) = (peer(&mut core, 0), peer(&mut core, 1), peer(&mut core, 2));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &b, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.invite", "id": "p2", "spectator": true }), 0.0);
    say(&mut core, &s1, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
    for p in [&b, &s1] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    }
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "", "skin": "" }), 0.0);
    }
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "pm.perks", "perks": [] }), 0.0);
    }
    for p in [&a, &b] {
        say(&mut core, p, json!({ "t": "match.loaded" }), 0.0);
    }
    assert_eq!(calls.0.lock().unwrap().clone(), ["start 1 p0 p1 watchers p2"]);
    // the spectator leaves the match: its index is free
    say(&mut core, &s1, json!({ "t": "match.leave" }), 1000.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher left 1 0");

    // a new member invited as a spectator joins under way: watcher 0, the match's begin and start
    say(&mut core, &a, json!({ "t": "lobby.invite", "id": "p3", "spectator": true }), 2000.0);
    let s2 = peer(&mut core, 3);
    say(&mut core, &s2, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 2000.0);
    let no_slot = json!(MAX_SLOTS);
    let begin = &s2.of("pm.begin")[0];
    assert_eq!((&begin["me"], &begin["watcher"]), (&no_slot, &json!(0)), "{begin}");
    assert_eq!(begin["id"], a.of("pm.begin")[0]["id"]);
    let start = &s2.of("match.start")[0];
    let player = &a.of("match.start")[0];
    assert_eq!((&start["slot"], &start["watcher"]), (&no_slot, &json!(0)), "{start}");
    assert_eq!((&start["seed"], &start["matchId"]), (&player["seed"], &player["matchId"]));
    assert_eq!(start["setup"]["players"], player["setup"]["players"]);
    assert_eq!(start["setup"]["spectators"], json!([{ "accountId": "p3", "username": "Player3" }]));
    assert!(s2.of("match.go").is_empty(), "no go before its level is loaded");
    // its level loaded: the referee adds it and its go has no time ahead
    say(&mut core, &s2, json!({ "t": "match.loaded" }), 5000.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher joined 1 0 p3");
    let go = &s2.of("match.go")[0];
    assert_eq!((&go["in"], &go["referee"], &go["peers"]), (&json!(0), &json!("ref.m1"), &a.of("match.go")[0]["peers"]));
    // a second match.loaded changes nothing
    say(&mut core, &s2, json!({ "t": "match.loaded" }), 5000.0);
    assert_eq!(s2.of("match.go").len(), 1);

    // the spectator that left comes back to the lobby screen: not joined again
    say(&mut core, &s1, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 6000.0);
    assert_eq!(s1.of("match.start").len(), 1);

    // a member on a team moves to the spectators under way: the next index
    let p = peer(&mut core, 4);
    say(&mut core, &p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 7000.0);
    assert!(p.of("match.start").is_empty(), "a player joins no match under way");
    say(&mut core, &p, json!({ "t": "lobby.joinSpectators" }), 7000.0);
    let start = &p.of("match.start")[0];
    assert_eq!(start["watcher"], json!(1), "{start}");
    say(&mut core, &p, json!({ "t": "match.loaded" }), 8000.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher joined 1 1 p4");
    // its leave frees the index for the referee
    say(&mut core, &p, json!({ "t": "match.leave" }), 9000.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher left 1 1");
}

/// A match of p1 and p2 going, watched by the lobby's leader p0.
fn watched_by_the_leader(calls: &Calls) -> (Core, [Peer; 3]) {
    let mut core = core(calls);
    let (a, b, c) = (peer(&mut core, 0), peer(&mut core, 1), peer(&mut core, 2));
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.joinSpectators" }), 0.0);
    for p in [&b, &c] {
        say(&mut core, p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }), 0.0);
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }), 0.0);
    }
    assert_eq!(ids(&a.state()["spectators"]), ["p0"]);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(b.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    for m in [
        json!({ "t": "pm.lock", "character": "", "skin": "" }),
        json!({ "t": "pm.perks", "perks": [] }),
        json!({ "t": "match.loaded" }),
    ] {
        for p in [&b, &c] {
            say(&mut core, p, m.clone(), 0.0);
        }
    }
    assert_eq!(a.of("match.go").len(), 1, "the leader watches");
    (core, [a, b, c])
}

#[test]
fn the_leader_spectator_leaving_after_a_result_makes_no_leaver() {
    let calls = Calls::default();
    let (mut core, [a, b, c]) = watched_by_the_leader(&calls);
    say(&mut core, &b, json!({ "t": "match.result", "team": 0 }), 10_000.0);
    say(&mut core, &a, json!({ "t": "match.leave" }), 10_000.0);
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "watcher left 1 0");
    for p in [&b, &c] {
        assert!(p.of("match.left").is_empty(), "the match goes on to the slower game's end: {:?}", p.of("match.left"));
        assert!(p.of("match.record").is_empty(), "the last result is waited for");
    }
    say(&mut core, &c, json!({ "t": "match.result", "team": 0 }), 11_000.0);
    for p in [&b, &c] {
        let records = p.of("match.record");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].get("left"), None, "no leaver: {}", records[0]);
    }
    for p in [&b, &c] {
        say(&mut core, p, json!({ "t": "match.leave" }), 12_000.0);
    }
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "end 1");
}

#[test]
fn the_leader_spectator_leaving_before_any_result_ends_the_match() {
    let calls = Calls::default();
    let (mut core, [a, b, c]) = watched_by_the_leader(&calls);
    say(&mut core, &a, json!({ "t": "match.leave" }), 10_000.0);
    for p in [&b, &c] {
        let left = p.of("match.left");
        assert_eq!(left.last().map(|m| m["slot"].clone()), Some(json!(-1)), "{left:?}");
        assert!(p.of("match.record").is_empty(), "a match with no result has no record");
    }
    assert_eq!(calls.0.lock().unwrap().last().unwrap(), "end 1");
}

#[test]
fn a_lobby_with_no_player_cannot_start() {
    let calls = Calls::default();
    let mut core = core(&calls);
    let a = peer(&mut core, 0);
    say(&mut core, &a, json!({ "t": "lobby.enter", "compat": "c1" }), 0.0);
    say(&mut core, &a, json!({ "t": "lobby.joinSpectators" }), 0.0);
    assert_eq!(ids(&a.state()["spectators"]), ["p0"]);
    say(&mut core, &a, json!({ "t": "lobby.startMatch" }), 0.0);
    assert_eq!(a.of("lobby.startFailed").len(), 1);
    assert!(a.of("pm.begin").is_empty());
}
