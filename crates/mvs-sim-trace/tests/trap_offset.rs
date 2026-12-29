//! HarleyJackInTheBox keeps its spawn yaw when Harley turns. The timer scans from the actor.

use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::harley::actors::{JackBox, receive_any_damage};
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::registry::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::spawn_world_actor;
use mvs_sim::{Real, World};
use mvs_sim_trace::harness;

fn jack(w: &mut World, id: ActorId) -> &mut JackBox {
    let WorldActorState::JackBox(j) = &mut w.actors.actors.get_mut(id).expect("the box").state else {
        panic!("expected Harley's box")
    };
    j
}

fn step_box(w: &mut World, id: ActorId) {
    let ActorHooks::World(hooks) = actor_entry(w, ActorRef::Actor(id)).expect("the box entry").hooks else {
        panic!("expected a world actor")
    };
    (hooks.step.expect("the box tick"))(w, id);
}

fn scene() -> Option<harness::Harness> {
    let player = |c: &str, t| MatchPlayer { character: Some(c.to_owned()), team: Some(t), ..MatchPlayer::default() };
    let players = vec![player("harley", 0), player("shaggy", 1)];
    let mut h = harness::fresh(&MatchSetup { players, ..Default::default() }, 1)?;
    for _ in 0..40 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

fn armed_box(h: &harness::Harness, facing: Real) -> (World, ActorId) {
    let owner = h.fighter(0);
    let r = SpawnRequest {
        cls: h.w.lit("HarleyJackInTheBox_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: h.w.fighter(owner).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Default::default()),
        instigator: None,
        origin: None,
    };
    let mut w = h.w.clone();
    w.fighter_mut(owner).body.facing_dir = facing;
    let id = spawn_world_actor(&mut w, owner, &r).expect("Harley's box spawns");
    let body = &mut w.fighter_mut(owner).body;
    (body.x, body.facing_dir) = (-800.0, -facing);
    let j = jack(&mut w, id);
    (j.x, j.y, j.active) = (0.0, 500.0, true);
    (w, id)
}

// At 150 above the components, idle Shaggy's hurt shapes meet a detector centered about 266 away
// and a blast about 422 away. The 30.5 forward offset puts him inside in front and outside behind.
// His movement capsule is clear of both shapes. Run just the actor so his pose stays fixed.
fn check(distance: Real, blast: bool) {
    let Some(h) = scene() else { return };
    let target = h.fighter(1);
    let idle = h.w.lit("Shaggy_Idle");
    for facing in [-1.0, 1.0] {
        let (armed, id) = armed_box(&h, facing);
        for front in [true, false] {
            let mut w = armed.clone();
            let side = if front { facing } else { -facing };
            let f = w.fighter_mut(target);
            (f.body.x, f.body.y, f.body.facing_dir) = (side * distance, 690.6, -side);
            (f.anim.anim, f.anim.anim_time) = (idle, 0.0);
            if blast {
                receive_any_damage(&mut w, id);
                assert!(jack(&mut w, id).exploded);
                assert_eq!(w.fighter(target).stats.damage > 0.0, front, "blast facing {facing}, front {front}");
            } else {
                step_box(&mut w, id);
                assert_eq!(jack(&mut w, id).exploded, front, "detector facing {facing}, front {front}");
            }
        }
    }
}

#[test]
fn the_detector_is_forward_of_the_trap() {
    check(266.0, false);
}

#[test]
fn the_explosion_is_forward_of_the_trap() {
    check(422.0, true);
}

#[test]
fn the_delayed_scan_uses_the_trap_root() {
    let Some(h) = scene() else { return };
    let target = h.fighter(1);
    // ScanForEnemyFighters @9359 queries Pawn at the actor transform. Isolate Shaggy's capsule.
    // The reach is 125 + 74. At -185 he is 215.5 from the detector but within reach of the root.
    for (x, expected) in [(-185.0, true), (-215.0, false)] {
        let (mut w, id) = armed_box(&h, 1.0);
        let hurt = w.lit("HurtBox");
        mvs_sim::fighter::update_hurt_boxes(&mut w, target, &[hurt], false);
        let body = &mut w.fighter_mut(target).body;
        (body.x, body.y) = (x, 500.0);
        step_box(&mut w, id);
        let j = jack(&mut w, id);
        assert!(!j.exploded && j.inside.is_empty(), "unexpected detector contact at {x}");
        j.scan_at = 2.0;
        step_box(&mut w, id);
        assert_eq!(jack(&mut w, id).exploded, expected, "timer scan at {x}");
    }
}
