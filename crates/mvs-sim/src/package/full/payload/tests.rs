//! The same shot declaration can launch with different timers. A reflected
//! parent's child keeps its source and replays the same way after rewind.

use crate::{
    MatchSetup, World,
    actors::{ProjectileClass, ProjectileExt, projectile},
    chars::CharState,
    fighter::moves::V2,
    package::{
        Definition,
        full::{decisions, hooks, objects, status},
        lab_world,
    },
    setup::MatchPlayer,
    state::hash_of,
    world::spawning,
};
use mvs_data::Value;
use serde_json::json;
use std::sync::Arc;

#[test]
#[ignore = "needs MVS_STORE"]
fn a_delayed_shot_launches_a_scoped_child_after_a_transfer_and_rewind() {
    const ID: &str = "mod.test.cascade";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    let root = json!({"BodyInstance":{"CollisionProfileName":"NoCollision",
        "CollisionEnabled":"ECollisionEnabled::NoCollision"}});
    let source = json!({"bodies":{
        "@shot:3":{
            "settings":{"HitBoxDamage":{},"HitBoxOn?":true,"EnableProjectileMovement":false,
                        "HitDelay":0.1,"HitForward":12,"MaxLifetime":1,"CanBeReflected":true,"EndOnOwnerKnockback":true},
            "components":{"Capsule":root.clone(),"ProjectileMovement":{},
                "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":3},
                "HurtBox":{"AttachParent":"Capsule"},"Comp_Actor_Destructible":{"IsProjectile":true}},
            "end_spawn":{"role":"@shot:52","chance":1,"offset":[11,-8]}
        },
        "@shot:52":{
            "settings":{"HitBoxDamage":{},"HitBoxOn?":false,"EnableProjectileMovement":false,"MaxLifetime":1},
            "components":{"Capsule":root,"ProjectileMovement":{}}
        }
    }});
    serde_json::from_value::<status::Status>(json!({"shared":[]})).unwrap().install(d).unwrap();
    serde_json::from_value::<objects::Objects>(source).unwrap().install(d).unwrap();
    hooks::Hooks::default().install(d).unwrap();
    decisions::Rules::default().install(d).unwrap();
    // lab_world binds the local actor keys exactly once.
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let (creator, peer) = (w.players[0], w.players[1]);
    let CharState::Package(values) = &w.fighter(creator).cs else { panic!("package missing") };
    assert!(values.decisions.is_some());
    let cls = w.lit("@shot:3#mod.test.cascade");
    let child = w.lit("@shot:52#mod.test.cascade");
    let overrides = [("LifetimeSeconds".into(), Value::Num(2.)), ("EndSpawnChance".into(), Value::Num(0.))].into();
    let p = projectile::make_projectile(
        &mut w,
        cls,
        ProjectileClass::ScriptedShot,
        Some(creator),
        1,
        &overrides,
        Some(V2 { x: 100., y: 250. }),
        Default::default(),
    );
    assert_eq!(p.max_life, Some(2.));
    assert_eq!(projectile::class_p(&w, &p)["SpawnAtDeathChance"], Value::Num(0.));

    let id = spawning::comp_spawn_projectile(&mut w, creator, cls, 100., 250., [Some(0.); 3], 0., 0., None).unwrap();
    let p = w.actors.projectiles.get(id).unwrap();
    assert_eq!(p.max_life, Some(1.));
    assert!(!p.hit_on && !p.hit_var);
    let ticks = p.activate_tick;
    assert!(ticks > 0);
    for _ in 0..ticks {
        spawning::projectiles_pass(&mut w);
    }
    assert!(!w.actors.projectiles.get(id).unwrap().hit_on);
    spawning::projectiles_pass(&mut w);
    let p = w.actors.projectiles.get(id).unwrap();
    assert!(p.hit_on && p.hit_var);
    assert_eq!(projectile::hit_xy(&w, p), (p.x + 12. * p.facing, p.y));
    let at = (p.x + 11., p.y - 8.);
    w.actors.projectiles.get_mut(id).unwrap().owner = Some(peer);
    let before = w.clone();
    let check = |w: &mut World| {
        w.fighter_mut(peer).attackers.knocked_back_count += 1;
        spawning::projectiles_pass(w);
        assert!(w.actors.projectiles.get(id).unwrap().dead);
        let mut children = w.actors.projectiles.iter().filter(|(_, p)| p.cls == child && !p.dead);
        let (_, shot) = children.next().unwrap();
        assert!(children.next().is_none());
        assert_eq!(shot.owner, Some(peer));
        assert_eq!((shot.x, shot.y), at);
        let ProjectileExt::ScriptedShot(s) = &shot.ext else { panic!("child missing") };
        assert!(s.child);
        assert_eq!(s.entity.creator, creator);
        hash_of(w)
    };
    let hash = check(&mut w);
    w.clone_from(&before);
    assert_eq!(check(&mut w), hash);
}

fn timers() -> serde_json::Value {
    let timer = json!({
        "settings":{"HitBoxDamage":{},"HitBoxOn?":false,"EnableProjectileMovement":true,"MaxLifetime":(1.0 / 60.0)},
        "components":{"Capsule":{"BodyInstance":{"CollisionProfileName":"NoCollision",
            "CollisionEnabled":"ECollisionEnabled::NoCollision"}},"ProjectileMovement":{}}
    });
    let mut source = json!({"bodies":{"@shot:0":timer,"@shot:1":timer,"@shot:2":timer}});
    source["bodies"]["@shot:0"]["end_spawn"] = json!({"role":"@shot:2","chance":1,"first_step":true});
    source["bodies"]["@shot:1"]["end_spawn"] = json!({"role":"@shot:2","chance":1});
    source
}

#[test]
fn first_step_is_reserved_for_independent_timers() {
    let install = |source| {
        let mut d = crate::package::body("mod.test.timer", Default::default());
        serde_json::from_value::<objects::Objects>(source).unwrap().install(&mut d)?;
        Ok::<_, String>(d)
    };
    let mut wrong = timers();
    wrong["bodies"]["@shot:0"]["end_spawn"]["first_step"] = json!(1);
    assert!(serde_json::from_value::<objects::Objects>(wrong).is_err());
    let mut bad = timers();
    bad["bodies"]["@shot:0"]["settings"]["EndOnOwnerKnockback"] = json!(true);
    assert!(matches!(install(bad), Err(e) if e.contains("first_step")));
    let d = install(timers()).unwrap();
    let props = &d.fighter.actors.as_ref().unwrap()["@shot:0"].p;
    let life = [("LifetimeSeconds".into(), Value::Num(2.))].into();
    assert!(super::site("test", &life, props, true, false).is_err());
    assert!(super::site("test", &Default::default(), props, true, true).is_err());
    let roll = [("EndSpawnChance".into(), Value::Num(0.5))].into();
    super::site("test", &roll, props, true, false).unwrap();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn first_step_rolls_one_pass_before_the_one_frame_lifetime() {
    const ID: &str = "mod.test.timer";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    serde_json::from_value::<status::Status>(json!({"shared":[]})).unwrap().install(d).unwrap();
    serde_json::from_value::<objects::Objects>(timers()).unwrap().install(d).unwrap();
    hooks::Hooks::default().install(d).unwrap();
    decisions::Rules::default().install(d).unwrap();
    // lab_world binds the local actor keys exactly once.
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let owner = w.players[0];
    let [first, ordinary] = ["@shot:0#mod.test.timer", "@shot:1#mod.test.timer"].map(|role| {
        let cls = w.lit(role);
        spawning::comp_spawn_projectile(&mut w, owner, cls, 100., 250., [Some(0.); 3], 0., 0., None).unwrap()
    });
    let child = w.lit("@shot:2#mod.test.timer");
    let rng = w.rng.clone();
    let before = w.clone();
    let check = |w: &mut World| {
        let mut stream = rng.clone();
        for end in [first, ordinary] {
            assert!(!w.actors.projectiles.get(end).unwrap().dead);
            spawning::projectiles_pass(w);
            assert!(w.actors.projectiles.get(end).unwrap().dead);
            stream.next();
            assert_eq!(w.rng, stream);
            let mut children = w.actors.projectiles.iter().filter(|(_, p)| p.cls == child && !p.dead);
            assert_eq!(children.next().unwrap().1.age, 1);
            assert!(children.next().is_none());
        }
        hash_of(w)
    };
    let hash = check(&mut w);
    w.clone_from(&before);
    assert_eq!(check(&mut w), hash);
}
