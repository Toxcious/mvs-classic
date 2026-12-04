//! (the port's own) A custom lobby match's rematch vote, as a queue set's game has: a match whose every human's game
//! said in its hello that it takes the vote starts with `vote`; after its results every player votes (its spectators
//! do not), all yes is a rematch of the same players through the pre-match on a map drawn again from the start's
//! maps, a decline or the vote's time ends it and the lobby is free again. A match with an older game in it has no
//! vote: its record ends at match.start as before.

mod common;

use std::sync::{Arc, Mutex};

use common::{ManualClock, MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostRand, SessionKind, SystemRand};
use mvs_protocol::queue_rules::{REMATCH_MS, VOTE_MS};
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

struct Lobby {
    core: Core,
    clock: ManualClock,
    a: Peer,
    b: Peer,
    s: Peer,
}

impl Lobby {
    fn say(&mut self, who: usize, m: Value) {
        let k = [&self.a, &self.b, &self.s][who].key;
        self.core.message(k, &m.to_string(), self.clock.t);
    }

    fn wait(&mut self, ms: f64) {
        self.clock.advance(&mut self.core, ms);
    }

    /// The players lock and send their perks: the match starts.
    fn play_pre_match(&mut self) {
        for p in [0, 1] {
            self.say(p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
        }
        for p in [0, 1] {
            self.say(p, json!({ "t": "pm.perks", "perks": [] }));
        }
    }

    /// The players' results and leaves: the match is over, its vote opens.
    fn end_match(&mut self) {
        for p in [0, 1] {
            self.say(p, json!({ "t": "match.result", "team": 0 }));
            self.say(p, json!({ "t": "match.leave" }));
        }
    }
}

const ENABLED: [&str; 3] = ["map_a", "map_b", "map_c"];
/// The maps the leader's game says hold the match: a rematch draws from these, never map_c.
const HOLD: [&str; 2] = ["map_a", "map_b"];

/// Two players (p0 the leader) and a spectator (p2) in a lobby, its match started; `rematch`: each game's hello says
/// it takes the vote (p1's alone when `old_b`).
fn lobby(rematch: bool, old_b: bool) -> Lobby {
    let rand: Box<dyn HostRand> = Box::new(SystemRand);
    let mut core = Core::new(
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
        },
        0.0,
    );
    let mut peer = |n: usize| {
        let (p, log) = MemoryPeer::new(&format!("p{n}"), "");
        let key = core.connect(Box::new(p), 0.0);
        let takes = rematch && !(old_b && n == 1);
        let mut hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{n}") });
        if takes {
            hello["rematch"] = json!(true);
        }
        core.message(key, &hello.to_string(), 0.0);
        Peer { key, log }
    };
    let (a, b, s) = (peer(0), peer(1), peer(2));
    let mut l = Lobby { core, clock: ManualClock { t: 0.0 }, a, b, s };
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(1, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    l.say(0, json!({ "t": "lobby.invite", "id": "p2", "spectator": true }));
    l.say(2, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    l.say(0, json!({ "t": "lobby.setMaps", "maps": ENABLED }));
    for p in [1, 2] {
        l.say(p, json!({ "t": "lobby.setReady", "on": true }));
    }
    l.say(0, json!({ "t": "lobby.startMatch", "maps": HOLD }));
    assert_eq!(l.a.of("pm.begin").len(), 1, "{:?}", l.a.of("lobby.startFailed"));
    assert_eq!(l.s.of("pm.begin")[0]["watcher"], json!(0), "the spectator watches");
    l.play_pre_match();
    assert_eq!(l.a.of("match.start").len(), 1);
    l
}

fn map_of(start: &Value) -> String {
    start["map"].as_str().expect("a map").to_string()
}

#[test]
fn all_accept_a_rematch_on_another_map_of_the_start() {
    let mut l = lobby(true, false);
    for p in [&l.a, &l.b] {
        assert_eq!(p.of("match.start")[0]["vote"], json!(true), "the players' start has the vote");
    }
    assert!(l.s.of("match.start")[0].get("vote").is_none(), "a spectator has no vote");
    let first = map_of(&l.a.of("match.start")[0]);
    assert!(HOLD.contains(&first.as_str()));
    l.end_match();
    // the spectator is back on the lobby screen; its vote is nobody's
    l.say(2, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(2, json!({ "t": "match.vote", "yes": false }));
    assert!(l.a.of("match.votes").is_empty() && l.a.of("match.set").is_empty(), "the spectator does not vote");
    // the leader cannot start or change the lobby while the vote runs
    l.say(0, json!({ "t": "lobby.setMatchDuration", "sec": 60 }));
    assert!(l.a.of("lobby.state").last().unwrap()["ev"] != "matchDuration", "no change in the vote");
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    l.say(1, json!({ "t": "match.vote", "yes": true }));
    for p in [&l.a, &l.b] {
        let votes: Vec<(u64, bool)> =
            p.of("match.votes").iter().map(|v| (v["slot"].as_u64().unwrap(), v["yes"].as_bool().unwrap())).collect();
        assert_eq!(votes, [(0, true), (1, true)]);
        assert_eq!(p.of("match.set"), [json!({ "t": "match.set", "rematch": true, "wins": [1, 0], "game": 1 })]);
    }
    assert!(l.s.of("match.votes").is_empty() && l.s.of("match.set").is_empty(), "nothing to the spectator");
    // the rematch's pre-match: the same players, the spectator watching it
    l.wait(REMATCH_MS);
    for (slot, p) in [&l.a, &l.b].into_iter().enumerate() {
        let begin = p.of("pm.begin");
        assert_eq!(begin.len(), 2);
        assert_eq!((&begin[1]["kind"], &begin[1]["me"]), (&json!("lobby"), &json!(slot)));
        assert_eq!(begin[1]["rematch"], json!({ "game": 2, "wins": [1, 0] }));
        let ids: Vec<&str> =
            begin[1]["players"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["p0", "p1"]);
    }
    let watch = l.s.of("pm.begin");
    assert_eq!((watch.len(), &watch[1]["watcher"]), (2, &json!(0)), "the spectator watches the rematch");
    let second = watch[1]["map"].as_str().unwrap().to_string();
    assert!(HOLD.contains(&second.as_str()) && second != first, "another map of the start's: {first} {second}");
    l.play_pre_match();
    for p in [&l.a, &l.b] {
        let start = &p.of("match.start")[1];
        assert_eq!((map_of(start), &start["vote"]), (second.clone(), &json!(true)));
        assert_eq!(start["setup"]["spectators"], json!([{ "accountId": "p2", "username": "Player2" }]));
    }
    assert_eq!(map_of(&l.s.of("match.start")[1]), second);
    // the third match: the start's maps played, the next one is not the last
    l.end_match();
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    l.say(1, json!({ "t": "match.vote", "yes": true }));
    l.wait(REMATCH_MS);
    l.play_pre_match();
    assert_eq!(map_of(&l.a.of("match.start")[2]), first);
}

#[test]
fn a_decline_ends_the_vote_and_frees_the_lobby() {
    let mut l = lobby(true, false);
    l.end_match();
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    l.say(1, json!({ "t": "match.vote", "yes": false }));
    for p in [&l.a, &l.b] {
        assert_eq!(p.of("match.set")[0]["rematch"], json!(false));
    }
    l.wait(REMATCH_MS + VOTE_MS);
    assert_eq!(l.a.of("pm.begin").len(), 1, "no rematch");
    // back to the lobby: its screens up, a new start of the leader's
    for p in [0, 1, 2] {
        l.say(p, json!({ "t": "lobby.enter", "compat": "c1" }));
    }
    for p in [1, 2] {
        l.say(p, json!({ "t": "lobby.setReady", "on": true }));
    }
    l.say(0, json!({ "t": "lobby.startMatch", "maps": HOLD }));
    assert_eq!(l.a.of("pm.begin").len(), 2, "{:?}", l.a.of("lobby.startFailed"));
    assert!(l.a.of("pm.begin")[1].get("rematch").is_none(), "a start of its own");
}

#[test]
fn a_player_back_in_the_lobby_declines() {
    let mut l = lobby(true, false);
    l.end_match();
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    // (an older game goes back to the lobby at its results' end)
    l.say(1, json!({ "t": "lobby.enter", "compat": "c1" }));
    let votes = l.a.of("match.votes");
    assert_eq!(votes.last().map(|v| (&v["slot"], &v["yes"])), Some((&json!(1), &json!(false))));
    assert_eq!(l.a.of("match.set")[0]["rematch"], json!(false));
}

#[test]
fn the_vote_s_time_ends_it() {
    let mut l = lobby(true, false);
    l.end_match();
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    l.wait(VOTE_MS - 1.0);
    assert!(l.a.of("match.set").is_empty());
    l.wait(1.0);
    for p in [&l.a, &l.b] {
        assert_eq!(p.of("match.set")[0]["rematch"], json!(false));
    }
    l.wait(REMATCH_MS);
    assert_eq!(l.b.of("pm.begin").len(), 1, "no rematch");
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(0, json!({ "t": "lobby.setMatchDuration", "sec": 60 }));
    assert_eq!(l.a.of("lobby.state").last().unwrap()["ev"], "matchDuration", "the lobby is the leader's again");
}

#[test]
fn an_older_game_in_the_match_holds_no_vote() {
    let mut l = lobby(true, true);
    for p in [&l.a, &l.b] {
        assert!(p.of("match.start")[0].get("vote").is_none());
    }
    l.end_match();
    l.say(0, json!({ "t": "match.vote", "yes": true }));
    l.wait(VOTE_MS + REMATCH_MS);
    assert!(l.a.of("match.votes").is_empty() && l.a.of("match.set").is_empty());
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(0, json!({ "t": "lobby.setMatchDuration", "sec": 60 }));
    assert_eq!(l.a.of("lobby.state").last().unwrap()["ev"], "matchDuration");
}
