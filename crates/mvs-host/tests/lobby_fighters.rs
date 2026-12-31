//! Custom lobbies and queues pin shared fighters and stages for each set.
//! Test admission, stage and rule agreement, re-entry, spectators, rematches and career credit.

use crate::common;

use std::sync::{Arc, Mutex};

use common::{ManualClock, MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostWhy, SessionKind, SystemRand};
use mvs_protocol::version::PROTOCOL;
use serde_json::{Value, json};

const FOX: &str = "mod.ann.fox";
const OWL: &str = "mod.ann.owl";

struct Peer {
    key: ConnKey,
    log: Arc<Mutex<PeerLog>>,
}

impl Peer {
    fn of(&self, t: &str) -> Vec<Value> {
        self.log.lock().expect("log").got.iter().filter(|m| m["t"] == t).cloned().collect()
    }

    fn last(&self, t: &str) -> Value {
        self.of(t).pop().unwrap_or_else(|| panic!("no {t}"))
    }

    fn offer(&self, id: &str) -> Value {
        self.of("lobby.mods").into_iter().rev().find(|m| m["id"] == id).unwrap_or_else(|| panic!("no mods for {id}"))
    }
}

struct Lobby {
    core: Core,
    clock: ManualClock,
    p: Vec<Peer>,
}

fn row(id: &str, play: char) -> Value {
    json!({ "id": id, "name": "A", "version": 1, "play": play.to_string().repeat(64) })
}

fn ids(v: &Value) -> Vec<&str> {
    v.as_array().map_or(Vec::new(), |a| a.iter().map(|x| x["id"].as_str().expect("an id")).collect())
}

impl Lobby {
    fn new(kind: SessionKind) -> Lobby {
        let options = HostOptions {
            kind,
            host: "p0".to_string(),
            name: None,
            lobby_id: Some("L1".to_string()),
            times: HOST_TIMES,
            referee: None,
            rand: Box::new(SystemRand),
            log: Some(Box::new(|_| {})),
            paths: false,
            server: String::new(),
        };
        Lobby { core: Core::new(options, 0.0), clock: ManualClock { t: 0.0 }, p: Vec::new() }
    }

    /// `n` members, p0 the leader.
    fn of(n: usize, fighters: &Value) -> Lobby {
        let mut l = Lobby::new(SessionKind::Custom);
        for _ in 0..n {
            l.join(fighters);
        }
        l
    }

    fn link(&mut self) -> usize {
        let n = self.p.len();
        let (p, log) = MemoryPeer::new(&format!("p{n}"), "");
        let key = self.core.connect(Box::new(p), self.clock.t);
        self.p.push(Peer { key, log });
        self.say(n, json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{n}"), "rematch": true }));
        n
    }

    fn join(&mut self, fighters: &Value) -> usize {
        let n = self.link();
        let t = if n == 0 { "lobby.enter" } else { "lobby.join" };
        // Long messages, as sent by a game, have the type first.
        let text = format!(r#"{{"t":"{t}","lobby":"L1","compat":"c1","fighters":{fighters}}}"#);
        self.core.message(self.p[n].key, &text, self.clock.t);
        n
    }

    fn spectator(&mut self, fighters: &Value) -> usize {
        self.say(0, json!({"t":"lobby.invite","id":format!("p{}", self.p.len()),"spectator":true}));
        self.join(fighters)
    }

    fn say(&mut self, who: usize, m: Value) {
        self.core.message(self.p[who].key, &m.to_string(), self.clock.t);
    }

    fn enqueue(&mut self, character: &str, fighters: &Value) -> usize {
        let n = self.link();
        let text = format!(
            r#"{{"t":"queue.join","modes":["1v1"],"character":"{character}","skin":"","compat":"c1","fighters":{fighters}}}"#
        );
        self.core.message(self.p[n].key, &text, self.clock.t);
        n
    }

    /// The leader's start, every other player ready.
    fn start(&mut self) {
        self.say(0, json!({ "t": "lobby.setMaps", "maps": ["map_a", "map_b"] }));
        // A refused join has a connection but never received room settings.
        for p in 1..self.p.len() {
            if !self.p[p].of("lobby.state").is_empty() {
                self.say(p, common::ready(&self.p[p].log));
            }
        }
        self.say(0, json!({ "t": "lobby.startMatch", "maps": ["map_a", "map_b"] }));
    }

    /// The match played: both loaded, both sent the same result and left.
    fn finish(&mut self) {
        self.finish_with(2);
    }

    fn finish_with(&mut self, reports: usize) {
        self.finish_score(reports, 0);
    }

    fn finish_score(&mut self, reports: usize, score: u32) {
        for p in [0, 1] {
            self.say(p, json!({ "t": "match.loaded" }));
        }
        let n = |s: usize| {
            let points = if s == 0 { score } else { 0 };
            json!({ "slot": s, "damage": 10, "ringouts": 0, "deaths": 0, "score": points, "assists": 0, "dodges": 0,
                "assisted": 0, "doubles": 0 })
        };
        for p in [0, 1] {
            if p < reports {
                self.say(p, json!({ "t": "match.result", "team": 0, "map": "map_a", "players": [n(0), n(1)] }));
            }
            self.say(p, json!({ "t": "match.leave" }));
        }
    }

    fn lock(&mut self, who: usize, character: &str) {
        self.say(who, json!({ "t": "pm.lock", "character": character, "skin": "Red-Coat" }));
    }

    fn both_pick(&mut self, character: &str) {
        for p in [0, 1] {
            self.lock(p, character);
        }
        for p in [0, 1] {
            self.say(p, json!({"t":"pm.perks","perks":[]}));
        }
    }

    fn rematch(&mut self) {
        for p in [0, 1] {
            self.say(p, json!({"t":"match.vote","yes":true}));
        }
        self.clock.advance(&mut self.core, mvs_protocol::queue_rules::REMATCH_MS);
    }
}

#[test]
fn current_stage_and_rule_checks_are_independent_of_ready() {
    let mut l = Lobby::of(2, &json!([]));
    let stage = json!({"map":"map_stage_landing", "revision":"a".repeat(64), "name":"Landing"});
    let rule = json!({"id":"meteor", "revision":"b".repeat(64), "settings":[1,-2]});
    let mut proposal = json!({"t":"lobby.propose", "stages":[stage], "rules":[rule]});
    let before = l.p[0].last("lobby.state")["data"].clone();
    l.say(1, proposal.clone());
    l.say(0, json!({"t":"lobby.setMaps","maps":["map_stage_landing"]}));
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_stage_landing"}],"rules":[]}));
    l.say(0, json!({"t":"lobby.propose","stages":[stage, stage],"rules":[]}));
    assert_eq!(l.p[0].last("lobby.state")["data"], before);
    assert!(l.p[0].of("lobby.agreement").is_empty());
    l.say(0, proposal.clone());
    let first = l.p[1].last("lobby.agreement");
    assert_eq!(first["players"], json!(["p0", "p1"]));
    assert_eq!(first["teams"], json!([0, 1]));
    let mut good =
        json!({"t":"lobby.check","generation":first["generation"],"stages":["available"],"rules":["available"]});
    l.say(1, good.clone());
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "the auto-ready leader still must check");
    l.say(0, json!({"t":"lobby.setMatchDuration","sec":120}));
    l.say(1, common::ready(&l.p[1].log));
    let next = l.p[0].last("lobby.agreement");
    assert_ne!(first["generation"], next["generation"]);
    l.say(1, good.clone());
    good["generation"] = next["generation"].clone();
    l.say(0, good.clone());
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "stale reply");
    let mut pending = good.clone();
    pending["rules"] = json!(["checking"]);
    l.say(1, pending);
    assert_eq!(l.p[0].last("lobby.checked")["id"], "p1");
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "still checking the selected rule");
    l.say(1, good);
    let weather = json!({"time":"night","sky":"snow"});
    proposal["stages"][0]["weather"] = weather.clone();
    l.say(0, proposal.clone());
    assert_eq!(l.p[1].last("lobby.agreement")["generation"], next["generation"]);
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].last("pm.begin").get("content").is_none(), "keep the reveal");
    for who in [0, 1] {
        l.lock(who, "shaggy");
    }
    let reveal = &l.p[0].last("pm.all")["content"];
    assert_eq!(reveal["stage"], proposal["stages"][0]);
    assert_eq!(reveal["rules"], proposal["rules"]);
    for who in [0, 1] {
        l.say(who, json!({"t":"pm.perks","perks":[]}));
    }
    let start = l.p[1].last("match.start");
    assert_eq!(start["weather"], weather);
    assert_eq!(&start["content"], reveal);
    l.finish();
    let result = l.p[1].last("match.record");
    assert_eq!(result["record"]["map"], "map_stage_landing");
    assert_eq!(result["totals"], false, "private games give no lifetime credit");
    assert_eq!(result["trackers"]["characters"]["shaggy"][1].as_f64(), Some(10.));
}

#[test]
fn removing_an_unshared_mode_rechecks_stages_and_pins_only_the_remaining_rules() {
    let mut l = Lobby::of(2, &json!([]));
    let watcher = l.spectator(&json!([]));
    let other = l.spectator(&json!([]));
    let meteor = json!({"id":"meteor","revision":"a".repeat(64),"settings":[1,-2]});
    let mode = json!({"id":"score","revision":"b".repeat(64),"settings":[3]});
    let wind = json!({"id":"wind","revision":"d".repeat(64),"settings":[]});
    let mut proposal = json!({"t":"lobby.propose","stages":[{"map":"map_a"}],"rules":[meteor, mode, wind]});
    l.say(0, proposal.clone());
    let first = l.p[0].last("lobby.agreement");
    let reply = |a: &Value, stage: &str, rules: Value, mode: bool| json!({"t":"lobby.check","generation":a["generation"],"stages":[stage],"rules":rules,"mode":mode});
    l.say(0, reply(&first, "unsupported", json!(["available", "available", "available"]), true));
    l.say(other, reply(&first, "available", json!(["missing", "missing", "missing"]), false));
    let different = json!({"different":"c".repeat(64)});
    l.say(1, common::ready(&l.p[1].log));
    l.say(1, reply(&first, "available", json!(["available", "available", different]), false));
    assert_eq!(l.p[1].last("lobby.state")["data"]["ready"], json!(["p0"]));
    let second = l.p[0].last("lobby.agreement");
    assert_ne!(second["generation"], first["generation"]);
    assert_eq!(second["proposal"]["rules"], json!([meteor, mode]));

    // The failed revision check masked an unsupported scoring mode on p1.
    let stale = reply(&second, "unsupported", json!(["available", "available"]), true);
    l.say(0, stale.clone());
    l.say(1, reply(&second, "available", json!(["available", "unsupported"]), false));
    let active = l.p[0].last("lobby.agreement");
    assert_ne!(active["generation"], second["generation"]);
    assert_eq!(active["selectedRules"], proposal["rules"]);
    assert_eq!(active["proposal"]["rules"], json!([meteor]));
    assert_eq!(active["proposal"]["stages"], proposal["stages"]);
    l.say(1, common::ready(&l.p[1].log));
    let yes = reply(&active, "available", json!(["available"]), false);
    l.say(0, stale);
    l.say(1, yes.clone());
    l.say(watcher, yes.clone());
    l.say(other, reply(&active, "available", json!(["missing"]), false));
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "every player must recheck the reduced proposal");

    l.say(0, yes);
    proposal["stages"][0]["weather"] = json!({"time":"night","sky":"snow"});
    l.say(0, proposal.clone());
    let weather = l.p[1].last("lobby.agreement");
    assert_eq!(weather["generation"], active["generation"]);
    assert_eq!(weather["selectedRules"], proposal["rules"]);
    assert_eq!(weather["proposal"]["rules"], json!([meteor]));
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert_eq!(l.p[watcher].last("pm.begin")["content"]["rules"], json!([meteor]));
    assert!(l.p[other].of("pm.begin").is_empty());
    l.say(0, reply(&active, "available", json!(["missing"]), false));
    l.say(0, proposal);
    assert_eq!(l.p[1].last("lobby.agreement"), weather);
    l.both_pick("shaggy");
    let draw = l.p[0].last("match.start")["content"].clone();
    assert_eq!(draw, json!({"stage":weather["proposal"]["stages"][0],"rules":[meteor]}));
    l.finish();
    l.rematch();
    l.both_pick("shaggy");
    assert_eq!(l.p[1].last("match.start")["content"], draw);
    l.finish_score(2, 5);
    assert_eq!(l.p[1].of("match.record").len(), 1, "the dropped mode cannot override ring-out scoring");
}

#[test]
fn only_an_agreed_scoring_mode_can_report_more_points_than_the_ring_out_limit() {
    for (modes, score, accepted) in
        [([true, true], 5, true), ([true, false], 5, false), ([false, false], 5, false), ([false, false], 4, true)]
    {
        let mut l = Lobby::of(2, &json!([]));
        let rule = json!({"id":"example","revision":"a".repeat(64),"settings":[]});
        l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_a"}],"rules":[rule]}));
        let generation = l.p[0].last("lobby.agreement")["generation"].clone();
        for (p, mode) in modes.into_iter().enumerate() {
            let reply = json!({"t":"lobby.check","generation":generation,"stages":["available"],
                "rules":["available"],"mode":mode});
            l.say(p, reply);
        }
        l.say(1, common::ready(&l.p[1].log));
        l.say(0, json!({"t":"lobby.startMatch"}));
        for p in [0, 1] {
            l.lock(p, "shaggy");
        }
        for p in [0, 1] {
            l.say(p, json!({"t":"pm.perks","perks":[]}));
        }
        assert_eq!(l.p[1].last("match.start")["setup"]["rules"]["knockoutsToWin"], 4);
        l.finish_score(2, score);
        let results = l.p[1].of("match.record");
        assert_eq!(results.len(), usize::from(accepted), "{modes:?} {score}");
        if accepted {
            let r = &results[0];
            assert_eq!(r["record"]["players"][0]["score"], score);
            assert_eq!(r["record"]["winningTeam"], 0);
            assert_eq!(r["record"]["checked"], true);
            assert!(r["trackers"].is_object());
            assert_eq!(r["totals"], false);
        }
    }
}

#[test]
fn a_set_draws_from_completed_checks_without_rewriting_the_selected_stages() {
    let mut l = Lobby::of(2, &json!([]));
    let weather = json!({"time":"night","sky":"snow"});
    let stages = json!([{"map":"map_stage_landing","revision":"a".repeat(64)}, {"map":"map_a","weather":weather}]);
    let rules = json!([{"id":"meteor","revision":"b".repeat(64),"settings":[1,-2]}]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":rules}));
    let generation = l.p[0].last("lobby.agreement")["generation"].clone();
    let reply =
        |checks: Value, rule: &str| json!({"t":"lobby.check","generation":generation,"stages":checks,"rules":[rule]});
    let maps = json!(["map_stage_landing", "map_a"]);
    let start = json!({"t":"lobby.startMatch","maps":maps});
    l.say(0, reply(json!(["available", "available"]), "available"));
    l.say(1, common::ready(&l.p[1].log));
    for blocked in [
        reply(json!(["checking", "available"]), "available"),
        reply(json!(["missing", "unsupported"]), "available"),
        reply(json!(["missing", "available"]), "checking"),
    ] {
        l.say(1, blocked);
        l.say(0, start.clone());
        assert!(l.p[0].of("pm.begin").is_empty());
    }
    l.say(1, reply(json!([{"different":"d".repeat(64)}, "available"]), "available"));
    assert_eq!(l.p[1].last("lobby.state")["data"]["ready"], json!(["p0"]));
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, start);
    for game in 1..=2 {
        assert_eq!(l.p[0].of("pm.begin").len(), game);
        l.both_pick("shaggy");
        let draw = l.p[1].last("match.start");
        assert_eq!(draw["content"]["stage"], stages[1]);
        assert_eq!(draw["content"]["rules"], rules);
        assert_eq!(draw["weather"], weather);
        l.finish();
        if game == 1 {
            l.rematch();
        }
    }
    l.say(1, json!({"t":"match.vote","yes":false}));
    l.say(0, json!({"t":"lobby.enter","compat":"c1"}));
    assert_eq!(l.p[0].last("lobby.state")["data"]["enabledMaps"], maps);
    assert_eq!(l.p[0].last("lobby.agreement")["proposal"]["stages"], stages);
}

#[test]
fn watchers_need_only_the_draw_and_mixed_rematches_count_the_actual_stage() {
    let mut l = Lobby::of(2, &json!([]));
    for _ in 0..2 {
        l.spectator(&json!([]));
    }
    let stages = json!([{"map":"map_stage_landing","revision":"a".repeat(64)}, {"map":"map_a"}]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":[]}));
    let agreement = l.p[0].last("lobby.agreement");
    let reply =
        |checks: Value| json!({"t":"lobby.check","generation":agreement["generation"],"stages":checks,"rules":[]});
    for p in [0, 1, 3] {
        l.say(p, reply(json!(["available", "available"])));
    }
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, json!({"t":"lobby.startMatch","maps":["map_a"]}));
    assert!(l.p[1].of("pm.begin").is_empty(), "a stale subset cannot narrow a checked rotation");
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[2].of("pm.begin").is_empty());
    let begin = l.p[3].last("pm.begin");
    assert_eq!(begin["watcher"], 0);
    let external = begin["map"] == "map_stage_landing";
    assert_eq!(begin["content"]["stage"], stages[usize::from(!external)]);
    l.both_pick("shaggy");
    let start = l.p[1].last("match.start");
    assert_eq!(start["setup"]["spectators"], json!([{"accountId":"p3","username":"Player3"}]));
    l.say(2, reply(json!(["missing", "missing"])));
    assert!(l.p[2].of("match.start").is_empty());
    let mut checks = json!(["missing", "missing"]);
    checks[usize::from(!external)] = json!("available");
    l.say(2, reply(checks));
    let late = l.p[2].last("match.start");
    assert_eq!(late["watcher"], 1);
    assert_eq!(late["content"], start["content"]);
    assert_eq!(late["setup"]["spectators"][1]["accountId"], "p2");
    // The pinned seats survive a mid-set join. Replacing the same account's connection
    // must not reuse a yes, or assign a watcher index before its new reply.
    l.spectator(&json!([]));
    assert_eq!(l.p[4].last("lobby.agreement"), agreement);
    l.say(4, reply(json!(["available", "available"])));
    let another = l.p[4].last("match.start");
    assert_eq!(another["watcher"], 2);
    assert_eq!(another["setup"]["spectators"][2]["accountId"], "p4");
    l.p.pop().unwrap();
    l.join(&json!([]));
    assert!(l.p[4].of("match.start").is_empty());
    l.say(4, reply(json!(["available", "available"])));
    assert_eq!(l.p[4].last("match.start")["watcher"], 2);
    l.finish();
    let first = l.p[1].last("match.record");
    assert_eq!(first["record"]["map"], begin["map"]);
    assert_eq!(first["totals"], false);
    assert!(first["trackers"].is_object());
    for p in [2, 3] {
        l.say(p, json!({"t":"lobby.enter","compat":"c1"}));
    }
    l.rematch();
    assert_eq!(l.p[2].of("pm.begin").len(), 1, "unavailable on the rematch");
    assert_eq!(l.p[3].last("pm.begin")["content"]["stage"], stages[usize::from(external)]);
    for who in [0, 1] {
        l.lock(who, "shaggy");
    }
    for who in [0, 1] {
        l.say(who, json!({"t":"pm.perks","perks":[]}));
    }
    l.finish();
    let second = l.p[1].last("match.record");
    assert_eq!(second["record"]["map"], stages[usize::from(external)]["map"]);
    assert_eq!(second["totals"], false);
    assert!(second["trackers"].is_object());
    assert_ne!(first["record"]["id"], second["record"]["id"]);
}

#[test]
fn a_spectator_leader_hears_about_rejected_edits_and_a_revoked_check_stops_watching() {
    let mut l = Lobby::of(3, &json!([]));
    l.say(0, json!({"t":"lobby.joinSpectators"}));
    l.spectator(&json!([]));
    let proposal =
        json!({"t":"lobby.propose","stages":[{"map":"map_stage_landing","revision":"a".repeat(64)}],"rules":[]});
    l.say(0, proposal.clone());
    let generation = l.p[0].last("lobby.agreement")["generation"].clone();
    let reply = |status: &str| json!({"t":"lobby.check","generation":generation,"stages":[status],"rules":[]});
    l.say(0, reply("missing"));
    for who in [1, 2, 3] {
        l.say(who, reply("available"));
        l.say(who, common::ready(&l.p[who].log));
    }
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[0].of("pm.begin").is_empty());
    assert_eq!(l.p[3].last("pm.begin")["watcher"], 0);
    l.say(0, proposal);
    l.say(0, json!({"t":"lobby.setMaps","maps":["map_a"]}));
    assert_eq!(l.p[0].of("lobby.startFailed").len(), 2);
    l.say(3, reply("disabled"));
    assert_eq!(l.p[3].of("pm.end").len(), 1);
    for who in [1, 2] {
        l.lock(who, "shaggy");
    }
    for who in [1, 2] {
        l.say(who, json!({"t":"pm.perks","perks":[]}));
    }
    assert!(l.p[3].of("pm.all").is_empty() && l.p[3].of("match.start").is_empty());
    let start = l.p[1].last("match.start");
    assert_eq!(start["map"], "map_stage_landing");
    assert!(start["setup"].get("spectators").is_none());
}

#[test]
fn rapid_lobby_returns_eventually_receive_the_current_agreement() {
    let mut l = Lobby::of(2, &json!([]));
    l.say(0, json!({"t":"lobby.propose","stages":[{"map":"map_stage_landing","revision":"a".repeat(64)}],"rules":[]}));
    let agreement = l.p[0].last("lobby.agreement");
    l.say(1, json!({"t":"lobby.check","generation":agreement["generation"],"stages":["available"],"rules":[]}));
    for _ in 0..6 {
        l.say(0, json!({"t":"lobby.enter","compat":"c1"}));
        assert_eq!(l.p[0].last("lobby.state")["data"]["proposal"], true);
    }
    let before = l.p[0].of("lobby.agreement").len();
    assert!(before < 7, "repeat snapshots are rate limited");
    let mut latest = agreement.clone();
    latest["proposal"]["stages"][0]["weather"] = json!({"time":"night","sky":"snow"});
    let mut weather = latest["proposal"].clone();
    weather["t"] = json!("lobby.propose");
    l.say(0, weather);
    l.clock.advance(&mut l.core, 2001.);
    assert_eq!(l.p[0].of("lobby.agreement").len(), before + 2);
    assert_eq!(l.p[0].last("lobby.agreement"), latest);
    assert_eq!(l.p[0].of("lobby.checked").len(), before + 1);
}

#[test]
fn a_plain_selection_clears_the_package_check_and_unblocks_a_standard_start() {
    let mut l = Lobby::of(2, &json!([]));
    let stage = json!({"map":"map_custom_moonbridge","revision":"a".repeat(64)});
    l.say(0, json!({"t":"lobby.propose","stages":[stage],"rules":[]}));
    let old = l.p[0].last("lobby.agreement")["generation"].clone();
    l.say(0, json!({"t":"lobby.addBot","team":1,"character":"shaggy","difficulty":4}));
    let with_bot = l.p[0].last("lobby.agreement");
    assert_ne!(with_bot["generation"], old);
    assert_eq!(with_bot["teams"], json!([0, 1, 0]));
    let bot = &with_bot["players"][2];
    l.say(0, json!({"t":"lobby.kickPlayer","id":bot}));
    let back = l.p[0].last("lobby.agreement");
    assert_ne!(back["generation"], with_bot["generation"]);
    assert_ne!(back["generation"], old);
    l.say(0, json!({"t":"lobby.setMaps","maps":["map_a"]}));
    let cleared = l.p[1].last("lobby.agreement");
    assert_eq!(cleared["proposal"], json!({"stages":[],"rules":[]}));
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, json!({"t":"lobby.startMatch"}));
    for who in [0, 1] {
        l.lock(who, "shaggy");
    }
    let all = l.p[1].last("pm.all");
    assert!(all.get("content").is_none());
    assert_eq!(all["map"], "map_a");
}

#[test]
fn only_seated_players_limit_the_roster_and_malformed_lists_still_fail() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    let mut l = Lobby::of(1, &both);
    let mut changed = row(FOX, 'a');
    changed["name"] = json!("Alternate portrait");
    changed["version"] = json!(2);
    changed["page"] = json!("https://example.com");
    l.join(&json!([row(OWL, 'b'), changed]));
    let offer = l.p[0].offer("p1");
    assert_eq!(ids(&offer["fighters"]), [FOX, OWL]);
    assert_eq!(offer["fighters"][0], json!({"id":FOX,"name":"Alternate portrait","revision":"a".repeat(64)}));
    assert_eq!(l.p[1].offer("p1"), offer);
    assert_eq!(ids(&l.p[1].offer("p0")["fighters"]), [FOX, OWL]);
    for bad in [json!([row(FOX, 'a'), row(FOX, 'a')]), Value::Null] {
        let k = l.join(&bad);
        assert!(l.p[k].of("lobby.state").is_empty());
        assert!(l.p[k].of("lobby.mods").is_empty());
        assert_eq!(l.p[k].last("lobby.error")["why"], "fighters");
    }

    let guest = l.join(&json!([row(FOX, 'c')]));
    assert_eq!(l.p[guest].of("lobby.mods").len(), 3);
    assert_eq!(l.p[0].offer("p4")["fighters"][0]["revision"], "c".repeat(64));
    l.say(guest, json!({"t":"lobby.joinSpectators"}));
    assert_eq!(l.p[0].of("lobby.mods").len(), 3, "a seat change needs no new offers");
    l.start();
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX, OWL]);
    assert!(l.p[guest].of("pm.begin").is_empty());
}

#[test]
fn each_member_reports_their_own_mods_and_can_replace_or_clear_them() {
    let mut l = Lobby::of(1, &json!([]));
    let stage = json!({"id":"map_stage_landing","name":"Landing","revision":"a".repeat(64)});
    let rule = json!({"id":"meteor","name":"Meteor Shower","revision":"b".repeat(64)});
    let mut mods = json!({"stages":[stage],"rules":[rule],"more":true});
    let guest = l.link();
    let join = |offer: &Value| json!({"t":"lobby.join","lobby":"L1","compat":"c1","id":"p0","mods":offer});
    l.say(guest, join(&json!({"stages":[stage, stage],"rules":[]})));
    assert!(l.p[guest].of("lobby.state").is_empty());
    assert_eq!(l.p[guest].of("lobby.error").len(), 1);
    assert!(l.p[0].of("lobby.mods").is_empty());

    l.say(guest, join(&mods));
    let observer = l.spectator(&json!([]));
    l.say(guest, join(&mods));
    for peer in &l.p {
        assert_eq!(peer.of("lobby.mods").len(), 1, "unchanged offers are sent once");
        assert_eq!(peer.offer("p1")["mods"], mods);
    }
    mods["stages"][0]["revision"] = json!("c".repeat(64));
    l.say(guest, join(&mods));
    assert_eq!(l.p[observer].offer("p1")["mods"], mods);
    l.say(guest, json!({"t":"lobby.enter","compat":"c1"}));
    for peer in &l.p {
        let offer = peer.offer("p1");
        assert_eq!(peer.of("lobby.mods").len(), 3);
        assert!(ids(&offer["mods"]["stages"]).is_empty());
        assert!(ids(&offer["mods"]["rules"]).is_empty());
        assert_ne!(offer["mods"]["more"], true);
    }
}

#[test]
fn the_leader_can_pause_a_selected_stage_beyond_the_display_limit() {
    let mut l = Lobby::of(2, &json!([]));
    let shown: Vec<_> = (0..mvs_protocol::fighters::MAX_MOD_ROWS)
        .map(|i| json!({"id":format!("map_stage_a{i:02}"),"name":"A","revision":"a".repeat(64)}))
        .collect();
    let mods = json!({"stages":shown,"more":true});
    let enter = format!(r#"{{"t":"lobby.enter","compat":"c1","mods":{mods}}}"#);
    l.core.message(l.p[0].key, &enter, l.clock.t);
    assert_eq!(l.p[1].offer("p0")["mods"], mods);

    let pause = |id: &str| json!({"t":"lobby.setMod","kind":"stage","id":id,"enabled":false});
    l.say(0, pause("map_stage_landing"));
    assert_eq!(l.p[0].of("lobby.startFailed").len(), 1, "neither offered nor selected");
    let stages = json!([{"map":"map_stage_landing","revision":"b".repeat(64)},{"map":"map_a"}]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":[]}));
    l.say(0, pause("map_a"));
    assert_eq!(l.p[0].of("lobby.startFailed").len(), 2, "a selected stock map is not a mod");
    l.say(1, common::ready(&l.p[1].log));
    l.say(0, pause("map_stage_landing"));
    assert_eq!(l.p[1].last("lobby.state")["data"]["ready"], json!(["p0"]));
    let disabled = json!([{"kind":"stage","id":"map_stage_landing"}]);
    assert_eq!(l.p[1].last("lobby.state")["data"]["disabledMods"], disabled);
    assert_eq!(l.p[1].last("lobby.agreement")["proposal"]["stages"], stages);
}

#[test]
fn a_disabled_fighter_stays_out_of_picks_and_rematches_in_this_room_only() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    let mut l = Lobby::of(2, &both);
    let disabled = json!([{"kind":"fighter","id":FOX}]);
    assert!(l.p[1].last("lobby.state")["data"].get("disabledMods").is_none());
    l.say(0, json!({"t":"lobby.setMod","kind":"fighter","id":FOX,"enabled":false}));
    for peer in &l.p {
        assert_eq!(peer.last("lobby.state")["data"]["disabledMods"], disabled);
    }
    let watcher = l.spectator(&json!([row(OWL, 'b')]));
    assert_eq!(l.p[watcher].last("lobby.state")["data"]["disabledMods"], disabled);
    assert_eq!(ids(&l.p[watcher].offer("p0")["fighters"]), [FOX, OWL], "the offer stays intact");
    l.start();
    for peer in &l.p {
        assert_eq!(ids(&peer.last("pm.begin")["fighters"]), [OWL]);
    }
    l.say(0, json!({"t":"lobby.setMod","kind":"fighter","id":FOX,"enabled":true}));
    l.lock(0, FOX);
    l.lock(1, OWL);
    assert!(l.p[1].of("pm.all").is_empty(), "the disabled fighter cannot lock");
    l.lock(0, OWL);
    for p in [0, 1] {
        l.say(p, json!({"t":"pm.perks","perks":[]}));
    }
    assert_eq!(l.p[watcher].last("match.start")["setup"]["players"][0]["character"], OWL);
    l.finish();
    l.rematch();
    assert_eq!(l.p[0].of("pm.begin").len(), 2);
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [OWL]);

    let mut fresh = Lobby::of(2, &both);
    assert!(fresh.p[1].last("lobby.state")["data"].get("disabledMods").is_none());
    fresh.start();
    assert_eq!(ids(&fresh.p[0].last("pm.begin")["fighters"]), [FOX, OWL]);
}

#[test]
fn only_the_current_leader_can_change_a_lobby_fighter_switch() {
    let mut l = Lobby::of(2, &json!([row(FOX, 'a')]));
    let toggle = |enabled: bool| json!({"t":"lobby.setMod","kind":"fighter","id":FOX,"enabled":enabled});
    l.say(1, toggle(false));
    l.say(0, json!({"t":"lobby.setMod","kind":"fighter","id":OWL,"enabled":false}));
    l.say(0, json!({"t":"lobby.setMaps","maps":["map_b"]}));
    assert!(l.p[0].last("lobby.state")["data"].get("disabledMods").is_none());
    l.say(0, toggle(false));
    l.say(0, json!({"t":"lobby.promoteNewLeader","id":"p1"}));
    l.say(0, toggle(true));
    l.say(1, json!({"t":"lobby.setMaps","maps":["map_a"]}));
    assert_eq!(l.p[1].last("lobby.state")["data"]["disabledMods"], json!([{"kind":"fighter","id":FOX}]));
    l.say(1, toggle(true));
    assert!(l.p[0].last("lobby.state")["data"].get("disabledMods").is_none());
    l.say(0, common::ready(&l.p[0].log));
    l.say(1, json!({"t":"lobby.startMatch"}));
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX]);
    l.both_pick(FOX);
    assert_eq!(l.p[0].last("match.start")["setup"]["players"][1]["character"], FOX);
}

#[test]
fn full_rosters_fit_at_lobby_and_queue_entry_without_raising_other_message_limits() {
    let page = format!("https://{}", "\"".repeat(192));
    let full: Vec<Value> = (0..64)
        .map(|i| {
            let mut r = row(&format!("mod.{}.f{i}", "x".repeat(50)), 'a');
            r["page"] = json!(page);
            r["name"] = json!("\u{1F600}".repeat(24));
            r
        })
        .collect();
    let rows = json!(full);
    assert!(rows.to_string().len() > 4096);
    let mut l = Lobby::of(2, &rows);
    assert_eq!(ids(&l.p[1].offer("p0")["fighters"]).len(), 64);
    let key = l.p[1].key;
    l.core.message(key, &format!(r#"{{"t":"lobby.join","x":"{}","t":"ping"}}"#, "x".repeat(5000)), l.clock.t);
    assert_eq!(l.p[1].log.lock().unwrap().closed_why, Some(HostWhy::MessageTooBig));
    let mut q = Lobby::new(SessionKind::OpenQueue);
    let stages: Vec<_> = (0..64)
        .map(|i| {
            json!({
                "map":format!("map_stage_{}{i:02}", "x".repeat(62)), "revision":"a".repeat(64), "modes":["1v1"]
            })
        })
        .collect();
    let stages = json!(stages);
    let ticket = format!(
        r#"{{"t":"queue.join","modes":["1v1"],"character":"shaggy","skin":"","compat":"c1","fighters":{rows},"stages":{stages},"stock":[1,1,1,1]}}"#
    );
    assert!(ticket.len() > mvs_protocol::fighters::FIGHTERS_BYTES);
    assert!(ticket.len() <= mvs_protocol::p2p_frame::MAX_JOINED);
    for _ in 0..2 {
        let i = q.link();
        q.core.message(q.p[i].key, &ticket, q.clock.t);
    }
    let found = q.p[1].last("queue.found");
    assert_eq!(found["stages"].as_array().unwrap().len(), 64);
    assert_eq!(ids(&found["fighters"]).len(), 64);
    assert!(found["fighters"][0].get("page").is_none());
}

#[test]
fn package_costumes_are_ids_in_both_kinds_of_match() {
    let enabled = json!([row(FOX, 'a')]);
    let mut l = Lobby::of(2, &enabled);
    l.start();
    l.say(0, json!({"t":"pm.lock","character":FOX,"skin":"constructor"}));
    l.lock(1, "shaggy");
    assert_eq!(l.p[1].last("pm.all")["picks"][0]["skin"], "constructor");

    let mut q = Lobby::new(SessionKind::OpenQueue);
    let first = q.link();
    q.say(
        first,
        json!({"t":"queue.join","modes":["1v1"],"character":FOX,"skin":"toString","compat":"c1","fighters":enabled}),
    );
    q.enqueue("shaggy", &enabled);
    assert_eq!(q.p[first].last("queue.found")["players"][0]["skin"], "toString");
}

#[test]
fn a_pre_match_keeps_its_own_list_and_takes_its_fighters_alone() {
    let mut l = Lobby::of(1, &json!([row(FOX, 'a'), row(OWL, 'b')]));
    l.join(&json!([row(FOX, 'a'), row(OWL, 'c')]));
    l.start();
    for p in &l.p {
        assert_eq!(ids(&p.last("pm.begin")["fighters"]), [FOX]);
    }
    for bad in [OWL, "mod.no.one", "mod.x"] {
        l.lock(0, bad);
    }
    l.say(0, json!({ "t": "pm.preview", "character": FOX, "skin": "x".repeat(81) }));
    l.lock(1, "shaggy");
    assert!(l.p[0].of("pm.all").is_empty(), "none of them locked");
    let taunts = json!(["Fox-Taunt", "", "", ""]);
    let loadout = json!({ "taunts": taunts, "ringOut": "", "banner": {}, "badges": [], "icon": {} });
    let skin = "s-".repeat(40);
    l.say(0, json!({ "t": "pm.lock", "character": FOX, "skin": skin, "loadout": loadout }));
    assert_eq!(l.p[1].last("pm.all")["picks"][0], json!({ "character": FOX, "skin": skin }));
    let perk = format!("{FOX}#fox-{}", "p".repeat(76));
    l.say(0, json!({ "t": "pm.perks", "perks": [perk, "a.b"] }));
    l.say(1, json!({ "t": "pm.perks", "perks": ["Perk_A", "not-one"] }));
    let start = l.p[1].last("match.start");
    assert_eq!(start["perks"], json!([[perk, ""], ["Perk_A", ""]]));
    let me = &start["setup"]["players"][0];
    assert_eq!((&me["character"], &me["skin"], &me["taunts"]), (&json!(FOX), &json!(skin), &taunts));

    // Both players earn trackers under their own pick. Private games give no lifetime totals.
    l.finish();
    for (peer, key) in l.p.iter().zip([FOX, "shaggy"]) {
        let r = peer.last("match.record");
        assert!(r["left"].is_null());
        assert_eq!(r["totals"], false);
        assert_eq!(r["trackers"]["characters"][key][2].as_f64(), Some(10.));
        assert_eq!(r["trackers"]["characters"].as_object().unwrap().len(), 1);
    }

    // A player joining during the vote has no say in this set.
    let waiting = l.join(&json!([]));
    assert!(!l.p[waiting].of("lobby.state").is_empty());
    l.rematch();
    assert_eq!(l.p[0].of("pm.begin").len(), 2);
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX]);
    assert!(l.p[waiting].of("pm.begin").is_empty());
}

#[test]
fn a_custom_signature_reaches_the_ally_and_survives_the_perk_deadline() {
    let mut l = Lobby::of(4, &json!([row(FOX, 'a'), row(OWL, 'b')]));
    for (p, team) in [(0, 0), (1, 0), (2, 1), (3, 1)] {
        l.say(p, json!({ "t": "lobby.joinTeam", "team": team }));
    }
    l.start();
    for (p, character) in [FOX, OWL, "shaggy", "shaggy"].into_iter().enumerate() {
        l.lock(p, character);
    }
    let fox = json!([format!("{FOX}#jump-2"), "Perk_A", "", ""]);
    let owl = json!([format!("{OWL}#glide"), "", "Perk_B", ""]);
    l.say(0, json!({ "t": "pm.perkPreview", "perks": fox }));
    assert_eq!(l.p[1].last("pm.perkPreview")["perks"], fox);
    assert!(l.p[2].of("pm.perkPreview").is_empty());
    l.say(1, json!({ "t": "pm.perkPreview", "perks": [format!("{OWL}#dive")] }));
    l.say(1, json!({ "t": "pm.perks", "perks": owl }));

    l.clock.advance(&mut l.core, HOST_TIMES.perks_ms + 1.0);
    let start = l.p[2].last("match.start");
    for (p, expected) in [(0, fox), (1, owl)] {
        let slot = usize::try_from(l.p[p].last("pm.begin")["me"].as_u64().unwrap()).unwrap();
        assert_eq!(start["perks"][slot], expected);
    }
}

#[test]
fn leaving_before_a_result_still_forfeits_queue_credit_with_a_package_pick() {
    let rows = json!([row(FOX, 'a')]);
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for _ in 0..2 {
        q.enqueue(FOX, &rows);
    }
    for p in [0, 1] {
        q.say(p, json!({"t":"pm.perks","perks":[]}));
    }
    q.finish_with(1);
    let complete = q.p[0].last("match.record");
    let left = q.p[1].last("match.record");
    assert_eq!(complete["record"]["id"], left["record"]["id"]);
    assert_eq!(complete["totals"], true);
    assert!(complete["trackers"].is_object());
    assert_eq!(left["totals"], false);
    assert_eq!(left["left"], true);
    assert!(left["trackers"].is_null());
}

#[test]
fn only_the_match_kind_and_player_participation_decide_career_credit() {
    for (rows, pick) in [
        (json!([]), "shaggy"),
        (json!([row(FOX, 'a')]), "shaggy"),
        (json!([row(FOX, 'a')]), FOX),
        (json!([row("mod.ann.fox.variant", 'b')]), "mod.ann.fox.variant"),
    ] {
        for queue in [true, false] {
            let mut game = if queue {
                let mut q = Lobby::new(SessionKind::OpenQueue);
                q.enqueue(pick, &rows);
                q.enqueue(pick, &rows);
                q
            } else {
                let mut l = Lobby::of(2, &rows);
                l.start();
                for p in [0, 1] {
                    l.lock(p, pick);
                }
                l
            };
            for p in [0, 1] {
                game.say(p, json!({ "t": "pm.perks", "perks": [] }));
            }
            game.finish();
            let rated =
                game.core.take_events().into_iter().filter(|e| matches!(e, mvs_host::HostEvent::Rated { .. })).count();
            assert_eq!(rated, usize::from(queue && pick == "shaggy"), "queue={queue}, pick={pick}");
            for p in &game.p {
                let record = p.last("match.record");
                assert!(record.get("modded").is_none());
                assert_eq!(record["totals"], queue, "{record}");
                assert_eq!(record["record"]["players"][0]["character"], pick);
                assert_eq!(record["trackers"]["characters"][pick][1].as_f64(), Some(10.));
            }
            if queue {
                // A rematch keeps the admitted roster, even after two beta picks.
                for p in [0, 1] {
                    game.say(p, json!({"t":"match.vote","yes":true}));
                }
                game.clock.advance(&mut game.core, mvs_protocol::queue_rules::REMATCH_MS);
                assert_eq!(ids(&game.p[0].last("pm.begin")["fighters"]), ids(&rows));
            }
        }
    }
}

#[test]
fn an_empty_intersection_allows_only_stock_picks_and_bots_cannot_pick_mods() {
    let mut l = Lobby::of(1, &json!([]));
    let extra = l.join(&json!([row(FOX, 'a')]));
    assert_eq!(ids(&l.p[0].offer("p1")["fighters"]), [FOX]);
    l.start();
    assert!(l.p[extra].last("pm.begin").get("fighters").is_none());
    l.lock(extra, FOX);
    l.lock(0, "shaggy");
    assert!(l.p[0].of("pm.all").is_empty());
    l.lock(extra, "shaggy");
    assert_eq!(l.p[0].last("pm.all")["picks"][1]["character"], "shaggy");
    let mut l = Lobby::of(2, &json!([row(FOX, 'a')]));
    let teams = l.p[0].last("lobby.state")["data"]["teams"].clone();
    l.say(0, json!({ "t": "lobby.addBot", "team": 0, "character": FOX, "skin": "", "difficulty": 4 }));
    assert_eq!(l.p[0].last("lobby.state")["data"]["teams"], teams);
}

#[test]
fn watchers_need_only_the_picks_and_wait_for_a_compatible_rematch() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    let fox = json!([row(FOX, 'a')]);
    let mut l = Lobby::of(2, &both);
    let partial = l.spectator(&fox);
    let wrong = l.spectator(&json!([row(FOX, 'c')]));
    let full = l.spectator(&both);
    l.start();
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX, OWL]);
    assert_eq!(l.p[full].last("pm.begin")["watcher"], 0);
    assert!(l.p[partial].of("pm.begin").is_empty());
    l.both_pick(FOX);
    let late = l.spectator(&fox);
    for (watcher, who) in [(1_usize, partial), (2, late)] {
        let begin = l.p[who].last("pm.begin");
        assert_eq!(ids(&begin["fighters"]), [FOX]);
        assert_eq!(begin["watcher"], watcher);
        let start = l.p[who].last("match.start");
        assert_eq!(start["watcher"], watcher);
        assert_eq!(start["seed"], l.p[0].last("match.start")["seed"]);
        assert_eq!(start["setup"]["spectators"][watcher]["accountId"], format!("p{who}"));
    }
    assert!(l.p[wrong].of("pm.begin").is_empty() && l.p[wrong].of("match.start").is_empty());
    assert_eq!(l.p[wrong].last("lobby.state")["data"]["busy"], true);
    l.finish();
    assert_eq!(l.p[wrong].last("lobby.state")["data"]["busy"], true, "still voting");
    l.rematch();
    assert!(l.p[wrong].of("pm.begin").is_empty());
    l.both_pick("shaggy");
    assert!(l.p[wrong].last("pm.begin").get("fighters").is_none());
    assert_eq!(l.p[wrong].of("match.start").len(), 1);

    // Watching the first match took the late arrival off the lobby screen too.
    // Only its explicit return makes it eligible to catch up with the rematch.
    assert_eq!(l.p[late].of("match.start").len(), 1);
    l.say(late, json!({"t":"lobby.enter","compat":"c1","fighters":fox}));
    assert_eq!(l.p[late].of("match.start").len(), 2);
}

#[test]
fn a_spectator_leaving_picks_or_perks_waits_in_the_lobby_until_the_rematch() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    for during_perks in [false, true] {
        let mut l = Lobby::of(2, &both);
        let rows = if during_perks { json!([row(FOX, 'a')]) } else { both.clone() };
        let leader = l.spectator(&rows);
        l.say(0, json!({"t":"lobby.promoteNewLeader","id":"p2"}));
        l.say(leader, json!({"t":"lobby.setMaps","maps":["map_a"]}));
        for p in [0, 1] {
            l.say(p, common::ready(&l.p[p].log));
        }
        l.say(leader, json!({"t":"lobby.startMatch"}));
        if during_perks {
            for p in [0, 1] {
                l.lock(p, FOX);
            }
        }
        assert_eq!(l.p[leader].last("pm.begin")["watcher"], 0);
        l.say(leader, json!({"t":"pm.leave"}));
        let enter = json!({"t":"lobby.enter","compat":"c1","fighters":rows});
        l.say(leader, enter.clone());
        assert_eq!(l.p[leader].last("lobby.state")["data"]["busy"], true);
        if !during_perks {
            for p in [0, 1] {
                l.lock(p, FOX);
            }
        }
        assert_eq!(l.p[leader].of("pm.begin").len(), 1, "stays out of the reveal");
        for p in [0, 1] {
            l.say(p, json!({"t":"pm.perks","perks":[]}));
        }
        assert_eq!(l.p[0].of("match.start").len(), 1);
        l.say(leader, enter);
        assert!(l.p[leader].of("match.start").is_empty(), "stays out of catch-up too");
        l.finish();
        l.rematch();
        l.both_pick(FOX);
        assert_eq!(l.p[leader].of("pm.begin").len(), 2);
        assert_eq!(l.p[leader].last("match.start")["watcher"], 0);
    }
}

#[test]
fn a_spectating_leader_waits_for_the_players_and_sees_their_cancellation() {
    let mut l = Lobby::of(1, &json!([]));
    for _ in 0..2 {
        l.join(&json!([row(FOX, 'a')]));
    }
    l.say(0, json!({"t":"lobby.joinSpectators"}));
    l.start();
    assert_eq!(ids(&l.p[1].last("pm.begin")["fighters"]), [FOX]);
    assert!(l.p[0].of("pm.begin").is_empty());
    assert_eq!(l.p[0].last("lobby.state")["data"]["busy"], true);
    l.say(1, json!({"t":"pm.leave"}));
    assert_ne!(l.p[0].last("lobby.state")["data"]["busy"], true);
}

#[test]
fn a_stock_watcher_can_watch_a_human_play_a_bot_with_an_unused_mod() {
    let mut l = Lobby::of(1, &json!([row(FOX, 'a')]));
    let watcher = l.spectator(&json!([]));
    l.say(0, json!({"t":"lobby.addBot","team":1,"character":"shaggy","difficulty":4}));
    l.start();
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX]);
    l.lock(0, "shaggy");
    l.clock.advance(&mut l.core, mvs_protocol::queue_rules::PM_BOT_LOCK_MS);
    l.say(0, json!({"t":"pm.perks","perks":[]}));
    assert!(l.p[0].last("match.start").get("local").is_none());
    assert_eq!(l.p[watcher].last("match.start")["watcher"], 0);
}

#[test]
fn winner_stays_recomputes_fighters_for_the_next_seated_pair() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    let fox = json!([row(FOX, 'a')]);
    let mut l = Lobby::of(1, &both);
    l.join(&fox);
    let next = l.spectator(&json!([row(OWL, 'b')]));
    l.say(0, json!({"t":"lobby.setOption","key":"rotation","value":true}));
    l.start();
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX]);
    l.both_pick(FOX);
    assert!(l.p[next].of("match.start").is_empty());
    l.finish();
    // The waiting player never left the lobby screen.
    l.say(0, json!({"t":"lobby.enter","compat":"c1","fighters":both}));
    l.say(1, json!({"t":"lobby.enter","compat":"c1","fighters":fox}));
    l.clock.advance(&mut l.core, HOST_TIMES.rotation_ms);
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [OWL]);
    assert_eq!(ids(&l.p[next].last("pm.begin")["fighters"]), [OWL]);
    assert!(l.p[next].last("pm.begin").get("watcher").is_none());
}

#[test]
fn the_open_queue_keeps_shared_picks_and_pins_them_for_rematches() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    q.enqueue(FOX, &both);
    let mut cosmetic = row(FOX, 'a');
    cosmetic["version"] = json!(3);
    q.enqueue("shaggy", &json!([row(OWL, 'a'), cosmetic]));
    for p in &q.p {
        let found = p.last("queue.found");
        assert_eq!(found["players"][0]["character"], FOX);
        assert_eq!(ids(&found["fighters"]), [FOX]);
        assert!(p.of("pm.begin").is_empty());
    }
    let perk = format!("{FOX}#fox-dash");
    q.say(0, json!({"t":"pm.perks","perks":[perk]}));
    q.say(1, json!({"t":"pm.perks","perks":[]}));
    assert_eq!(q.p[0].last("match.start")["perks"][0], json!([perk]));
    q.finish();
    for p in [0, 1] {
        q.say(p, json!({"t":"match.vote","yes":true}));
    }
    q.clock.advance(&mut q.core, mvs_protocol::queue_rules::REMATCH_MS);
    assert_eq!(ids(&q.p[0].last("pm.begin")["fighters"]), [FOX]);
    q.lock(0, OWL);
    q.lock(1, FOX);
    assert!(q.p[1].of("pm.all").is_empty());
    q.lock(0, FOX);
    assert_eq!(q.p[1].last("pm.all")["picks"][0]["character"], FOX);
}

#[test]
fn queue_admission_rejects_bad_lists_and_picks_outside_ones_own_list() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.enqueue(FOX, &json!([]));
    q.enqueue("shaggy", &json!([row(FOX, 'a'), row(FOX, 'a')]));
    q.enqueue("shaggy", &json!([row("broken", 'a')]));
    assert!(q.p.iter().all(|p| p.last("queue.state")["on"] == false));
}

#[test]
fn queue_backups_require_an_admitted_primary_and_an_explicit_stock_fighter() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for (primary, backup) in [
        ("shaggy", json!({"character":"finn","skin":""})),
        (OWL, json!({"character":"finn","skin":""})),
        (FOX, Value::Null),
        (FOX, json!({"skin":""})),
        (FOX, json!({"character":"","skin":""})),
        (FOX, json!({"character":FOX,"skin":""})),
        (FOX, json!({"character":"unlisted","skin":""})),
        (FOX, json!({"character":"finn","skin":false})),
        (FOX, json!({"character":"finn","skin":"constructor"})),
        (FOX, json!({"character":"finn","skin":"a".repeat(97)})),
        (FOX, json!({"character":"finn","skin":"","loadout":[]})),
    ] {
        let i = q.link();
        q.say(
            i,
            json!({"t":"queue.join","modes":["1v1"],"character":primary,"skin":"","compat":"c1",
            "fighters":[row(FOX, 'a')],"backup":backup}),
        );
        assert_eq!(q.p[i].last("queue.state")["on"], false, "{primary} {backup}");
    }
}

fn fox_with_backup() -> Value {
    json!({"t":"queue.join","modes":["1v1"],"character":FOX,"skin":"FoxCoat","compat":"c1",
        "fighters":[row(FOX, 'a')],"draw":123,
        "loadout":{"taunts":["FoxTaunt"], "ringOut":"FoxRing", "banner":{"slug":"fox"},
            "input":{"inputBufferCap":4}},
        "backup":{"character":"finn","skin":"BlueHat","loadout":{
            "taunts":["FinnTaunt"], "ringOut":"FinnRing", "banner":{"slug":"finn"},
            "input":{"inputBufferCap":8}}}})
}

#[test]
fn priority_belongs_to_the_pick_even_when_an_older_opponent_is_waiting() {
    for shared in [false, true] {
        let mut q = Lobby::new(SessionKind::OpenQueue);
        q.enqueue("shaggy", &json!([]));
        q.clock.advance(&mut q.core, 12_000.);
        q.link();
        q.say(1, fox_with_backup());
        q.clock.advance(&mut q.core, 5000.);
        q.say(1, fox_with_backup()); // retrying a join cannot restart the window
        q.clock.advance(&mut q.core, 4999.);
        assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
        if shared {
            q.enqueue(FOX, &json!([row(FOX, 'a')]));
            assert!(q.p[0].of("queue.found").is_empty());
            assert_eq!(q.p[2].last("queue.found")["players"][0]["character"], FOX);
        } else {
            q.clock.advance(&mut q.core, 1.);
            assert_eq!(q.p[0].last("queue.found")["players"][1]["character"], "finn");
        }
        assert!(q.p[1].of("pm.begin").is_empty());
    }
}

#[test]
fn a_protected_pick_leaves_others_free_but_a_hosted_queue_needs_its_host() {
    for kind in [SessionKind::OpenQueue, SessionKind::Queue] {
        let open = matches!(kind, SessionKind::OpenQueue);
        let mut q = Lobby::new(kind);
        q.link();
        let mut host = fox_with_backup();
        host["rtt"] = json!(40);
        q.say(0, host);
        for i in [1, 2] {
            q.link();
            q.say(i, json!({"t":"queue.join","modes":["1v1"],"character":"jake","skin":"","compat":"c1","rtt":2}));
        }
        assert!(q.p[0].of("queue.found").is_empty());
        for p in &q.p[1..] {
            assert_eq!(p.of("queue.found").len(), usize::from(open));
        }
        q.clock.advance(&mut q.core, 3000.);
        // In the hosted case the two guests at 2 ms are not a fallback for the new guest.
        // The match with the host at 21 ms is available immediately.
        q.link();
        let mut guest = fox_with_backup();
        guest["rtt"] = json!(2);
        q.say(3, guest);
        assert_eq!(q.p[3].last("queue.found")["players"][0]["character"], FOX);
    }
}

#[test]
fn a_queue_uses_the_actual_selections_skin_loadout_perks_and_record() {
    for (kind, guest, primary) in [
        (SessionKind::OpenQueue, json!([row(FOX, 'a')]), true),
        (SessionKind::OpenQueue, json!([row(FOX, 'b')]), false),
        (SessionKind::Queue, json!([]), false),
    ] {
        let mut q = Lobby::new(kind);
        q.link();
        q.say(0, fox_with_backup());
        q.enqueue("shaggy", &guest);
        if !primary {
            assert!(q.p[0].of("queue.found").is_empty());
            q.clock.advance(&mut q.core, 10_000.);
        }
        let (fighter, skin, banner, taunt, ring, cap) = if primary {
            (FOX, "FoxCoat", "fox", "FoxTaunt", "FoxRing", 4)
        } else {
            ("finn", "BlueHat", "finn", "FinnTaunt", "FinnRing", 8)
        };
        for p in &q.p {
            let found = p.last("queue.found");
            let selected = &found["players"][0];
            assert!(found.get("repick").is_none() && p.of("pm.begin").is_empty());
            assert_eq!(selected["character"], fighter);
            assert_eq!(selected["skin"], skin);
            assert_eq!(selected["cosmetics"]["banner"]["slug"], banner);
        }
        let signature = format!("{FOX}#dash");
        q.say(0, json!({"t":"pm.perks","perks":[signature,"Speed"]}));
        q.say(1, json!({"t":"pm.perks","perks":[]}));
        let start = q.p[1].last("match.start");
        let selected = &start["setup"]["players"][0];
        assert_eq!(selected["character"], fighter);
        assert_eq!(selected["skin"], skin);
        assert_eq!(selected["banner"], banner);
        assert_eq!(selected["taunts"][0], taunt);
        assert_eq!(selected["ringOut"], ring);
        assert_eq!(selected["input"]["inputBufferCap"], cap);
        assert_eq!(start["perks"][0][0], if primary { signature.as_str() } else { "" });
        assert_eq!(start["perks"][0][1], "Speed");
        q.finish();
        assert_eq!(q.p[0].last("match.record")["record"]["players"][0]["character"], fighter);
    }
}

#[test]
fn the_party_gets_one_window_from_the_last_join_across_all_modes() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for i in 0..4 {
        q.link();
        let mut join = if i == 0 {
            fox_with_backup()
        } else {
            json!({"t":"queue.join","character":"jake","skin":"","compat":"c1",
                "fighters": if i == 1 { json!([row(FOX, 'a')]) } else { json!([]) }})
        };
        join["modes"] = json!(["2v2", "ffa"]);
        if i < 2 {
            join["party"] = json!({"members":["p0","p1"]});
        }
        if i == 1 {
            q.clock.advance(&mut q.core, 4000.);
        }
        q.say(i, join);
    }
    q.clock.advance(&mut q.core, 9999.);
    assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
    q.clock.advance(&mut q.core, 1.);
    for p in &q.p {
        assert_eq!(p.of("queue.found").len(), 1);
        assert_eq!(p.last("queue.found")["players"][0]["character"], "finn");
    }
}

#[test]
fn a_party_member_missing_a_fighter_uses_the_owners_backup_without_inheriting_loadout() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for i in 0..4 {
        q.link();
        let mut m = if i == 1 {
            let mut custom = fox_with_backup();
            custom["backup"] = json!({"character":"jake","skin":""});
            custom
        } else {
            json!({"t":"queue.join","character":"shaggy","skin":"","compat":"c1",
                "fighters": if i == 0 { json!([]) } else { json!([row(FOX, 'a')]) }})
        };
        m["modes"] = json!(["2v2"]);
        if i < 2 {
            m["party"] = json!({"members":["p0","p1"]});
        }
        q.say(i, m);
    }
    let found = q.p[1].last("queue.found");
    let slot = usize::try_from(found["me"].as_u64().unwrap()).unwrap();
    assert!(found.get("repick").is_none());
    assert_eq!(found["players"][slot]["character"], "jake");
    assert_eq!(found["players"][slot]["skin"], "");
    assert!(found["players"][slot].get("cosmetics").is_none());
    for i in 0..4 {
        q.say(i, json!({"t":"pm.perks","perks":[]}));
    }
    let start = q.p[0].last("match.start");
    let selected = &start["setup"]["players"][slot];
    assert_eq!(selected["character"], "jake");
    for key in ["skin", "taunts", "ringOut", "banner", "input"] {
        assert!(selected.get(key).is_none(), "{key}");
    }
}

#[test]
fn a_missing_pick_with_no_backup_still_requires_explicit_picks_from_everyone() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.link();
    q.say(0, fox_with_backup());
    q.enqueue(OWL, &json!([row(OWL, 'b')]));
    q.clock.advance(&mut q.core, 10_000.);
    let found = q.p[0].last("queue.found");
    assert_eq!(found["repick"], true);
    assert_eq!(found["players"][0]["character"], "finn");
    assert_eq!(found["players"][1]["character"], "");
    q.lock(1, "shaggy");
    assert!(q.p[0].of("pm.all").is_empty());
    q.lock(0, "jake");
    assert_eq!(q.p[1].last("pm.all")["picks"][0]["character"], "jake");
}

#[test]
fn a_retry_cannot_keep_a_stale_primary_or_backup() {
    for field in ["primary", "skin", "loadout", "backup", "backupSkin", "backupLoadout", "removed"] {
        let mut q = Lobby::new(SessionKind::OpenQueue);
        q.link();
        let mut m = fox_with_backup();
        m["fighters"] = json!([row(FOX, 'a'), row(OWL, 'b')]);
        q.say(0, m.clone());
        m["draw"] = json!(456);
        q.say(0, m.clone());
        assert_eq!(q.p[0].last("queue.state")["on"], true);
        match field {
            "primary" => m["character"] = json!(OWL),
            "skin" => m["skin"] = json!("NewCoat"),
            "loadout" => m["loadout"]["ringOut"] = json!("NewRing"),
            "backup" => m["backup"]["character"] = json!("jake"),
            "backupSkin" => m["backup"]["skin"] = json!("GreenHat"),
            "backupLoadout" => m["backup"]["loadout"]["ringOut"] = json!("NewRing"),
            _ => {
                m.as_object_mut().unwrap().remove("backup");
            }
        }
        q.say(0, m);
        assert_eq!(q.p[0].last("queue.state")["on"], false, "{field}");
        q.enqueue("shaggy", &json!([]));
        assert!(q.p[0].of("queue.found").is_empty());
    }
}

#[test]
fn a_missing_pick_reopens_selection_without_a_silent_replacement() {
    for (kind, guest) in [(SessionKind::Queue, json!([])), (SessionKind::OpenQueue, json!([row(FOX, 'b')]))] {
        let mut q = Lobby::new(kind);
        q.enqueue(FOX, &json!([row(FOX, 'a')]));
        q.enqueue("shaggy", &guest);
        q.clock.advance(&mut q.core, 10_000.);
        for p in &q.p {
            let found = p.last("queue.found");
            let begin = p.last("pm.begin");
            assert_eq!(found["repick"], true);
            assert_eq!(found["players"][0]["character"], "");
            assert_eq!(found["players"][1]["character"], "shaggy");
            assert_eq!(begin["id"], found["match"]);
            assert!(begin.get("rematch").is_none());
            assert!(ids(&begin["fighters"]).is_empty());
        }
        q.lock(0, FOX);
        q.lock(0, "");
        q.lock(1, "shaggy");
        assert!(q.p[0].of("pm.all").is_empty());
        q.lock(0, "shaggy");
        for p in [0, 1] {
            q.say(p, json!({"t":"pm.perks","perks":[]}));
        }
        assert_eq!(q.p[0].last("match.start")["setup"]["players"][0]["character"], "shaggy");
    }
}

#[test]
fn timing_out_a_repick_never_locks_a_hover_or_default() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.enqueue(FOX, &json!([row(FOX, 'a')]));
    q.enqueue("shaggy", &json!([]));
    q.clock.advance(&mut q.core, 10_000.);
    q.say(0, json!({"t":"pm.preview","character":"shaggy","skin":""}));
    // Wait in the Lab spends three seconds announcing the match and one fading out before picking.
    q.clock.advance(&mut q.core, HOST_TIMES.pick_ms + 3999.);
    assert!(q.p.iter().all(|p| p.of("pm.end").is_empty()));
    q.clock.advance(&mut q.core, 1.);
    assert!(q.p.iter().all(|p| p.last("pm.end")["why"] == "error"));
    q.clock.advance(&mut q.core, HOST_TIMES.perks_ms + 1.);
    for p in q.p {
        assert!(p.of("pm.all").is_empty());
        assert!(p.of("match.start").is_empty());
    }
}

#[test]
fn a_mixed_party_matches_with_every_members_eligibility() {
    for mode in ["2v2", "ffa", "chaos"] {
        let mut q = Lobby::new(SessionKind::OpenQueue);
        for members in [["p0", "p1"], ["p2", "p3"]] {
            for _ in 0..2 {
                let i = q.link();
                let fighters = if i == 1 { json!([]) } else { json!([row(FOX, 'a')]) };
                let modes = if i == 1 { json!(["1v1"]) } else { json!([mode]) };
                q.say(
                    i,
                    json!({"t":"queue.join","modes":[mode],"character":"shaggy","skin":"","compat":"c1",
                    "fighters":fighters,"party":{"members":members},"stock":[1,1,1,1],
                    "stages":[{"map":"map_stage_bridge","revision":"a".repeat(64),"modes":modes}]}),
                );
            }
        }
        for p in &q.p {
            let found = p.last("queue.found");
            assert_eq!(found["mode"], mode);
            assert!(found.get("stages").is_none() && found.get("fighters").is_none());
            assert!(p.of("pm.begin").is_empty());
        }
    }
}

#[test]
fn queue_draw_uses_only_shared_eligible_revisions_through_a_repick_and_rematch() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    let bridge = json!({"map":"map_stage_bridge","revision":"a".repeat(64)});
    for (fighters, pick, revision, modes) in [
        (json!([row(FOX, 'a'), row(OWL, 'b')]), OWL, 'a', json!(["1v1", "2v2"])),
        (json!([row(FOX, 'a')]), "shaggy", 'b', json!(["2v2"])),
    ] {
        let i = q.link();
        q.say(
            i,
            json!({"t":"queue.join","modes":["1v1"],"character":pick,"skin":"","compat":"c1",
            "fighters":fighters,"stock":[1,2,2,2],"draw":i,
            "stages":[
                {"map":"map_stage_bridge","revision":"a".repeat(64),"modes":["1v1"]},
                {"map":"map_stage_island","revision":revision.to_string().repeat(64),"modes":["1v1"]},
                {"map":"map_stage_tower","revision":"b".repeat(64),"modes":modes}
            ]}),
        );
    }
    q.clock.advance(&mut q.core, 10_000.);
    let found = q.p[0].last("queue.found");
    let pick = found["mapPick"].as_u64().unwrap();
    assert_eq!(found["stages"], json!([bridge]));
    assert_eq!(found["repick"], true);
    for game in 1..=2 {
        let begin = q.p[0].last("pm.begin");
        assert_eq!(ids(&begin["fighters"]), [FOX]);
        q.lock(0, OWL);
        q.lock(1, "shaggy");
        assert_eq!(q.p[0].of("pm.all").len(), game - 1);
        if game == 1 {
            q.lock(0, FOX);
        } else {
            // A rematch has no Lab exit and still locks a valid hover at the original deadline.
            q.say(0, json!({"t":"pm.preview","character":FOX,"skin":""}));
            q.clock.advance(&mut q.core, HOST_TIMES.pick_ms);
        }
        assert_eq!(q.p[0].of("pm.all").len(), game);
        let reveal = q.p[0].last("pm.all");
        assert_eq!(reveal["picks"][0]["character"], FOX);
        let external = (pick % 2 == 1) == (game == 1);
        assert_eq!(reveal["mapPick"], pick);
        if external {
            assert_eq!(reveal["content"], json!({"stage":bridge, "rules":[]}));
            assert_eq!(reveal["map"], "map_stage_bridge");
        } else {
            assert!(reveal.get("content").is_none());
            assert_eq!(reveal["map"], "");
        }
        for i in [0, 1] {
            q.say(i, json!({"t":"pm.perks","perks":[]}));
        }
        let start = q.p[1].last("match.start");
        assert_eq!(start["mapPick"], pick);
        assert_eq!(start["map"], reveal["map"]);
        assert_eq!(start["content"], reveal["content"]);
        q.finish();
        if external {
            assert_eq!(q.p[0].last("match.record")["record"]["map"], "map_stage_bridge");
        }
        if game == 1 {
            for i in [0, 1] {
                q.say(i, json!({"t":"match.vote","yes":true}));
            }
            q.clock.advance(&mut q.core, mvs_protocol::queue_rules::REMATCH_MS);
            assert_eq!(q.p[0].last("pm.begin")["rematch"]["game"], 2);
        }
    }
}

#[test]
fn a_changed_stage_cancels_the_search_and_bad_advertisements_are_rejected() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    let mut join = json!({"t":"queue.join","modes":["1v1"],"character":"shaggy","skin":"","compat":"c1",
        "stock":[1,2,2,2], "stages":[{"map":"map_stage_bridge","revision":"a".repeat(64),"modes":["1v1"]}]});
    let first = q.link();
    q.say(first, join.clone());
    assert_eq!(q.p[first].last("queue.state")["on"], true);
    join["stages"][0]["revision"] = json!("c".repeat(64));
    q.say(first, join.clone());
    assert_eq!(q.p[first].last("queue.state")["on"], false);
    join["stages"][0]["map"] = json!("map_custom_moonbridge");
    q.say(first, join);
    assert_eq!(q.p[first].last("queue.state")["on"], false);
    q.enqueue("shaggy", &json!([]));
    assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
}

#[test]
fn a_new_search_or_connection_leaves_an_unseen_repick_and_drops_its_library() {
    for reconnect in [false, true] {
        let mut q = Lobby::new(SessionKind::OpenQueue);
        q.enqueue("shaggy", &json!([]));
        let i = q.link();
        q.say(
            i,
            json!({"t":"queue.join","modes":["1v1"],"character":FOX,"skin":"","compat":"c1",
            "fighters":[row(FOX, 'a')],"draw":1}),
        );
        q.clock.advance(&mut q.core, 10_000.);
        assert_eq!(q.p[i].last("queue.found")["repick"], true);
        if reconnect {
            q.p.pop();
            assert_eq!(q.link(), i);
        } else {
            q.say(i, json!({"t":"queue.cancel"}));
        }
        q.say(i, json!({"t":"queue.join","modes":["1v1"],"character":"shaggy","skin":"","compat":"c1","draw":2}));
        assert_eq!(q.p[0].last("pm.end")["why"], "left");
        q.enqueue("shaggy", &json!([row(FOX, 'a')]));
        let found = q.p[i].last("queue.found");
        assert_eq!(found["draw"], 2);
        assert!(found.get("repick").is_none());
        assert!(found.get("fighters").is_none());
    }
}

#[test]
fn unmatched_extras_leave_the_stock_map_draw_and_match_seed_alone() {
    let play = |extra| {
        let mut q = Lobby::new(SessionKind::OpenQueue);
        for i in [0, 1] {
            q.link();
            let mut join =
                json!({"t":"queue.join","modes":["1v1"],"character":"shaggy","skin":"","compat":"c1","draw":i});
            if extra && i == 0 {
                join["fighters"] = json!([row(FOX, 'a')]);
                join["stages"] = json!([{"map":"map_stage_bridge","revision":"a".repeat(64),"modes":["1v1"]}]);
                join["stock"] = json!([8, 3, 3, 3]);
            }
            q.say(i, join);
        }
        for i in [0, 1] {
            q.say(i, json!({"t":"pm.perks","perks":[]}));
        }
        let mut start = q.p[0].last("match.start");
        assert_eq!(start["map"], "");
        assert!(start.get("content").is_none());
        start.as_object_mut().unwrap().remove("match");
        start
    };
    assert_eq!(play(false), play(true));
}

#[test]
fn a_new_link_and_returning_screens_replace_the_previous_advertisement() {
    let rows = json!([row(FOX, 'a')]);
    let mut l = Lobby::of(2, &rows);
    let old = l.p.pop().unwrap();
    l.core.closed(old.key, l.clock.t);
    l.join(&json!([]));
    assert_eq!(ids(&l.p[1].offer("p0")["fighters"]), [FOX]);
    assert!(l.p[1].of("lobby.mods").iter().all(|m| m["id"] != "p1"));
    l.say(1, json!({"t":"lobby.enter","compat":"c1","fighters":rows}));
    assert_eq!(ids(&l.p[0].offer("p1")["fighters"]), [FOX]);
    l.say(1, json!({"t":"lobby.join","lobby":"L1","compat":"c1","fighters":[]}));
    assert!(ids(&l.p[0].offer("p1")["fighters"]).is_empty());
    l.start();
    assert!(l.p[1].last("pm.begin").get("fighters").is_none());
}

#[test]
fn omitting_the_build_on_retry_cancels_the_old_ticket() {
    let rows = json!([row(FOX, 'a')]);
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.enqueue(FOX, &rows);
    q.say(0, json!({"t":"queue.join","modes":["1v1"],"character":FOX,"skin":"","fighters":rows}));
    let state = q.p[0].last("queue.state");
    assert_eq!(state["on"], false);
    assert_eq!(state["why"], "compat");
    q.enqueue(FOX, &rows);
    assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
}

#[test]
fn changing_the_roster_on_retry_cancels_the_old_ticket() {
    let rows = json!([row(FOX, 'a')]);
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.enqueue(FOX, &rows);
    q.say(0, json!({"t":"queue.join","compat":"c1","fighters":rows}));
    assert_eq!(q.p[0].last("queue.state")["on"], true);
    q.say(0, json!({"t":"queue.join","compat":"c1","fighters":[]}));
    assert_eq!(q.p[0].last("queue.state")["why"], "fighters");
    q.enqueue(FOX, &rows);
    assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
}

#[test]
fn two_parties_with_the_same_fighters_can_meet() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for members in [["p0", "p1"], ["p2", "p3"]] {
        for rows in [json!([row(FOX, 'a'), row(OWL, 'b')]), json!([row(OWL, 'b'), row(FOX, 'a')])] {
            let i = q.link();
            q.say(
                i,
                json!({"t":"queue.join","modes":["2v2"],"character":FOX,"skin":"","compat":"c1",
            "fighters":rows,"party":{"members":members}}),
            );
        }
    }
    assert!(q.p.iter().all(|p| p.of("queue.found").len() == 1));
}
