//! pm.perkPreview (the port's own message): a human's perk slots while it picks reach its human team-mates only,
//! checked as pm.perks' are, in the perk phase and before its own pm.perks; never the other team.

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

    fn slot(&self) -> u64 {
        self.of("pm.begin")[0]["me"].as_u64().expect("a slot")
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
    say(core, &p, json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{n}") }));
    p
}

fn say(core: &mut Core, p: &Peer, m: Value) {
    core.message(p.key, &m.to_string(), 0.0);
}

fn preview(perks: Value) -> Value {
    json!({ "t": "pm.perkPreview", "perks": perks })
}

#[test]
fn a_perk_preview_reaches_the_team_mate_alone() {
    let mut core = core();
    let ps: Vec<Peer> = (0..4).map(|n| peer(&mut core, n)).collect();
    let [a, b, c, d] = [&ps[0], &ps[1], &ps[2], &ps[3]];
    say(&mut core, a, json!({ "t": "lobby.enter", "compat": "c1" }));
    for p in [b, c, d] {
        say(&mut core, p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    }
    for (p, team) in [(a, 0), (b, 0), (c, 1), (d, 1)] {
        say(&mut core, p, json!({ "t": "lobby.joinTeam", "team": team }));
    }
    let maps = json!(["map_m011_small"]);
    say(&mut core, a, json!({ "t": "lobby.setMaps", "maps": maps }));
    for p in [a, b, c, d] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }));
    }
    say(&mut core, a, json!({ "t": "lobby.startMatch", "maps": maps }));
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.of("lobby.startFailed"));
    let begin = &a.of("pm.begin")[0];
    assert_eq!(begin["teamStyle"], json!(1), "a 2 vs 2: {begin}");
    let team = |p: &Peer| begin["players"][p.slot() as usize]["team"].clone();
    assert!(team(a) == team(b) && team(a) != team(c) && team(c) == team(d), "{begin}");

    // the pick phase: not passed on
    say(&mut core, a, preview(json!(["Perk_A", "", "", ""])));
    assert!(ps.iter().all(|p| p.of("pm.perkPreview").is_empty()), "a preview before the perk phase");
    for p in [a, b, c, d] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    assert_eq!(a.of("pm.all").len(), 1, "every pick locked: the perk phase");

    // to the team-mate alone, each slot checked as pm.perks' (a bad name '', no fifth slot)
    let long = "x".repeat(65);
    say(&mut core, a, preview(json!(["Perk_A", "not a name", 7, long, "Perk_E"])));
    let got = b.of("pm.perkPreview");
    assert_eq!(got, [json!({ "t": "pm.perkPreview", "slot": a.slot(), "perks": ["Perk_A", "", "", ""] })]);
    for p in [a, c, d] {
        assert!(p.of("pm.perkPreview").is_empty(), "the sender and the other team get nothing");
    }
    // the other team's preview reaches its own team-mate only
    say(&mut core, c, preview(json!(["Perk_C"])));
    assert_eq!(d.of("pm.perkPreview").len(), 1);
    assert_eq!(b.of("pm.perkPreview").len(), 1, "nothing of the other team");
    // not a list: dropped
    say(&mut core, a, json!({ "t": "pm.perkPreview", "perks": "Perk_A" }));
    say(&mut core, a, json!({ "t": "pm.perkPreview" }));
    assert_eq!(b.of("pm.perkPreview").len(), 1, "no list, no preview");
    // after the sender's own pm.perks: dropped
    say(&mut core, a, json!({ "t": "pm.perks", "perks": ["Perk_A"] }));
    say(&mut core, a, preview(json!(["Perk_B"])));
    assert_eq!(b.of("pm.perkPreview").len(), 1, "a preview after the lock");
}

/// A sender's previews past its budget (a burst, then PERK_PREVIEW_PER_SEC a second) are dropped; the budget
/// fills again with time.
#[test]
fn a_perk_preview_flood_is_dropped_past_its_budget() {
    let mut core = core();
    let ps: Vec<Peer> = (0..4).map(|n| peer(&mut core, n)).collect();
    let [a, b, c, d] = [&ps[0], &ps[1], &ps[2], &ps[3]];
    say(&mut core, a, json!({ "t": "lobby.enter", "compat": "c1" }));
    for p in [b, c, d] {
        say(&mut core, p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    }
    for (p, team) in [(a, 0), (b, 0), (c, 1), (d, 1)] {
        say(&mut core, p, json!({ "t": "lobby.joinTeam", "team": team }));
    }
    let maps = json!(["map_m011_small"]);
    say(&mut core, a, json!({ "t": "lobby.setMaps", "maps": maps }));
    for p in [a, b, c, d] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }));
    }
    say(&mut core, a, json!({ "t": "lobby.startMatch", "maps": maps }));
    for p in [a, b, c, d] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    for _ in 0..30 {
        say(&mut core, a, preview(json!(["Perk_A"])));
    }
    assert_eq!(b.of("pm.perkPreview").len(), 8, "the burst, the rest dropped");
    // a second later: four more
    for _ in 0..30 {
        core.message(a.key, &preview(json!(["Perk_B"])).to_string(), 1000.0);
    }
    assert_eq!(b.of("pm.perkPreview").len(), 12);
}

/// A player whose pm.perks has not come when the perk time is over plays with the perks its page last showed; one who
/// showed none plays with none, and a pm.perks in time wins over the preview.
#[test]
fn a_late_player_plays_with_the_perks_last_shown() {
    let mut core = core();
    let ps: Vec<Peer> = (0..3).map(|n| peer(&mut core, n)).collect();
    let [a, b, c] = [&ps[0], &ps[1], &ps[2]];
    say(&mut core, a, json!({ "t": "lobby.enter", "compat": "c1" }));
    for p in [b, c] {
        say(&mut core, p, json!({ "t": "lobby.join", "lobby": "L1", "compat": "c1" }));
    }
    for (p, team) in [(a, 0), (b, 0), (c, 1)] {
        say(&mut core, p, json!({ "t": "lobby.joinTeam", "team": team }));
    }
    let maps = json!(["map_m011_small"]);
    say(&mut core, a, json!({ "t": "lobby.setMaps", "maps": maps }));
    for p in [a, b, c] {
        say(&mut core, p, json!({ "t": "lobby.setReady", "on": true }));
    }
    say(&mut core, a, json!({ "t": "lobby.startMatch", "maps": maps }));
    for p in [a, b, c] {
        say(&mut core, p, json!({ "t": "pm.lock", "character": "shaggy", "skin": "" }));
    }
    // more than the budget passes on: the last one counts all the same
    for _ in 0..30 {
        say(&mut core, a, preview(json!(["Perk_A"])));
    }
    say(&mut core, a, preview(json!(["Perk_A", "Perk_B", "", ""])));
    say(&mut core, b, preview(json!(["Perk_C"])));
    say(&mut core, b, json!({ "t": "pm.perks", "perks": ["Perk_D"] }));
    assert!(a.of("match.start").is_empty(), "two players are still picking");
    core.pump(HOST_TIMES.perks_ms + 1.0);
    let start = a.of("match.start");
    assert_eq!(start.len(), 1, "the perk time is over");
    let of = |p: &Peer| start[0]["perks"][p.slot() as usize].clone();
    assert_eq!(of(a), json!(["Perk_A", "Perk_B", "", ""]));
    assert_eq!(of(b), json!(["Perk_D"]));
    assert_eq!(of(c), json!([]));
}
