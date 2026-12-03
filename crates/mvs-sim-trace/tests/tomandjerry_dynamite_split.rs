//! The DynamiteSplit perk, which no trace match runs: the aerial neutral's racket on the dynamite makes three splits.
//! Each is reflected by the racket inside its own spawn, which takes it out of SpawnedActors ahead of the next one's
//! NumberOfActorsAllowed (2), and flies in its launch direction (BPI_SetInitialMovement comes behind the overlap).

use std::sync::Arc;

use mvs_data::value::{Props, Value};
use mvs_sim::actors::ActorRef;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

const JUMP: InputState = InputState { jump: true, ..NO_INPUT };
const ATTACK: InputState = InputState { attack: true, ..NO_INPUT };

fn start(perks: &[&str]) -> Option<Harness> {
    let p = |c: &str, team: u8, perks: &[&str]| MatchPlayer {
        character: Some(c.to_owned()),
        team: Some(team),
        perks: perks.iter().map(|&s| s.to_owned()).collect(),
        ..MatchPlayer::default()
    };
    let players = vec![p("tomandjerry", 0, perks), p("shaggy", 1, &[])];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    steps(&mut h, NO_INPUT, 400);
    Some(h)
}

fn steps(h: &mut Harness, input: InputState, n: usize) {
    for _ in 0..n {
        h.step(&[input, NO_INPUT]);
    }
}

/// The velocities of the live splits, in the order they spawned.
fn splits(h: &mut Harness) -> Vec<(f32, f32)> {
    let cls = h.w.lit("CantSplitDynamite_SpawnedActor_C");
    h.w.actors.projectiles.iter().filter(|(_, p)| p.cls == cls && !p.dead).map(|(_, p)| (p.vx, p.vy)).collect()
}

/// The splits behind the aerial neutral's hit on a dynamite held by the racket, and the facing.
fn held_by_the_racket(h: &mut Harness, left: bool) -> (Vec<(f32, f32)>, f32) {
    let t = h.fighter(0);
    if left {
        steps(h, InputState { x: -1.0, ..NO_INPUT }, 6);
        steps(h, NO_INPUT, 30);
    }
    steps(h, JUMP, 9);
    steps(h, ATTACK, 1);
    steps(h, NO_INPUT, 6);
    let dynamite = h.w.lit("Dynamite_SpawnedActor_C");
    let mut id = None;
    for _ in 0..60 {
        let b = &h.w.fighter(t).body;
        let (x, y, facing) = (b.x + b.facing_dir * 120.0, b.y + 60.0, b.facing_dir);
        let held = *id.get_or_insert_with(|| {
            let up = [Some(0.0), Some(0.0), Some(1.0)];
            comp_spawn_projectile(&mut h.w, t, dynamite, x, y, up, 250.0, 3000.0, None).expect("a dynamite spawns")
        });
        if let Some(p) = h.w.actors.projectiles.get_mut(held) {
            (p.x, p.y, p.vx, p.vy) = (x, y, 0.0, 10.0);
        }
        steps(h, NO_INPUT, 1);
        let v = splits(h);
        if !v.is_empty() {
            return (v, facing);
        }
    }
    (Vec::new(), 0.0)
}

/// The three directions, 30 degrees apart: up, down, and the dynamite's own between them.
fn assert_fan(v: &[(f32, f32)], facing: f32) {
    assert_eq!(v.len(), 3, "three splits live: {v:?}");
    assert!(v.iter().all(|s| s.0 * facing > 0.0), "all forward: {v:?}");
    let deg = |s: (f32, f32)| s.1.atan2(s.0 * facing).to_degrees();
    let (up, down, mid) = (deg(v[0]), deg(v[1]), deg(v[2]));
    // (a tick of gravity bends each a little)
    assert!((up - mid - 30.0).abs() < 1.5 && (mid - down - 30.0).abs() < 1.5, "the fan: {up} {mid} {down}");
}

#[test]
fn the_racket_splits_the_dynamite_in_three() {
    for left in [false, true] {
        let Some(mut h) = start(&["Perk_TomAndJerry_DynamiteSplit"]) else { return };
        let (v, facing) = held_by_the_racket(&mut h, left);
        assert_eq!(facing < 0.0, left, "the facing asked for");
        assert_fan(&v, facing);
        // They go on as three: no second hit of the racket bends them together.
        steps(&mut h, NO_INPUT, 8);
        assert_eq!(splits(&mut h).len(), 3, "three still fly");
    }
}

#[test]
fn no_split_without_the_perk() {
    let Some(mut h) = start(&[]) else { return };
    assert!(held_by_the_racket(&mut h, false).0.is_empty(), "no split");
}

/// The player's own inputs: the down special in the air, then the aerial neutral.
#[test]
fn the_down_special_into_the_aerial_neutral_splits_in_three() {
    let Some(mut h) = start(&["Perk_TomAndJerry_DynamiteSplit"]) else { return };
    let t = h.fighter(0);
    steps(&mut h, JUMP, 10);
    steps(&mut h, InputState { y: -1.0, special: true, ..NO_INPUT }, 1);
    steps(&mut h, NO_INPUT, 12);
    for k in 0..90 {
        steps(&mut h, if k % 4 == 0 && k < 24 { ATTACK } else { NO_INPUT }, 1);
        let v = splits(&mut h);
        if !v.is_empty() {
            assert_fan(&v, h.w.fighter(t).body.facing_dir);
            return;
        }
    }
    panic!("the racket met no dynamite");
}

/// A dynamite launched straight up at the racket by a request served in the step `after` steps behind the one whose
/// mesh tick turns the racket on: its X velocity behind that step, and that it is out of SpawnedActors.
fn requested_at_the_racket(after: usize) -> Option<(f32, bool)> {
    let swing = |n: usize| -> Option<Harness> {
        let mut h = start(&[])?;
        steps(&mut h, JUMP, 9);
        steps(&mut h, ATTACK, 1);
        steps(&mut h, NO_INPUT, n);
        Some(h)
    };
    let mut h = swing(0)?;
    let t = h.fighter(0);
    let mut on = 0;
    while h.w.fighter(t).montages.active_hits.is_empty() {
        steps(&mut h, NO_INPUT, 1);
        on += 1;
        assert!(on < 60, "the racket turns on");
    }
    let mut h = swing(on - 1 + after)?;
    let t = h.fighter(0);
    assert_eq!(h.w.fighter(t).montages.active_hits.is_empty(), after == 0, "the racket's step");
    let cls = h.w.lit("Dynamite_SpawnedActor_C");
    let b = &h.w.fighter(t).body;
    let at = V2 { x: b.x + b.facing_dir * 120.0, y: b.y + 60.0 };
    let mut dir = Props::new();
    for (k, v) in [("X", 0.0), ("Y", 0.0), ("Z", 1.0)] {
        dir.insert(k.to_owned(), Value::Num(v));
    }
    let mut props = Props::new();
    props.insert("InitialMovementDirection".to_owned(), Value::Obj(dir));
    props.insert("InitialSpeed".to_owned(), Value::Num(250.0));
    props.insert("MaxSpeed".to_owned(), Value::Num(3000.0));
    let attack_id = h.w.fighter(t).decay.attack_count;
    h.w.fighter_mut(t).requests.spawn_requests.push(SpawnRequest {
        cls,
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id,
        foreign: Foreign::None,
        copy: Some(Some(at)),
        charge: None,
        aim: None,
        props: Some(Arc::new(props)),
        instigator: None,
        origin: None,
    });
    steps(&mut h, NO_INPUT, 1);
    let (id, vx) = h.w.actors.projectiles.iter().find(|(_, p)| p.cls == cls && !p.dead).map(|(id, p)| (id, p.vx))?;
    Some((vx, !h.w.fighter(t).items.spawned_actors.contains(&ActorRef::Projectile(id))))
}

/// A racket on before the step meets the dynamite inside its spawn: BPI_SetInitialMovement comes behind the reflect.
#[test]
fn a_box_on_before_the_spawn_leaves_the_launch() {
    if start(&[]).is_none() {
        return;
    }
    let (vx, unlisted) = requested_at_the_racket(1).expect("a dynamite");
    assert!(unlisted, "reflected");
    assert!(vx.abs() < 1.0, "it flies as launched: {vx}");
}

/// A racket off at the spawn meets the dynamite at the mesh's overlap update, behind BPI_SetInitialMovement.
#[test]
fn a_box_begun_behind_the_spawn_keeps_its_reflect() {
    if start(&[]).is_none() {
        return;
    }
    let (vx, unlisted) = requested_at_the_racket(0).expect("a dynamite");
    assert!(unlisted, "reflected");
    assert!(vx.abs() > 100.0, "the reflect's velocity stays: {vx}");
}
