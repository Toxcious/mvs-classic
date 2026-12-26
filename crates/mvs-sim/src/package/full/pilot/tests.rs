//! Guided flight, the self-contact edge and the two packets of a reflection.
use super::*;
use crate::{
    actors::{ProjectileClass, scripted::ScriptedShot},
    names::Name,
};
use serde_json::{Value as Json, json};

fn source() -> Json {
    json!({
        "control":["Guide"], "turn":120, "acceleration":200, "accelerate_after":3, "sphere_after":2,
        "lifetime":1, "radius":30, "reflected":[3,4,5],
        "collision":{"after":4,"montage":"Land","hit":{"ForceKnockback":true,"BaseKnockBack":45}},
        "feedback":{"looping":["tag","begin","end"],"explosion":["puff",1]}
    })
}

#[test]
fn settings_are_bound_to_the_local_shot_and_fighter() {
    let mut d = crate::package::body("mod.test.pilot", Default::default());
    d.fighter.actors = Some(serde_json::from_value(json!({"@shot:3":{"p":{"CanBeReflected":true}}})).unwrap());
    for key in ["Guide", "Land"] {
        let m = json!({"name":key,"length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,"blendOutTriggerTime":-1,
                      "rateScale":1,"sections":[],"slots":[],"notifies":[]});
        d.fighter.montages.insert(key.into(), serde_json::from_value(m).unwrap());
    }
    let cfg: Pilot = serde_json::from_value(source()).unwrap();
    assert!(cfg.validate(&d, 3).is_ok());
    assert!(cfg.validate(&d, 4).is_err());
    for (field, invalid) in [
        ("/control", json!(["Guide", "Guide"])),
        ("/control/0", json!("Other")),
        ("/lifetime", json!(0)),
        ("/sphere_after", json!(3601)),
        ("/turn", json!(-10)),
        ("/reflected/0", json!(-1)),
        ("/collision/hit", json!({"ForceKnockback":true,"Unknown":1})),
        ("/collision/montage", json!("Guide")),
        ("/feedback/explosion/1", json!(0)),
        ("/feedback/looping/2", json!("begin")),
        ("/feedback/looping/1", json!(" ")),
        ("/feedback/looping/0", json!(":vo")),
        ("/feedback/looping/1", json!("pkg_3#pkg_loop")),
        ("/feedback/looping/2", json!("pkg_stop")),
    ] {
        let mut value = source();
        *value.pointer_mut(field).unwrap() = invalid;
        assert!(serde_json::from_value::<Pilot>(value).unwrap().validate(&d, 3).is_err(), "{field}");
    }
    let mut value = source();
    value["feedback"]["unknown"] = json!(1);
    assert!(serde_json::from_value::<Pilot>(value).is_err());
}

#[test]
fn acceleration_and_control_are_independent() {
    let cfg: Pilot = serde_json::from_value(source()).unwrap();
    for active in [true, false] {
        for (age, expected) in [(3, 0.), (4, 200.)] {
            let Steering::Drive { turn, acceleration, .. } = cfg.drive(active, age) else { unreachable!() };
            assert_eq!(turn, active.then_some(120.));
            assert_eq!(acceleration, expected);
        }
    }
}

#[test]
fn continuing_contact_never_becomes_an_owner_hit_when_the_delay_expires() {
    let mut s = PilotState::default();
    assert!(!entered(&mut s, true, 4, 4));
    assert!(!entered(&mut s, true, 5, 4));
    assert!(!entered(&mut s, false, 6, 4));
    assert!(entered(&mut s, true, 7, 4));
    s.reflected = true;
    assert!(!entered(&mut s, false, 8, 4));
    assert!(!entered(&mut s, true, 9, 4));
}

#[test]
fn sphere_delay_leaves_2d_live_and_clank_damage_does_not_change_contact_damage() {
    let f = FighterId::new(0, 0);
    let mut p = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(f), 0, 0);
    let mut shot = ScriptedShot::new(f, 3);
    packet_mut(&mut p).damage = Some(2.);
    assert_eq!(p.hit.damage, Some(2.));
    shot.pilot = Some(Box::new(PilotState { sphere_at: 2, packet: p.hit.clone(), ..Default::default() }));
    p.ext = ProjectileExt::ScriptedShot(Box::new(shot));
    p.age = 2;
    p.sphere_3d = false;
    assert!(overlaps_live(&p));
    p.sphere_3d = true;
    assert!(!overlaps_live(&p));
    p.age += 1;
    assert!(overlaps_live(&p));
    packet_mut(&mut p).damage = Some(9.);
    assert_eq!(packet(&p).unwrap().damage, Some(9.));
    assert_eq!(p.hit.damage, Some(2.));
}

#[test]
fn reflection_never_switches_a_local_loop_to_the_new_owners_bank() {
    let creator = FighterId::new(0, 0);
    let owner = FighterId::new(1, 0);
    let mut p = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(owner), 0, 0);
    p.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 3)));
    assert_eq!(sound_owner(&p, "pkg_loop"), Some(creator));
    assert_eq!(sound_owner(&p, "pkg_stop"), Some(creator));
    assert_eq!(sound_owner(&p, "sfx_shared_hit"), Some(owner));
}
