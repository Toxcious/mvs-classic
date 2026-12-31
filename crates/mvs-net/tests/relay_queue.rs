//! The queue, the party and the making of a custom lobby over a relay on 127.0.0.1: an
//! mvs-relay in this process, each player a net service signed in to it by its own relay client, driven by the wall
//! clock. Since wire 5 the relay's one queue core holds every queuer: two queuers pair off into one 1v1, four into one
//! 2v2; a queuer alone waits on (a queue never fills with bots); a party of two queues as one ticket (with two solo
//! queuers), is out of the queue on both sides when it ends, and out late when its member never joins; a
//! party is made, joined, talked in and left. With `MVS_RELAY_AT` set (`host:port`) the same runs against that relay:
//! a check of a deployed one.

#[path = "common/tape.rs"]
mod tape;

use std::time::{Duration, Instant};

use mvs_net::backend::BackendKind;
use mvs_net::link::relay::key::RelayKey;
use mvs_net::link::relay::{ClientOptions, RelayClient};
use mvs_net::service::page::PageId;
use mvs_net::service::{NetService, ServiceConfig, ServiceOptions};
use mvs_protocol::online::{QueueBackup, QueueFoundMsg};
use mvs_protocol::version::PROTOCOL;
use mvs_relay::server::{Options, start_relay};
use serde_json::{Value, json};

/// A relay on 127.0.0.1 in a thread of its own, for the rest of the test process: its port.
fn relay() -> u16 {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        let local = tokio::task::LocalSet::new();
        local.block_on(&rt, async move {
            let o = Options { port: 0, host: "127.0.0.1".into(), ..Options::default() };
            let r = start_relay(o).expect("the relay listens");
            tx.send(r.port).expect("the port");
            std::future::pending::<()>().await;
            drop(r);
        });
    });
    rx.recv_timeout(Duration::from_secs(5)).expect("the relay started")
}

/// A player: its net service on the relay, one page, the page's events as the oracle's JSON.
struct Player {
    svc: NetService,
    page: PageId,
    id: String,
    events: Vec<Value>,
}

struct World {
    epoch: Instant,
    all: Vec<Player>,
}

impl World {
    /// `MVS_RELAY_AT` (`host:port`) runs the test against that relay, a deployed one, instead of its own.
    fn new(n: usize) -> World {
        let addr = std::env::var("MVS_RELAY_AT").unwrap_or_else(|_| format!("127.0.0.1:{}", relay()));
        Self::at(n, addr)
    }

    fn at(n: usize, addr: String) -> World {
        let epoch = Instant::now();
        let mut all = Vec::new();
        for _ in 0..n {
            let now = epoch.elapsed().as_secs_f64() * 1000.0;
            let c = RelayClient::connect(&addr, &RelayKey::fresh(), &ClientOptions::new("mvs-test 0", epoch))
                .expect("signed in to the relay");
            let mut svc = NetService::new(ServiceOptions::default(), now);
            // (the config names the relay: a relay lobby's code holds its address)
            let config = ServiceConfig {
                relay: Some(addr.clone()),
                known_relays: vec![mvs_protocol::relay_wire::KnownRelay { address: addr.clone(), id: None }],
                ..ServiceConfig::default()
            };
            svc.configure(config, now);
            svc.start_backend(BackendKind::Relay, Box::new(c), now);
            let page = svc.open_page(now);
            all.push(Player { svc, page, id: String::new(), events: Vec::new() });
        }
        let mut w = World { epoch, all };
        w.until(5000, |w| w.all.iter().all(|p| p.status_me().is_some()));
        for p in &mut w.all {
            p.id = p.status_me().unwrap_or_default();
        }
        w
    }

    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    /// Runs every service until `f` holds, `ms` at the most; whether it held.
    fn until(&mut self, ms: u64, mut f: impl FnMut(&World) -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            self.step();
            if f(self) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn run(&mut self, ms: u64) {
        self.until(ms, |_| false);
    }

    fn step(&mut self) {
        let now = self.now();
        for p in &mut self.all {
            p.svc.pump(now);
            let page = p.page;
            p.events.extend(p.svc.events(page).iter().map(tape::ts_event));
        }
    }

    fn post(&mut self, i: usize, req: Value) {
        let now = self.now();
        let p = &mut self.all[i];
        let r = tape::request_of(&req).unwrap_or_else(|| panic!("a request: {req}"));
        p.svc.take(p.page, r, now);
    }

    fn say(&mut self, i: usize, m: Value) {
        self.post(i, json!({ "t": "msg", "text": m.to_string() }));
    }
}

impl Player {
    fn status_me(&self) -> Option<String> {
        self.events
            .iter()
            .rev()
            .find(|e| e["t"] == "status" && e["online"] == true)
            .and_then(|e| e["me"].as_str().map(str::to_string))
    }

    /// The page's messages of kind `t`.
    fn msgs(&self, t: &str) -> Vec<Value> {
        self.events
            .iter()
            .filter(|e| e["t"] == "msg")
            .filter_map(|e| serde_json::from_str::<Value>(e["text"].as_str()?).ok())
            .filter(|m| m["t"] == t)
            .collect()
    }

    fn last(&self, t: &str) -> Option<&Value> {
        self.events.iter().rev().find(|e| e["t"] == t)
    }

    /// The party the page was last told of (None: none).
    fn party(&self) -> Option<&Value> {
        self.last("party").map(|e| &e["party"]).filter(|p| !p.is_null())
    }

    fn party_size(&self) -> usize {
        self.party().and_then(|p| p["members"].as_array()).map_or(0, Vec::len)
    }
}

fn presence(name: &str) -> Value {
    json!({ "t": "presence", "presence": { "name": name, "icon": "PI_Test", "busy": false, "listed": true, "invites": true } })
}

/// The oracle's queue test's queue(): open, hello, then the join.
fn queue(w: &mut World, i: usize, name: &str, modes: &[&str], draw: u32) {
    queue_with(w, i, name, modes, draw, None);
}

fn open_queue(w: &mut World, i: usize, name: &str) {
    w.post(i, json!({ "t": "open", "target": { "queue": true } }));
    assert!(w.until(5000, |w| !w.all[i].msgs("server").is_empty()), "{name}: no server message");
    w.say(i, json!({ "t": "hello", "proto": PROTOCOL, "app": "test", "name": name }));
    assert!(w.until(5000, |w| !w.all[i].msgs("welcome").is_empty()), "{name}: no welcome");
}

/// queue() with a party's ids. The join carries `botAfter` as an old game sends it: the relay ignores it.
fn queue_with(w: &mut World, i: usize, name: &str, modes: &[&str], draw: u32, party: Option<&[String]>) {
    open_queue(w, i, name);
    let mut join = json!({ "t": "queue.join", "modes": modes, "character": "shaggy", "skin": "", "compat": "ctest.1",
        "draw": draw, "botAfter": 1 });
    if let Some(ids) = party {
        join["party"] = json!({ "members": ids });
    }
    w.say(i, join);
}

/// The humans' ids of a queue.found, sorted, and its bots.
fn humans(m: &Value) -> (Vec<String>, usize) {
    let all: Vec<&Value> = m["players"].as_array().into_iter().flatten().collect();
    let mut ids: Vec<String> =
        all.iter().filter(|p| p["bot"] == false).filter_map(|p| p["id"].as_str().map(str::to_string)).collect();
    ids.sort();
    (ids, all.iter().filter(|p| p["bot"] == true).count())
}

/// Every player's first queue.found, once each has one (`ms` at the most).
fn all_found(w: &mut World, ms: u64) -> Option<Vec<Value>> {
    let found = w.until(ms, |w| w.all.iter().all(|p| !p.msgs("queue.found").is_empty()));
    found.then(|| w.all.iter().filter_map(|p| p.msgs("queue.found").first().cloned()).collect())
}

/// A queue.state off with `why` came to the player's page.
fn off(p: &Player, why: &str) -> bool {
    p.msgs("queue.state").iter().any(|m| m["on"] == false && m["why"] == why)
}

/// The oracle's party test's form(): the leader's invite, the member's join, both told the party of two.
fn form(w: &mut World, a: usize, b: usize) -> bool {
    let to = w.all[b].id.clone();
    w.post(a, json!({ "t": "party.invite", "to": to, "name": "Leader" }));
    if !w.until(5000, |w| w.all[b].last("invited").is_some()) {
        return false;
    }
    let code = w.all[b].last("invited").map(|e| e["code"].clone()).unwrap_or_default();
    w.post(b, json!({ "t": "party.join", "code": code }));
    w.until(8000, |w| w.all[a].party_size() == 2 && w.all[b].party_size() == 2)
}

#[test]
fn party_queues_together_over_the_relay() {
    let mut w = World::new(4);
    w.post(0, presence("Velma"));
    w.post(1, presence("Fred"));
    w.run(300);
    assert!(form(&mut w, 0, 1), "a party of two");
    let ids = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 0, "Velma", &["2v2"], 7919, Some(&ids));
    queue_with(&mut w, 1, "Fred", &["2v2"], 2 * 7919, Some(&ids));
    queue_with(&mut w, 2, "Daphne", &["2v2"], 3 * 7919, None);
    queue_with(&mut w, 3, "Shaggy", &["2v2"], 4 * 7919, None);
    let found = w.until(20000, |w| w.all.iter().all(|p| !p.msgs("queue.found").is_empty()));
    let f: Vec<Value> = w.all.iter().filter_map(|p| p.msgs("queue.found").first().cloned()).collect();
    assert!(found, "all found a match: {f:?}");
    assert!(f.iter().all(|m| m["match"] == f[0]["match"]), "one match of all");
    let humans = f[0]["players"].as_array().into_iter().flatten().filter(|p| p["bot"] == false).count();
    assert_eq!(humans, 4, "its humans the party and two solos: {}", f[0]);
    let b = &w.all[1];
    let on = b.msgs("queue.state").iter().filter(|m| m["on"] == true).count();
    assert!(
        b.msgs("server").len() == 1 && b.msgs("welcome").len() == 1 && on == 1,
        "the member saw one server, one welcome, one queue.state on"
    );
    assert!(w.all[..2].iter().all(|p| p.party_size() == 2), "the party stays");
}

#[test]
fn standings_round_trip_over_loopback() {
    use mvs_net::service::api::NetRequest;
    use mvs_protocol::standings::*;
    let path = std::env::temp_dir().join(format!(
        "loopback-standings-{}-{}.jsonl",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let local = tokio::task::LocalSet::new();
    let result=local.block_on(&rt,async{
let relay=start_relay(Options{port:0,host:"127.0.0.1".into(),..Default::default()}).unwrap();
relay.with_core(|c,_|c.enable_standings(path.clone())).unwrap();
let port=relay.port;
let result=tokio::task::spawn_blocking(move||{
let mut w=World::at(2,format!("127.0.0.1:{port}"));
let read=|w:&mut World,id:u32,query:Query|->Reply{
let now=w.now();
let p=&mut w.all[0];
p.svc.take(p.page,NetRequest::Standings{id,query},now);
assert!(w.until(5000,|w|w.all[0].last("standings").is_some_and(|v|v["id"]==id)));
serde_json::from_value(w.all[0].last("standings").unwrap()["reply"].clone()).unwrap()
};
queue(&mut w,0,"First",&["1v1"],17);
queue(&mut w,1,"Second",&["1v1"],19);
let found=all_found(&mut w,15000).unwrap();
let ids=w.all.iter().map(|p|p.id.clone()).collect::<Vec<_>>();
let Reply::Cards(cards)=read(&mut w,1,Query::Cards{ids,fighter:String::new()})else{panic!()};
assert_eq!(cards.len(),2);
assert_eq!(cards[0].modes[0].games,0);
for i in 0..2{w.say(i,json!({"t":"pm.perks","perks":[]}));}
assert!(w.until(5000,|w|w.all.iter().all(|p|!p.msgs("match.start").is_empty())));
for i in 0..2{w.say(i,json!({"t":"match.loaded"}));}
assert!(w.until(5000,|w|w.all.iter().all(|p|!p.msgs("match.go").is_empty())));
let player=|slot:i32|json!({"slot":slot,"damage":10,"ringouts":0,"deaths":0,"score":0,"assists":0,"dodges":0,"assisted":0,"doubles":0});
let team=&found[0]["players"][found[0]["me"].as_u64().unwrap() as usize]["team"];
for i in 0..2{
w.say(i,json!({"t":"match.result","team":team,"map":"map_a","players":[player(0),player(1)]}));
w.say(i,json!({"t":"match.leave"}));
}
assert!(w.until(5000,|w|!w.all[0].msgs("match.record").is_empty()));
let record=&w.all[0].msgs("match.record")[0];
assert_eq!(record["record"]["checked"],true,"{record}");
let game=record["record"]["id"].as_str().unwrap().to_string();
let Reply::Result(Some(delta))=read(&mut w,2,Query::Result{game})else{panic!()};
assert_eq!(delta[0].change,16);
assert_eq!(delta[1].change,16);
let filter=Filter{metric:Metric::Wins,fighter:"shaggy".into(),..Default::default()};
let Reply::Page(page)=read(&mut w,3,Query::Page{filter,page:None})else{panic!()};
assert_eq!(page.total,2);
assert_eq!(page.mine.unwrap().rank,1);
}).await;
relay.close().await;
result
});
    drop(local);
    drop(rt);
    std::fs::remove_file(path).unwrap();
    result.unwrap();
}

#[test]
fn queue_pairs_two_queuers_over_the_relay() {
    let mut w = World::new(2);
    queue(&mut w, 0, "Velma", &["1v1"], 7919);
    // (10 ms apart: lobbies of one `at` go by their ids, which a relay draws at random)
    w.run(10);
    queue(&mut w, 1, "Fred", &["1v1"], 2 * 7919);
    let found = w.until(15000, |w| w.all.iter().all(|p| !p.msgs("queue.found").is_empty()));
    let f: Vec<Value> = w.all.iter().filter_map(|p| p.msgs("queue.found").first().cloned()).collect();
    assert!(found, "both found a match: {f:?}");
    let ids = |m: &Value| -> Vec<String> {
        let mut v: Vec<String> = m["players"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["id"].as_str().map(str::to_string))
            .collect();
        v.sort();
        v
    };
    let mut both = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    both.sort();
    assert_eq!(ids(&f[0]), both, "the match is of the two queuers");
    assert_eq!(f[0]["match"], f[1]["match"], "one match");
    assert!(
        w.all.iter().all(|p| p.msgs("server").len() == 1 && p.msgs("welcome").len() == 1),
        "one server, one welcome"
    );
    // (a cancel after the found match ends nothing on its own; the page closes the session)
    w.post(1, json!({ "t": "close" }));
    w.run(1500);
    assert!(w.all[1].last("closed").is_some(), "the closed session is told so");
}

/// A relay whose config holds a lobby smaller than the game's custom one refuses every custom lobby.
#[test]
fn a_custom_lobby_is_made_over_the_relay() {
    let mut w = World::new(1);
    w.post(0, json!({ "t": "open", "target": { "host": true } }));
    w.until(8000, |w| w.all[0].last("opened").is_some() || w.all[0].last("closed").is_some());
    let closed = w.all[0].last("closed").map(|e| e["why"].clone());
    assert!(w.all[0].last("opened").is_some(), "no lobby: {closed:?}");
    w.post(0, json!({ "t": "close" }));
    w.run(300);
}

#[test]
fn party_made_joined_talked_in_and_left_over_the_relay() {
    let mut w = World::new(2);
    w.post(0, presence("Velma"));
    w.post(1, presence("Fred"));
    w.run(300);
    let b = w.all[1].id.clone();
    w.post(0, json!({ "t": "party.invite", "to": b, "name": "Velma" }));
    let came = w.until(5000, |w| w.all[1].last("invited").is_some());
    assert!(came, "the invite came: {:?} / {:?}", w.all[0].events, w.all[1].events);
    let inv = w.all[1].last("invited").cloned().unwrap_or_default();
    assert_eq!(inv["kind"], "party");
    assert_eq!(inv["from"]["id"].as_str(), Some(w.all[0].id.as_str()));
    assert_eq!(w.all[0].party_size(), 1, "the leader's party of one at once");
    w.post(1, json!({ "t": "party.join", "code": inv["code"] }));
    let joined = w.until(8000, |w| w.all[0].party_size() == 2 && w.all[1].party_size() == 2);
    assert!(joined, "a party of two: {:?} {:?}", w.all[0].last("party"), w.all[1].last("party"));
    let names = |p: &Player| -> String {
        p.party()
            .and_then(|x| x["members"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|m| m["name"].as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(names(&w.all[0]), "Velma,Fred");
    assert_eq!(names(&w.all[1]), "Velma,Fred");
    // says both ways, each its own kinds
    w.post(0, json!({ "t": "party.say", "say": { "k": "queue", "modes": ["2v2", "ffa"] } }));
    w.post(1, json!({ "t": "party.say", "say": { "k": "queue", "modes": ["2v2"] } }));
    w.post(1, json!({ "t": "party.say", "say": { "k": "ready" } }));
    w.run(500);
    let kinds = |p: &Player| -> String {
        p.events
            .iter()
            .filter(|e| e["t"] == "party.say")
            .filter_map(|e| e["say"]["k"].as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(kinds(&w.all[1]), "queue", "the leader's say to the member");
    assert_eq!(kinds(&w.all[0]), "ready", "the member's ready to the leader, its queue dropped");
    // the leader leaves: the member's party ends, the leader left
    w.post(0, json!({ "t": "party.leave" }));
    let ended = w.until(5000, |w| w.all[1].last("party").is_some_and(|e| e["party"].is_null()));
    assert!(ended, "the member's party ended");
    let why = w.all[1].last("party").map(|e| e["why"].clone()).unwrap_or_default();
    assert_eq!(why, "the party leader left");
    assert!(
        w.all[0].last("party").is_some_and(|e| e["party"].is_null() && e["why"] == ""),
        "the leader's own leave: no why"
    );
}

#[test]
fn four_queuers_make_one_2v2_over_the_relay() {
    let mut w = World::new(4);
    for i in 0..4 {
        queue_with(&mut w, i, &format!("P{i}"), &["2v2"], 7919 * (i as u32 + 1), None);
    }
    let f = all_found(&mut w, 15000).expect("all four found a match");
    let mut ids: Vec<String> = w.all.iter().map(|p| p.id.clone()).collect();
    ids.sort();
    assert!(f.iter().all(|m| m["match"] == f[0]["match"]), "one match: {f:?}");
    assert_eq!(humans(&f[0]), (ids, 0), "of the four queuers, no bot");
}

#[test]
fn a_queuer_alone_waits_on_and_is_never_filled_with_a_bot_over_the_relay() {
    let mut w = World::new(2);
    queue_with(&mut w, 0, "Velma", &["1v1"], 7919, None);
    let on = w.until(5000, |w| w.all[0].msgs("queue.state").iter().any(|m| m["on"] == true));
    assert!(on, "queued: {:?}", w.all[0].events);
    // (its join asks for a bot after 1 s, as an old game's does: far past that, and past the old 3 s floor)
    assert!(!w.until(8000, |w| !w.all[0].msgs("queue.found").is_empty()), "no match for a lone queuer");
    assert!(w.all[0].msgs("queue.state").iter().all(|m| m["on"] == true), "still searching");
    // a second human is found at once
    queue_with(&mut w, 1, "Fred", &["1v1"], 2 * 7919, None);
    let f = all_found(&mut w, 15000).expect("both found a match");
    let mut ids: Vec<String> = w.all.iter().map(|p| p.id.clone()).collect();
    ids.sort();
    assert_eq!(humans(&f[0]), (ids, 0), "the two humans, no bot: {}", f[0]);
}

#[test]
fn a_party_and_a_solo_queuer_wait_for_a_fourth_human_over_the_relay() {
    let mut w = World::new(4);
    for (i, n) in ["Velma", "Fred", "Daphne", "Shaggy"].into_iter().enumerate() {
        w.post(i, presence(n));
    }
    w.run(300);
    assert!(form(&mut w, 0, 1), "a party of two");
    let ids = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 2, "Daphne", &["2v2"], 3 * 7919, None);
    queue_with(&mut w, 0, "Velma", &["2v2"], 7919, Some(&ids));
    queue_with(&mut w, 1, "Fred", &["2v2"], 2 * 7919, Some(&ids));
    // (three humans are short of a 2v2, however long they wait)
    assert!(!w.until(8000, |w| w.all[..3].iter().any(|p| !p.msgs("queue.found").is_empty())), "no bot fill");
    queue_with(&mut w, 3, "Shaggy", &["2v2"], 4 * 7919, None);
    let f = all_found(&mut w, 20000).expect("all four found a match");
    assert!(f.iter().all(|m| m["match"] == f[0]["match"]), "one match: {f:?}");
    let mut all: Vec<String> = w.all.iter().map(|p| p.id.clone()).collect();
    all.sort();
    assert_eq!(humans(&f[0]), (all, 0), "the party and the two solo queuers, no bot: {}", f[0]);
    assert!(w.all[..2].iter().all(|p| p.party_size() == 2), "the party stays");
}

#[test]
fn a_party_that_ends_while_it_queues_is_out_on_both_sides() {
    let mut w = World::new(2);
    w.post(0, presence("Velma"));
    w.post(1, presence("Fred"));
    w.run(300);
    assert!(form(&mut w, 0, 1), "a party of two");
    let ids = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 0, "Velma", &["2v2"], 7919, Some(&ids));
    queue_with(&mut w, 1, "Fred", &["2v2"], 2 * 7919, Some(&ids));
    let on = w.until(5000, |w| w.all.iter().all(|p| p.msgs("queue.state").iter().any(|m| m["on"] == true)));
    assert!(on, "both queued");
    w.post(1, json!({ "t": "party.leave" }));
    let out = w.until(5000, |w| w.all.iter().all(|p| off(p, "party")));
    w.run(1000);
    let states: Vec<Vec<Value>> = w.all.iter().map(|p| p.msgs("queue.state")).collect();
    assert!(out, "both pages told off party: {states:?}");
    for (i, p) in w.all.iter().enumerate() {
        let offs = p.msgs("queue.state").iter().filter(|m| m["on"] == false).count();
        assert_eq!(offs, 1, "player {i} told off once: {states:?}");
        assert!(p.msgs("queue.found").is_empty() && p.last("closed").is_none(), "no match, no session closed");
    }
}

#[test]
fn a_party_whose_member_never_joins_is_out_late() {
    let mut w = World::new(2);
    w.post(0, presence("Velma"));
    w.post(1, presence("Fred"));
    w.run(300);
    assert!(form(&mut w, 0, 1), "a party of two");
    let ids = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 0, "Velma", &["2v2"], 7919, Some(&ids));
    let late = w.until(15000, |w| off(&w.all[0], "partyLate"));
    assert!(late, "the leader told off partyLate: {:?}", w.all[0].msgs("queue.state"));
    assert!(w.all[0].last("closed").is_none() && w.all[0].party_size() == 2, "the session and the party stay");
}

#[test]
fn a_party_of_one_queues_solo_and_its_ticket_stands_when_it_leaves_the_party() {
    let mut w = World::new(2);
    w.post(0, presence("Velma"));
    w.post(1, presence("Fred"));
    w.run(300);
    assert!(form(&mut w, 0, 1), "a party of two");
    // the member leaves: the leader leads a party of one, and queues solo
    w.post(1, json!({ "t": "party.leave" }));
    assert!(w.until(5000, |w| w.all[0].party_size() < 2), "the leader's party of one");
    let me = vec![w.all[0].id.clone()];
    queue_with(&mut w, 0, "Velma", &["2v2"], 7919, Some(&me));
    let on = w.until(5000, |w| w.all[0].msgs("queue.state").iter().any(|m| m["on"] == true));
    assert!(on, "queued: {:?}", w.all[0].events);
    // the leader leaves the party of one too: the solo ticket stands
    w.post(0, json!({ "t": "party.leave" }));
    w.run(1500);
    let offs: Vec<Value> = w.all[0].msgs("queue.state").into_iter().filter(|m| m["on"] == false).collect();
    assert!(offs.is_empty(), "a solo ticket is not taken out by the party: {offs:?}");
}

/// A full join travels through the service's RTT rewrite, then channel 0 in
/// both directions. The last row differs on each side and must stay local.
#[test]
fn full_catalogs_cross_the_relay_and_only_shared_rows_come_back() {
    use mvs_protocol::agreement::MAX_STAGES;
    use mvs_protocol::fighters::{FighterRow, MAX_FIGHTERS};
    use mvs_protocol::messages::ClientMessage;
    use mvs_protocol::online::QueueMode;
    use mvs_protocol::queue_rules::QueueStage;
    let mut w = World::at(2, format!("127.0.0.1:{}", relay()));
    let fighter = |n: usize| format!("mod.test.player{n:02}");
    let map = |n: usize| format!("map_stage_arena{n:02}");
    for i in 0..2 {
        open_queue(&mut w, i, &format!("Player{i}"));
        let mut fighters = (0..MAX_FIGHTERS)
            .map(|n| FighterRow {
                id: fighter(n),
                name: format!("Player{i}"),
                version: 1,
                page: String::new(),
                play: "a".repeat(64),
            })
            .collect::<Vec<_>>();
        let mut stages = (0..MAX_STAGES)
            .map(|n| QueueStage { map: map(n), revision: "c".repeat(64), modes: vec![QueueMode::OneVOne] })
            .collect::<Vec<_>>();
        if i == 1 {
            fighters.last_mut().unwrap().play = "b".repeat(64);
            fighters.reverse();
            stages.last_mut().unwrap().revision = "d".repeat(64);
        }
        let text = ClientMessage::QueueJoin {
            modes: vec![QueueMode::OneVOne],
            character: "shaggy".into(),
            skin: String::new(),
            compat: "ctest.1".into(),
            fighters,
            stages,
            stock: [1; 4],
            loadout: None,
            backup: None,
            party: None,
            draw: Some(7919),
            rtt: None,
        }
        .text();
        assert!(text.starts_with(r#"{"t":"queue.join""#));
        assert!(text.len() > 4096);
        w.post(i, json!({"t":"msg", "text":text}));
    }
    let found = all_found(&mut w, 15000).expect("different catalogs still pair");
    assert_eq!(found[0]["match"], found[1]["match"]);
    for m in found {
        let found: QueueFoundMsg = serde_json::from_value(m).unwrap();
        assert!(!found.repick);
        assert_eq!(found.fighters.len(), MAX_FIGHTERS - 1);
        assert_eq!(found.stages.len(), MAX_STAGES - 1);
        for (n, row) in found.fighters.iter().enumerate() {
            assert_eq!(row.id, fighter(n));
            assert_eq!(row.play, "a".repeat(64));
        }
        for (n, row) in found.stages.iter().enumerate() {
            assert_eq!(row.map, map(n));
            assert_eq!(row.revision, Some("c".repeat(64)));
        }
    }
    // Both players search again with a fresh draw and no enabled mods.
    // Keep the same pages and connections to catch a stale set on either side.
    for i in 0..2 {
        w.say(
            i,
            json!({
                "t":"queue.join","modes":["1v1"],"character":"shaggy","skin":"",
                "compat":"ctest.1","draw":9271
            }),
        );
    }
    assert!(w.until(15000, |w| w.all.iter().all(|p| p.msgs("queue.found").len() == 2)));
    for p in &w.all {
        assert_eq!(p.msgs("welcome").len(), 1);
        let next: QueueFoundMsg = serde_json::from_value(p.msgs("queue.found").pop().unwrap()).unwrap();
        assert_eq!(next.draw, Some(9271));
        assert!(next.fighters.is_empty() && next.stages.is_empty() && !next.repick);
    }
}

/// The client needs the queue acknowledgement immediately, even when the host
/// must wait for the priority window to expire before revealing the backup.
#[test]
fn a_backup_survives_the_priority_window_on_the_same_relay_connection() {
    let mut w = World::at(2, format!("127.0.0.1:{}", relay()));
    queue(&mut w, 0, "First", &["1v1"], 7919);
    open_queue(&mut w, 1, "Second");
    let sent = Instant::now();
    w.say(
        1,
        json!({
            "t":"queue.join","modes":["1v1"],"compat":"ctest.1","draw":7920,
            "character":"mod.test.hero","skin":"",
            "fighters":[{"id":"mod.test.hero","name":"Hero","version":1,"play":"a".repeat(64)}],
            "backup":{"character":"velma","skin":"BackupSkin"}
        }),
    );
    assert!(w.until(5000, |w| w.all.iter().all(|p| p.msgs("queue.state").iter().any(|m| m["on"] == true))));
    let found = all_found(&mut w, 15_000).expect("fallback without another join");
    assert!(sent.elapsed() >= Duration::from_secs(10));
    assert_eq!(found[0]["match"], found[1]["match"]);
    let slot = usize::try_from(found[1]["me"].as_u64().unwrap()).unwrap();
    for (p, msg) in w.all.iter().zip(found) {
        assert_eq!(p.msgs("welcome").len(), 1);
        assert!(p.msgs("pm.begin").is_empty() && p.last("closed").is_none());
        assert_eq!(msg["players"][slot]["character"], "velma");
        assert_eq!(msg["players"][slot]["skin"], "BackupSkin");
    }
}

/// The party's second member is the only one with the custom fighter.
fn party_with_an_unavailable_pick(backup: Option<QueueBackup>) -> (World, Vec<QueueFoundMsg>) {
    let mut w = World::at(4, format!("127.0.0.1:{}", relay()));
    w.post(0, presence("Leader"));
    w.post(1, presence("Member"));
    w.run(300);
    assert!(form(&mut w, 0, 1));
    let members = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 0, "Leader", &["2v2"], 7919, Some(&members));
    open_queue(&mut w, 1, "Member");
    let mut join = json!({
        "t":"queue.join","modes":["2v2"],"compat":"ctest.1",
        "party":{"members":members},"character":"mod.test.hero","skin":"HeroSkin",
        "loadout":{"taunts":["HeroTaunt"],"ringOut":"HeroRing"},
        "fighters":[{"id":"mod.test.hero","name":"Hero","version":1,"play":"a".repeat(64)}],
        "stages":[{"map":"map_stage_arena","revision":"a".repeat(64),"modes":["2v2"]}],
        "stock":[1,1,1,1]
    });
    if let Some(pick) = backup {
        join["backup"] = json!(pick);
    }
    w.say(1, join);
    queue(&mut w, 2, "Third", &["2v2"], 3 * 7919);
    queue(&mut w, 3, "Fourth", &["2v2"], 4 * 7919);
    let found = all_found(&mut w, 20000).expect("the party and two solos");
    let found = found.into_iter().map(|m| serde_json::from_value(m).unwrap()).collect();
    (w, found)
}

#[test]
fn a_party_can_match_stock_players_and_repick_an_unavailable_fighter() {
    let (mut w, found) = party_with_an_unavailable_pick(None);
    assert!(w.until(5000, |w| w.all.iter().all(|p| !p.msgs("pm.begin").is_empty())));
    for found in found {
        assert!(found.repick && found.fighters.is_empty() && found.stages.is_empty());
        for player in found.players {
            assert_eq!(player.character, if player.id == w.all[1].id { "" } else { "shaggy" });
        }
    }
    assert!(w.all[..2].iter().all(|p| p.party_size() == 2));
    assert!(w.all.iter().all(|p| !off(p, "fighters") && p.msgs("pm.begin")[0]["rematch"].is_null()));
}

#[test]
fn only_the_party_member_with_an_unavailable_fighter_uses_their_backup() {
    use mvs_protocol::loadout::NetLoadout;
    let backup = QueueBackup {
        character: "velma".into(),
        skin: "BackupSkin".into(),
        loadout: Some(NetLoadout {
            taunts: vec!["BackupTaunt".into()],
            ring_out: "BackupRing".into(),
            ..NetLoadout::default()
        }),
    };
    let (mut w, found) = party_with_an_unavailable_pick(Some(backup));
    let slot = found[1].me as usize;
    for m in &found {
        assert_eq!(m.match_id, found[0].match_id);
        assert!(!m.repick && m.fighters.is_empty() && m.stages.is_empty());
        assert_eq!(m.players.len(), 4);
        assert_eq!(m.players[slot].id, w.all[1].id);
        assert_eq!(m.players[slot].team, m.players[found[0].me as usize].team);
        for (i, player) in m.players.iter().enumerate() {
            assert_eq!(player.character, if i == slot { "velma" } else { "shaggy" });
            assert_eq!(player.skin, if i == slot { "BackupSkin" } else { "" });
        }
    }
    // No second fighter selection. All four can submit perks immediately.
    for i in 0..4 {
        w.say(i, json!({"t":"pm.perks","perks":[]}));
    }
    assert!(w.until(5000, |w| w.all.iter().all(|p| !p.msgs("match.start").is_empty())));
    for p in &w.all {
        assert!(p.msgs("pm.begin").is_empty());
        assert_eq!(p.msgs("pm.ready").len(), 4);
        let start = p.msgs("match.start").pop().unwrap();
        assert_eq!(start["match"], found[0].match_id);
        let member = &start["setup"]["players"][slot];
        assert_eq!(member["character"], "velma");
        assert_eq!(member["skin"], "BackupSkin");
        assert_eq!(member["taunts"][0], "BackupTaunt");
        assert_eq!(member["ringOut"], "BackupRing");
    }
    assert!(w.all[..2].iter().all(|p| p.party_size() == 2));
}

#[test]
fn different_compat_ids_cancel_the_search_for_both_party_members() {
    let mut w = World::at(2, format!("127.0.0.1:{}", relay()));
    w.post(0, presence("Leader"));
    w.post(1, presence("Member"));
    w.run(300);
    assert!(form(&mut w, 0, 1));
    let members = vec![w.all[0].id.clone(), w.all[1].id.clone()];
    queue_with(&mut w, 0, "Leader", &["2v2"], 7919, Some(&members));
    open_queue(&mut w, 1, "Member");
    w.say(
        1,
        json!({
            "t":"queue.join", "modes":["2v2"], "compat":"ctest.2",
            "party":{"members":members}, "character":"shaggy","skin":""
        }),
    );
    assert!(w.until(5000, |w| w.all.iter().all(|p| off(p, "compat"))));
    assert!(w.all.iter().all(|p| p.party_size() == 2 && p.msgs("queue.found").is_empty()));
}
