//! The relay's open queue (`SessionKind::OpenQueue`): nobody hosts it, so every join is a ticket of its own, many
//! matches run at once and a player who leaves ends only what they were in. Pairing by ping
//! (`mvs_protocol::pairing`) and the referee's room (`MatchReferee::room`) hold tickets back.

use crate::common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{ManualClock, MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, HostRand, MatchReferee, RefereeStart, SessionKind, SystemRand};
use mvs_protocol::version::PROTOCOL;
use serde_json::{Value, json};

/// The referee's calls as text, and its room: none while `full`, else (`max` > 0) for `max` matches running and
/// pending.
#[derive(Clone, Default)]
struct Seen {
    calls: Arc<Mutex<Vec<String>>>,
    full: Arc<AtomicBool>,
    max: Arc<AtomicUsize>,
}

struct TestReferee(Seen, usize);

impl MatchReferee for TestReferee {
    fn start(&mut self, m: &RefereeStart, _now: f64) -> String {
        let ids: Vec<&str> = m.humans.iter().map(|h| h.id.as_str()).collect();
        self.0.calls.lock().expect("calls").push(format!("start {} {}", m.match_id, ids.join(" ")));
        self.1 += 1;
        format!("queue.m{}", m.match_id)
    }

    fn left(&mut self, match_id: u32, slot: u32) {
        self.0.calls.lock().expect("calls").push(format!("left {match_id} {slot}"));
    }

    fn end(&mut self, match_id: u32) {
        self.0.calls.lock().expect("calls").push(format!("end {match_id}"));
        self.1 -= 1;
    }

    fn room(&self, pending: usize) -> bool {
        let max = self.0.max.load(Ordering::Relaxed);
        !self.0.full.load(Ordering::Relaxed) && (max == 0 || self.1 + pending < max)
    }
}

struct Player {
    id: String,
    key: ConnKey,
    log: Arc<Mutex<PeerLog>>,
}

impl Player {
    fn got(&self) -> Vec<Value> {
        self.log.lock().expect("log").got.clone()
    }

    fn of(&self, t: &str) -> Vec<Value> {
        self.got().into_iter().filter(|m| m["t"] == t).collect()
    }

    fn clear(&self) {
        self.log.lock().expect("log").got.clear();
    }
}

struct Run {
    core: Core,
    clock: ManualClock,
    seen: Seen,
}

fn session(kind: SessionKind, host: &str) -> Run {
    run_with(kind, host, "")
}

fn run_with(kind: SessionKind, host: &str, server: &str) -> Run {
    let seen = Seen::default();
    let rand: Box<dyn HostRand> = Box::new(SystemRand);
    let core = Core::new(
        HostOptions {
            kind,
            host: host.to_string(),
            name: None,
            lobby_id: None,
            times: HOST_TIMES,
            referee: Some(Box::new(TestReferee(seen.clone(), 0))),
            rand,
            log: Some(Box::new(|_| {})),
            paths: false,
            server: server.to_string(),
        },
        0.0,
    );
    Run { core, clock: ManualClock { t: 0.0 }, seen }
}

impl Run {
    fn open() -> Run {
        session(SessionKind::OpenQueue, "")
    }

    fn send(&mut self, p: &Player, m: &Value) {
        self.core.message(p.key, &m.to_string(), self.clock.t);
    }

    fn player(&mut self, n: usize) -> Player {
        let id = format!("p{n}");
        let (peer, log) = MemoryPeer::new(&id, "");
        let key = self.core.connect(Box::new(peer), self.clock.t);
        let p = Player { id, key, log };
        self.send(&p, &json!({ "t": "hello", "proto": PROTOCOL, "name": format!("Player{n}") }));
        p
    }

    /// A queue.join of 1v1, `rtt` its round trip (None: none sent).
    fn join(&mut self, p: &Player, mode: &str, rtt: Option<f64>) {
        let mut m = json!({ "t": "queue.join", "modes": [mode], "character": "", "skin": "", "compat": "c1" });
        if let Some(r) = rtt {
            m["rtt"] = json!(r);
        }
        self.send(p, &m);
    }

    fn advance(&mut self, ms: f64) {
        self.clock.advance(&mut self.core, ms);
    }

    fn calls(&self) -> Vec<String> {
        self.seen.calls.lock().expect("calls").clone()
    }

    /// Each player's pm.perks, then their match.loaded once match.start came.
    fn play(&mut self, ps: &[&Player]) {
        for p in ps {
            self.send(p, &json!({ "t": "pm.perks", "perks": [] }));
        }
        for p in ps {
            assert_eq!(p.of("match.start").len(), 1, "{} has its match.start", p.id);
            self.send(p, &json!({ "t": "match.loaded" }));
        }
    }
}

/// The match id of a player's queue.found.
fn found_of(p: &Player) -> Option<String> {
    p.of("queue.found").first().map(|m| m["match"].as_str().unwrap_or("").to_string())
}

#[test]
fn custom_stage_and_rule_messages_have_no_effect_on_queue_games() {
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    let stage = json!({"map":"map_stage_landing","revision":"a".repeat(64)});
    let rule = json!({"id":"meteor","revision":"b".repeat(64),"settings":[1]});
    r.send(&a, &json!({"t":"lobby.propose","stages":[stage],"rules":[rule]}));
    r.send(&b, &json!({"t":"lobby.check","generation":1,"stages":["available"],"rules":["available"]}));
    r.join(&a, "1v1", None);
    r.join(&b, "1v1", None);
    r.play(&[&a, &b]);
    for peer in [&a, &b] {
        assert!(peer.of("lobby.agreement").is_empty() && peer.of("lobby.checked").is_empty());
        let start = &peer.of("match.start")[0];
        assert!(start.get("content").is_none());
        assert_eq!(start["map"], "");
        assert!(start["mapPick"].as_u64().is_some_and(|n| n > 0));
    }
}

#[test]
fn many_groups_find_their_matches_at_once() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..8).map(|n| r.player(n)).collect();
    for p in &ps {
        r.join(p, "1v1", None);
    }
    // four matches, each of two of the queue's order, all found at once
    let ids: Vec<String> = ps.iter().map(|p| found_of(p).expect("found")).collect();
    for pair in ids.chunks(2) {
        assert_eq!(pair[0], pair[1]);
    }
    let mut distinct = ids.clone();
    distinct.dedup();
    assert_eq!(distinct.len(), 4);
    for pair in ps.chunks(2) {
        r.play(&[&pair[0], &pair[1]]);
    }
    let starts: Vec<String> = r.calls().into_iter().filter(|c| c.starts_with("start")).collect();
    assert_eq!(starts, ["start 1 p0 p1", "start 2 p2 p3", "start 3 p4 p5", "start 4 p6 p7"]);
    for (i, p) in ps.iter().enumerate() {
        let go = p.of("match.go");
        assert_eq!(go.len(), 1);
        assert_eq!(go[0]["referee"], format!("queue.m{}", i / 2 + 1));
    }
    // a later pair queues beside the matches that run
    let more: Vec<Player> = (8..10).map(|n| r.player(n)).collect();
    r.join(&more[0], "2v2", None);
    r.join(&more[1], "2v2", None);
    assert!(found_of(&more[0]).is_none(), "2v2 waits for four humans");
    r.advance(600_000.0);
    assert!(found_of(&more[0]).is_none(), "and never fills with bots, however long it waits");
    let rest: Vec<Player> = (10..12).map(|n| r.player(n)).collect();
    r.join(&rest[0], "2v2", None);
    assert!(found_of(&more[0]).is_none(), "three humans are still short of four");
    r.join(&rest[1], "2v2", None);
    let id = found_of(&more[0]).expect("four humans are found");
    assert!([&more[1], &rest[0], &rest[1]].iter().all(|p| found_of(p).as_deref() == Some(id.as_str())));
    assert!(more[0].of("queue.found")[0]["players"].as_array().is_some_and(|ps| ps.iter().all(|p| p["bot"] != true)));
    assert!(!r.core.ended());
}

#[test]
fn a_quitter_in_a_pre_match_ends_that_match_alone() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..4).map(|n| r.player(n)).collect();
    for p in &ps {
        r.join(p, "1v1", None);
    }
    for p in &ps[2..] {
        p.clear();
    }
    r.core.closed(ps[0].key, r.clock.t);
    assert!(!r.core.ended(), "nobody's leave ends the open queue");
    assert!(!ps[1].got().is_empty(), "the quitter's partner is told");
    assert!(ps[2].got().is_empty() && ps[3].got().is_empty(), "the other match hears nothing");
    r.play(&[&ps[2], &ps[3]]);
    assert_eq!(r.calls(), ["start 1 p2 p3"]);
    // the partner queues again and is matched with a newcomer
    let p4 = r.player(4);
    r.join(&ps[1], "1v1", None);
    r.join(&p4, "1v1", None);
    assert!(found_of(&p4).is_some());
}

#[test]
fn a_new_search_leaves_the_match_its_cancelled_one_found() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..3).map(|n| r.player(n)).collect();
    let join = |draw: u32| json!({ "t": "queue.join", "modes": ["1v1"], "character": "", "skin": "", "compat": "c1", "draw": draw });
    r.send(&ps[0], &join(1));
    // an idempotent retry: the match found answers the later join
    r.send(&ps[0], &join(2));
    r.send(&ps[1], &join(3));
    assert_eq!(ps[0].of("queue.found")[0]["draw"], 2);
    assert_eq!(ps[1].of("queue.found")[0]["draw"], 3);
    for p in &ps {
        p.clear();
    }
    // the same join again, or one that names no draw: the found match stands
    r.send(&ps[0], &join(2));
    r.join(&ps[0], "1v1", None);
    assert_eq!(ps[0].of("queue.state").iter().map(|m| m["why"].clone()).collect::<Vec<_>>(), ["error", "error"]);
    assert!(ps[1].got().is_empty());
    ps[0].clear();
    // its cancel and next join, sent before the match found came in
    r.send(&ps[0], &json!({ "t": "queue.cancel" }));
    r.send(&ps[0], &join(4));
    assert_eq!(ps[0].of("queue.state").last().unwrap()["on"], true);
    assert_eq!(ps[1].of("queue.state").last().unwrap()["why"], "left", "the other player is told");
    r.send(&ps[2], &join(5));
    assert_eq!(ps[0].of("queue.found")[0]["draw"], 4);
    r.play(&[&ps[0], &ps[2]]);
    assert_eq!(r.calls(), ["start 1 p0 p2"]);
}

#[test]
fn a_quitter_in_a_match_ends_that_match_alone() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..4).map(|n| r.player(n)).collect();
    for p in &ps {
        r.join(p, "1v1", None);
    }
    r.play(&[&ps[0], &ps[1]]);
    r.play(&[&ps[2], &ps[3]]);
    for p in &ps {
        p.clear();
    }
    r.send(&ps[2], &json!({ "t": "match.leave" }));
    let calls = r.calls();
    assert_eq!(&calls[2..], ["left 2 0"], "{calls:?}");
    assert!(ps[0].got().is_empty() && ps[1].got().is_empty(), "the other match hears nothing");
    assert_eq!(ps[3].of("match.left").len(), 1, "the quitter's partner is told");
    // a link that closes in a match: the same
    r.core.closed(ps[0].key, r.clock.t);
    assert_eq!(r.calls().last().map(String::as_str), Some("left 1 0"));
    assert!(ps[3].of("match.left").len() == 1 && !r.core.ended());
}

/// Pairing by ping: near ones at once, others as the first ticket's wait allows more (25 ms one way, 1.5 ms more a
/// second, any from 20 s), a ticket with no round trip with anyone, never a bot.
#[test]
fn tickets_pair_by_ping() {
    // 25 ms one way: at once
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", Some(20.0));
    r.join(&b, "1v1", Some(30.0));
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b));

    // 10 and 52: 31 ms one way is 4 s of the first one's wait
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", Some(10.0));
    r.join(&b, "1v1", Some(52.0));
    r.advance(3_750.0);
    assert!(found_of(&a).is_none(), "30.6 ms at 3.75 s");
    r.advance(250.0);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b), "31 ms at 4 s");

    // the best one of those waiting, not the first in line
    let mut r = Run::open();
    let (a, b, c, d) = (r.player(0), r.player(1), r.player(2), r.player(3));
    r.seen.full.store(true, Ordering::Relaxed);
    for (p, rtt) in [(&a, 10.0), (&b, 90.0), (&c, 30.0), (&d, 100.0)] {
        r.join(p, "1v1", Some(rtt));
    }
    r.advance(20_000.0);
    r.seen.full.store(false, Ordering::Relaxed);
    r.advance(250.0);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&c));
    assert!(found_of(&b).is_some() && found_of(&b) == found_of(&d));

    // far apart: any with any from 20 s
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", Some(10.0));
    r.join(&b, "1v1", Some(1000.0));
    r.advance(19_750.0);
    assert!(found_of(&a).is_none());
    r.advance(250.0);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b));
    assert!(a.of("queue.found")[0]["players"].as_array().is_some_and(|ps| ps.iter().all(|p| p["bot"] != true)));

    // no round trip: with anyone at once
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", Some(10.0));
    r.join(&b, "1v1", None);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b));

    // no bot fill: a lone ticket waits on long past the old bot wait, and a second human takes it at once
    let mut r = Run::open();
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", Some(10.0));
    r.advance(600_000.0);
    assert!(found_of(&a).is_none(), "a lone queuer is never filled with a bot");
    assert_eq!(a.of("queue.state").last().map(|m| m["on"].clone()), Some(json!(true)), "still searching");
    r.join(&b, "1v1", Some(10.0));
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b));

    // a party counts with each of its members
    let mut r = Run::open();
    let (a, b, c, d) = (r.player(0), r.player(1), r.player(2), r.player(3));
    let party = json!({ "members": ["p0", "p1"] });
    for (p, rtt) in [(&a, 10.0), (&b, 52.0)] {
        r.send(
            p,
            &json!({ "t": "queue.join", "modes": ["2v2"], "character": "", "skin": "", "compat": "c1", "rtt": rtt, "party": party }),
        );
    }
    r.join(&c, "2v2", Some(10.0));
    r.join(&d, "2v2", Some(10.0));
    r.advance(3_750.0);
    assert!(found_of(&a).is_none() && found_of(&c).is_none(), "the slow member and any other: 31 ms");
    r.advance(250.0);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&d), "31 ms at 4 s");
}

/// Hold the referee until all candidates are waiting. RTT differences are twice the
/// one-way cost. The two opponents are too far apart to match each other during the window.
#[test]
fn the_selected_fighter_allowance_grows_inside_the_normal_limit() {
    let fox = "mod.ann.fox";
    let row = |play: char| json!({"id":fox, "name":"Fox", "version":1, "play":play.to_string().repeat(64)});
    for (mode, base, extra, wait, pick, expected) in [
        ("1v1", 14, Some(20), 250., fox, Some(true)),  // +10 ms
        ("1v1", 14, Some(21), 250., fox, None),        // +10.5 ms is too soon
        ("1v1", 14, Some(25), 5000., fox, Some(true)), // +12.5 ms
        ("1v1", 14, Some(26), 5000., fox, None),
        ("1v1", 14, Some(30), 10_000., fox, Some(true)), // +15 ms
        ("1v1", 14, Some(31), 10_000., fox, Some(false)),
        ("1v1", 14, Some(31), 20_000., fox, Some(false)),
        ("1v1", 22, Some(8), 250., fox, None), // 26 ms exceeds the normal limit
        ("1v1", 22, Some(8), 1000., fox, Some(true)),
        ("1v1", 18, None, 10_000., fox, Some(false)),
        ("1v1", 18, Some(6), 250., "shaggy", Some(false)), // enabled but not selected
        ("2v2", 14, Some(20), 250., fox, Some(true)),
        ("2v2", 14, Some(21), 250., fox, None),
        ("2v2", 14, Some(31), 10_000., fox, Some(false)),
    ] {
        let mut r = Run::open();
        r.seen.full.store(true, Ordering::Relaxed);
        let mut join = |i, character: &str, play, rtt: Option<i32>| {
            let p = r.player(i);
            let mut msg = json!({"t":"queue.join","modes":[mode],"compat":"c1","skin":"",
                "rtt":rtt,"character":character,"fighters":[row(play)]});
            if mode == "2v2" && i <= 1 {
                msg["party"] = json!({"members":["p0","p1"]});
            }
            r.send(&p, &msg);
            p
        };
        let anchor = join(0, pick, 'a', Some(2));
        let team = (mode == "2v2").then(|| [join(1, "jake", 'a', Some(2)), join(2, "taz", 'a', Some(2))]);
        let near = 2 * base - 2;
        let fast = join(3, "jake", 'b', Some(near)); // same ID, incompatible gameplay
        let shared = join(4, "jake", 'a', extra.map(|ms| near + ms));
        r.advance(wait - 250.);
        r.seen.full.store(false, Ordering::Relaxed);
        r.advance(250.);
        let Some(prefer) = expected else {
            assert!(found_of(&anchor).is_none(), "{mode} {base} {extra:?} {wait}");
            continue;
        };
        let game = found_of(&anchor).expect("the group matched");
        let (chosen, other) = if prefer { (&shared, &fast) } else { (&fast, &shared) };
        assert_eq!(found_of(chosen).as_ref(), Some(&game), "{mode} {base} {extra:?} {wait} {pick}");
        assert_eq!(found_of(other), None);
        for p in team.iter().flatten() {
            assert_eq!(found_of(p).as_ref(), Some(&game));
        }
    }
}

/// The picker joins second. With the earlier ticket they pay 15 ms and use a backup.
/// A shared opponent at exactly 30 ms should get the match when the window closes.
#[test]
fn the_pick_preference_survives_an_incompatible_first_ticket() {
    let fox = "mod.ann.fox";
    let row = json!({"id":fox, "name":"Fox", "version":1, "play":"a".repeat(64)});
    for (open, owl, fast, shared, keep) in [
        (true, false, 28, 58, true),   // +15 ms
        (true, true, 28, 58, true),    // no opponent supports the first ticket's own pick
        (true, false, 28, 59, false),  // +15.5 ms
        (true, false, 50, 80, false),  // +15 ms but 41 ms exceeds the normal 40 ms limit
        (false, false, 28, 58, false), // a hosted queue must include its host
        (false, true, 28, 58, false),
    ] {
        let mut r = if open { Run::open() } else { session(SessionKind::Queue, "p0") };
        let (first, picker, other) = (r.player(0), r.player(1), r.player(2));
        if owl {
            r.send(
                &first,
                &json!({"t":"queue.join","modes":["1v1"],"character":"mod.ann.owl",
                    "fighters":[{"id":"mod.ann.owl","name":"Owl","version":1,"play":"b".repeat(64)}],
                    "backup":{"character":"finn","skin":""},"rtt":fast,"skin":"","compat":"c1"}),
            );
        } else {
            r.join(&first, "1v1", Some(f64::from(fast)));
        }
        r.send(
            &picker,
            &json!({"t":"queue.join","modes":["1v1"],"character":fox,"fighters":[row],
                "backup":{"character":"taz","skin":""},"rtt":2,"skin":"","compat":"c1"}),
        );
        r.send(
            &other,
            &json!({"t":"queue.join","modes":["1v1"],"character":"jake","fighters":[row],
                "rtt":shared,"skin":"","compat":"c1"}),
        );
        r.advance(9_999.);
        assert!(found_of(&picker).is_none());
        r.advance(1.);
        let game = found_of(&picker).expect("no delay after the window");
        let (opponent, waiting, choice) = if keep { (&other, &first, fox) } else { (&first, &other, "taz") };
        assert_eq!(found_of(opponent), Some(game), "open {open}, owl {owl}, RTTs {fast} and {shared}");
        assert_eq!(found_of(waiting), None);
        let found = &picker.of("queue.found")[0];
        assert!(found["players"].as_array().unwrap().iter().any(|p| p["character"] == choice));
    }
}

/// A slightly slower fourth player can keep all three primary choices. The intermediate
/// candidate would save Fox by losing both Owls. With two partners we may save only one.
#[test]
fn the_queue_prefers_shared_picks_without_losing_other_primaries() {
    let (fox, owl) = ("mod.ann.fox", "mod.ann.owl");
    for party in [false, true] {
        let mut r = Run::open();
        r.seen.full.store(true, Ordering::Relaxed);
        let mut players = Vec::new();
        let mut join = |character: &str, ids: &[&str], rtt| {
            let i = players.len();
            let p = r.player(i);
            let rows: Vec<_> =
                ids.iter().map(|id| json!({"id":id,"name":"A","play":"a".repeat(64),"version":1})).collect();
            let mut msg = json!({"t":"queue.join","modes":["2v2"],"character":character,"compat":"c1",
                "fighters":rows,"skin":"","rtt":rtt});
            if character != "shaggy" {
                msg["backup"] = json!({"character":"taz","skin":""});
            }
            if party && i < 2 {
                msg["party"] = json!({"members":["p0","p1"]});
            }
            r.send(&p, &msg);
            players.push(p);
        };
        join(fox, &[fox, owl], 18);
        join(owl, &[fox, owl], 18);
        if party {
            join("shaggy", &[fox], 18);
            join("shaggy", &[], 18);
            join("shaggy", &[fox], 24);
        } else {
            join(owl, &[fox, owl], 18);
            join("shaggy", &[owl], 18);
            join("shaggy", &[fox], 24);
            join("shaggy", &[fox, owl], 26);
        }
        r.seen.full.store(false, Ordering::Relaxed);
        r.advance(250.);
        if party {
            // Both picks work within the party. Use one backup only after the full window.
            assert!(found_of(&players[0]).is_none());
            r.advance(9750.);
        }
        let game = found_of(&players[0]).expect("the group matched");
        assert_eq!(found_of(players.last().unwrap()), Some(game));
        let found = &players[0].of("queue.found")[0];
        let choices: Vec<_> =
            found["players"].as_array().unwrap().iter().map(|p| p["character"].as_str().unwrap()).collect();
        assert_eq!(choices.iter().filter(|&&c| c == fox).count(), 1);
        assert_eq!(choices.iter().filter(|&&c| c == owl).count(), if party { 0 } else { 2 });
        assert_eq!(choices.contains(&"taz"), party);
    }
}

/// A solo two parties would both rather have keeps them from each other no longer than one look.
#[test]
fn a_solo_does_not_hold_two_parties_up() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..5).map(|n| r.player(n)).collect();
    r.join(&ps[4], "2v2", Some(10.0));
    for (i, rtt) in [(0, 30.0), (1, 30.0), (2, 40.0), (3, 20.0)] {
        let party = json!({ "members": if i < 2 { ["p0", "p1"] } else { ["p2", "p3"] } });
        r.send(
            &ps[i],
            &json!({ "t": "queue.join", "modes": ["2v2"], "character": "", "skin": "", "compat": "c1", "rtt": rtt, "party": party }),
        );
    }
    r.advance(20_000.0);
    assert!(found_of(&ps[0]).is_some() && found_of(&ps[0]) == found_of(&ps[3]));
    assert!(found_of(&ps[4]).is_none());
}

/// A party whose members share no way is told, in the words its games know.
#[test]
fn a_party_with_no_way_in_common_is_told() {
    let mut r = run_with(SessionKind::OpenQueue, "", "own");
    let (a, b) = (r.player(0), r.player(1));
    // (the first one's game names its servers, this core's not among them; the second one's is an older game)
    r.send(&a, &json!({ "t": "hello", "proto": PROTOCOL, "name": "A", "servers": [] }));
    let party = json!({ "members": ["p0", "p1"] });
    for p in [&a, &b] {
        r.send(p, &json!({ "t": "queue.join", "modes": ["2v2"], "character": "", "skin": "", "compat": "c1", "party": party }));
    }
    r.advance(14_750.0);
    assert_eq!(a.of("queue.state").last().map(|m| m["on"].clone()), Some(json!(true)));
    r.advance(250.0);
    let why = |p: &Player| p.of("queue.state").last().map(|m| (m["on"].clone(), m["why"].clone()));
    assert_eq!(why(&a), Some((json!(false), json!("noServer"))));
    assert_eq!(why(&b), Some((json!(false), json!("party"))));
}

#[test]
fn no_room_holds_the_tickets() {
    let mut r = Run::open();
    r.seen.full.store(true, Ordering::Relaxed);
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "1v1", None);
    r.join(&b, "1v1", None);
    r.advance(61_000.0);
    assert!(found_of(&a).is_none(), "no match while there is no room, ");
    assert_eq!(a.of("queue.state").last().map(|m| m["on"].clone()), Some(json!(true)), "still searching");
    r.seen.full.store(false, Ordering::Relaxed);
    r.advance(250.0);
    assert!(found_of(&a).is_some() && found_of(&a) == found_of(&b), "matched at the next beat");
}

/// The found matches not started yet count against the referee's room: a group waits while they would fill it.
#[test]
fn pending_matches_hold_the_queue() {
    let mut r = Run::open();
    r.seen.max.store(1, Ordering::Relaxed);
    let ps: Vec<Player> = (0..4).map(|n| r.player(n)).collect();
    for p in &ps {
        r.join(p, "1v1", None);
    }
    assert!(found_of(&ps[0]).is_some() && found_of(&ps[2]).is_none(), "one match pending fills a room of one");
    r.play(&[&ps[0], &ps[1]]);
    assert_eq!(r.calls(), ["start 1 p0 p1"]);
    r.advance(61_000.0);
    assert!(found_of(&ps[2]).is_none(), "one running fills it too");
    r.send(&ps[0], &json!({ "t": "match.leave" }));
    r.send(&ps[1], &json!({ "t": "match.leave" }));
    assert_eq!(r.calls().last().map(String::as_str), Some("end 1"));
    r.advance(250.0);
    assert!(found_of(&ps[2]).is_some() && found_of(&ps[2]) == found_of(&ps[3]), "matched once it is over");
}

/// A match whose go comes when the referee has no place for it is ended for its peers, as a failed start.
#[test]
fn no_room_at_the_go_ends_that_match() {
    let mut r = Run::open();
    let ps: Vec<Player> = (0..4).map(|n| r.player(n)).collect();
    for p in &ps {
        r.join(p, "1v1", None);
    }
    r.play(&[&ps[2], &ps[3]]);
    r.seen.full.store(true, Ordering::Relaxed);
    r.play(&[&ps[0], &ps[1]]);
    assert_eq!(r.calls(), ["start 1 p2 p3"], "no referee for the second");
    for p in &ps[..2] {
        assert!(p.of("match.go").is_empty());
        let left = p.of("match.left");
        assert_eq!(left.len(), 1, "{}: {:?}", p.id, p.got());
        assert_eq!(left[0]["why"], "error");
    }
    assert!(ps[2].of("match.left").is_empty() && !r.core.ended());
}

#[test]
fn no_room_refuses_a_lobby_start() {
    let mut r = session(SessionKind::Custom, "p0");
    let a = r.player(0);
    r.send(&a, &json!({ "t": "lobby.enter", "compat": "c1" }));
    r.send(&a, &json!({ "t": "lobby.setTeamStyle", "style": 0 }));
    r.send(&a, &json!({ "t": "lobby.addBot", "team": 1 }));
    r.send(&a, &json!({ "t": "lobby.setReady", "on": true }));
    r.seen.full.store(true, Ordering::Relaxed);
    a.clear();
    r.send(&a, &json!({ "t": "lobby.startMatch" }));
    assert_eq!(a.of("lobby.startFailed").len(), 1, "{:?}", a.got());
    r.seen.full.store(false, Ordering::Relaxed);
    r.send(&a, &json!({ "t": "lobby.startMatch" }));
    assert_eq!(a.of("pm.begin").len(), 1, "{:?}", a.got());
}

/// A lobby bot's difficulty runs from Very Easy (2) to the port's own Expert (6), past it clamped; the match's level
/// is difficulty - 2, Expert's 4.
#[test]
fn a_lobby_bot_takes_the_expert_difficulty() {
    let mut r = session(SessionKind::Custom, "p0");
    let a = r.player(0);
    let bot = |a: &Player| a.of("lobby.state").last().expect("a lobby state")["data"]["teams"][1][0].clone();
    r.send(&a, &json!({ "t": "lobby.enter", "compat": "c1" }));
    r.send(&a, &json!({ "t": "lobby.setTeamStyle", "style": 0 }));
    r.send(&a, &json!({ "t": "lobby.addBot", "team": 1, "character": "shaggy", "skin": "", "difficulty": 9 }));
    assert_eq!(bot(&a)["difficulty"], 6, "{:?}", a.got());
    let id = bot(&a)["accountId"].clone();
    let update = |d: i32| {
        let mut m = json!({ "t": "lobby.updateSettingsForBot", "id": id, "character": "shaggy", "skin": "" });
        m["difficulty"] = json!(d);
        m
    };
    r.send(&a, &update(5));
    assert_eq!(bot(&a)["difficulty"], 5);
    r.send(&a, &update(6));
    assert_eq!(bot(&a)["difficulty"], 6);
    r.send(&a, &update(1));
    assert_eq!(bot(&a)["difficulty"], 2);
    r.send(&a, &update(6));
    r.send(&a, &json!({ "t": "lobby.setReady", "on": true }));
    r.send(&a, &json!({ "t": "lobby.startMatch" }));
    r.send(&a, &json!({ "t": "pm.lock", "character": "", "skin": "" }));
    // (the bot locks its pick when the pick's time is up)
    r.advance(60_000.0);
    r.play(&[&a]);
    let start = &a.of("match.start")[0];
    assert_eq!(start["setup"]["players"][1]["difficulty"], 4, "{start}");
}

/// The queue lobby of a host as before: its host's leave still ends it.
#[test]
fn a_queue_lobby_still_ends_with_its_host() {
    let mut r = session(SessionKind::Queue, "p0");
    let (a, b) = (r.player(0), r.player(1));
    r.join(&a, "2v2", None);
    r.join(&b, "2v2", None);
    r.core.closed(a.key, r.clock.t);
    assert!(r.core.ended());
}

/// An old game's queue.join still sends `botAfter` and `waited`: both mean nothing, a lone queuer is not filled.
#[test]
fn an_old_games_bot_wait_is_ignored() {
    let mut r = Run::open();
    let a = r.player(0);
    let join = json!({ "t": "queue.join", "modes": ["1v1"], "character": "", "skin": "", "compat": "c1", "waited": 59000, "botAfter": 3 });
    r.send(&a, &join);
    r.advance(1_000.0);
    assert!(found_of(&a).is_none());
    r.advance(600_000.0);
    assert!(found_of(&a).is_none(), "no bots, whatever the join asked");
}
