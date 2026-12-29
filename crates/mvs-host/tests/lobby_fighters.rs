//! A custom lobby pins one full gameplay roster. Queue sets use the shared fighters and stages.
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

    fn required(&self) -> Vec<String> {
        self.last("lobby.fighterList")["fighters"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|x| x["fighter"]["id"].as_str().expect("an id").to_string())
            .collect()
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
        for p in 1..self.p.len() {
            self.say(p, json!({ "t": "lobby.setReady", "on": true }));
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
    l.say(1, json!({"t":"lobby.setReady","on":true}));
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "the auto-ready leader still must check");
    l.say(0, json!({"t":"lobby.setMatchDuration","sec":120}));
    let next = l.p[0].last("lobby.agreement");
    assert_ne!(first["generation"], next["generation"]);
    l.say(1, good.clone());
    good["generation"] = next["generation"].clone();
    l.say(0, good.clone());
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "stale reply");
    let mut bad = good.clone();
    bad["rules"] = json!([{"different":"d".repeat(64)}]);
    l.say(1, bad);
    assert_eq!(l.p[0].last("lobby.checked")["id"], "p1");
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[1].of("pm.begin").is_empty(), "active rule mismatch");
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
        l.say(1, json!({"t":"lobby.setReady","on":true}));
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
fn watchers_need_only_the_draw_and_mixed_rematches_count_the_actual_stage() {
    let mut l = Lobby::of(2, &json!([]));
    for n in [2, 3] {
        l.say(0, json!({"t":"lobby.invite","id":format!("p{n}"),"spectator":true}));
        l.join(&json!([]));
    }
    let stages = json!([{"map":"map_stage_landing","revision":"a".repeat(64)}, {"map":"map_a"}]);
    l.say(0, json!({"t":"lobby.propose","stages":stages,"rules":[]}));
    let agreement = l.p[0].last("lobby.agreement");
    let reply =
        |checks: Value| json!({"t":"lobby.check","generation":agreement["generation"],"stages":checks,"rules":[]});
    for p in [0, 1, 3] {
        l.say(p, reply(json!(["available", "available"])));
    }
    l.say(1, json!({"t":"lobby.setReady","on":true}));
    l.say(0, json!({"t":"lobby.startMatch","maps":["map_a"]}));
    assert!(l.p[1].of("pm.begin").is_empty(), "a stale subset cannot narrow a checked rotation");
    l.say(0, json!({"t":"lobby.startMatch"}));
    assert!(l.p[2].of("pm.begin").is_empty());
    let begin = l.p[3].last("pm.begin");
    assert_eq!(begin["watcher"], 0);
    let external = begin["map"] == "map_stage_landing";
    assert_eq!(begin["content"]["stage"], stages[usize::from(!external)]);
    for p in [0, 1] {
        l.lock(p, "shaggy");
    }
    for p in [0, 1] {
        l.say(p, json!({"t":"pm.perks","perks":[]}));
    }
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
    l.say(0, json!({"t":"lobby.invite","id":"p4","spectator":true}));
    l.join(&json!([]));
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
    for p in [0, 1] {
        l.say(p, json!({"t":"match.vote","yes":true}));
    }
    l.clock.advance(&mut l.core, mvs_protocol::queue_rules::REMATCH_MS);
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
    l.say(0, json!({"t":"lobby.invite","id":"p3","spectator":true}));
    l.join(&json!([]));
    let proposal =
        json!({"t":"lobby.propose","stages":[{"map":"map_stage_landing","revision":"a".repeat(64)}],"rules":[]});
    l.say(0, proposal.clone());
    let generation = l.p[0].last("lobby.agreement")["generation"].clone();
    let reply = |status: &str| json!({"t":"lobby.check","generation":generation,"stages":[status],"rules":[]});
    l.say(0, reply("missing"));
    for who in [1, 2, 3] {
        l.say(who, reply("available"));
        l.say(who, json!({"t":"lobby.setReady","on":true}));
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
    l.say(1, json!({"t":"lobby.setReady","on":true}));
    l.say(0, json!({"t":"lobby.startMatch"}));
    for who in [0, 1] {
        l.lock(who, "shaggy");
    }
    let all = l.p[1].last("pm.all");
    assert!(all.get("content").is_none());
    assert_eq!(all["map"], "map_a");
}

#[test]
fn the_host_pins_a_roster_and_every_join_or_return_requires_a_match() {
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    let mut l = Lobby::of(1, &both);
    let mut changed = row(FOX, 'a');
    changed["name"] = json!("Alternate portrait");
    changed["version"] = json!(2);
    changed["page"] = json!("https://example.com");
    l.join(&json!([row(OWL, 'b'), changed]));
    assert_eq!(l.p[1].required(), [FOX, OWL]);
    for bad in [
        json!([]),
        json!([row(FOX, 'a')]),
        json!([row(FOX, 'a'), row(OWL, 'c')]),
        json!([row(FOX, 'a'), row(OWL, 'b'), row("mod.more.one", 'c')]),
        json!([row(FOX, 'a'), row(OWL, 'b'), row(FOX, 'a')]),
        Value::Null,
    ] {
        let k = l.join(&bad);
        assert!(l.p[k].of("lobby.state").is_empty());
        assert_eq!(l.p[k].last("lobby.error")["why"], "fighters");
        assert_eq!(l.p[k].required(), [FOX, OWL]);
    }
    for t in ["lobby.enter", "lobby.join"] {
        l.say(1, json!({"t":t, "lobby":"L1", "compat":"c1", "fighters":[]}));
        assert_eq!(l.p[1].last("lobby.error")["why"], "fighters");
    }
    l.say(1, json!({"t":"lobby.join", "lobby":"L1", "compat":"c1", "fighters":both}));
    assert_eq!(l.p[1].required(), [FOX, OWL]);
    l.start();
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX, OWL]);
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
    assert_eq!(l.p[1].required().len(), 64);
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
    let mut l = Lobby::of(2, &json!([row(FOX, 'a')]));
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

    // A rematch has the same roster.
    for p in [0, 1] {
        l.say(p, json!({ "t": "match.vote", "yes": true }));
    }
    l.clock.advance(&mut l.core, 60_000.0_f64.min(mvs_protocol::queue_rules::REMATCH_MS));
    assert_eq!(l.p[0].of("pm.begin").len(), 2);
    assert_eq!(ids(&l.p[0].last("pm.begin")["fighters"]), [FOX]);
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
fn a_clean_lobby_refuses_extra_fighters_and_bots_cannot_pick_mods() {
    let mut l = Lobby::of(2, &json!([]));
    let extra = l.join(&json!([row(FOX, 'a')]));
    assert!(l.p[extra].required().is_empty());
    assert_eq!(l.p[extra].last("lobby.error")["why"], "fighters");
    l.start();
    assert!(l.p[0].last("pm.begin").get("fighters").is_none());
    for p in [0, 1] {
        l.lock(p, FOX);
    }
    assert!(l.p[0].of("pm.all").is_empty());
    let mut l = Lobby::of(2, &json!([row(FOX, 'a')]));
    let teams = l.p[0].last("lobby.state")["data"]["teams"].clone();
    l.say(0, json!({ "t": "lobby.addBot", "team": 0, "character": FOX, "skin": "", "difficulty": 4 }));
    assert_eq!(l.p[0].last("lobby.state")["data"]["teams"], teams);
}

#[test]
fn a_late_spectator_must_match_even_unplayed_fighters() {
    let both = json!([row(FOX, 'a'), row(OWL, 'a')]);
    let mut l = Lobby::of(2, &both);
    l.start();
    for p in [0, 1] {
        l.lock(p, FOX);
    }
    for p in [0, 1] {
        l.say(p, json!({ "t": "pm.perks", "perks": [] }));
    }
    assert_eq!(l.p[0].of("match.start").len(), 1);
    l.say(0, json!({ "t": "lobby.invite", "id": "p2", "spectator": true }));
    l.join(&json!([row(FOX, 'a')]));
    assert_eq!(l.p[2].last("lobby.error")["why"], "fighters");
    assert!(l.p[2].of("pm.begin").is_empty());
    l.say(2, json!({"t":"lobby.join","compat":"c1","lobby":"L1","fighters":both}));
    assert_eq!(ids(&l.p[2].last("pm.begin")["fighters"]), [FOX, OWL]);
    assert_eq!(l.p[2].of("match.start").len(), 1);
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
fn a_new_link_must_rejoin_with_the_same_fighters() {
    let rows = json!([row(FOX, 'a')]);
    let mut l = Lobby::of(2, &rows);
    let old = l.p.pop().unwrap();
    l.core.closed(old.key, l.clock.t);
    l.join(&json!([]));
    for _ in 0..8 {
        l.say(1, json!({"t":"lobby.join", "lobby":"L1", "compat":"c1", "fighters":[]}));
    }
    assert!(l.p[1].of("lobby.state").is_empty());
    assert_eq!(l.p[1].of("lobby.fighterList").len(), 4);
    l.say(1, json!({"t":"lobby.join","lobby":"L1","compat":"c1","fighters":rows}));
    assert_eq!(l.p[1].of("lobby.state").len(), 1);
    l.start();
    assert_eq!(ids(&l.p[1].last("pm.begin")["fighters"]), [FOX]);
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
