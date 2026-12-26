//! Developer-only projection of the inputs to the shared constructors.
//! Keep source names until the same token substitution as the montage links.
use super::{super::Objects, Body, COMPONENTS, PASSIVE, Props, SHAPES, Value, field};
use mvs_data::CharData;

fn select(kind: &str, p: &Props) -> Props {
    // Subclass timers and steering are already driven by decisions. Keep
    // these settings out of the parent constructor in this projection.
    let mut out: Props =
        p.iter().filter(|(k, _)| field(kind, k).is_some()).map(|(k, v)| (k.clone(), v.clone())).collect();
    if kind == "ProjectileMovement" {
        for k in ["bIsHomingProjectile", "HomingAccelerationMagnitude", "MaxSpeed"] {
            out.shift_remove(k);
        }
    }
    if kind == "@shot" {
        for k in ["LocalMinDistance", "TargetFrontOnly", "DurationToGravity", "Projectile Gravity Scale", "DeathVFX"] {
            out.shift_remove(k);
        }
    }
    out
}

fn component(key: &str, p: &Props) -> Value {
    let mut out = select(key, p);
    if let Some(Value::Obj(root)) = out.get_mut("BodyInstance") {
        root.retain(|k, _| field("shot_root", k).is_some());
        // The movement sweep reads only the root's platform response.
        if let Some(Value::Obj(responses)) = root.get_mut("CollisionResponses")
            && let Some(Value::Arr(rows)) = responses.get_mut("ResponseArray")
        {
            rows.retain(|v| v.as_obj().and_then(|r| r.get("Channel")).and_then(Value::as_str) == Some("Platform"));
        }
    }
    Value::Obj(out)
}

pub(in super::super) fn project(d: &CharData) -> Objects {
    let mut out = Objects { bodies: Default::default() };
    for (name, actor) in d.fighter.actors.iter().flatten() {
        if name == "Cheese_SpawnedActor_C" {
            continue;
        }
        // A world actor's private graph controls its components. Only shots
        // use the parent projectile's component tree. Homing targets and
        // subclass timers are not parent projectile settings.
        let shot = COMPONENTS.iter().all(|&key| actor.components.contains_key(key));
        let mut settings = select(if shot { "@shot" } else { "@body" }, &actor.p);
        if name == crate::actors::WorldActorClass::TomAndJerrySlingShotAim02.name() {
            settings.insert("RoundExitClock".into(), Value::Bool(true));
        }
        let mut components = Props::new();
        if shot {
            for (key, profile) in SHAPES {
                let shape = actor.components[key].as_obj().unwrap();
                let body = shape["BodyInstance"].as_obj().unwrap();
                assert_eq!(body["CollisionProfileName"].as_str(), Some(profile), "{name}.{key}");
            }
            for &key in COMPONENTS {
                components.insert(key.into(), component(key, actor.components[key].as_obj().expect("component")));
            }
        } else if let Some(manager) = actor.components.get(PASSIVE) {
            components.insert(PASSIVE.into(), manager.clone());
        }
        let parent = actor.supers.as_deref().and_then(|chain| {
            let rows = d.fighter.actors.as_ref()?;
            chain.split(' ').find(|&key| rows.contains_key(key)).map(str::to_owned)
        });
        out.bodies.insert(name.clone(), Body { parent, end_spawn: None, settings, components });
    }
    out
}
