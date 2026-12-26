//! Scoped sticky explosive. Only the six sphere dimensions are authored,
//! keeping collision profiles, attachment links and the carry hooks fixed.
use super::{Body, Field, Props, Value, check_fields};

const SETTINGS: &str = "objects.bodies.@satchel.settings";
const COMPONENTS: &str = "objects.bodies.@satchel.components";

pub(super) fn field(scope: &str, key: &str) -> Option<Field> {
    use Field::{Flag, Integer, Number, Object};
    Some(match (scope, key) {
        ("@satchel", "BlastRadius") => Number(0.01, 65535.),
        ("@satchel", "MaxKnockBackY" | "MaxKnockBackZ") => Number(0., 65535.),
        ("@satchel", "GravityIncrementRate") => Number(0.001, 60.),
        ("@satchel", "TerminalVelocity" | "GravityIncrementValue") => Number(-65535., 0.),
        ("@satchel", "ProjectileClankHitbox") => Object("hit"),
        ("@satchel", "TriggerAbilityIndex") => Integer(255),
        ("@satchel", "TriggerAbilityOnSpawnIndex" | "DestroyOnCleanse?") => Flag,
        (
            "@satchel",
            "Die With Instigator"
            | "DestroyOnExitedArena?"
            | "ForceSpawnPositionInsideBlastBox"
            | "HitBoxOn?"
            | "HitBoxDamage"
            | "CanProjectileClank"
            | "On Hit Buffs"
            | "ProjectileAttackType"
            | "ReceiveChargeValuesFromInstigator"
            | "UpdateAttackID",
        ) => return super::field("settings", key),
        ("satchel_shape", "radius" | "attach_radius" | "hurt_radius" | "exit_radius") => Number(0.01, 4096.),
        ("satchel_shape", "root_scale" | "attach_scale") => Number(0.001, 16.),
        _ => return None,
    })
}

pub(super) fn install(body: &mut Body, abilities: usize) -> Result<(), String> {
    let p = &body.settings;
    check_fields(SETTINGS, "@satchel", p)?;
    for key in [
        "BlastRadius",
        "MaxKnockBackY",
        "MaxKnockBackZ",
        "GravityIncrementRate",
        "TerminalVelocity",
        "GravityIncrementValue",
        "HitBoxDamage",
    ] {
        if !p.contains_key(key) {
            return Err(format!("{SETTINGS}.{key} required"));
        }
    }
    if p.get("CanProjectileClank") == Some(&Value::Bool(true)) && !p.contains_key("ProjectileClankHitbox") {
        return Err(format!("{SETTINGS}.ProjectileClankHitbox required for clanking"));
    }
    let trigger = p.get("TriggerAbilityOnSpawnIndex") == Some(&Value::Bool(true));
    let slot = p.get("TriggerAbilityIndex").and_then(Value::as_f64);
    if trigger != slot.is_some()
        || slot.is_some_and(|n| usize::try_from(crate::math::dbl::to_int32(n)).map_or(true, |s| s >= abilities))
    {
        return Err(format!("{SETTINGS}.TriggerAbilityIndex requires a valid enabled slot"));
    }
    let shapes = &body.components;
    check_fields(COMPONENTS, "satchel_shape", shapes)?;
    let required =
        |key: &str| shapes.get(key).and_then(Value::as_f64).ok_or_else(|| format!("{COMPONENTS}.{key} required"));
    let radius = required("radius")?;
    let attach = required("attach_radius")?;
    let hurt = required("hurt_radius")?;
    let exit = required("exit_radius")?;
    let root_scale = required("root_scale")?;
    let attach_scale = required("attach_scale")?;
    if attach * attach_scale * root_scale > 65535. || hurt * root_scale > 65535. {
        return Err(format!("{COMPONENTS}: scaled sphere too large"));
    }
    let profile = |name: &str| Value::Obj(Props::from([("CollisionProfileName".into(), Value::Str(name.into()))]));
    let scale = |v| Value::Obj(Props::from(["X", "Y", "Z"].map(|k| (k.into(), Value::Num(v)))));
    // Keep parent and child scales separate. The simulation narrows each to f32
    // and multiplies them in order at the spawn and on hurt-box queries.
    body.components = Props::from([
        (
            "Capsule".into(),
            Value::Obj(Props::from([
                ("CapsuleRadius".into(), Value::Num(radius)),
                ("CapsuleHalfHeight".into(), Value::Num(radius)),
                ("BodyInstance".into(), profile("ProjectileNavPlatform")),
            ])),
        ),
        (
            "ExitedArenaCapsule".into(),
            Value::Obj(Props::from([
                ("CapsuleRadius".into(), Value::Num(exit)),
                ("CapsuleHalfHeight".into(), Value::Num(exit)),
                ("AttachParent".into(), Value::Str("Capsule".into())),
            ])),
        ),
        (
            "SceneRoot".into(),
            Value::Obj(Props::from([
                ("AttachParent".into(), Value::Str("Capsule".into())),
                ("RelativeScale3D".into(), scale(root_scale)),
            ])),
        ),
        (
            "PlayerAttachCollision".into(),
            Value::Obj(Props::from([
                ("SphereRadius".into(), Value::Num(attach)),
                ("AttachParent".into(), Value::Str("SceneRoot".into())),
                ("RelativeScale3D".into(), scale(attach_scale)),
            ])),
        ),
        (
            "HurtBox".into(),
            Value::Obj(Props::from([
                ("SphereRadius".into(), Value::Num(hurt)),
                ("AttachParent".into(), Value::Str("SceneRoot".into())),
                ("BodyInstance".into(), profile("ProjectileDestructible")),
            ])),
        ),
        ("Comp_Actor_Destructible".into(), Value::Obj(Props::from([("IsProjectile".into(), Value::Bool(true))]))),
    ]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        actors::{ActorClass, WorldActorClass},
        registry::Registry,
    };

    fn sample() -> Body {
        serde_json::from_str(
            r#"{
            "settings":{"BlastRadius":240,"MaxKnockBackY":350,"MaxKnockBackZ":450,
                "GravityIncrementRate":0.1,"TerminalVelocity":-2000,"GravityIncrementValue":-35,
                "HitBoxDamage":{"Damage":1},"TriggerAbilityOnSpawnIndex":true,"TriggerAbilityIndex":1},
            "components":{"radius":25,"attach_radius":30,"hurt_radius":20,"exit_radius":24,
                "root_scale":2,"attach_scale":0.5}
        }"#,
        )
        .unwrap()
    }

    #[test]
    fn sticky_explosive_is_local_and_keeps_carry_hooks() {
        let reg = Registry::build().unwrap();
        let kind = WorldActorClass::Satchel;
        let e = reg.actors.get("@satchel#mod.test.sphere").unwrap();
        assert_eq!(e.class, ActorClass::World(kind));
        assert!(e.carry.is_some() && e.spawned_meet_bodies);
        assert!(reg.actors.get("@satchel#native").is_none());
        let mut b = sample();
        install(&mut b, 2).unwrap();
        let hurt = b.components["HurtBox"].as_obj().unwrap();
        assert_eq!(hurt["AttachParent"].as_str(), Some("SceneRoot"));
        assert_eq!(
            hurt["BodyInstance"].as_obj().unwrap()["CollisionProfileName"].as_str(),
            Some("ProjectileDestructible")
        );
    }

    #[test]
    fn sticky_explosive_rejects_bad_slots_packets_and_scales() {
        assert!(install(&mut sample(), 1).unwrap_err().contains("TriggerAbilityIndex"));
        for (key, value) in [
            ("CanProjectileClank", Value::Bool(true)),
            ("GravityIncrementRate", Value::Num(0.)),
            ("ActorClassSpawnedAtDeath", Value::Str("@satchel".into())),
            ("HitBoxDamage", Value::Num(1.)),
        ] {
            let mut b = sample();
            b.settings.insert(key.into(), value);
            assert!(install(&mut b, 2).is_err());
        }
        let mut b = sample();
        for (key, value) in [("root_scale", 16.), ("attach_scale", 16.), ("attach_radius", 4096.)] {
            b.components.insert(key.into(), Value::Num(value));
        }
        assert!(install(&mut b, 2).unwrap_err().contains("scaled sphere"));
    }
    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn timed_actor_spawn_and_early_detonation_survive_rewind() {
        use crate::{
            MatchSetup, World,
            events::NotifyRef,
            fighter::match_side::SpawnRequest,
            input::NO_INPUT,
            names::Name,
            package::{Definition, lab_world, live_actor_count, reference_source},
            registry::ActorHooks,
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
            world::spawning,
        };

        const ID: &str = "mod.test.sphere";
        const CLASS: &str = "@satchel#mod.test.sphere";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let mut local = serde_json::to_value(sample()).unwrap();
        let settings = local["settings"].as_object_mut().unwrap();
        settings.remove("TriggerAbilityOnSpawnIndex");
        settings.remove("TriggerAbilityIndex");
        source["objects"]["bodies"]["@satchel"] = local;
        let bytes = serde_json::to_vec(&source).unwrap();
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&bytes, &samples).unwrap();
        let setup = MatchSetup {
            players: [0, 1]
                .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
                .to_vec(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        for _ in 0..60 {
            w.step(&[NO_INPUT; 2]);
        }
        let from = w.players[0];
        let request = SpawnRequest {
            cls: w.lit(CLASS),
            n: NotifyRef { montage: Name::NONE, index: 0 },
            attack_id: 0,
            foreign: Default::default(),
            copy: None,
            charge: None,
            aim: None,
            props: Some(Default::default()),
            instigator: None,
            origin: None,
        };
        let ActorHooks::World(hooks) = w.registry.actors.get(CLASS).unwrap().hooks else { panic!() };
        let activate = hooks.activate.unwrap();
        let mut snapshots = SnapshotRing::new(1, &w);
        snapshots.save(0, &w);
        let play = |w: &mut World| {
            spawning::request_spawn(w, from, request.clone());
            spawning::serve_requests(w, from);
            let id = w.actors.actors.iter().find(|(_, a)| a.cls == request.cls).unwrap().0;
            assert_eq!(w.actors.actors.get(id).unwrap().class, WorldActorClass::Satchel);
            for _ in 0..24 {
                w.step(&[NO_INPUT; 2]);
            }
            assert_eq!(live_actor_count(w, from), 1);
            let armed = hash_of(w);
            activate(w, id);
            assert_eq!(live_actor_count(w, from), 0);
            let after = hash_of(w);
            let events = w.events.len();
            activate(w, id);
            assert_eq!(hash_of(w), after);
            assert_eq!(w.events.len(), events);
            (armed, after)
        };
        let result = play(&mut w);
        assert!(snapshots.load(0, &mut w));
        assert_eq!(play(&mut w), result);
    }
}
