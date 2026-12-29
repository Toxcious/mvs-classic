//! Read the base and the target attack entirely from the test player's import.
#![cfg(feature = "custom-fighters")]
use mvs_data::GameData;
use mvs_sim::{
    InputState, MatchSetup, World,
    fighter::{anim, control, match_side},
    input::{Btn, Dir},
    package::{self, Definition, Profile, roster_key},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
};
use serde_json::{Value, json};
use std::sync::Arc;

const ID: &str = "mod.test.alternate";
const OTHER: &str = "mod.test.other";

fn definition(id: &str, variant: Value) -> Definition {
    Definition::new(id, Profile::default()).unwrap().with_variant(serde_json::from_value(variant).unwrap()).unwrap()
}

fn setup(a: &str, b: &str) -> MatchSetup {
    MatchSetup {
        players: [a, b].map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).to_vec(),
        ..Default::default()
    }
}

fn data(base: &str) -> GameData {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    GameData::load(&store, &[base], "trainingroomsmall").unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn empty_variant_preserves_native_state_perks_and_rollback() {
    for base in ["shaggy", "tomandjerry", "irongiant"] {
        let data = data(base);
        let mut picks = setup(base, base);
        if base == "shaggy" {
            picks.players[0].perks.push("Perk_Shaggy_DyingRage".into());
        }
        let mut original = World::new(Arc::new(data.clone()), 7, &picks).unwrap();
        let def = definition(ID, json!({"base":base}));
        picks.players[0].character = Some(ID.into());
        if let Some(first) = picks.players[0].perks.first_mut() {
            *first = format!("{ID}#{first}");
        }
        let mut w = package::lab_world(data, 7, &picks, &[def]).unwrap();
        let f = w.players[0];
        assert_eq!(roster_key(&w, f), ID);
        assert_eq!(roster_key(&w, w.players[1]), base);
        assert_eq!(w.names.str(w.fighter(f).ch), base);
        assert!(std::ptr::eq(w.fighter(f).hooks.char, original.fighter(original.players[0]).hooks.char));
        assert_eq!(w.fighter(f).hooks.pickup.is_some(), original.fighter(original.players[0]).hooks.pickup.is_some());
        assert_eq!(w.fixed.perks, original.fixed.perks);
        if base == "irongiant" {
            assert!(w.fighter(f).hooks.pickup.is_some());
        }
        if base == "shaggy" {
            let buff = w.lit("Buff_Shaggy_DyingRage_C");
            assert!(mvs_sim::combat::buffs::buff_of(&w, f, buff).is_some());
            assert!(mvs_sim::combat::buffs::buff_of(&w, w.players[1], buff).is_none());
        }
        let mut replay = w.clone();
        let mut spawned = false;
        for tick in 0..250 {
            let input = if base == "tomandjerry" && (100..=110).contains(&tick) {
                InputState {
                    jump: tick < 110,
                    special: tick == 110,
                    y: if tick == 110 { -1. } else { 0. },
                    ..Default::default()
                }
            } else {
                InputState {
                    x: if tick < 30 { 1. } else { 0. },
                    jump: tick == 30,
                    attack: matches!(tick, 38 | 108 | 123),
                    item: tick == 145,
                    special: tick == 175,
                    ..Default::default()
                }
            };
            for world in [&mut original, &mut w, &mut replay] {
                world.step(&[input, InputState::default()]);
            }
            assert_eq!(hash_of(&w), hash_of(&original), "{base} tick {tick}");
            assert_eq!(hash_of(&w), hash_of(&replay), "{base} replay tick {tick}");
            spawned |= w.actors.projectiles.iter().any(|(_, p)| p.owner == Some(f));
        }
        if base == "tomandjerry" {
            assert!(spawned);
        }
    }
}

fn attack(w: &mut World, slot: usize, d: Dir) -> String {
    let f = w.players[slot];
    let picked = control::pick_attack(w, f, Btn::Attack, d, d, None).unwrap();
    w.names.str(picked.montage).to_owned()
}

fn ready(mut w: World) -> World {
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    w
}

fn strike(w: &mut World, slot: usize) -> f32 {
    let a = w.players[slot];
    let b = w.players[1 - slot];
    for tick in 0..60 {
        let body = &w.fighter(a).body;
        w.fighter_mut(b).body.x = body.x + 70.0 * body.facing_dir;
        let mut input = [InputState::default(); 2];
        input[slot].attack = tick < 2;
        w.step(&input);
        if w.fighter(b).stats.damage > 0.0 {
            return w.fighter(b).stats.damage;
        }
    }
    panic!("attack made no contact");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn variant_hit_changes_real_contact_only_for_its_slot_and_move() {
    let base = "shaggy";
    let data = data(base);
    let mut original = ready(World::new(Arc::new(data.clone()), 7, &setup(base, base)).unwrap());
    let montage = attack(&mut original, 0, Dir::Neutral);
    let other = attack(&mut original, 0, Dir::Up);
    let def = definition(ID, json!({"base":base,"hits":[{"montage":montage,"damage":47}]}));
    let second =
        definition(OTHER, json!({"base":base,"attacks":[{"button":"attack","direction":"neutral","use":"up"}]}));
    let build =
        |b: &str| ready(package::lab_world(data.clone(), 7, &setup(ID, b), &[def.clone(), second.clone()]).unwrap());
    let mut pair = build(OTHER);
    assert_eq!(attack(&mut pair, 0, Dir::Neutral), montage);
    assert_eq!(attack(&mut pair, 0, Dir::Up), other);
    assert_eq!(attack(&mut pair, 1, Dir::Neutral), other);
    let mut w = build(base);
    assert_eq!(strike(&mut w.clone(), 1), strike(&mut original.clone(), 1));
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let damage = strike(&mut w, 0);
    assert!(damage > strike(&mut original, 0));
    let mut replay = w.clone();
    assert!(ring.load(0, &mut replay));
    assert_eq!(strike(&mut replay, 0), damage);
    assert_eq!(hash_of(&w), hash_of(&replay));
    for world in [&mut w, &mut replay] {
        let f = world.players[0];
        anim::stop_montage(world, f, Some(0.), None);
        match_side::reset_for_respawn(world, f);
        assert_eq!(roster_key(world, f), ID);
        assert!(world.fighter(f).montages.active_hits.is_empty());
        world.step(&[InputState::default(); 2]);
    }
    assert_eq!(hash_of(&w), hash_of(&replay));
    let bad = definition(ID, json!({"base":base,"hits":[{"montage":montage,"hit":65535,"damage":3}]}));
    let why = package::lab_world(data, 7, &setup(ID, base), &[bad]).err().unwrap();
    assert!(why.contains("variant.hits[0].hit"), "{why}");
}
