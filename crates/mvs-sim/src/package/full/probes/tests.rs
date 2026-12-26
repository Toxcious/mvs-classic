//! Contact probes never lend their slots to ordinary shots or callbacks.
use super::{CONTACTS, full, site};
use crate::package::full::{decisions::Rules, objects::Objects};
use mvs_data::{CharData, Props};
use serde_json::{Value as Json, json};

fn base() -> Json {
    json!({
        "settings":{
            "ContactProbe":true, "MaxLifetime":0.012, "NumberOfActorsAllowed":3,
            "EnableProjectileMovement":false, "HitBoxOn?":true, "CanBeReflected":false,
            "HitBoxDamage":{"Damage":0, "HitEachActorOnlyOnce":true},
            "On Hit Buffs":{"OnHitBuffs":[{"AppliedBuffs":"@mark:1", "StackCount":1, "BuffDuration":0.6,
                "ApplyBuffSelf?":true, "ApplyBuffHit?":false,"ApplyBuffEnemy?":false,"ApplyBuffAlly?":false,
                "RequireHitToApplyBuffToSelf":false}]}
        },
        "components":{
            "Capsule":{"CapsuleRadius":6,"CapsuleHalfHeight":8,
                "BodyInstance":{"CollisionProfileName":"NoCollision","CollisionEnabled":"ECollisionEnabled::NoCollision"}},
            "ProjectileMovement":{"ProjectileGravityScale":0},
            "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":17}
        }
    })
}

fn install(rows: Json) -> Result<CharData, String> {
    let mut d = crate::package::body("mod.test.probes", Default::default());
    d.fighter.buffs = Some([("@mark:1".into(), Props::new())].into());
    let objects: Objects = serde_json::from_value(json!({"bodies":rows})).unwrap();
    objects.install(&mut d)?;
    Ok(d)
}

#[test]
fn no_payload_movement_damage_or_extra_grants() {
    let mut d = install(json!({"@shot:0":base()})).unwrap();
    let choices: Rules = serde_json::from_value(json!({"events":[{"kind":1,"role":0,"choices":[]}]})).unwrap();
    assert!(choices.install(&mut d).unwrap_err().contains("ContactProbe"));
    Rules::default().install(&mut d).unwrap();
    for (path, value) in [
        ("/settings/MaxLifetime", json!(0.021)),
        ("/settings/NumberOfActorsAllowed", json!(17)),
        ("/settings/HitBoxDamage/Damage", json!(1)),
        ("/settings/EnableProjectileMovement", json!(true)),
        ("/settings/CanBeReflected", json!(true)),
        ("/components/HitBox/SphereRadius", json!(101)),
        ("/components/ProjectileMovement/ProjectileGravityScale", json!(1)),
        ("/settings/On Hit Buffs/OnHitBuffs/0/AppliedBuffs", json!("Buff_Fire_C")),
        ("/settings/On Hit Buffs/OnHitBuffs/0/ApplyBuffHit?", json!(true)),
    ] {
        let mut bad = base();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(install(json!({"@shot:0":bad})).is_err(), "{path}");
    }
    let mut extra = base();
    extra["settings"]["HitBoxDamage"]["DestroyProjectiles"] = json!(true);
    assert!(install(json!({"@shot:0":extra})).is_err());
    let mut source = base();
    source["end_spawn"] = json!({"role":"@shot:0","chance":1});
    assert!(install(json!({"@shot:0":base(), "@shot:1":source})).is_err());
    source["settings"]["ContactProbe"] = json!(false);
    assert!(install(json!({"@shot:0":base(), "@shot:1":source})).is_err());
}

#[test]
fn direct_spawns_disallow_overrides() {
    let validate = |s: Json| {
        let p: Props = serde_json::from_value(s).unwrap();
        site("site", "AnimNotify_Spawner_C", &p)
    };
    validate(json!({"InitialSpeed":0,"AttachToActor":false})).unwrap();
    for s in [
        json!({"InitialSpeed":2}),
        json!({"MaxSpeed":2}),
        json!({"LifetimeSeconds":2}),
        json!({"AimOn":true}),
        json!({"Socket":"Hand"}),
        json!({"AttachToActor":true}),
        json!({"Transforms":{"Scale3D":{"X":9,"Y":9,"Z":9}}}),
    ] {
        assert!(validate(s).is_err());
    }
}

#[test]
fn separate_queue_limits_in_either_order() {
    let mut pending = vec![false; 31];
    pending.extend([true; CONTACTS]);
    assert!(full(true, pending.iter().copied()));
    assert!(!full(false, pending.iter().copied()));
    pending.push(false);
    assert!(full(false, pending.iter().copied()));
    pending.reverse();
    assert!(full(false, pending.iter().copied()));
    assert!(full(true, pending.iter().copied()));
    pending.remove(1);
    assert!(!full(true, pending.iter().copied()));
    assert!(full(false, pending.iter().copied()));
}
