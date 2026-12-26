//! A custom lobby and each queue ticket admit one full gameplay roster.
//! Test admission, re-entry, spectators, choices, rematches and career credit.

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
        for p in [0, 1] {
            self.say(p, json!({ "t": "match.loaded" }));
        }
        let n = |s: usize| {
            json!({ "slot": s, "damage": 10, "ringouts": 0, "deaths": 0, "score": 0, "assists": 0, "dodges": 0,
                "assisted": 0, "doubles": 0 })
        };
        for p in [0, 1] {
            self.say(p, json!({ "t": "match.result", "team": 0, "map": "map_a", "players": [n(0), n(1)] }));
            self.say(p, json!({ "t": "match.leave" }));
        }
    }

    fn lock(&mut self, who: usize, character: &str) {
        self.say(who, json!({ "t": "pm.lock", "character": character, "skin": "Red-Coat" }));
    }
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
    let page = format!("https://{}", "p".repeat(192));
    let full: Vec<Value> = (0..64)
        .map(|i| {
            let mut r = row(&format!("mod.{}.f{i}", "x".repeat(50)), 'a');
            r["page"] = json!(page);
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
    q.enqueue("shaggy", &rows);
    q.enqueue("shaggy", &rows);
    assert_eq!(q.p[1].of("queue.found").len(), 1);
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

    // its results: a record that counts for nothing
    l.finish();
    let r = l.p[0].last("match.record");
    assert!(r["left"].is_null() && r["totals"] == json!(false) && r["trackers"].is_null(), "{r}");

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
fn modded_sessions_skip_stats_even_when_every_player_picks_a_beta_fighter() {
    for rows in [json!([]), json!([row(FOX, 'a')])] {
        let vanilla = rows == json!([]);
        for queue in [true, false] {
            let mut game = if queue {
                let mut q = Lobby::new(SessionKind::OpenQueue);
                q.enqueue("shaggy", &rows);
                q.enqueue("shaggy", &rows);
                q
            } else {
                let mut l = Lobby::of(2, &rows);
                l.start();
                for p in [0, 1] {
                    l.lock(p, "shaggy");
                }
                l
            };
            for p in [0, 1] {
                game.say(p, json!({ "t": "pm.perks", "perks": [] }));
            }
            game.finish();
            for p in &game.p {
                let record = p.last("match.record");
                assert_eq!(record.get("modded").is_some_and(|v| v == true), !vanilla, "{record}");
                assert_eq!(record["totals"], vanilla && queue, "{record}");
                assert_eq!(record["trackers"].is_object(), vanilla, "{record}");
            }
            if queue {
                // Initial queue.found uses the game's own list. The rematch sends
                // the admitted roster explicitly, even after two beta picks.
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
fn the_open_queue_groups_by_full_roster_regardless_of_order_or_selected_fighter() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    let both = json!([row(FOX, 'a'), row(OWL, 'b')]);
    q.enqueue(FOX, &both);
    q.enqueue(FOX, &json!([row(FOX, 'a')]));
    q.enqueue(FOX, &json!([row(FOX, 'a'), row(OWL, 'a')]));
    q.enqueue("shaggy", &json!([]));
    assert!(q.p.iter().all(|p| p.of("queue.found").is_empty()));
    let mut cosmetic = row(FOX, 'a');
    cosmetic["version"] = json!(3);
    q.enqueue("shaggy", &json!([row(OWL, 'b'), cosmetic]));
    assert_eq!(q.p[0].last("queue.found")["players"][0]["character"], FOX);
    assert_eq!(q.p[4].of("queue.found").len(), 1);
    assert!(q.p[1..4].iter().all(|p| p.of("queue.found").is_empty()));
    let perk = format!("{FOX}#fox-dash");
    q.say(0, json!({"t":"pm.perks","perks":[perk]}));
    q.say(4, json!({"t":"pm.perks","perks":[]}));
    assert_eq!(q.p[0].last("match.start")["perks"][0], json!([perk]));
}

#[test]
fn queue_admission_rejects_bad_lists_out_of_set_picks_and_mismatched_guests() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    q.enqueue(FOX, &json!([]));
    q.enqueue("shaggy", &json!([row(FOX, 'a'), row(FOX, 'a')]));
    q.enqueue("shaggy", &json!([row("broken", 'a')]));
    assert!(q.p.iter().all(|p| p.last("queue.state")["on"] == false));
    let mut q = Lobby::new(SessionKind::Queue);
    q.enqueue(FOX, &json!([row(FOX, 'a')]));
    q.enqueue("shaggy", &json!([]));
    assert_eq!(q.p[1].last("queue.state")["why"], "fighters");
    q.enqueue("shaggy", &json!([row(FOX, 'a')]));
    assert_eq!(q.p[0].of("queue.found").len(), 1);
}

#[test]
fn a_mixed_party_is_rejected_as_a_whole() {
    let mut q = Lobby::new(SessionKind::OpenQueue);
    for rows in [json!([row(FOX, 'a')]), json!([])] {
        let i = q.link();
        q.say(
            i,
            json!({"t":"queue.join","modes":["2v2"],"character":"shaggy","skin":"","compat":"c1",
            "fighters":rows,"party":{"members":["p0","p1"]}}),
        );
    }
    for p in &q.p {
        assert_eq!(p.last("queue.state")["why"], "fighters");
        assert!(p.of("queue.found").is_empty());
    }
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
