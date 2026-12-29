//! HarleyJackInTheBox receives HitBox overlaps from hurtboxes. BaseFighter's construction script
//! @498–669, @1639 makes the movement capsule ignore that channel even while the hurtboxes are off.

use mvs_sim::World;
use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::harley::actors::JackBox;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::{FighterId, update_hurt_boxes};
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::registry::ActorHooks;
use mvs_sim::registry::entries::WorldActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::capsules_in_sphere;
use mvs_sim::world::spawning::spawn_world_actor;
use mvs_sim_trace::harness;

fn jack(w: &mut World, id: ActorId) -> &mut JackBox {
    let WorldActorState::JackBox(j) = &mut w.actors.actors.get_mut(id).expect("the trap").state else {
        panic!("expected Harley's box")
    };
    j
}

fn hooks(w: &World, id: ActorId) -> WorldActorHooks {
    let ActorHooks::World(hooks) = actor_entry(w, ActorRef::Actor(id)).expect("the trap entry").hooks else {
        panic!("expected a world actor")
    };
    hooks
}

/// Put only the chosen fighter at the detector's center. Tick just the trap to keep the pose and position fixed.
fn inside_detector(slot: usize) -> Option<(World, ActorId, FighterId)> {
    let player = |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..Default::default() };
    let players = vec![player("harley", 0), player("shaggy", 1)];
    let mut h = harness::fresh(&MatchSetup { players, ..Default::default() }, 1)?;
    for _ in 0..40 {
        h.step(&[NO_INPUT; 2]);
    }
    let (owner, target, other) = (h.fighter(0), h.fighter(slot), h.fighter(1 - slot));
    let mut w = h.w;
    let r = SpawnRequest {
        cls: w.lit("HarleyJackInTheBox_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: w.fighter(owner).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Default::default()),
        instigator: None,
        origin: None,
    };
    let id = spawn_world_actor(&mut w, owner, &r).expect("Harley's box spawns");
    let j = jack(&mut w, id);
    (j.x, j.y, j.active) = (0.0, 500.0, true);
    let mut shapes = Vec::new();
    assert!(hooks(&w, id).hit_shapes.expect("the detector")(&w, id, &mut shapes));
    let [s] = shapes.as_slice() else { panic!("expected one detector") };
    w.fighter_mut(other).body.x = -800.0;
    let body = &mut w.fighter_mut(target).body;
    (body.x, body.y) = (s.x, s.y);
    assert_eq!(capsules_in_sphere(&w, &[target], s.x, s.y, s.r), [target]);
    Some((w, id, target))
}

#[test]
fn the_movement_capsule_alone_cannot_set_off_the_trap() {
    let Some((mut w, id, enemy)) = inside_detector(1) else { return };
    let step = hooks(&w, id).step.expect("the trap tick");
    let hurt = w.lit("HurtBox");
    update_hurt_boxes(&mut w, enemy, &[hurt], false);
    assert!(!w.fighter(enemy).hit.hurt_off.is_empty());
    step(&mut w, id);
    let j = jack(&mut w, id);
    assert!(!j.exploded && j.inside.is_empty(), "only the movement capsule overlaps");

    update_hurt_boxes(&mut w, enemy, &[hurt], true);
    step(&mut w, id);
    assert!(jack(&mut w, id).exploded, "the restored hurtboxes trigger a new overlap");
}

#[test]
fn harley_loses_the_jump_binding_when_her_hurtboxes_stop_overlapping() {
    let Some((mut w, id, harley)) = inside_detector(0) else { return };
    let step = hooks(&w, id).step.expect("the trap tick");
    let bound = |w: &World| w.fighter(harley).frame.jump_listeners.iter().any(|j| j.actor == ActorRef::Actor(id));
    step(&mut w, id);
    assert!(bound(&w));
    assert_eq!(jack(&mut w, id).allies, [harley]);

    let hurt = w.lit("HurtBox");
    update_hurt_boxes(&mut w, harley, &[hurt], false);
    step(&mut w, id);
    assert!(!bound(&w));
    assert!(jack(&mut w, id).allies.is_empty());
}
