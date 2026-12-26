//! Preflight for move parity. The idle pose participates in combat before any attack input.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    combat::boxes::{WorldSphere, first_hurt},
    fighter::anim::box_pose::sample_boxes,
    package::{Definition, Profile, lab_world},
    setup::MatchPlayer,
};

// Probe in fighter-local space so movement and spawn side cannot explain a difference.
fn contacts(w: &World) -> Vec<bool> {
    let id = w.players[0];
    let mut pose = Vec::new();
    assert!(sample_boxes(w, id, &mut pose));
    grid(w, id, &pose)
}

fn grid(w: &World, id: mvs_sim::fighter::FighterId, pose: &[f32]) -> Vec<bool> {
    let f = w.fighter(id);
    let sampler = &w.fixed.samplers[&f.ch];
    let mut hits = Vec::new();
    for y in -50_i16..=50 {
        for x in -40_i16..=40 {
            let s = WorldSphere { x: f32::from(x * 5), y: f32::from(y * 5), r: 5., ..Default::default() };
            hits.push(first_hurt(sampler, &s, pose, 0., 0., 1., None, Some(&f.hit.hurt_off)) >= 0.);
        }
    }
    hits
}

fn idle(mut w: World) -> Vec<Vec<bool>> {
    let input = [InputState::default(); 2];
    for _ in 0..120 {
        w.step(&input);
    }
    let mut replay = w.clone();
    let initial = w.fighter(w.players[0]).anim.anim;
    let mut initial_ticks = 0;
    let mut frames = Vec::new();
    for _ in 0..120 {
        w.step(&input);
        replay.step(&input);
        let sample = contacts(&w);
        if frames.len() == initial_ticks && w.fighter(w.players[0]).anim.anim == initial {
            initial_ticks += 1;
        }
        assert_eq!(sample, contacts(&replay));
        frames.push(sample);
    }
    let f = w.fighter(w.players[0]);
    eprintln!(
        "{} hurt shapes {}, first {initial_ticks} ticks in {} with {} varying locations, last clip {}",
        w.names.str(f.ch),
        w.fixed.samplers[&f.ch].hurt.len(),
        w.names.str(initial),
        varying(&frames[..initial_ticks]),
        w.names.str(f.anim.anim)
    );
    frames
}

fn varying(frames: &[Vec<bool>]) -> usize {
    let Some(first) = frames.first() else { return 0 };
    (0..first.len()).filter(|&i| frames.iter().any(|frame| frame[i] != first[i])).count()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn idle_contact_requires_a_time_varying_pose() {
    const ID: &str = "mod.test.capsule";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let d = &data.chars["shaggy"].def;
    let profile = Profile {
        radius: d.cap_radius,
        half_height: d.cap_half,
        // This control never crouches. The native crouch is shorter than its radius.
        crouched_half: d.cap_radius,
        inset: d.cap_radius - d.inner_cap_radius,
        ..Default::default()
    };
    let setup = |key: &str| MatchSetup {
        players: [key, "shaggy"].map(|k| MatchPlayer { character: Some(k.into()), ..Default::default() }).to_vec(),
        ..Default::default()
    };
    let native = idle(World::new(data.clone().into(), 7, &setup("shaggy")).unwrap());
    let control = idle(lab_world(data, 7, &setup(ID), &[Definition::new(ID, profile).unwrap()]).unwrap());
    let changes = varying(&native);
    let capsule_changes = varying(&control);
    let mismatches = native.iter().flatten().zip(control.iter().flatten()).filter(|(a, b)| a != b).count();
    eprintln!(
        "{changes} varying locations versus {capsule_changes} on the capsule, {mismatches} mismatches in {} probes",
        native.len() * native[0].len()
    );
    // Interpolating identical capsule endpoints can still change a tangent contact by one float step.
    assert!(changes > capsule_changes);
}

// Keep both fighters, all moves and every pose intact. Remove only the voice table
// after binding so even the interned names and the initial state are identical.
#[test]
#[ignore = "needs MVS_STORE"]
fn intro_voice_selection_affects_hit_geometry() {
    use mvs_sim::fighter::anim::set_hit_react_info;
    use std::sync::Arc;

    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let setup = MatchSetup {
        flow: true,
        players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let mut native = World::new(data.into(), 5, &setup).unwrap();
    let mut silent = native.clone();
    let chars = &mut Arc::make_mut(&mut silent.data).chars;
    assert!(Arc::make_mut(chars.get_mut("shaggy").unwrap()).fighter.vo.take().is_some());
    let input = [InputState::default(); 2];
    for tick in 1..=600 {
        native.step(&input);
        silent.step(&input);
        for (slot, &id) in native.players.iter().enumerate() {
            let a = native.fighter(id);
            let b = silent.fighter(id);
            if a.rng == b.rng {
                continue;
            }
            eprintln!(
                "step {tick}, slot {slot}, RNG {} vs {}, speakers {} vs {}",
                a.rng.s, b.rng.s, native.flow.vo_shared.speakers, silent.flow.vo_shared.speakers
            );
            assert!(a.vo.vo_speaking && !b.vo.vo_speaking);
            // Probe one neutral reaction directly, outside the still-playing intro.
            let probe = |world: &mut World| {
                set_hit_react_info(world, id, 100., 0., true);
                mvs_sim::fighter::anim::machines::hit_pose(world, id);
                let clip = world.fighter(id).anim.loco_anim;
                let mut pose = Vec::new();
                assert!(mvs_sim::fighter::anim::box_pose::pose_boxes(world, id, clip, 0., &mut pose));
                (world.fighter(id).react.hit_react_int, grid(world, id, &pose))
            };
            let (x, left) = probe(&mut native.clone());
            let (y, right) = probe(&mut silent);
            let changed = left.iter().zip(&right).filter(|(l, r)| l != r).count();
            eprintln!("reaction {x} vs {y}, {changed} of {} local contacts differ", left.len());
            assert_ne!(x, y);
            assert!(changed > 0);
            return;
        }
    }
    panic!("expected the intro to draw from the fighter's random stream");
}
