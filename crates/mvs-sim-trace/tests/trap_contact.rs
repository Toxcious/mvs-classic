//! HarleyJackInTheBox.HandleFighterOverlap @3063 leaves an ordinary enemy to HitEnemyPlayer
//! @9631. Batman's smoke stops the hit before that broadcast (pfgDoDamage @4598).

use mvs_sim::World;
use mvs_sim::actors::smoke_bomb::projectile_blocked;
use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::harley::actors::JackBox;
use mvs_sim::combat::buffs::{end_buff, spawn_buff};
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::registry::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::spawn_world_actor;
use mvs_sim_trace::harness;

fn jack(w: &mut World, id: ActorId) -> &mut JackBox {
    let WorldActorState::JackBox(j) = &mut w.actors.actors.get_mut(id).expect("the trap").state else {
        panic!("expected Harley's box")
    };
    j
}

#[test]
fn smoke_protects_batman_without_spending_the_trap() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..Default::default() };
    let players = vec![player("harley", 0), player("batman", 1)];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..Default::default() }, 1) else { return };
    for _ in 0..40 {
        h.step(&[NO_INPUT; 2]);
    }
    let (harley, batman) = (h.fighter(0), h.fighter(1));
    let w = &mut h.w;
    let r = SpawnRequest {
        cls: w.lit("HarleyJackInTheBox_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: w.fighter(harley).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Default::default()),
        instigator: None,
        origin: None,
    };
    let id = spawn_world_actor(w, harley, &r).expect("Harley's box spawns");
    let ActorHooks::World(hooks) = actor_entry(w, ActorRef::Actor(id)).expect("the box entry").hooks else {
        panic!("expected a world actor")
    };
    let step = hooks.step.expect("the trap tick");
    let j = jack(w, id);
    (j.x, j.y, j.active) = (0.0, 500.0, true);
    w.fighter_mut(harley).body.x = -800.0;
    let body = &mut w.fighter_mut(batman).body;
    (body.x, body.y) = (0.0, 540.0);

    // SmokeGrenadeOcclusionBP @1974. Step only the trap to isolate each begin overlap.
    let cls = w.lit("Buff_SmokeGrenadeProjectileBlock_C");
    let block = spawn_buff(w, batman, cls, 6.0, Some(0), Some(batman), true, None).expect("smoke protection");
    assert!(projectile_blocked(w, batman));
    let before = w.fighter(batman).stats.damage;
    let target = w.fighter(batman).id;
    step(w, id);
    let j = jack(w, id);
    assert!(j.active && !j.exploded, "a blocked hit cannot detonate the trap");
    assert_eq!(j.inside, [target]);
    assert!(w.fighter(batman).stats.damage <= before);

    w.fighter_mut(batman).body.x = 800.0;
    step(w, id);
    assert!(jack(w, id).inside.is_empty());
    end_buff(w, batman, block);
    assert!(!projectile_blocked(w, batman));
    w.fighter_mut(batman).body.x = 0.0;
    step(w, id);
    assert!(jack(w, id).exploded, "the next unprotected contact detonates the trap");
    assert!(w.fighter(batman).stats.damage > before);
}
