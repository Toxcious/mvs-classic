//! Deliberately extreme mechanics. Exercise loops, real branch entry, quota and replay.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{self, Definition, debug},
    setup::MatchPlayer,
    state::hash_of,
    world::{blast, reset},
};
use std::time::Instant;

const ID: &str = "mod.example.stress";
const MOVES: &str = include_str!("../../../examples/lab-fighters/stress/moves/main.toml");
const ATTACK: InputState = InputState { attack: true, ..mvs_sim::input::NO_INPUT };

fn build(n: usize) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let players = (0..n).map(|_| MatchPlayer { character: Some(ID.into()), ..Default::default() }).collect();
    let setup = MatchSetup { players, friendly_fire: true, ..Default::default() };
    let def = Definition::new(ID, Default::default()).unwrap().with_moves(MOVES).unwrap();
    let mut w = package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        w.step(&vec![InputState::default(); n]);
    }
    for (i, f) in w.players.clone().into_iter().enumerate() {
        let b = &mut w.fighter_mut(f).body;
        b.x = if i == 0 { 0. } else { 200. };
        b.prev_x = b.x;
        b.facing_dir = if i == 0 { 1. } else { -1. };
    }
    w
}
fn count(w: &World) -> usize {
    w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count()
}
fn active(w: &World) -> &str {
    w.fighter(w.players[0]).montages.montage.as_ref().map_or("", |m| w.names.str(m.montage.name))
}
#[test]
#[ignore = "needs MVS_STORE"]
fn unlimited_flight() {
    let mut w = build(1);
    let me = w.players[0];
    let mut copy = w.clone();
    let mut dropped = 0;
    for tick in 0..240 {
        copy.clone_from(&w);
        let input = [if tick == 0 {
            InputState { special: true, ..Default::default() }
        } else if tick >= 8 {
            ATTACK
        } else {
            InputState::default()
        }];
        let log = debug::step(&mut w, &input, me);
        dropped += log.iter().filter(|e| matches!(e, debug::Event::Dropped { .. })).count();
        copy.step(&input);
        assert_eq!(hash_of(&copy), hash_of(&w));
        if tick == 6 {
            assert!(active(&w).ends_with(".Liftoff"));
        }
        if tick >= 20 {
            assert!(active(&w).ends_with(".Cloud"), "tick {tick} {}", active(&w));
            assert!(w.fighter(me).moves.flying, "tick {tick}");
        }
        assert!(count(&w) <= package::LIVE_ACTORS);
    }
    assert!(dropped > 0);
    let mut timed = w.clone();
    let now = Instant::now();
    for _ in 0..3600 {
        timed.step(&[ATTACK]);
    }
    let elapsed = now.elapsed() / 3600;
    assert!(timed.fighter(me).moves.flying);
    let now = Instant::now();
    for _ in 0..1000 {
        copy.clone_from(&timed);
        std::hint::black_box(&copy);
    }
    println!("Cloud: step {elapsed:?}, snapshot {:?}, live {}, dropped {dropped}", now.elapsed() / 1000, count(&timed));
    let mut ko = w.clone();
    ko.fighter_mut(me).body.x = 100000.;
    blast::check_blast(&mut ko, me);
    ko.step(&[InputState::default()]);
    assert!(!ko.fighter(me).moves.flying);
    assert_eq!(count(&ko), 0);
    let mut fresh = w.clone();
    reset::reset(&mut fresh);
    assert!(!fresh.fighter(me).moves.flying);
    assert_eq!(count(&fresh), 0);
    for _ in 0..180 {
        w.step(&[InputState::default()]);
    }
    assert!(!w.fighter(me).moves.flying);
    assert_eq!(count(&w), 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn minute_loop() {
    let mut w = build(2);
    let enemy = w.players[1];
    let inputs = [ATTACK, InputState::default()];
    for _ in 0..3590 {
        w.step(&inputs);
    }
    assert!(active(&w).ends_with(".Minute"));
    assert_eq!(w.fighter(enemy).stats.damage, 0.);
    let mut before = w.clone();
    for _ in 0..100 {
        w.step(&inputs);
        before.step(&inputs);
        assert_eq!(hash_of(&w), hash_of(&before));
        if w.fighter(enemy).life.dead > 0. {
            return;
        }
    }
    panic!("timed loop did not finish in a knockout");
}
