//! Timers and class templates of a placed hazard.
use super::*;

fn example() -> Hazard {
    serde_json::from_str(
        r#"{
        "trigger_radius":70,"hit_radius":90,"hurt_radius":22,
        "arm_delay":0.1,"trigger_delay":0.05,"timeout":1,
        "hit_duration":0.2,"destroy_delay":0.3,
        "hit":{"Damage":3,"HitEachActorOnlyOnce":true}
    }"#,
    )
    .unwrap()
}

#[test]
fn snap_is_once_even_after_its_timer_fires() {
    let rule = example();
    let mut h = rule.initial();
    assert_eq!((h.arm_at, h.timeout_at), (6, 60));
    assert!(h.bait_visible && h.aura && !h.sprung);
    assert!(schedule(&mut h, 6, rule.trigger_delay));
    assert!(h.sprung && !h.bait_visible && h.aura && !h.audio_once);
    assert!(!schedule(&mut h, 8, rule.trigger_delay));
    assert!(!due(&mut h.detonate, 8));
    assert!(due(&mut h.detonate, 9));
    assert!(!due(&mut h.detonate, 10));
    assert!(!schedule(&mut h, 60, rule.trigger_delay));
    assert!(activate(&mut h, 9, rule.hit_duration, rule.destroy_delay));
    assert!(!h.aura && h.active);
}

#[test]
fn ground_probe_and_cues_are_checked_before_spawning() {
    let d = crate::package::body("mod.test.hazard", Default::default());
    let mut rule = example();
    let ground = |end_depth: u16| {
        serde_json::from_value(serde_json::json!({
            "start_depth":20,"end_depth":end_depth,"half_width":30,"half_depth":30,"carry":true
        }))
        .unwrap()
    };
    rule.ground = Some(ground(20));
    assert!(rule.validate(&d).is_err());
    rule.ground = Some(ground(30));
    rule.sounds = Some(Sounds { contact: Some("pkg_ping".into()), timeout: None, bait: None });
    rule.validate(&d).unwrap();
    for event in ["", "pkg_", "pkg_escape#actor", "pkg_/"] {
        rule.sounds.as_mut().unwrap().contact = Some(event.into());
        assert!(rule.validate(&d).is_err());
    }
    rule.sounds = Some(Sounds { contact: None, timeout: None, bait: Some("pkg_ping".into()) });
    assert!(rule.validate(&d).is_err());
}

#[test]
fn invalid_delays_shapes_and_unsupported_contact_data_are_rejected() {
    let d = crate::package::body("mod.test.hazard", Default::default());
    example().validate(&d).unwrap();
    for rule in [
        Hazard { trigger_radius: 0., ..example() },
        Hazard { hurt_radius: Real::INFINITY, ..example() },
        Hazard { arm_delay: 1., ..example() },
        Hazard { destroy_delay: 0.1, ..example() },
        Hazard { bait: Some(Bait { damage: 2., base_knock_back: 80., knock_back_scaling: 1. }), ..example() },
    ] {
        assert!(rule.validate(&d).is_err());
    }
    let mut rule = example();
    rule.hit.insert("HitOnlyOneFighter".into(), Value::Bool(true));
    assert!(rule.validate(&d).is_err());
    rule.hit.insert("HitOnlyOneFighter".into(), Value::Bool(false));
    rule.hit.insert("Unknown".into(), Value::Bool(false));
    assert!(rule.validate(&d).is_err());
}

#[test]
fn melee_and_actor_hits_read_the_bound_channels() {
    let mut d = crate::package::body("mod.test.hazard", Default::default());
    let rule = example();
    assert!(rule.bind(&mut d, 3).is_err());
    let actor = mvs_data::fighter::ActorDef { p: Props::new(), components: Props::new(), supers: None, ifaces: None };
    d.fighter.actors = Some([("@body:3".into(), actor)].into());
    rule.bind(&mut d, 3).unwrap();
    let components = &d.fighter.actors.as_ref().unwrap()["@body:3"].components;
    let info = body_info(components["ProjectileCollision"].as_obj(), None).unwrap();
    assert!(info.on);
    assert_eq!(info.kind, OBJ_PROJECTILE_DESTRUCTIBLE);
    let response = |key: &str| crate::fighter::traces::response_to(components[key].as_obj(), 7.); // HitBox
    assert_eq!(response("Capsule"), name!("ECR_Ignore"));
    assert_eq!(response("ProjectileCollision"), name!("ECR_Overlap"));
    assert_eq!(crate::combat::spawned_hits::hit_box_types(components["HitBox"].as_obj()), rule.initial().hit_types);
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn imported_hazard_uses_native_shape_defaults_and_checked_hit_fields() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &data.chars["tomandjerry"];
    let mut rule = project(source);
    assert_eq!(rule.hurt_radius, 32.);
    assert!(rule.bait.take().is_some());
    assert!(rule.sounds.as_mut().unwrap().bait.take().is_some());
    // The follow status is installed separately by the status compiler.
    rule.validate(source).unwrap();
}

#[test]
fn repeats_do_not_extend_pending_delays() {
    let mut h = HazardState::default();
    assert!(activate(&mut h, 10, 0.1, 0.4));
    assert!(!activate(&mut h, 11, 0.1, 0.4));
    let off = 10 + frames(0.1);
    assert!(!due(&mut h.off, off - 1));
    assert!(due(&mut h.off, off));
    h.active = false;
    assert!(activate(&mut h, off + 1, 0.1, 0.4));
    assert_eq!(h.off, Some(off + 1 + frames(0.1)));
    assert_eq!(h.destroy, Some(10 + frames(0.4)));
}
