//! HarleyJackInTheBox receives HitBox overlaps according to the fighter's construction script.

use mvs_sim::World;
use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::harley::actors::JackBox;
use mvs_sim::chars::steven::steven_of;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::control::enable_invulnerability;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::{FighterId, update_hurt_boxes};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::registry::ActorHooks;
use mvs_sim::registry::entries::WorldActorHooks;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules};
use mvs_sim::state::hash_of;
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
fn inside_detector(slot: usize, opponent: &str) -> Option<(World, ActorId, FighterId)> {
    let player = |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..Default::default() };
    let players = vec![player("harley", 0), player(opponent, 1)];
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
fn shaggys_movement_capsule_alone_cannot_set_off_the_trap() {
    let Some((mut w, id, enemy)) = inside_detector(1, "shaggy") else { return };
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

/// Pawn_StevenUniverse overrides BaseFighter's construction script, including on Watermelon.
#[test]
fn stevens_movement_capsule_can_set_off_the_trap() {
    let Some((mut w, id, enemy)) = inside_detector(1, "steven") else { return };
    let step = hooks(&w, id).step.expect("the trap tick");
    let hurt = w.lit("HurtBox");
    update_hurt_boxes(&mut w, enemy, &[hurt], false);
    assert!(!w.fighter(enemy).hit.hurt_off.is_empty());
    w.fighter_mut(enemy).capsule.capsule_off = true;
    step(&mut w, id);
    let j = jack(&mut w, id);
    assert!(!j.exploded && j.inside.is_empty());
    w.fighter_mut(enemy).capsule.capsule_off = false;
    step(&mut w, id);
    assert!(jack(&mut w, id).exploded, "only Steven's movement capsule overlaps");
}

#[test]
fn harley_loses_the_jump_binding_when_her_hurtboxes_stop_overlapping() {
    let Some((mut w, id, harley)) = inside_detector(0, "shaggy") else { return };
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

#[test]
fn watermelon_steven_triggers_the_box_and_takes_the_blast() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..Default::default() };
    let setup = MatchSetup {
        players: vec![player("harley", 0), player("steven", 1)],
        rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..Default::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 28505, "m011") else { return };
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    // Both players tap down special. Save immediately before the Watermelon's first contact.
    h.step(&[InputState { y: -1.0, special: true, ..NO_INPUT }; 2]);
    for _ in 1..255 {
        h.step(&[NO_INPUT; 2]);
    }
    let (harley, steven) = (h.fighter(0), h.fighter(1));
    let melon = steven_of(&h.w, steven).unwrap().pawn.watermelon_steven.expect("Steven's Watermelon");
    let id =
        h.w.actors
            .actors
            .iter()
            .find_map(|(id, a)| matches!(a.state, WorldActorState::JackBox(_)).then_some(id))
            .expect("Harley's box");
    assert!(jack(&mut h.w, id).active);
    let before = h.w.clone();
    h.step(&[NO_INPUT; 2]);
    assert!(jack(&mut h.w, id).exploded);
    assert!(h.w.fighter(melon).stats.damage > 0.0);
    assert_eq!(h.w.fighter(steven).stats.damage, 0.0);
    let after = hash_of(&h.w);
    h.w.clone_from(&before);
    // The summon thinks on confirmed steps. Its controller is outside the rollback state.
    h.w.pawn_ctl.clone_from(&before.pawn_ctl);
    h.step(&[NO_INPUT; 2]);
    assert_eq!(hash_of(&h.w), after);

    // At this point the summon is already within blast range. Harley can trigger it before entry.
    h.w = before.clone();
    h.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
    let harley_id = h.w.fighter(harley).id;
    assert_eq!(jack(&mut h.w, id).reset_for, harley_id);
    assert!(h.w.fighter(melon).stats.damage > 0.0);

    // Isolate ScanForEnemyFighters by making just the entry invulnerable.
    h.w = before.clone();
    enable_invulnerability(&mut h.w, melon, true, false);
    h.step(&[NO_INPUT; 2]);
    let j = jack(&mut h.w, id);
    assert!(j.active && j.scan_at.is_finite());
    enable_invulnerability(&mut h.w, melon, false, false);
    for _ in 0..7 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(jack(&mut h.w, id).exploded);
    assert!(h.w.fighter(melon).stats.damage > 0.0);

    // A friendly summon leaving play ends the overlap even though it no longer ticks.
    h.w = before;
    let x = jack(&mut h.w, id).x;
    h.w.fighter_mut(melon).team.team = h.w.fighter(harley).team.team;
    h.w.fighter_mut(melon).body.x = x;
    let step = hooks(&h.w, id).step.expect("the trap tick");
    step(&mut h.w, id);
    assert!(jack(&mut h.w, id).allies.contains(&melon));
    let oid = h.w.fighter(melon).id;
    (h.w.fighter(steven).hooks.char.minion_defeated.expect("Steven's cleanup"))(&mut h.w, steven, melon);
    step(&mut h.w, id);
    let j = jack(&mut h.w, id);
    assert!(j.active && !j.allies.contains(&melon) && !j.inside.contains(&oid));
    assert!(!h.w.fighter(melon).frame.jump_listeners.iter().any(|l| l.actor == ActorRef::Actor(id)));
}
