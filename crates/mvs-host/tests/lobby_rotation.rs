//! (the port's own) Winner Stays On: a 1 vs 1 of two humans whose loser goes to the back of a line of the lobby's
//! spectators. Its matches wait for their result with no vote; after each the seats rotate and the lobby stops
//! (`HostTimes::rotation_ms`) naming the next pair, then the next game's pre-match opens by itself once the pair's
//! lobby screens are up. The leader may end it in the stop, a member step out of the line or back in; it ends by
//! itself under three in the rotation. A leaver of a match is its loser.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{ManualClock, MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostRand, SessionKind, SystemRand};
use mvs_protocol::version::PROTOCOL;
use serde_json::{Value, json};

const STOP_MS: f64 = HOST_TIMES.rotation_ms;
const MAPS: [&str; 2] = ["map_a", "map_b"];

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
    p: Vec<Peer>,
}

fn index(id: &str) -> usize {
    id.trim_start_matches('p').parse().expect("a peer's id")
}

impl Lobby {
    fn say(&mut self, who: usize, m: Value) {
        self.core.message(self.p[who].key, &m.to_string(), self.clock.t);
    }

    fn wait(&mut self, ms: f64) {
        self.clock.advance(&mut self.core, ms);
    }

    /// A different stage pool or active rule cancels the automatic start. The
    /// next pair stays seated and must approve the newly checked selection.
    fn approve_change(&mut self, guest: usize) {
        assert!(self.on() && self.data().get("stop").is_none());
        assert_eq!(self.data()["ready"], json!(["p0"]));
        self.say(guest, common::ready(&self.p[guest].log));
        self.say(0, json!({"t":"lobby.startMatch"}));
    }

    /// The lobby as p0 last saw it.
    fn data(&self) -> Value {
        self.p[0].of("lobby.state").last().expect("a lobby state")["data"].clone()
    }

    fn seats(&self) -> Vec<String> {
        let d = self.data();
        let teams = d["teams"].as_array().expect("teams").clone();
        teams.iter().filter_map(|t| t[0]["accountId"].as_str()).map(str::to_string).collect()
    }

    fn line(&self) -> Vec<String> {
        let d = self.data();
        let rows = d["spectators"].as_array().cloned().unwrap_or_default();
        rows.iter().map(|r| r["accountId"].as_str().expect("an id").to_string()).collect()
    }

    fn on(&self) -> bool {
        self.data()["options"]["rotation"] == json!(true)
    }

    /// The seated pair picks and the match starts; `winner` the team their results name (None: the seat at `leaver`
    /// leaves the lobby mid-match and the other names `team`).
    fn play(&mut self, team: i64, leaver: Option<usize>) {
        let seats: Vec<usize> = self.seats().iter().map(|s| index(s)).collect();
        for &s in &seats {
            self.say(s, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
        }
        for &s in &seats {
            self.say(s, json!({ "t": "pm.perks", "perks": [] }));
        }
        for &s in &seats {
            let start = self.p[s].of("match.start");
            assert!(start.last().expect("its match starts").get("vote").is_none(), "no rematch vote");
        }
        if let Some(l) = leaver {
            self.say(l, json!({ "t": "match.leave" }));
            self.say(l, json!({ "t": "lobby.leave" }));
        }
        for &s in seats.iter().filter(|&&s| Some(s) != leaver) {
            self.say(s, json!({ "t": "match.result", "team": team }));
            self.say(s, json!({ "t": "match.leave" }));
        }
        // (every game back on its lobby screen)
        for i in 0..self.p.len() {
            if Some(i) != leaver {
                self.say(i, json!({ "t": "lobby.enter", "compat": "c1" }));
            }
        }
    }

    /// The seated pair picks and its match starts; their indexes.
    fn pick(&mut self) -> Vec<usize> {
        let seats: Vec<usize> = self.seats().iter().map(|s| index(s)).collect();
        for &s in &seats {
            self.say(s, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
        }
        for &s in &seats {
            self.say(s, json!({ "t": "pm.perks", "perks": [] }));
        }
        seats
    }

    /// The pair's match ends with `team` the winner; every game back on its lobby screen but `late`'s.
    fn end(&mut self, team: i64, late: Option<usize>) {
        for s in self.seats().iter().map(|s| index(s)).collect::<Vec<_>>() {
            self.say(s, json!({ "t": "match.result", "team": team }));
            self.say(s, json!({ "t": "match.leave" }));
        }
        for i in 0..self.p.len() {
            if Some(i) != late {
                self.say(i, json!({ "t": "lobby.enter", "compat": "c1" }));
            }
        }
    }

    fn begins(&self, who: usize) -> usize {
        self.p[who].of("pm.begin").iter().filter(|b| b.get("watcher").is_none()).count()
    }
}

/// p0 (the host, the leader) and p1 seated, p2.. in the line, Winner Stays On on and its first match started.
fn rotation(n: usize) -> Lobby {
    let mut l = before_start(n);
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.begins(0), 1, "{:?}", l.p[0].of("lobby.startFailed"));
    l
}

fn before_start(n: usize) -> Lobby {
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
            server: String::new(),
        },
        0.0,
    );
    let mut p = Vec::new();
    for i in 0..n {
        let (peer, log) = MemoryPeer::new(&format!("p{i}"), "");
        let key = core.connect(Box::new(peer), 0.0);
        let hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{i}"), "rematch": true });
        core.message(key, &hello.to_string(), 0.0);
        p.push(Peer { key, log });
    }
    let mut l = Lobby { core, clock: ManualClock { t: 0.0 }, p };
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(1, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    for i in 2..n {
        l.say(0, json!({ "t": "lobby.invite", "id": format!("p{i}"), "spectator": true }));
        l.say(i, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    }
    l.say(0, json!({ "t": "lobby.setMaps", "maps": MAPS }));
    l.say(0, json!({ "t": "lobby.setOption", "key": "rotation", "value": true }));
    assert!(l.on() == (n >= 3), "on with a line of one at least");
    l.say(1, common::ready(&l.p[1].log));
    l
}

#[test]
fn winner_stays_waits_for_the_new_pairs_checks() {
    let mut l = before_start(3);
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_stage_landing","revision":"a".repeat(64)}],"rules":[]}));
    let first = l.p[0].of("lobby.agreement").pop().unwrap();
    let check =
        |a: &Value, status: &str| json!({"t":"lobby.check","generation":a["generation"],"stages":[status],"rules":[]});
    for p in [0, 1, 2] {
        l.say(p, check(&first, "available"));
    }
    l.approve_change(1);
    l.play(0, None);
    let next = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_ne!(first["generation"], next["generation"]);
    assert_eq!(next["players"], json!(["p0", "p2"]));
    l.say(0, check(&next, "available"));
    l.say(2, check(&first, "available"));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 0);
    l.say(2, check(&next, "missing"));
    assert_eq!(l.begins(2), 0);
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_stage_shared","revision":"d".repeat(64)}],"rules":[]}));
    let shared = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_ne!(next["generation"], shared["generation"]);
    l.say(2, check(&next, "available"));
    l.say(0, check(&shared, "available"));
    assert_eq!(l.begins(2), 0);
    l.say(2, check(&shared, "available"));
    l.approve_change(2);
    assert_eq!(l.begins(2), 1);

    // Replacing every package with a plain map during a stop still checks the new pair.
    l.play(0, None);
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_a"}],"rules":[]}));
    let plain = l.p[0].of("lobby.agreement").pop().unwrap();
    assert_eq!(plain["players"], json!(["p0", "p1"]));
    l.say(0, check(&plain, "available"));
    l.wait(STOP_MS);
    assert_eq!(l.begins(1), 1);
    l.say(1, check(&plain, "available"));
    l.approve_change(1);
    assert_eq!(l.begins(1), 2);
    l.pick();
    assert_eq!(l.p[1].of("match.start").pop().unwrap()["map"], "map_a");
}

#[test]
fn winner_stays_draws_from_the_full_rotation_again_for_each_pair() {
    let mut l = before_start(3);
    let weather = json!({"time":"night","sky":"snow"});
    let stages = json!([
        {"map":"map_stage_landing","revision":"a".repeat(64)},
        {"map":"map_stage_bridge","revision":"b".repeat(64),"weather":weather}
    ]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":[]}));
    let check = |a: &Value, stages: [&str; 2]| json!({"t":"lobby.check","generation":a["generation"],"stages":stages,"rules":[]});
    let first = l.p[0].of("lobby.agreement").pop().unwrap();
    l.say(0, check(&first, ["available", "available"]));
    l.say(1, check(&first, ["available", "missing"]));
    l.say(2, check(&first, ["disabled", "available"]));
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, json!({"t":"lobby.startMatch","maps":["map_stage_landing","map_stage_bridge"]}));
    assert_eq!(l.begins(0), 1);
    assert!(l.p[2].of("pm.begin").is_empty(), "the bench cannot watch this draw");
    l.play(0, None);
    assert_eq!(l.p[0].of("match.start")[0]["content"]["stage"], stages[0]);

    let next = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_eq!(next["players"], json!(["p0", "p2"]));
    assert_eq!(next["proposal"]["stages"], stages);
    l.say(0, check(&next, ["available", "available"]));
    l.say(2, check(&next, ["checking", "available"]));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 0, "wait for the entire rotation to finish checking");
    l.say(2, check(&next, ["disabled", "available"]));
    l.approve_change(2);
    assert_eq!(l.begins(2), 1);
    l.pick();
    let start = l.p[2].of("match.start").pop().unwrap();
    assert_eq!(start["content"]["stage"], stages[1]);
    assert_eq!(start["weather"], weather);
}

#[test]
fn winner_stays_restores_a_skipped_rule_for_the_next_pair() {
    let mut l = before_start(3);
    let rules = json!([{"id":"meteor","revision":"a".repeat(64),"settings":[5,-2]}]);
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_a"}],"rules":rules}));
    let check = |a: &Value, rules: Value| json!({"t":"lobby.check","generation":a["generation"],"stages":["available"],"rules":rules});
    let first = l.p[0].of("lobby.agreement").pop().unwrap();
    l.say(0, check(&first, json!(["available"])));
    l.say(1, check(&first, json!(["disabled"])));
    let reduced = l.p[0].of("lobby.agreement").pop().unwrap();
    assert_eq!(reduced["proposal"]["rules"], json!([]));
    assert_eq!(reduced["selectedRules"], rules);
    for p in [0, 1] {
        l.say(p, check(&reduced, json!([])));
    }
    l.approve_change(1);
    l.play(0, None);
    assert_eq!(l.p[0].of("match.start")[0]["content"]["rules"], json!([]));

    let next = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_eq!(next["players"], json!(["p0", "p2"]));
    assert_eq!(next["proposal"]["rules"], rules);
    l.say(0, check(&next, json!(["available"])));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 0);
    l.say(2, check(&next, json!(["available"])));
    l.approve_change(2);
    assert_eq!(l.begins(2), 1);
    l.pick();
    assert_eq!(l.p[2].of("match.start")[0]["content"]["rules"], rules);
}

#[test]
fn only_the_leader_can_pause_a_stage_and_rule_between_games() {
    let mut l = before_start(3);
    // The selected rule can be beyond the limit of every member's display list.
    let mods = json!({
        "stages":[{"id":"map_stage_landing","name":"Landing","revision":"a".repeat(64)}],
        "more":true
    });
    let enter = json!({"t":"lobby.enter","compat":"c1","mods":mods});
    l.say(0, enter.clone());
    let stages = json!([{"map":"map_stage_landing","revision":"a".repeat(64)},{"map":"map_a"}]);
    let rules = json!([{"id":"meteor","revision":"b".repeat(64),"settings":[5,-2]}]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":rules}));
    let stage = |enabled: bool| json!({"t":"lobby.setMod","kind":"stage","id":"map_stage_landing","enabled":enabled});
    let rule = |enabled: bool| json!({"t":"lobby.setMod","kind":"rule","id":"meteor","enabled":enabled});
    let check = |a: &Value, stock: &str, rules: Value| json!({"t":"lobby.check","generation":a["generation"],"stages":["available",stock],"rules":rules});
    let first = l.p[0].of("lobby.agreement").pop().unwrap();
    l.say(1, stage(false));
    l.say(2, rule(false));
    assert_eq!(l.p[0].of("lobby.agreement").pop().unwrap(), first);
    l.say(0, rule(false));
    let no_rule = l.p[1].of("lobby.agreement").pop().unwrap();
    assert_eq!(no_rule["proposal"]["rules"], json!([]));
    assert_eq!(no_rule["selectedRules"], rules);
    l.say(0, stage(false));
    let disabled = l.p[1].of("lobby.agreement").pop().unwrap();
    assert_ne!(disabled["generation"], no_rule["generation"]);
    assert_eq!(disabled["proposal"]["stages"], stages);
    l.say(0, check(&disabled, "available", json!([])));
    l.say(1, check(&no_rule, "available", json!([])));
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert_eq!(l.begins(1), 0, "a stage toggle invalidates the old answer");
    l.say(1, check(&disabled, "available", json!([])));
    l.approve_change(1);
    assert_eq!(l.begins(1), 1);
    l.say(0, stage(true));
    l.say(0, rule(true));
    l.pick();
    assert_eq!(l.p[1].of("match.start")[0]["content"], json!({"stage":stages[1],"rules":[]}));

    l.end(0, Some(0));
    l.say(0, enter);
    let next = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_eq!(next["players"], json!(["p0", "p2"]));
    assert_eq!(next["proposal"], disabled["proposal"], "no changes during a set");
    l.say(0, check(&next, "available", json!([])));
    l.say(2, check(&next, "unsupported", json!([])));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 0, "the only shared stage is disabled");
    l.say(0, rule(true));
    l.say(0, stage(true));
    let restored = l.p[2].of("lobby.agreement").pop().unwrap();
    assert_eq!(restored["proposal"], first["proposal"]);
    l.say(0, check(&restored, "available", json!(["available"])));
    l.say(2, check(&restored, "unsupported", json!(["available"])));
    l.approve_change(2);
    assert_eq!(l.begins(2), 1);
    l.pick();
    assert_eq!(l.p[2].of("match.start")[0]["content"], json!({"stage":stages[0],"rules":rules}));
}

#[test]
fn four_rotate_through_three_matches() {
    let mut l = rotation(4);
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p1".into()], vec!["p2".into(), "p3".into()]));
    assert_eq!(l.p[2].of("pm.begin")[0]["watcher"], json!(0), "the line watches");
    // p0 wins: p1 to the back, p2 in; the stop names the pair
    l.play(0, None);
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p2".into()], vec!["p3".into(), "p1".into()]));
    let stop = l.data()["stop"].clone();
    assert_eq!(stop["pair"], json!(["p0", "p2"]));
    assert!(stop["ms"].as_u64().expect("ms") > 0);
    // no start of the leader's in the stop, and none before its end
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.p[0].of("lobby.startFailed").len(), 1);
    l.wait(STOP_MS - 1.0);
    assert_eq!(l.begins(2), 0);
    l.wait(1.0);
    assert_eq!((l.begins(0), l.begins(2)), (2, 1), "the next pre-match opens by itself, no ready");
    assert_eq!(l.p[1].of("pm.begin").last().unwrap()["watcher"], json!(1), "the loser watches from the line");
    assert!(l.data().get("stop").is_none());
    // p2 wins: p0 to the back, p3 in
    l.play(1, None);
    assert_eq!((l.seats(), l.line()), (vec!["p3".into(), "p2".into()], vec!["p1".into(), "p0".into()]));
    l.wait(STOP_MS);
    assert_eq!(l.begins(3), 1);
    // a draw: both stay
    l.play(-1, None);
    assert_eq!((l.seats(), l.line()), (vec!["p3".into(), "p2".into()], vec!["p1".into(), "p0".into()]));
    l.wait(STOP_MS);
    assert_eq!((l.begins(3), l.begins(2)), (2, 3));
    assert!(l.on());
}

#[test]
fn a_member_who_steps_out_is_skipped_and_a_seated_one_gives_up_the_seat() {
    let mut l = rotation(5);
    l.play(0, None);
    assert_eq!(l.line(), ["p3", "p4", "p1"]);
    // p3 steps out; p2, seated, steps out to the back: p4 takes its seat
    l.say(3, json!({ "t": "lobby.sitOut", "on": true }));
    assert_eq!(l.data()["spectators"][0]["sitsOut"], json!(true));
    l.say(2, json!({ "t": "lobby.sitOut", "on": true }));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p4".into()], vec!["p3".into(), "p1".into(), "p2".into()]));
    assert_eq!(l.data()["stop"]["pair"], json!(["p0", "p4"]));
    l.wait(STOP_MS);
    assert_eq!((l.begins(4), l.begins(3)), (1, 0));
    // p4 loses: p3 is skipped, p1 comes in
    l.play(0, None);
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p1".into()], vec!["p3".into(), "p2".into(), "p4".into()]));
    // p3 back in: the first of the line again
    l.say(3, json!({ "t": "lobby.sitOut", "on": false }));
    l.wait(STOP_MS);
    l.play(0, None);
    assert_eq!(l.seats(), ["p0", "p3"]);
    // a seated player cannot step out during its match
    l.wait(STOP_MS);
    l.say(3, json!({ "t": "lobby.sitOut", "on": true }));
    assert_eq!(l.seats(), ["p0", "p3"]);
}

/// The stop goes to every member with the match's result, while each game is still on its results screen (none back
/// on its lobby screen): the results screen names the next pair and the line from it (`mvs-ui` `results_next`).
#[test]
fn every_member_hears_the_next_pair_at_the_match_s_result() {
    let mut l = rotation(5);
    let seats = l.pick();
    for &s in &seats {
        l.say(s, json!({ "t": "match.result", "team": 1 }));
        l.say(s, json!({ "t": "match.leave" }));
    }
    for (i, p) in l.p.iter().enumerate() {
        let last = p.of("lobby.state").last().expect("a lobby state").clone();
        let d = &last["data"];
        assert_eq!(d["stop"]["pair"], json!(["p2", "p1"]), "p{i}: p0 lost, p2 takes its seat");
        let line: Vec<&str> =
            d["spectators"].as_array().expect("a line").iter().filter_map(|r| r["accountId"].as_str()).collect();
        assert_eq!(line, ["p3", "p4", "p0"], "p{i}: the loser at the back");
    }
}

#[test]
fn the_leader_ends_the_rotation_in_the_stop() {
    let mut l = rotation(3);
    l.play(0, None);
    assert!(l.data().get("stop").is_some());
    // a member who does not lead cannot
    l.say(1, json!({ "t": "lobby.setOption", "key": "rotation", "value": false }));
    assert!(l.on());
    l.say(0, json!({ "t": "lobby.setOption", "key": "rotation", "value": false }));
    assert!(!l.on() && l.data().get("stop").is_none());
    l.wait(STOP_MS * 2.0);
    assert_eq!(l.begins(0), 1, "no next game");
    // a plain lobby: the leader's start, the others ready
    l.say(2, common::ready(&l.p[2].log));
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.begins(0), 2, "{:?}", l.p[0].of("lobby.startFailed"));
}

#[test]
fn under_three_in_the_rotation_ends_it() {
    // a line member steps out in the stop: two left
    let mut l = rotation(3);
    l.play(0, None);
    assert_eq!(l.line(), ["p1"]);
    l.say(1, json!({ "t": "lobby.sitOut", "on": true }));
    assert!(!l.on());
    let last = l.p[0].of("lobby.state").last().unwrap().clone();
    assert_eq!(last["ev"], "options", "the settings show it off");
    l.wait(STOP_MS);
    assert_eq!(l.begins(0), 1);
    // a member leaves in the stop
    let mut l = rotation(3);
    l.play(0, None);
    l.say(1, json!({ "t": "lobby.leave" }));
    assert!(!l.on());
    // two humans and nobody in the line: it does not turn on
    let l = rotation(2);
    assert!(!l.on());
}

#[test]
fn a_leaver_of_the_match_is_its_loser() {
    let mut l = rotation(4);
    // p1 leaves mid-match; p0's game says p1's side won (a bot took the leaver's fighter): p0 stays all the same
    l.play(1, Some(1));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p2".into()], vec!["p3".into()]));
    assert!(l.on());
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 1);
    // the next game's seated player leaves: two in the rotation, it ends at once (a plain lobby, its spectator one)
    l.play(0, Some(2));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into()], vec!["p3".into()]));
    assert!(!l.on());
    l.wait(STOP_MS);
    assert_eq!(l.begins(0), 2, "no next game");
}

#[test]
fn a_seated_player_back_late_holds_the_next_game() {
    let mut l = rotation(3);
    l.play(0, None);
    // p2, seated next, is not back on its lobby screen yet (a leave of the lobby screen: a new hello's enter later)
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 1, "both screens were up");
    let mut l = rotation(3);
    let seats: Vec<usize> = l.seats().iter().map(|s| index(s)).collect();
    for &s in &seats {
        l.say(s, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    for &s in &seats {
        l.say(s, json!({ "t": "pm.perks", "perks": [] }));
    }
    for &s in &seats {
        l.say(s, json!({ "t": "match.result", "team": 0 }));
        l.say(s, json!({ "t": "match.leave" }));
    }
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(1, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 0, "p2 is still on its results");
    assert_eq!(l.data()["stop"]["ms"], json!(0));
    l.say(2, json!({ "t": "lobby.enter", "compat": "c1" }));
    assert_eq!(l.begins(2), 1, "its screen up: the game goes");
}

#[test]
fn a_desync_keeps_both_seats_and_a_lost_link_loses() {
    let mut l = rotation(4);
    l.pick();
    // the match goes out of sync: neither game sends a result, both leave and come back
    l.say(0, json!({ "t": "match.desync", "tick": 90, "slot": 1, "mine": 1, "theirs": 2 }));
    l.say(0, json!({ "t": "match.leave" }));
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(1, json!({ "t": "match.leave" }));
    for i in 1..4 {
        l.say(i, json!({ "t": "lobby.enter", "compat": "c1" }));
    }
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p1".into()], vec!["p2".into(), "p3".into()]));
    assert!(l.data().get("stop").is_some());
    l.wait(STOP_MS);
    assert_eq!(l.begins(1), 2, "the same pair again");
    // p1's link goes in the match: it loses (and leaves the lobby), p2 comes in
    l.pick();
    l.core.closed(l.p[1].key, l.clock.t);
    l.say(0, json!({ "t": "match.result", "team": 1 }));
    l.say(0, json!({ "t": "match.leave" }));
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p2".into()], vec!["p3".into()]));
}

#[test]
fn the_first_back_on_the_lobby_screen_keeps_its_win() {
    let mut l = rotation(3);
    l.pick();
    // p0 sends its result and is back on its lobby screen before p1's result comes
    l.say(0, json!({ "t": "match.result", "team": 0 }));
    l.say(0, json!({ "t": "match.leave" }));
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(1, json!({ "t": "match.result", "team": 0 }));
    l.say(1, json!({ "t": "match.leave" }));
    l.say(1, json!({ "t": "lobby.enter", "compat": "c1" }));
    l.say(2, json!({ "t": "lobby.enter", "compat": "c1" }));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p2".into()], vec!["p1".into()]));
}

/// p0 beats p1 in a lobby of four; p2, seated next, is not back on its lobby screen.
fn waiting_on_p2() -> Lobby {
    let mut l = rotation(4);
    l.pick();
    l.end(0, Some(2));
    assert_eq!((l.seats(), l.line()), (vec!["p0".into(), "p2".into()], vec!["p3".into(), "p1".into()]));
    l
}

#[test]
fn a_seat_that_changes_in_the_wait_starts_the_next_game() {
    // past the stop, the seated p2 kicked: p3 in, the game goes at once
    let mut l = waiting_on_p2();
    l.wait(STOP_MS);
    assert_eq!(l.begins(0), 1, "waiting on p2's screen");
    l.say(0, json!({ "t": "lobby.kickPlayer", "id": "p2" }));
    assert_eq!(l.seats(), ["p0", "p3"]);
    assert_eq!(l.begins(3), 1);
    // p2 leaves the lobby
    let mut l = waiting_on_p2();
    l.wait(STOP_MS);
    l.say(2, json!({ "t": "lobby.leave" }));
    assert_eq!(l.begins(3), 1);
    // p2 steps out (from the results: not on its lobby screen)
    let mut l = waiting_on_p2();
    l.wait(STOP_MS);
    l.say(2, json!({ "t": "lobby.sitOut", "on": true }));
    assert_eq!((l.seats(), l.begins(3)), (vec!["p0".into(), "p3".into()], 1));
    // p2 joins the spectators
    let mut l = waiting_on_p2();
    l.wait(STOP_MS);
    l.say(2, json!({ "t": "lobby.joinSpectators" }));
    assert_eq!((l.seats(), l.begins(3)), (vec!["p0".into(), "p3".into()], 1));
}

#[test]
fn a_seat_that_changes_in_the_stop_waits_for_its_end() {
    for (who, msg) in [
        (0, json!({ "t": "lobby.kickPlayer", "id": "p2" })),
        (2, json!({ "t": "lobby.leave" })),
        (2, json!({ "t": "lobby.sitOut", "on": true })),
    ] {
        let mut l = waiting_on_p2();
        l.say(who, msg);
        assert_eq!(l.seats(), ["p0", "p3"]);
        assert_eq!(l.data()["stop"]["pair"], json!(["p0", "p3"]));
        assert_eq!(l.begins(3), 0, "not before the stop's end");
        l.wait(STOP_MS);
        assert_eq!(l.begins(3), 1);
    }
}

#[test]
fn a_new_leader_in_the_stop_keeps_the_rotation() {
    let mut l = rotation(3);
    l.pick();
    l.end(0, None);
    l.say(0, json!({ "t": "lobby.promoteNewLeader", "id": "p1" }));
    assert_eq!(l.data()["leaderId"], json!("p1"));
    l.wait(STOP_MS);
    assert_eq!(l.begins(2), 1);
}

#[test]
fn the_lobby_emptied_in_the_stop() {
    let mut l = rotation(3);
    l.pick();
    l.end(0, None);
    for i in [2, 1, 0] {
        l.say(i, json!({ "t": "lobby.leave" }));
    }
    l.wait(STOP_MS * 2.0);
    assert_eq!(l.begins(2), 0, "no game in an empty lobby");
}

#[test]
fn changing_gameplay_during_the_stop_needs_a_fresh_vote() {
    let mut l = rotation(3);
    l.pick();
    l.end(0, None);
    l.say(0, json!({ "t": "lobby.setOption", "key": "parry", "value": true }));
    assert!(l.on() && l.data().get("stop").is_none());
    l.wait(STOP_MS * 2.0);
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.begins(2), 0);
    l.say(2, common::ready(&l.p[2].log));
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.begins(2), 1);
}

#[test]
fn the_rule_off_and_on_again_in_the_stop() {
    let mut l = rotation(3);
    l.pick();
    l.end(0, None);
    l.say(0, json!({ "t": "lobby.setOption", "key": "rotation", "value": false }));
    l.say(0, json!({ "t": "lobby.setOption", "key": "rotation", "value": true }));
    assert!(l.on() && l.data().get("stop").is_none(), "on again: no stop, the leader starts");
    l.wait(STOP_MS * 2.0);
    assert_eq!(l.begins(0), 1, "the old stop's timer is gone");
    l.say(2, common::ready(&l.p[2].log));
    l.say(0, json!({ "t": "lobby.startMatch", "maps": MAPS }));
    assert_eq!(l.begins(2), 1, "{:?}", l.p[0].of("lobby.startFailed"));
}

#[test]
fn the_listing_counts_the_rotations_places() {
    // (in the stop: the options are the leader's between games)
    let mut l = rotation(4);
    l.pick();
    l.end(0, None);
    l.say(0, json!({ "t": "lobby.setOption", "key": "public", "value": true }));
    let listing = l
        .core
        .take_events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            mvs_host::HostEvent::Listing(t) => t,
            _ => None,
        })
        .expect("listed");
    let v: Value = serde_json::from_str(&listing).expect("json");
    assert_eq!((v["players"].as_u64(), v["slots"].as_u64(), v["humans"].as_u64()), (Some(4), Some(6), Some(4)));
}
