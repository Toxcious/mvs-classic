//! The open queue on made-up players in twenty cities: who meets whom, how long they wait and what ping they play at
//! (`mvs_protocol::pairing`). Round trips are made from distances, no real measurement; the two servers are where a
//! European and an American one could be.
//!
//! `cargo test --profile trace -p mvs-host --test all pairing_cities:: -- --nocapture` prints the table.

use crate::common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use common::{ManualClock, MemoryPeer, PeerLog};
use mvs_host::{ConnKey, Core, HOST_TIMES, HostOptions, SessionKind, SystemRand};
use mvs_protocol::pairing::{Reach, Seen, guess};
use mvs_protocol::version::PROTOCOL;
use serde_json::json;

/// Name, latitude, longitude, how many of a hundred players are there.
const CITIES: [(&str, f64, f64, u32); 20] = [
    ("London", 51.5, -0.1, 7),
    ("Paris", 48.9, 2.3, 6),
    ("Amsterdam", 52.4, 4.9, 5),
    ("Berlin", 52.5, 13.4, 6),
    ("Madrid", 40.4, -3.7, 5),
    ("Warsaw", 52.2, 21.0, 4),
    ("Istanbul", 41.0, 29.0, 3),
    ("New York", 40.7, -74.0, 9),
    ("Atlanta", 33.7, -84.4, 6),
    ("Dallas", 32.8, -96.8, 6),
    ("Chicago", 41.9, -87.6, 5),
    ("Los Angeles", 34.1, -118.2, 8),
    ("Seattle", 47.6, -122.3, 3),
    ("Mexico City", 19.4, -99.1, 6),
    ("Bogota", 4.7, -74.1, 3),
    ("Lima", -12.0, -77.0, 3),
    ("Santiago", -33.4, -70.7, 4),
    ("Sao Paulo", -23.6, -46.6, 7),
    ("Sydney", -33.9, 151.2, 2),
    ("Tokyo", 35.7, 139.7, 2),
];
/// Latitude and longitude of the main server and of the other one.
const SERVERS: [(f64, f64); 2] = [(50.1, 8.7), (39.0, -77.5)];

/// A server's id, in the shape of a real one.
fn id(server: usize) -> String {
    format!("r{server:032}")
}

/// A small fixed generator: the same players each run.
struct Rand(u64);

impl Rand {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        u32::try_from((self.0 >> 33) % u64::from(n)).expect("below a u32")
    }
}

/// The round trip (ms) between two places: 100 km of fibre a ms, half as long again as the straight line.
fn far(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p, q, d) = (a.0.to_radians(), b.0.to_radians(), (a.1 - b.1).to_radians());
    let c = (p.sin() * q.sin() + p.cos() * q.cos() * d.cos()).clamp(-1.0, 1.0);
    c.acos() * 6371.0 / 100.0 * 1.5
}

struct Player {
    city: usize,
    /// Its own line's part of every round trip (ms).
    line: f64,
    epic: bool,
    /// The servers it has on, with the round trip.
    servers: Vec<(usize, u32)>,
    joined: f64,
    log: Arc<Mutex<PeerLog>>,
    key: ConnKey,
}

impl Player {
    fn found(&self) -> Option<String> {
        let log = self.log.lock().expect("log");
        log.got.iter().find(|m| m["t"] == "queue.found").map(|m| m["match"].as_str().expect("an id").to_string())
    }
}

/// The one-way time (ms) of a match of two on the best way they really have; None: no way.
fn really(a: &Player, b: &Player) -> Option<f64> {
    let place = |p: &Player| (CITIES[p.city].1, CITIES[p.city].2);
    let epic = (a.epic && b.epic).then(|| (far(place(a), place(b)) + a.line + b.line) / 2.0);
    let of = |p: &Player, s: usize| p.servers.iter().find(|(x, _)| *x == s).map(|(_, ms)| f64::from(*ms));
    let servers = (0..SERVERS.len()).filter_map(|s| Some((of(a, s)? + of(b, s)?) / 2.0));
    servers.chain(epic).min_by(f64::total_cmp)
}

/// What a run came to.
struct Outcome {
    /// Of each match: its players, its one-way time, its first player's wait (s).
    matches: Vec<(usize, usize, f64, f64)>,
    players: Vec<Player>,
}

fn core() -> Core {
    Core::new(
        HostOptions {
            kind: SessionKind::OpenQueue,
            host: String::new(),
            name: None,
            lobby_id: None,
            times: HOST_TIMES,
            referee: None,
            rand: Box::new(SystemRand),
            log: Some(Box::new(|_| {})),
            paths: true,
            server: id(0),
        },
        0.0,
    )
}

fn arrive(core: &mut Core, r: &mut Rand, n: usize, now: f64) -> Player {
    let mut at = r.below(100);
    let city = CITIES.iter().position(|c| at.checked_sub(c.3).map(|x| at = x).is_none()).expect("a hundred");
    let line = 6.0 + f64::from(r.below(18));
    let place = (CITIES[city].1, CITIES[city].2);
    // (one in ten without Epic, one in ten with one server off, never left with nothing)
    let (epic, off) = (r.below(10) != 0, r.below(20) as usize);
    let servers: Vec<(usize, u32)> = (0..SERVERS.len())
        .filter(|&s| s != off)
        .map(|s| {
            let ms = far(place, SERVERS[s]) + line;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a round trip in ms")]
            (s, ms as u32)
        })
        .collect();
    let (peer, log) = MemoryPeer::new(&format!("p{n}"), "");
    let key = core.connect(Box::new(peer), now);
    let list: Vec<_> = servers.iter().map(|&(s, ms)| json!({ "id": id(s), "ms": ms })).collect();
    let mut hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("P{n}"), "servers": list });
    if epic {
        hello["epic"] = json!(format!("e{n}"));
    }
    core.message(key, &hello.to_string(), now);
    Player { city, line, epic, servers, joined: now, log, key }
}

fn join(core: &mut Core, p: &Player, mode: &str, now: f64) {
    let m = json!({ "t": "queue.join", "modes": [mode], "character": "", "skin": "", "compat": "c1" });
    core.message(p.key, &m.to_string(), now);
}

/// `n` players who queue 1v1 one after another, `every` ms apart on average, and a minute after the last.
fn run(n: usize, every: u32, seed: u64) -> Outcome {
    let (mut core, mut r, mut clock) = (core(), Rand(seed), ManualClock { t: 0.0 });
    let mut players: Vec<Player> = Vec::new();
    let mut waiting: Vec<usize> = Vec::new();
    let mut matches = Vec::new();
    let mut next = 0.0;
    let mut end = f64::INFINITY;
    while clock.t < end {
        while players.len() < n && next <= clock.t {
            let p = arrive(&mut core, &mut r, players.len(), clock.t);
            join(&mut core, &p, "1v1", clock.t);
            waiting.push(players.len());
            players.push(p);
            next += f64::from(r.below(2 * every));
        }
        if players.len() == n && end.is_infinite() {
            end = clock.t + 60_000.0;
        }
        clock.advance(&mut core, 250.0);
        let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        waiting.retain(|&i| players[i].found().map(|m| by.entry(m).or_default().push(i)).is_none());
        for pair in by.values() {
            let [a, b] = pair[..] else { panic!("a match of {}", pair.len()) };
            let ms = really(&players[a], &players[b]).expect("they share a way");
            matches.push((a, b, ms, (clock.t - players[a].joined) / 1000.0));
        }
    }
    Outcome { matches, players }
}

fn at(mut xs: Vec<f64>, part: f64) -> f64 {
    xs.sort_by(f64::total_cmp);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "a place")]
    xs[((xs.len() - 1) as f64 * part) as usize]
}

#[test]
fn players_of_twenty_cities_meet_near_ones_first() {
    println!("one every | matches | ping (round trip) half / nine of ten | wait half / nine of ten");
    let mut half = Vec::new();
    for every in [15_000, 5_000, 1_000] {
        let o = run(400, every, 7);
        let pings: Vec<f64> = o.matches.iter().map(|m| m.2 * 2.0).collect();
        let waits: Vec<f64> = o.matches.iter().map(|m| m.3).collect();
        println!(
            "{:6} s  | {:7} | {:5.0} / {:3.0} ms | {:4.1} / {:4.1} s",
            every / 1000,
            o.matches.len(),
            at(pings.clone(), 0.5),
            at(pings.clone(), 0.9),
            at(waits.clone(), 0.5),
            at(waits.clone(), 0.9),
        );
        if every == 5_000 {
            for (a, b, ms, wait) in o.matches.iter().take(25) {
                let city = |i: &usize| CITIES[o.players[*i].city].0;
                println!("    {:12} {:12} {:4.0} ms  after {wait:4.1} s", city(a), city(b), ms * 2.0);
            }
        }
        // (all but those at the end who are left with nobody)
        assert!(o.matches.len() >= 195, "{} matches", o.matches.len());
        half.push(at(pings, 0.5));
    }
    assert!(half[2] <= half[0], "the more players, the nearer: {half:?}");
    // (the pairing by round trips to one server, which this replaced, came to 63 ms at one a second)
    assert!(half[2] < 60.0, "{half:?}");
}

/// The guess for Epic's way beside the real one, over all pairs of cities.
#[test]
fn the_guess_for_epic_follows_the_distance() {
    let mut off = Vec::new();
    for (i, a) in CITIES.iter().enumerate() {
        for b in &CITIES[i + 1..] {
            let reach = |c: &(&str, f64, f64, u32)| {
                let seen =
                    |(server, s): (usize, &(f64, f64))| Seen { server, ms: Some(far((c.1, c.2), *s) + 12.0), on: true };
                Reach { epic: true, servers: SERVERS.iter().enumerate().map(seen).collect() }
            };
            let real = far((a.1, a.2), (b.1, b.2)) + 24.0;
            off.push((guess(&reach(a), &reach(b)).expect("both know both") - real).abs());
        }
    }
    println!("the guess is off by {:.0} ms (half), {:.0} ms (nine of ten)", at(off.clone(), 0.5), at(off.clone(), 0.9));
    assert!(at(off, 0.5) < 60.0);
}

/// What a beat costs (ms) with 500 waiting for a 1v1, a 2v2 and an FFA who are not matched: `one` a player's servers
/// and round trip.
fn beat_of(epic: bool, one: impl Fn(usize) -> (Vec<usize>, u32)) -> f64 {
    let mut core = core();
    let mut clock = ManualClock { t: 0.0 };
    for n in 0..500 {
        let (peer, _) = MemoryPeer::new(&format!("p{n}"), "");
        let key = core.connect(Box::new(peer), 0.0);
        let (on, ms) = one(n);
        let servers: Vec<_> = on.iter().map(|&s| json!({ "id": id(s), "ms": ms })).collect();
        let mut hello = json!({ "t": "hello", "proto": PROTOCOL, "name": format!("P{n}"), "servers": servers });
        if epic {
            hello["epic"] = json!(format!("e{n}"));
        }
        core.message(key, &hello.to_string(), 0.0);
        let modes = ["1v1", "2v2", "ffa"];
        let m = json!({ "t": "queue.join", "modes": modes, "character": "", "skin": "", "compat": "c1" });
        core.message(key, &m.to_string(), 0.0);
    }
    let start = Instant::now();
    clock.advance(&mut core, 2_500.0);
    start.elapsed().as_secs_f64() * 1000.0 / 10.0
}

/// 500 players who cannot meet (yet) cost a beat little, though the queue looks at every pair.
#[test]
fn a_full_queue_of_lonely_players_is_cheap() {
    let few = beat_of(false, |n| ((0..4).map(|s| 100 + n * 4 + s).collect(), 20));
    let near = beat_of(true, |_| ((0..3).collect(), 400));
    let many = beat_of(true, |_| ((0..16).collect(), 400));
    println!("a beat of 500: {few:.1} ms no server shared, {near:.1} ms on 3 and Epic, {many:.1} ms on 16 and Epic");
    assert!(few.max(near) < 125.0, "{few} {near}");
}
