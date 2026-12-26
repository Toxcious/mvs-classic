//! Same-instance callbacks raised by an accepted contact or move change.
use super::{Commands, Event, Phase, apply, dispatch, inspect, instance};
use crate::{
    InputState, MatchSetup, World,
    actors::{ActorRef, Projectile, ProjectileClass, projectile::ProjectileExt},
    fighter,
    package::{Definition, full::entities::ScriptedShot, lab_world, reference_source},
    setup::MatchPlayer,
    state::hash_of,
};
use serde_json::json;

const ID: &str = "mod.test.callback";
const GROUND: &str = "Shaggy_Heavy_D_Montage";
const NEXT: &str = "Shaggy_Heavy_U_Montage";

fn world() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
    source["objects"]["bodies"]["@body:1"] = json!({"settings":{}, "components":{}});
    source["objects"]["bodies"]["@shot:0"] = json!({
        "settings":{"HitBoxDamage":{"Damage":2},"HitBoxOn?":true,"EnableProjectileMovement":true,
                    "Supports2DHitboxes":true,"MaxLifetime":0.5,"CanBeReflected":true},
        "components":{
            "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
            "ProjectileMovement":{"ProjectileGravityScale":1},
            "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":12},
            "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":12},
            "HurtBox":{"AttachParent":"Capsule"},
            "Comp_Actor_Destructible":{"IsProjectile":true}
        }
    });
    source["decisions"] = json!({"cues":["Open"],"events":[{"kind":4,"role":0},{"kind":10},{"kind":11}]});
    let list = source["timeline"]["montages"][GROUND]["notifies"].as_array_mut().unwrap();
    let at = list.partition_point(|n| n["t"].as_f64().unwrap() < 0.001);
    list.insert(
        at,
        json!({"cls":"AnimNotify_PlayMontageNotifyWindow","t":0.001,"dur":1.0,
                            "state":true,"tick":"BranchingPoint","track":12,"p":{"NotifyName":"Open"}}),
    );
    let bytes = serde_json::to_vec(&source).unwrap();
    let cfg = serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock","moves":[GROUND,NEXT]})).unwrap();
    let guest = wat::parse_str(
        r#"(module
        (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "reflect" (func $reflect))
        (memory (export "memory") 1 1)
        (func (export "before_control"))
        (func (export "hit_given") (param f32))
        (func (export "contact") (param i32 i32 f32)
            i32.const 0 i32.const 41 call $write
            call $reflect)
        (func (export "on_actor") (param i32 i32 i32 i32)
            i32.const 0 i32.const 0 call $read i32.const 1 i32.add call $write
            i32.const 1 local.get 0 call $write))"#,
    )
    .unwrap();
    let def = Definition::new(ID, Default::default())
        .unwrap()
        .with_simulation(&bytes, &samples)
        .unwrap()
        .with_script(cfg, &guest)
        .unwrap();
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
        w.events.clear();
    }
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn returning_shot_reads_contact_words_and_refusal_restores_them() {
    let mut w = world();
    let (f, enemy) = (w.players[0], w.players[1]);
    let cls = w.lit("@shot:0#mod.test.callback");
    let mut shot = Projectile::new(cls, ProjectileClass::ScriptedShot, Some(enemy), w.fighter(enemy).id, 1);
    shot.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(f, 0)));
    let id = w.actors.projectiles.insert(shot);
    let reflect = |w: &mut World| {
        dispatch(
            w,
            f,
            Phase::Contact { defending: true, projectile: true, damage: 1.0 },
            Some(ActorRef::Projectile(id)),
            Some(Event::default()),
        )
        .reflect
    };
    w.actors.projectiles.get_mut(id).unwrap().dead = true;
    assert!(!reflect(&mut w));
    assert_eq!(inspect(&w, f).unwrap().words, &[0, 0]);
    w.actors.projectiles.get_mut(id).unwrap().dead = false;
    let before = w.clone();
    assert!(reflect(&mut w));
    assert_eq!(inspect(&w, f).unwrap().words, &[42, 4]);
    assert_eq!(w.actors.projectiles.get(id).unwrap().owner, Some(f));
    let hash = hash_of(&w);
    w.clone_from(&before);
    assert!(reflect(&mut w));
    assert_eq!(hash_of(&w), hash);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn branch_end_marker_reads_proposed_words_and_keeps_its_updates() {
    let mut w = world();
    let f = w.players[0];
    let binding = instance(&w, f).unwrap().binding.clone();
    let first = Commands { start: Some(0), ..Default::default() };
    assert!(apply(&mut w, f, &binding, first, &mut [0, 0], None, &[]).is_ok());
    for _ in 0..3 {
        w.step(&[InputState::default(); 2]);
        if inspect(&w, f).unwrap().words[1] == 10 && fighter::is_attacking(&w, f) {
            break;
        }
    }
    assert_eq!(inspect(&w, f).unwrap().words, &[1, 10]);
    // The branch runs before the next pose pass, as in before_control.
    w.fighter_mut(f).root.anim_updated = false;
    let branch = Commands { start: Some(1), branch: true, ..Default::default() };
    assert!(apply(&mut w, f, &binding, branch, &mut [41, 10], None, &[]).is_ok());
    assert_eq!(inspect(&w, f).unwrap().words, &[42, 11]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn disabled_guest_retires_only_its_creations_even_after_reflection_and_rewind() {
    use crate::{
        actors::{WorldActorClass, WorldActorState},
        package::full::{actions, entities::ScriptedBody},
        world::spawning,
    };

    let mut w = world();
    let (a, b) = (w.players[0], w.players[1]);
    assert!(instance(&w, b).unwrap().binding.summoners);
    let cls = w.lit("@shot:0#mod.test.callback");
    let body = w.lit("@body:1#mod.test.callback");
    let make = |w: &mut World, owner, creator| {
        let mut shot = Projectile::new(cls, ProjectileClass::ScriptedShot, Some(owner), w.fighter(owner).id, 1);
        shot.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 0)));
        let shot = w.actors.projectiles.insert(shot);
        let state = WorldActorState::ScriptedBody(Box::new(ScriptedBody::new(creator, 1)));
        let actor = spawning::new_world_actor(w, body, WorldActorClass::ScriptedBody, owner, false, state);
        (shot, w.actors.actors.insert(actor))
    };
    let (mine, child) = make(&mut w, b, a);
    let (theirs, other) = make(&mut w, a, b);
    // The guest tries to reflect on attack. Only a defender may do so.
    dispatch(
        &mut w,
        a,
        Phase::Contact { defending: false, projectile: true, damage: 1.0 },
        Some(ActorRef::Projectile(mine)),
        Some(Event::default()),
    );
    assert!(super::disabled(&w, a));
    assert!(actions::at_limit_for(&w, b, a, cls));
    assert!(actions::at_limit(&w, a, body));
    assert!(!actions::at_limit_for(&w, a, b, cls));
    assert!(!w.actors.projectiles.get(mine).unwrap().dead);
    // A stock reset keeps a permanent fault and its scheduled cleanup.
    super::reset(&mut w.fighter_mut(a).cs, true);
    let before = w.clone();
    super::advance_marks(&mut w);
    assert!(w.actors.projectiles.get(mine).unwrap().dead);
    assert!(w.actors.actors.get(child).unwrap().dead);
    assert!(!w.actors.projectiles.get(theirs).unwrap().dead);
    assert!(!w.actors.actors.get(other).unwrap().dead);
    let hash = hash_of(&w);
    w.clone_from(&before);
    super::advance_marks(&mut w);
    assert_eq!(hash_of(&w), hash);
}
