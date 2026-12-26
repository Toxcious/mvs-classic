//! The matches a relay referees for another server's core (`mvs_protocol::match_server`): who gets a seat, what starts
//! one, its signed news, its end, its limits.

use crate::common;

use common::*;
use ed25519_dalek::SigningKey;
use mvs_protocol::match_server::{SignedNews, UNBEGUN_MS, secret_text, ticket_of};
use mvs_protocol::match_wire::{
    ALL_TICKS, INPUT_BYTES, MAX_SLOTS, MSG_INPUT, RESUME_MS, SILENT_MS, WatchAck, input_header,
};
use mvs_protocol::messages::RefNewsWire;
use mvs_protocol::relay_wire::key_id;
use mvs_relay::limits::{DEFAULT_LIMITS, RelayLimits};
use serde_json::{Value, json};

const BAD: &str = "EOS_InvalidParameters";

fn id(c: char) -> String {
    format!("r{}", c.to_string().repeat(32))
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&[5; 32])
}

/// A relay with a key, and three players on it.
fn relay(limits: RelayLimits) -> (World, P, P, P) {
    let mut w = World::new(limits);
    w.core.with_key(key());
    let (a, b, c) = (w.join(&id('a')), w.join(&id('b')), w.join(&id('c')));
    (w, a, b, c)
}

fn secret(n: u8) -> String {
    secret_text(&[n; 16])
}

/// The words of a match of a and b (slots 0 and 1), by its secret's number.
fn game(n: u8, watchable: bool) -> Value {
    let mut g = json!({ "ticket": ticket_of(&secret(n)), "slots": 2,
        "humans": [{ "slot": 0, "id": id('a') }, { "slot": 1, "id": id('b') }] });
    if watchable {
        g["watchable"] = json!(true);
    }
    g
}

fn join(g: &Value) -> Value {
    json!({ "op": "match.join", "match": g })
}

fn watch(g: &Value) -> Value {
    json!({ "op": "match.join", "match": g, "watcher": true })
}

fn begin(n: u8) -> Value {
    json!({ "op": "match.begin", "ticket": ticket_of(&secret(n)), "secret": secret(n) })
}

fn quit(n: u8) -> Value {
    json!({ "op": "match.quit", "ticket": ticket_of(&secret(n)) })
}

fn rid(n: u8) -> String {
    format!("{}.m1", ticket_of(&secret(n)).unwrap())
}

/// Ten ticks of a slot's input from `tick`, acknowledging everything.
fn input(slot: u8, tick: u32) -> Vec<u8> {
    let mut p = vec![0u8; input_header(2) + 10 * INPUT_BYTES];
    (p[0], p[1], p[6]) = (MSG_INPUT, slot, 10);
    p[2..6].copy_from_slice(&tick.to_le_bytes());
    for k in 0..2 {
        p[11 + 4 * k..15 + 4 * k].copy_from_slice(&ALL_TICKS.to_le_bytes());
    }
    p
}

fn news(p: &P) -> Vec<SignedNews> {
    let of = |m: Value| (m["t"] == "matchNews").then(|| serde_json::from_value(m["news"].clone()).unwrap());
    p.f.take().into_iter().filter_map(of).collect()
}

/// The match going, both players in it, their packets so far cleared.
fn going(w: &mut World, a: &P, b: &P, watchable: bool) {
    let g = game(1, watchable);
    w.req(a, join(&g));
    w.req(b, join(&g));
    w.req(a, begin(1));
    a.f.clear_packets();
    b.f.clear_packets();
}

#[test]
fn a_match_starts_with_its_secret_alone_and_carries_both_players() {
    let (mut w, a, b, _) = relay(DEFAULT_LIMITS);
    let g = game(1, false);
    assert_eq!(w.req(&a, join(&g)), json!({}));
    assert_eq!(w.req(&a, join(&g)), json!({}), "asked again");
    w.req(&b, join(&g));
    assert_eq!((w.core.tickets(), w.core.matches()), (1, 0));
    // (another match's secret, and a player without a seat)
    let wrong = json!({ "op": "match.begin", "ticket": ticket_of(&secret(1)), "secret": secret(2) });
    assert_eq!(w.refusal(&a, wrong), BAD);
    assert_eq!(w.core.matches(), 0);
    w.req(&b, begin(1));
    w.req(&a, begin(1));
    assert_eq!(w.core.matches(), 1);
    w.later(250.0);
    w.packet(&a, 1, &rid(1), &input(0, 0));
    w.packet(&b, 1, &rid(1), &input(1, 0));
    w.later(100.0);
    for p in [&a, &b] {
        assert!(p.f.packets().iter().any(|(c, from, _)| *c == 1 && *from == rid(1)), "ruled packets from the match");
    }
}

#[test]
fn only_its_named_players_with_the_same_words_get_a_seat() {
    let (mut w, a, b, c) = relay(DEFAULT_LIMITS);
    let g = game(1, false);
    w.req(&a, join(&g));
    assert_eq!(w.refusal(&c, join(&g)), BAD, "not one of its humans");
    assert_eq!(w.refusal(&b, watch(&g)), BAD, "a human is no spectator");
    let mut other = g.clone();
    other["slots"] = json!(3);
    assert_eq!(w.refusal(&b, join(&other)), BAD, "other words");
    assert_eq!(w.refusal(&c, begin(1)), "EOS_NotFound");
    let mut named = game(2, false);
    named["humans"][1]["id"] = json!("queue");
    assert_eq!(w.refusal(&a, join(&named)), BAD, "an id that is no player's");
}

#[test]
fn a_relay_with_no_key_takes_none() {
    let mut w = world();
    let a = w.join(&id('a'));
    assert_eq!(w.refusal(&a, join(&game(1, false))), BAD);
}

#[test]
fn a_silent_player_is_signed_away_then_gone_and_the_last_one_out_ends_it() {
    let (mut w, a, b, _) = relay(DEFAULT_LIMITS);
    going(&mut w, &a, &b, false);
    let server = key_id(key().verifying_key().as_bytes());
    let mut got: Vec<SignedNews> = Vec::new();
    let mut tick = 0;
    // (b says nothing; a plays on)
    for _ in 0..((SILENT_MS + RESUME_MS) / 100.0) as u32 + 20 {
        w.packet(&a, 1, &rid(1), &input(0, tick));
        tick += 6;
        w.later(100.0);
        got.extend(news(&a));
    }
    let said: Vec<(u32, RefNewsWire)> = got.iter().map(|n| (n.slot, n.news)).collect();
    assert_eq!(said, [(1, RefNewsWire::Away), (1, RefNewsWire::Gone)]);
    assert!(got.iter().all(|n| n.from_server(&server)) && got[0].n < got[1].n);
    assert!(b.f.take().contains(&peer_closed(&rid(1))));
    assert_eq!(w.refusal(&b, join(&game(1, false))), "EOS_NotFound", "no way back in");
    w.req(&a, quit(1));
    assert_eq!((w.core.tickets(), w.core.matches()), (0, 0));
}

#[test]
fn a_player_back_after_a_cut_is_told_the_news_again() {
    let (mut w, a, b, _) = relay(DEFAULT_LIMITS);
    going(&mut w, &a, &b, false);
    let got = a.f.got0();
    w.cut(&a);
    // (both silent: a away, whose connection is cut, and b)
    for _ in 0..(SILENT_MS / 100.0) as u32 + 5 {
        w.later(100.0);
    }
    let (a, _, _) = w.rejoin(&id('a'), Some(got));
    let slots: Vec<u32> = news(&a).iter().map(|n| n.slot).collect();
    assert!(slots.contains(&1), "b's news, sent while a was away: {slots:?}");
}

#[test]
fn a_seat_given_up_before_the_start_is_out_of_the_match() {
    let (mut w, a, b, _) = relay(DEFAULT_LIMITS);
    let g = game(1, false);
    w.req(&a, join(&g));
    w.req(&b, join(&g));
    w.req(&b, quit(1));
    w.req(&a, begin(1));
    assert_eq!(w.core.matches(), 1);
    w.req(&a, quit(1));
    assert_eq!((w.core.tickets(), w.core.matches()), (0, 0));
    // the last seat given up before any start: nothing is held
    let g = game(2, false);
    w.req(&a, join(&g));
    w.req(&a, quit(2));
    assert_eq!(w.core.tickets(), 0);
}

#[test]
fn spectators_join_before_and_under_way() {
    let (mut w, a, b, c) = relay(DEFAULT_LIMITS);
    let d = w.join(&id('d'));
    let g = game(1, true);
    w.req(&c, watch(&g));
    going(&mut w, &a, &b, true);
    w.req(&d, watch(&g));
    w.later(250.0);
    w.packet(&a, 1, &rid(1), &input(0, 0));
    w.packet(&b, 1, &rid(1), &input(1, 0));
    w.later(200.0);
    for p in [&c, &d] {
        assert!(p.f.packets().iter().any(|(_, from, _)| *from == rid(1)), "the match's streams");
    }
    // a match nobody may join under way
    let g = game(2, false);
    w.req(&a, join(&g));
    w.req(&a, begin(2));
    assert_eq!(w.refusal(&c, watch(&g)), "EOS_NotFound");
}

#[test]
fn spectators_reaching_the_relay_in_reverse_order_acknowledge_their_own_streams() {
    let (mut w, a, b, c) = relay(DEFAULT_LIMITS);
    let d = w.join(&id('d'));
    let g = game(1, true);
    // The lobby sent c index 0 and d index 1. Here d arrives first and gets seat 0.
    w.req(&d, watch(&g));
    w.req(&c, watch(&g));
    going(&mut w, &a, &b, true);
    let referee = rid(1);
    let ack = |watcher| WatchAck { watcher, acks: [ALL_TICKS; MAX_SLOTS] }.bytes(2);
    let (c_ack, d_ack) = (ack(0), ack(1));
    let mut tick = 0;
    let mut play = |both: bool| {
        let until = w.t + RESUME_MS + 500.0;
        while w.t < until {
            w.packet(&a, 1, &referee, &input(0, tick));
            w.packet(&b, 1, &referee, &input(1, tick));
            w.packet(&c, 1, &referee, &c_ack);
            if both {
                w.packet(&d, 1, &referee, &d_ack);
            }
            tick += 6;
            w.later(100.0);
        }
    };
    play(true);
    for p in [&c, &d] {
        assert!(!p.f.take().contains(&peer_closed(&referee)), "both spectators still answering");
        p.f.clear_packets();
    }
    play(false);
    assert!(c.f.npackets() > 0 && !c.f.take().contains(&peer_closed(&referee)));
    assert!(d.f.take().contains(&peer_closed(&referee)), "c's index 0 cannot keep d's seat 0 alive");
}

#[test]
fn matches_held_are_limited_and_let_go() {
    let (mut w, a, b, _) = relay(RelayLimits { matches: 2.0, ..DEFAULT_LIMITS });
    w.req(&a, join(&game(1, false)));
    w.req(&a, join(&game(2, false)));
    assert_eq!(w.refusal(&a, join(&game(3, false))), "EOS_LimitExceeded");
    // nobody starts them
    w.wait(UNBEGUN_MS + 1.0);
    w.core.expire(w.t);
    assert_eq!(w.core.tickets(), 0);
    w.req(&a, join(&game(3, false)));
    // (a player who leaves the relay gives its seats up)
    w.leave(&a);
    assert_eq!(w.core.tickets(), 0);
    w.req(&b, join(&game(4, false)));

    // (one that started ends in time, whatever its players do)
    let (mut w, a, b, _) = relay(DEFAULT_LIMITS);
    going(&mut w, &a, &b, false);
    w.wait(3.0 * 3_600_000.0);
    w.core.expire(w.t);
    assert_eq!(w.core.tickets(), 0);

    let (mut w, a, ..) = relay(RelayLimits { matches_per_address: 1.0, ..DEFAULT_LIMITS });
    w.req(&a, join(&game(1, false)));
    assert_eq!(w.refusal(&a, join(&game(2, false))), "EOS_LimitExceeded");
}
