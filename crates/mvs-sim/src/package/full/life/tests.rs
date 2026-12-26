//! Health, counter re-entry, delay order and the collision templates.

use super::*;
use crate::fighter::traces::{OBJ_PAWN, OBJ_PROJECTILE_DESTRUCTIBLE, OBJ_WORLD_DYNAMIC, response_to};

fn example() -> Life {
    serde_json::from_str(
        r#"{
        "health":12,"radius":22,"half_height":44,
        "projectile":{"radius":15,"half_height":30,"scale":1.5},
        "pickup_box":[8,12],"invulnerable_frames":3,
        "reaction":{"choices":4,"seconds":0.4,"flash_frames":9}
    }"#,
    )
    .unwrap()
}

fn data() -> CharData {
    let mut d = crate::package::body("mod.test.life", Default::default());
    let def = mvs_data::fighter::ActorDef { p: Props::new(), components: Props::new(), supers: None, ifaces: None };
    d.fighter.actors = Some([("@body:6".into(), def)].into());
    d
}

#[test]
fn protected_frames_and_carrier_forwarding_use_separate_gates() {
    let rule = example();
    let mut s = rule.initial();
    for _ in 0..3 {
        assert_eq!(take(&mut s, 5., false, false), Impact::Ignore);
        assert!(!advance(&mut s, rule.reaction.as_ref().map(|r| r.seconds)));
    }
    assert_eq!(s.hp, rule.health);
    assert_eq!(take(&mut s, 5., false, false), Impact::Hurt);
    assert_eq!(s.hp, 7.);

    let mut s = rule.initial();
    assert_eq!(take(&mut s, 1., true, false), Impact::Ignore);
    assert_eq!(take(&mut s, 1., false, true), Impact::Ignore);
    assert_eq!(take(&mut s, 5., true, true), Impact::Hurt);
    assert_eq!(take(&mut s, 7., true, true), Impact::Break);
    assert_eq!(s.hp, 0.);
}

#[test]
fn reciprocal_counters_cannot_repeat_a_fatal_hit() {
    let mut left = Life { invulnerable_frames: 0, ..example() }.initial();
    let mut right = left.clone();
    assert_eq!(take(&mut left, 14., false, false), Impact::Break);
    assert_eq!(take(&mut right, 12., false, false), Impact::Break);
    assert_eq!(take(&mut left, 14., false, false), Impact::Ignore);
    assert_eq!((left.hp, right.hp), (-2., 0.));
}

#[test]
fn second_hit_restarts_the_reaction_but_keeps_the_flash_deadline() {
    let rule = example();
    let r = rule.reaction.as_ref().unwrap();
    let mut s = rule.initial();
    start(&mut s, r.flash_frames, 2);
    for _ in 0..8 {
        assert!(!advance(&mut s, Some(r.seconds)));
    }
    assert_eq!(s.flash, 1);
    start(&mut s, r.flash_frames, 3);
    assert_eq!(s.reaction, 3);
    assert!(!advance(&mut s, Some(r.seconds)));
    assert_eq!(s.flash, 0);
    for _ in 1..23 {
        assert!(!advance(&mut s, Some(r.seconds)));
    }
    assert!(advance(&mut s, Some(r.seconds)));
    assert_eq!(s.reaction, -1);
    assert!(!advance(&mut s, Some(r.seconds)));
}

#[test]
fn rejects_unknown_fields_and_degenerate_or_unbounded_inputs() {
    let d = data();
    example().validate(&d).unwrap();
    let bad = |r: Reaction| Life { reaction: Some(r), ..example() };
    let r = example().reaction.unwrap();
    for invalid in [
        Life { radius: 45., ..example() },
        Life { health: 0., ..example() },
        Life { health: Real::NAN, ..example() },
        Life { pickup_box: Some([10., 0.]), ..example() },
        Life { invulnerable_frames: u16::MAX, ..example() },
        Life { projectile: Some(ProjectileHurt { radius: 2., half_height: 40000., scale: 2. }), ..example() },
        bad(Reaction { seconds: Real::INFINITY, ..r.clone() }),
        bad(Reaction { choices: 0, ..r.clone() }),
        bad(Reaction { sound: Some("pkg_1#pkg_foreign".into()), ..r.clone() }),
        bad(Reaction { effect: Some(("$mod.other.test/spark".into(), 1.)), ..r.clone() }),
        bad(Reaction { effect: Some(("spark".into(), Real::NAN)), ..r.clone() }),
        bad(Reaction { flash_frames: u16::MAX, ..r }),
    ] {
        assert!(invalid.validate(&d).is_err());
    }
    assert!(serde_json::from_str::<Life>(r#"{"health":3,"radius":2,"half_height":6,"damage":999}"#).is_err());
}

#[test]
fn reaction_and_defeat_events_use_the_root_and_only_reaction_uses_the_actor_emitter() {
    let at = Root { cls: name!("Capsule"), fighter: 2, seq: 17, x: -330., y: 145. };
    let cue = name!("HitBox");
    for (attached, key) in [(true, Some(SoundKey { tag: name!("ak"), n: 17 })), (false, None)] {
        assert_eq!(
            at.sound(cue, attached),
            Event::Sound { fighter: 2, ev: cue, x: Some(-330.), y: Some(145.), hit: None, pooled: false, key }
        );
    }
    assert_eq!(
        at.effect(cue, 0.5),
        Event::ProjectileDeath {
            cls: at.cls,
            fighter: 2,
            vfx: Some(cue),
            x: -330.,
            y: 145.,
            ox: 0.,
            rot: [0.; 3],
            scale: 0.5,
            tint: None,
            to: None,
        }
    );
    assert!(valid_effect(&("$mod.test.life/spark".into(), 1.), "mod.test.life"));
    assert!(valid_event("pkg_hit"));
    assert!(!valid_event("pkg_"));
}

#[test]
fn bound_shapes_keep_their_distinct_query_channels() {
    let mut d = data();
    let rule = example();
    assert!(rule.bind(&mut d, 4).is_err());
    rule.bind(&mut d, 6).unwrap();
    let cs = &d.fighter.actors.as_ref().unwrap()["@body:6"].components;
    for (name, kind) in
        [("Capsule", OBJ_PAWN), ("ProjectileHurtBox", OBJ_PROJECTILE_DESTRUCTIBLE), ("Box", OBJ_WORLD_DYNAMIC)]
    {
        let c = cs[name].as_obj();
        let info = body_info(c, None).unwrap();
        assert!(info.on);
        assert_eq!(info.kind, kind);
        assert_eq!(response_to(c, 7.), name!("ECR_Overlap"));
    }
    let p = rule.projectile.unwrap();
    let scaled = shape(-20., 60., p.radius, p.half_height, p.scale * 2.);
    assert_eq!((scaled.x, scaled.y0, scaled.y1, scaled.r), (-20., 15., 105., 45.));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn projection_preserves_both_damage_gates_and_all_object_responses() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let game = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &game.chars["tomandjerry"];
    for (temporary, name) in [(false, "Jerry_SpawnedActor_C"), (true, "Jerry_SpawnedActor_TempInvincibility_C")] {
        let native = &source.fighter.actors.as_ref().unwrap()[name];
        let mut d = data();
        let rule = project(source, temporary);
        rule.validate(&d).unwrap();
        rule.bind(&mut d, 6).unwrap();
        assert_eq!(rule.initial().invulnerable, if temporary { 12 } else { 0 });
        assert_eq!(rule.initial().hp, num(&native.p, "JerryHealthHP").unwrap());
        let cs = &d.fighter.actors.as_ref().unwrap()["@body:6"].components;
        assert_eq!(cs.contains_key("Comp_Actor_Destructible"), temporary);
        for key in ["Capsule", "ProjectileHurtBox", "Box"] {
            let a = native.components[key].as_obj();
            let b = cs[key].as_obj();
            let x = body_info(a, None).unwrap();
            let y = body_info(b, None).unwrap();
            assert_eq!((x.on, x.kind, x.profile, x.blocks), (y.on, y.kind, y.profile, y.blocks));
            for i in 0..20 {
                assert_eq!(response_to(a, crate::real(i)), response_to(b, crate::real(i)), "{key} channel {i}");
            }
        }
    }
}
