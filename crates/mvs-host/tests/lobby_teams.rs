//! (the port's own) A Versus lobby of three or four teams: the leader's Teams row (`lobby.setOption` `teams`, 2 to
//! 4), a column per team, bots and switches on any of them, a lower count handing the members of the teams that go to
//! those left, and a start whose set-up is a 2v2 of `teams` that many with every player's team named.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{ManualClock, MemoryPeer, PeerLog};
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

struct Lobby {
    core: Core,
    clock: ManualClock,
    p: Vec<Peer>,
}

impl Lobby {
    fn say(&mut self, who: usize, m: Value) {
        self.core.message(self.p[who].key, &m.to_string(), self.clock.t);
    }

    fn wait(&mut self, ms: f64) {
        self.clock.advance(&mut self.core, ms);
    }

    fn data(&self, who: usize) -> Value {
        self.p[who].of("lobby.state").last().expect("a lobby state")["data"].clone()
    }

    /// Each team's ids as p0 last saw them.
    fn teams(&self) -> Vec<Vec<String>> {
        let d = self.data(0);
        let teams = d["teams"].as_array().expect("teams").clone();
        teams
            .iter()
            .map(|t| t.as_array().unwrap().iter().map(|p| p["accountId"].as_str().unwrap().to_string()).collect())
            .collect()
    }

    fn set_teams(&mut self, who: usize, n: Value) {
        self.say(who, json!({ "t": "lobby.setOption", "key": "teams", "value": n }));
    }

    fn bot(&mut self, team: u32) {
        self.say(0, json!({ "t": "lobby.addBot", "team": team, "character": "shaggy", "skin": "", "difficulty": 3 }));
    }
}

/// One human per team, p0 the leader.
fn lobby(teams: usize) -> Lobby {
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
    for i in 0..teams {
        let (peer, log) = MemoryPeer::new(&format!("p{i}"), "");
        let key = core.connect(Box::new(peer), 0.0);
        let hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{i}") });
        core.message(key, &hello.to_string(), 0.0);
        p.push(Peer { key, log });
    }
    let mut l = Lobby { core, clock: ManualClock { t: 0.0 }, p };
    l.say(0, json!({ "t": "lobby.enter", "compat": "c1" }));
    if teams > 2 {
        l.set_teams(0, json!(teams));
    }
    for i in 1..teams {
        l.say(i, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    }
    l.say(0, json!({ "t": "lobby.setMaps", "maps": ["map_a"] }));
    l
}

#[test]
fn the_leader_sets_three_or_four_teams_and_nothing_else() {
    let mut l = lobby(2);
    assert_eq!(l.teams().len(), 2);
    assert!(l.data(0)["options"].get("teams").is_none(), "two: off the wire");
    l.set_teams(0, json!(3));
    assert_eq!((l.teams().len(), &l.data(1)["options"]["teams"]), (3, &json!(3)), "every member sees three");
    // refused: off the list, of another kind, a member who does not lead
    for v in [json!(1), json!(5), json!(true), json!("4"), json!(-3)] {
        l.set_teams(0, v);
        assert_eq!(l.teams().len(), 3);
    }
    l.set_teams(1, json!(4));
    assert_eq!(l.teams().len(), 3, "not the leader's");
    l.set_teams(0, json!(4));
    assert_eq!(l.teams().len(), 4);
    l.set_teams(0, json!(2));
    assert_eq!(l.teams(), [vec!["p0"], vec!["p1"]]);
}

#[test]
fn bots_and_switches_reach_every_team_and_fewer_teams_keep_everyone() {
    let mut l = lobby(2);
    l.set_teams(0, json!(4));
    l.bot(3);
    l.bot(2);
    l.bot(9);
    assert_eq!(l.teams(), [vec!["p0"], vec!["p1"], vec!["bot-2"], vec!["bot-1", "bot-3"]], "past the last: the last");
    l.say(1, json!({ "t": "lobby.joinTeam", "team": 2 }));
    assert_eq!(l.teams()[2], ["bot-2", "p1"]);
    // three: the fourth team's to the smallest left (the first of a tie first)
    l.set_teams(0, json!(3));
    assert_eq!(l.teams(), [vec!["p0", "bot-3"], vec!["bot-1"], vec!["bot-2", "p1"]]);
    // two: the third's to the smallest
    l.set_teams(0, json!(2));
    assert_eq!(l.teams(), [vec!["p0", "bot-3", "p1"], vec!["bot-1", "bot-2"]]);
}

#[test]
fn a_start_of_three_teams_names_every_players_team() {
    let mut l = lobby(2);
    l.set_teams(0, json!(3));
    l.say(1, json!({ "t": "lobby.setReady", "on": true }));
    l.say(0, json!({ "t": "lobby.startMatch", "maps": ["map_a"] }));
    assert_eq!(l.p[0].of("lobby.startFailed").len(), 1, "an empty team blocks");
    l.bot(2);
    l.bot(2);
    l.say(1, json!({ "t": "lobby.setReady", "on": true }));
    l.say(0, json!({ "t": "lobby.startMatch", "maps": ["map_a"], "shape": { "teamStyle": 1, "big": false } }));
    let begin = l.p[0].of("pm.begin");
    assert_eq!(begin.len(), 1, "{:?}", l.p[0].of("lobby.startFailed"));
    let teams: Vec<u64> = begin[0]["players"].as_array().unwrap().iter().map(|x| x["team"].as_u64().unwrap()).collect();
    assert_eq!(teams, [0, 1, 2, 2]);
    for p in 0..2 {
        l.say(p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    // (the bots lock on their own time)
    l.wait(HOST_TIMES.pick_ms);
    for p in 0..2 {
        l.say(p, json!({ "t": "pm.perks", "perks": [] }));
    }
    let start = l.p[1].of("match.start");
    let setup = &start.last().expect("the match starts")["setup"];
    assert_eq!((&setup["teamStyle"], &setup["teams"]), (&json!(1), &json!(3)));
    let named: Vec<&Value> = setup["players"].as_array().unwrap().iter().map(|x| &x["team"]).collect();
    assert_eq!(named, [&json!(0), &json!(1), &json!(2), &json!(2)], "every team named");
    // a result of the third team is one of the match's
    for p in 0..2 {
        l.say(p, json!({ "t": "match.result", "team": 2 }));
    }
}

fn play_and_report(l: &mut Lobby, winner: usize, stats: &[(u32, u32, u32)]) {
    let n = stats.len();
    for p in 1..n {
        l.say(p, json!({ "t": "lobby.setReady", "on": true }));
    }
    l.say(0, json!({ "t": "lobby.startMatch", "maps": ["map_a"], "shape": { "teamStyle": 1, "big": false } }));
    for p in 0..n {
        l.say(p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    for p in 0..n {
        l.say(p, json!({ "t": "pm.perks", "perks": [] }));
    }
    for p in 0..n {
        l.say(p, json!({ "t": "match.loaded" }));
    }
    assert_eq!(l.p[0].of("match.go").len(), 1);
    let players: Vec<_> = stats
        .iter()
        .enumerate()
        .map(|(slot, &(ringouts, deaths, score))| {
            json!({ "slot": slot, "damage": 10, "ringouts": ringouts, "deaths": deaths, "score": score,
            "assists": 0, "dodges": 0, "assisted": 0, "doubles": 0 })
        })
        .collect();
    for p in 0..n {
        l.say(p, json!({ "t": "match.result", "team": winner, "map": "map_a", "players": players }));
    }
}

#[test]
fn falls_can_follow_the_body_instead_of_the_pool_only_when_body_swap_can_roll() {
    use mvs_protocol::lobby_rules::WheelOptions;

    let on = WheelOptions { on: true, seconds: 20, ..WheelOptions::default() };
    let without_swap = on.with(mvs_mutators::find("Chaos_BodySwap").unwrap(), false);
    for (wheel, duration, allowed) in [
        (on, 420, true),
        (WheelOptions { on: false, ..on }, 420, false),
        (WheelOptions { chaos: 0, ..on }, 420, false),
        (without_swap, 420, false),
        (on, 10, false),
    ] {
        let mut l = lobby(3);
        l.say(0, json!({ "t": "lobby.setOption", "key": "wheel", "value": wheel }));
        l.say(0, json!({ "t": "lobby.setMatchDuration", "sec": duration }));
        // A drove B when B fell. A lost a life, but B's fighter has the fall after the swap ends.
        play_and_report(&mut l, 1, &[(0, 0, 3), (0, 1, 4), (0, 0, 4)]);
        for peer in &l.p {
            let records = peer.of("match.record");
            assert_eq!(records.len(), usize::from(allowed), "{wheel:?} for {duration} s");
            if allowed {
                let record = &records[0]["record"];
                assert_eq!(record["checked"], true);
                assert_eq!(record["winningTeam"], 1);
                assert_eq!(record["players"][0]["score"], 3);
                assert_eq!(record["players"][1]["deaths"], 1);
            }
        }
    }
}

#[test]
fn shared_life_results_reach_history_and_trackers() {
    // (winner, each player's ring-outs, falls and lives left). One player can take five lives from two pools.
    // Time can run out with several teams still on all four lives.
    for (winner, stats) in [
        (0, vec![(5, 0, 4), (2, 4, 0), (1, 4, 0)]),
        (1, vec![(0, 0, 4), (1, 0, 4), (0, 1, 3)]),
        (2, vec![(0, 1, 3), (0, 0, 4), (1, 0, 4), (0, 0, 4)]),
    ] {
        let n = stats.len();
        let mut l = lobby(n);
        play_and_report(&mut l, winner, &stats);
        for (p, peer) in l.p.iter().enumerate() {
            let messages = peer.of("match.record");
            assert_eq!(messages.len(), 1, "p{p} in {stats:?}");
            let record = &messages[0]["record"];
            assert_eq!(record["checked"], true);
            assert_eq!(record["winningTeam"], winner);
            assert_eq!(record["players"][p]["score"], stats[p].2);
            if p == winner {
                assert_eq!(messages[0]["trackers"]["totals"]["TotalRingouts"].as_f64(), Some(f64::from(stats[p].0)));
            }
        }
    }
}
