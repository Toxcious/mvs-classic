//! A guest and the full fighter's own hooks and pose layers share a rollback snapshot.
#![cfg(feature = "package-parity")]

use mvs_data::GameData;
use mvs_sim::{
    InputState, MatchSetup, World,
    combat::defense::enable_rage,
    fighter,
    input::NO_INPUT,
    package::{self, Definition, script},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
    world::{blast, flow, reset},
};
use serde_json::json;

const ID: &str = "mod.test.motion";
const GROUND: &str = "Shaggy_Heavy_D_Montage";
const UP: &str = "Shaggy_Heavy_U_Montage";
const AIR: &str = "Shaggy_Air_DownSpike_Montage";
const ITEM: InputState = InputState { item: true, ..NO_INPUT };
const WORDS: usize = 26;

// Words 0..=8 deliberately overlap the indices of the host's private slots.
// Count control, starts, ends, hits given and taken. Record the observed active
// move, both signal IDs and a marker committed only on an accepted start.
// Three separate records capture contact, actual damage and outcome.
fn guest() -> Vec<u8> {
    wat::parse_str(
        r#"(module
        (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "start_move" (func $start (param i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (memory (export "memory") 1 1)
        (func $count (param $i i32)
          (call $write (local.get $i) (i32.add (call $read (local.get $i)) (i32.const 1))))
        (func (export "before_control")
          (call $count (i32.const 0))
          (if (i32.eq (call $input (i32.const 5)) (i32.const 2))
            (then (call $write (i32.const 5) (i32.const 2))))
          (if (call $pressed (i32.const 4)) (then
            (call $write (i32.const 8) (i32.const 73))
            (call $consume (i32.const 4))
            (call $start (i32.const 2)))))
        (func (export "on_signal") (param $kind i32) (param $id i32)
          (if (i32.le_u (local.get $kind) (i32.const 1)) (then
            (call $count (i32.add (i32.const 1) (local.get $kind)))
            (call $write (i32.add (i32.const 6) (local.get $kind)) (local.get $id)))))
        (func $record (param $i i32)
          (call $write (local.get $i) (call $event (i32.const 2)))
          (call $write (i32.add (local.get $i) (i32.const 1)) (call $event (i32.const 3)))
          (call $write (i32.add (local.get $i) (i32.const 2)) (call $event (i32.const 4)))
          (call $write (i32.add (local.get $i) (i32.const 3)) (call $event (i32.const 5)))
          (call $write (i32.add (local.get $i) (i32.const 4)) (call $event (i32.const 6))))
        (func (export "contact") (param i32 i32 f32) (call $record (i32.const 9)))
        (func (export "hit_given") (param f32)
          (call $count (i32.const 3)) (call $record (i32.const 14)))
        (func (export "hit_taken") (param f32)
          (call $count (i32.const 4)) (call $record (i32.const 14)))
        (func (export "outcome") (param i32 i32)
          (call $record (i32.const 19))
          (call $write (i32.const 24) (local.get 0))
          (call $write (i32.const 25) (local.get 1))))"#,
    )
    .unwrap()
}

fn config(moves: &[&str], reset: &str) -> script::Config {
    let mut fields = json!({"abi":1,"words":WORDS,"reset":reset});
    if !moves.is_empty() {
        fields["moves"] = json!(moves);
    }
    serde_json::from_value(fields).unwrap()
}

fn reference() -> (GameData, Definition) {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (json, samples) = package::reference_source(&data.chars["shaggy"]);
    let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    (data, def)
}

fn step(w: &mut World, input: InputState) {
    w.step(&[input, NO_INPUT]);
    w.events.clear();
}

fn world(data: GameData, def: Definition) -> World {
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let mut w = package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        step(&mut w, NO_INPUT);
    }
    w
}

fn words(w: &World, i: usize) -> &[i32] {
    let r = script::inspect(w, w.players[i]).unwrap();
    assert!(!r.disabled && r.strikes == 0, "{:?}", r.notice);
    r.words
}

// Restore each tick, including the first snapshot with a queued start signal.
fn replay(w: &mut World, ticks: u32, input: impl Fn(u32) -> InputState, mut observe: impl FnMut(&World, InputState)) {
    let mut direct = w.clone();
    let mut ring = SnapshotRing::new(1, w);
    for tick in 0..ticks {
        let edge = input(tick);
        ring.save(tick, w);
        step(&mut direct, edge);
        step(w, edge);
        assert!(ring.load(tick, w));
        step(w, edge);
        assert_eq!(hash_of(w), hash_of(&direct), "tick {tick}");
        for i in 0..2 {
            assert_eq!(words(w, i), words(&direct, i));
            let f = w.players[i];
            assert_eq!(package::pose_layers(w, f), package::pose_layers(&direct, f));
        }
        observe(w, edge);
    }
}

// Read the notify from the hitbox that registered the victim. The action
// comes from the explicit script order, the cast from the original start.
fn check_impact(w: &World, cast: i32) {
    let owner = w.fighter(w.players[0]);
    let victim = w.fighter(w.players[1]);
    let hit = owner.montages.active_hits.values().find(|h| h.hit_set.contains(&victim.id)).unwrap();
    assert_eq!(w.names.str(hit.n.montage), GROUND);
    let expected = [owner.id, 1, 2, hit.n.index.cast_signed(), cast];
    for (i, defending) in [(0, 0), (1, 1)] {
        let record = words(w, i);
        assert_eq!(&record[9..14], &expected, "contact {i}");
        assert_eq!(&record[14..19], &expected, "damage {i}");
        assert_eq!(&record[19..24], &expected, "outcome {i}");
        assert_eq!(&record[24..], &[defending, 1]);
    }
}

fn respawn(w: &mut World) {
    let f = w.players[0];
    w.fighter_mut(f).body.x = 100000.;
    blast::check_blast(w, f);
    assert!(w.fighter(f).life.dead > 0.);
    flow::respawn(w, f);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn ordered_attack_binding_delivers_signals_and_hits_across_rewind() {
    let (data, def) = reference();
    let def = def.with_script(config(&[AIR, UP, GROUND], "stock"), &guest()).unwrap();
    let mut w = world(data, def);
    for (i, x) in [0., 115.].into_iter().enumerate() {
        let f = w.players[i];
        let b = &mut w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = if i == 0 { 1. } else { -1. };
    }
    let f = w.players[0];
    replay(&mut w, 1, |_| ITEM, |_, _| {});
    let m = w.fighter(f).montages.montage.as_ref().unwrap();
    let cast = m.montage.uid.cast_signed();
    assert_eq!(w.names.str(m.montage.name), GROUND);
    assert_eq!(words(&w, 0)[8], 73);
    assert!(w.fighter(f).controls.prev.item);
    let mut damage = 0.;
    replay(
        &mut w,
        150,
        |_| NO_INPUT,
        |w, _| {
            let dealt = w.fighter(w.players[1]).stats.damage;
            if dealt > damage {
                check_impact(w, cast);
                damage = dealt;
            }
        },
    );
    let a = words(&w, 0);
    let b = words(&w, 1);
    assert_eq!(&a[1..3], &[1, 1]);
    assert_eq!(&a[5..9], &[2, 2, 2, 73]);
    assert!(a[3] > 0 && damage > 0.);
    assert_eq!(a[3], b[4]);
    assert_eq!(&b[1..4], &[0; 3]);
    assert_eq!(&b[5..9], &[0; 4]);
    respawn(&mut w);
    assert_eq!(words(&w, 0), &[0; WORDS]);
    assert!(words(&w, 1)[4] > 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn guest_without_bindings_preserves_motion_and_layers_until_match_reset() {
    let (data, def) = reference();
    let mut plain = world(data.clone(), def.clone());
    let mut w = world(data, def.with_script(config(&[], "match"), &guest()).unwrap());
    for world in [&mut w, &mut plain] {
        let f = world.players[0];
        assert!(fighter::has_equipped(world, f, world.lit("rockmesh")));
        enable_rage(world, f, false);
    }
    let f = w.players[0];
    let mut airborne = false;
    let mut visible = false;
    replay(
        &mut w,
        60,
        |tick| InputState { jump: tick == 6, ..NO_INPUT },
        |w, input| {
            step(&mut plain, input);
            let layers = package::pose_layers(w, f).unwrap();
            assert_eq!(Some(layers), package::pose_layers(&plain, plain.players[0]));
            assert_eq!(w.fighter(f).body.y, plain.fighter(plain.players[0]).body.y);
            airborne |= layers.ground_weight == 0.;
            visible |= layers.additive.is_some() && layers.clock > 0.;
        },
    );
    assert!(airborne && visible);
    let before = words(&w, 0).to_vec();
    assert!(before[0] > 0);
    respawn(&mut w);
    assert_eq!(words(&w, 0), before);
    reset::reset(&mut w);
    assert_eq!(words(&w, 0), &[0; WORDS]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reject_ambiguous_names_and_wrong_air_state() {
    let (data, def) = reference();
    let wasm = guest();
    for (name, reason) in [
        ("Absent", "no local attack row"),
        (GROUND, "duplicate montage"),
        ("Shaggy_NeutralAttack1_Montage", "ambiguous montage"),
        ("Shaggy_TeleportAlly_Montage", "ambiguous montage"),
    ] {
        let why = def.clone().with_script(config(&[GROUND, name], "stock"), &wasm).unwrap_err();
        assert!(why.contains("script.moves[1]") && why.contains(reason) && why.contains(name), "{why}");
    }
    let cfg = config(&[GROUND, UP, AIR], "stock");
    assert!(def.clone().with_script(cfg.clone(), b"broken guest").is_err());
    let def = def.with_script(cfg.clone(), &wasm).unwrap();
    assert!(def.clone().with_script(cfg, &wasm).is_err());
    let mut w = world(data, def);
    let before = words(&w, 0).to_vec();
    step(&mut w, ITEM);
    let r = script::inspect(&w, w.players[0]).unwrap();
    assert!(r.notice.is_some_and(|s| s.contains("requires air")), "{:?}", r.notice);
    assert_eq!(words(&w, 0), before);
}
