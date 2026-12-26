//! A scripted declaration is an input to one shared constructor and one
//! per-package actor index. Parents must name declared actors of that kind.
use super::super::{Objects, scope, validate_spawners};
use mvs_data::{CharData, Value};
use serde_json::{Value as Json, json};

fn source() -> Json {
    json!({"bodies":{
        "@body:0":{"settings":{"NumberOfActorsAllowed":1}, "components":{}},
        "@shot:31":{
            "settings":{"HitBoxDamage":{"Damage":2,"AdditiveKBMode":"AdditiveKBMode::NewEnumerator1"},
                "HitBoxOn?":true,"EnableProjectileMovement":true,"Supports2DHitboxes":true,
                "MaxLifetime":0.5,"NumberOfActorsAllowed":2},
            "components":{
                "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
                "ProjectileMovement":{"ProjectileGravityScale":1,"bShouldBounce":true,"Bounciness":0.5},
                "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":12},
                "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":12},
                "HurtBox":{"AttachParent":"Capsule"},
                "Comp_Actor_Destructible":{"IsProjectile":true}
            }
        }
    }})
}

#[test]
fn end_cooldown_needs_an_explicit_slot_and_a_declared_alternate_timer() {
    let mut src = source();
    src["bodies"]["@shot:31"]["settings"]["EndCooldown"] = json!(0);
    assert!(matches!(install(src.clone()), Err(e) if e.contains("EndCooldown")));
    let settings = &mut src["bodies"]["@shot:31"]["settings"];
    settings["TriggerAbilityOnSpawnIndex"] = json!(false);
    settings["TriggerAbilityIndex"] = json!(0);
    assert!(matches!(install(src.clone()), Err(e) if e.contains("unknown ability slot")));
    let mut d = crate::package::body("mod.test.entities", Default::default());
    d.def.abilities.push(mvs_data::def::AbilityDef {
        cooldown: -1.,
        icon: None,
        max_count: 0.,
        start_count: 0.,
        count_cooldown: 0.,
        count_spent_per_trigger: 0.,
        count_refreshed_per_cooldown: 0.,
        cooldown_always_visible: false,
        ally_cooldown_visible: false,
        foe_cooldown_visible: false,
        alternate_cooldowns: Some(vec![3.]),
        static_ability_cooldown: false,
        static_ammo_cooldown: false,
        refresh_cooldown_on_respawn: true,
    });
    serde_json::from_value::<Objects>(src.clone()).unwrap().install(&mut d).unwrap();
    src["bodies"]["@shot:31"]["settings"]["EndCooldown"] = json!(1);
    let bad = serde_json::from_value::<Objects>(src).unwrap();
    assert!(bad.install(&mut d).unwrap_err().contains("EndCooldown"));
}

#[test]
fn startup_speed_is_a_single_timed_movement_passive() {
    let mut src = source();
    let pm = &mut src["bodies"]["@shot:31"]["components"]["ProjectileMovement"];
    pm["StartSpeedFactor"] = json!(0.5);
    assert!(matches!(install(src.clone()), Err(e) if e.contains("must be paired")));
    src["bodies"]["@shot:31"]["components"]["ProjectileMovement"]["StartSpeedSeconds"] = json!(0.1);
    let data = install(src.clone()).unwrap();
    let shot = &data.fighter.actors.as_ref().unwrap()["@shot:31"];
    assert_eq!(shot.p["@start_speed"].as_obj().unwrap()["SpeedReduction"], Value::Num(0.5));
    let manager = shot.components["Comp_Pawn_PassiveBuffManager"].as_obj().unwrap();
    let grant = manager["Buffs"].as_arr().unwrap()[0].as_obj().unwrap();
    assert_eq!(grant["Duration"], Value::Num(0.1));
    assert_eq!(grant["BuffSelf"], Value::Bool(true));
    assert_eq!(grant["Buff"].as_str(), Some("Buff_Slow30PercentProjectile_C"));
    for (field, invalid) in [("StartSpeedSeconds", 0.), ("StartSpeedFactor", 0.), ("StartSpeedFactor", 1.01)] {
        let mut bad = src.clone();
        bad["bodies"]["@shot:31"]["components"]["ProjectileMovement"][field] = json!(invalid);
        assert!(install(bad).is_err());
    }
    src["bodies"]["@shot:31"]["settings"]["EnableProjectileMovement"] = json!(false);
    assert!(matches!(install(src), Err(e) if e.contains("requires enabled movement")));
}

#[test]
fn reverse_after_pause_preserves_a_separate_timer_and_requires_independent_motion() {
    let mut src = source();
    src["bodies"]["@shot:31"]["components"]["ProjectileMovement"]["ReverseAfterPause"] = json!(1.6);
    let data = install(src.clone()).unwrap();
    let shot = &data.fighter.actors.as_ref().unwrap()["@shot:31"];
    assert_eq!(shot.p["@launch_reverse"].as_obj().unwrap()["DurationOfPause"], Value::Num(1.6));
    let manager = shot.components[super::PASSIVE].as_obj().unwrap();
    let grant = manager["Buffs"].as_arr().unwrap()[0].as_obj().unwrap();
    assert_eq!(grant["Duration"], Value::Num(0.));
    assert_eq!(grant["StartingStacks"], Value::Num(1.));
    assert_eq!(grant["BuffSelf"], Value::Bool(true));
    assert_eq!(grant["Buff"].as_str(), Some("Buff_C018ReverseProjectile_C"));
    let site = super::super::super::payload::site;
    assert!(site("spawn", &Default::default(), &shot.p, true, true).is_err());
    for (field, invalid) in [("ReverseAfterPause", 0.), ("ReverseAfterPause", 61.), ("StartSpeedFactor", 0.75)] {
        let mut bad = src.clone();
        bad["bodies"]["@shot:31"]["components"]["ProjectileMovement"][field] = json!(invalid);
        assert!(install(bad).is_err());
    }
    src["bodies"]["@shot:31"]["settings"]["EnableProjectileMovement"] = json!(false);
    assert!(matches!(install(src), Err(e) if e.contains("requires enabled movement")));
}

fn install(source: Json) -> Result<CharData, String> {
    let mut d = crate::package::body("mod.test.entities", Default::default());
    serde_json::from_value::<Objects>(source).unwrap().install(&mut d)?;
    Ok(d)
}

#[test]
fn passive_proof_rows_need_local_declarations_and_self_targets() {
    let rows = |key: &str, target: bool| {
        let mut v = source();
        v["bodies"]["@body:0"]["components"][super::PASSIVE] = json!({"Buffs":[{"Buff":key,"BuffSelf":target}]});
        v
    };
    let fire = "Buff_Elemental_Fireproof_C";
    assert!(matches!(install(rows(fire, true)), Err(e) if e.contains(fire)));
    let mut d = crate::package::body("mod.test.entities", Default::default());
    d.fighter.buffs = Some([(fire.into(), Default::default())].into());
    for (name, target, valid) in [(fire, true, true), (fire, false, false), ("@size", true, false)] {
        let objects = serde_json::from_value::<Objects>(rows(name, target)).unwrap();
        assert_eq!(objects.install(&mut d).is_ok(), valid);
    }
}

#[test]
fn parent_filters_are_local_acyclic_and_transitive() {
    let mut v = source();
    for (child, parent) in [("@body:2", "@body:1"), ("@body:1", "@body:0"), ("@shot:30", "@shot:31")] {
        v["bodies"][child] = v["bodies"][if child.starts_with("@shot:") { "@shot:31" } else { "@body:0" }].clone();
        v["bodies"][child]["parent"] = json!(parent);
    }
    let mut d = install(v.clone()).unwrap();
    scope(&mut d).unwrap();
    let actors = d.fighter.actors.as_ref().unwrap();
    assert_eq!(
        actors["@body:2#mod.test.entities"].supers.as_deref(),
        Some("@body:1#mod.test.entities @body:0#mod.test.entities SpawnedActorParent_C Actor")
    );
    assert_eq!(
        actors["@shot:30#mod.test.entities"].supers.as_deref(),
        Some("@shot:31#mod.test.entities ParentProjectilePhysics_C SpawnedActorParent_C Actor")
    );
    for parent in ["@body:0", "@body:2", "@body:3", "@shot:31", "@body:1#mod.test.other", "Native_C"] {
        let mut bad = v.clone();
        bad["bodies"]["@body:0"]["parent"] = json!(parent);
        assert!(install(bad).is_err(), "{parent}");
    }
}

#[test]
fn each_index_is_unique_across_both_kinds_and_bound_to_its_package() {
    let mut d = install(source()).unwrap();
    scope(&mut d).unwrap();
    let actors = d.fighter.actors.unwrap();
    assert_eq!(actors.len(), 2);
    let body = &actors["@body:0#mod.test.entities"];
    assert_eq!(body.supers.as_deref(), Some("SpawnedActorParent_C Actor"));
    assert!(!body.p.contains_key("MaxLifetime"));
    let shot = &actors["@shot:31#mod.test.entities"];
    assert_eq!(shot.supers.as_deref(), Some("ParentProjectilePhysics_C SpawnedActorParent_C Actor"));
    for role in ["@body:31", "@body:53", "@shot:00", "@body:-1", "@shot:1#mod.test.other", "Native_C"] {
        let mut v = source();
        v["bodies"][role] = v["bodies"]["@body:0"].clone();
        assert!(install(v).is_err(), "{role}");
    }
}

#[test]
fn named_collision_profiles_are_installed_on_both_hit_modes_and_the_hurt_box() {
    let d = install(source()).unwrap();
    let cs = &d.fighter.actors.as_ref().unwrap()["@shot:31"].components;
    for (name, profile) in [("HitBox", "HitBox"), ("HitBox2D", "HitBox"), ("HurtBox", "ProjectileDestructible")] {
        let c = cs[name].as_obj().unwrap();
        let b = crate::fighter::traces::body_info(Some(c), None).unwrap();
        assert_eq!(b.kind, crate::world::profiles::profile(profile).unwrap().0);
        let mut bad = source();
        bad["bodies"]["@shot:31"]["components"][name]["BodyInstance"] = json!({"CollisionProfileName":"NoCollision"});
        assert!(matches!(install(bad), Err(e) if e.contains("BodyInstance")));
    }
}

#[test]
fn spawn_costs_need_an_existing_local_slot_even_when_using_the_default() {
    for role in ["@shot:31", "@body:0"] {
        for setting in [
            json!({"TriggerAbilityIndex":0}),
            json!({"TriggerAbilityOnSpawnIndex":true}),
            json!({"TriggerAbilityOnSpawnIndex":true,"TriggerAbilityIndex":-1}),
            json!({"TriggerAbilityOnSpawnIndex":true,"TriggerAbilityIndex":0.5}),
            json!({"TriggerAbilityOnSpawnIndex":true,"TriggerAbilityIndex":256}),
        ] {
            let mut bad = source();
            bad["bodies"][role]["settings"].as_object_mut().unwrap().extend(setting.as_object().unwrap().clone());
            assert!(matches!(install(bad), Err(e) if e.contains("TriggerAbility")));
        }
    }
}

#[test]
fn reflected_shot_angles_and_life_are_scoped_to_reflection() {
    let mut v = source();
    let settings = &mut v["bodies"]["@shot:31"]["settings"];
    settings["CanBeReflected"] = json!(true);
    settings["CanAimReflect"] = json!(true);
    settings["MinReflectAngle"] = json!(-20);
    settings["MaxReflectAngle"] = json!(20);
    settings["InitialLifeSpan"] = json!(2);
    let d = install(v.clone()).unwrap();
    let settings = &d.fighter.actors.as_ref().unwrap()["@shot:31"].p;
    assert_eq!(settings["MaxLifetime"], Value::Num(0.5));
    assert_eq!(settings["InitialLifeSpan"], Value::Num(2.));
    for (field, invalid) in [
        ("InitialLifeSpan", json!(0)),
        ("InitialLifeSpan", json!(61)),
        ("CanAimReflect", json!(1)),
        ("MinReflectAngle", json!(1)),
        ("MaxReflectAngle", json!(181)),
    ] {
        let mut bad = v.clone();
        bad["bodies"]["@shot:31"]["settings"][field] = invalid;
        assert!(matches!(install(bad), Err(e) if e.contains(field)));
    }
    v["bodies"]["@shot:31"]["settings"].as_object_mut().unwrap().remove("MinReflectAngle");
    assert!(matches!(install(v), Err(e) if e.contains("MinReflectAngle")));
}

#[test]
fn only_consumed_settings_and_valid_component_trees_are_accepted() {
    for (path, bad) in [
        ("@body:0/settings/NumberOfActorsAllowed", json!(0)),
        ("@body:0/settings/MaxLifetime", json!(0)),
        ("@body:0/settings/NumberOfActorsAllowed", json!(33)),
        ("@body:0/settings/CanBeReflected", json!(true)),
        ("@body:0/components/ProjectileMovement", json!({})),
        ("@shot:31/settings/InitialLifeSpan", json!(1)),
        ("@shot:31/settings/PolymorphScaleUp?", json!(1)),
        ("@shot:31/settings/Ak Death Location", json!("None")),
        ("@shot:31/settings/DeathVFXScale", json!({"X":1,"Y":2,"Z":1})),
        ("@shot:31/settings/HitBoxDamage/AttackAnimation", json!("Peer")),
        ("@shot:31/settings/HitBoxDamage/Damage", json!(-1)),
        ("@shot:31/components/ProjectileMovement/Bounciness", json!(1.5)),
        ("@shot:31/components/ProjectileMovement/bIsHomingProjectile", json!(true)),
        ("@shot:31/components/HitBox/SphereRadius", json!(0)),
        ("@shot:31/components/HurtBox/AttachParent", json!("HurtBox")),
        ("@shot:31/components/HitBox2D/ComponentTags", json!(["HitBox"])),
        ("@shot:31/components/Capsule/BodyInstance/CollisionProfileName", json!("Ghost")),
    ] {
        let mut v = source();
        let mut obj = &mut v["bodies"];
        for key in path.split('/') {
            obj = &mut obj[key];
        }
        *obj = bad;
        let Err(e) = install(v) else { panic!("accepted {path}") };
        assert!(e.contains(path.rsplit('/').next().unwrap()), "{e}");
    }
    let mut v = source();
    v["bodies"]["@shot:31"]["components"]["Capsule"]["BodyInstance"]["CollisionProfileName"] =
        json!("ProjectileNavNoPlatform");
    assert!(matches!(install(v), Err(e) if e.contains("Platform ECR_Ignore")));
}

#[test]
fn owner_markers_are_scoped_to_non_reflectable_shot_contacts() {
    let rows = |other: bool| {
        serde_json::from_value(json!({"AppliedBuffs":"@mark:1",
        "ApplyBuffSelf?":true,"ApplyBuffHit?":other}))
        .unwrap()
    };
    super::check_fields("grant", "shot_contact", &rows(false)).unwrap();
    assert!(super::check_fields("grant", "shot_contact", &rows(true)).is_err());
    assert!(super::check_fields("grant", "contact", &rows(false)).is_err());
    let mut v = source();
    let settings = &mut v["bodies"]["@shot:31"]["settings"];
    settings["CanBeReflected"] = json!(true);
    settings["On Hit Buffs"] = json!({"OnHitBuffs":[rows(false)]});
    assert!(matches!(install(v), Err(e) if e.contains("must keep their owner")));
}

#[test]
fn radius_growth_and_hit_voice_are_optional_shot_options() {
    let mut v = source();
    let p = &mut v["bodies"]["@shot:31"]["settings"];
    p["GrowRadius"] = json!(true);
    p["HitVoice"] = json!("ability_ping");
    assert!(matches!(install(v.clone()), Err(e) if e.contains("HitVoiceChance")));
    v["bodies"]["@shot:31"]["settings"]["HitVoiceChance"] = json!(0.1);
    install(v.clone()).unwrap();
    for (field, bad) in [("HitVoice", json!("bad#alias")), ("GrowRadius", json!(1)), ("HitVoiceChance", json!(1.1))] {
        let mut row = v.clone();
        row["bodies"]["@shot:31"]["settings"][field] = bad;
        assert!(matches!(install(row), Err(e) if e.contains(field)));
    }
}

#[test]
fn weighted_launches_are_local_acyclic_and_bounded() {
    let mut v = source();
    let base = v["bodies"]["@shot:31"].clone();
    let name = |i| format!("@shot:{i}");
    for i in 48..=52 {
        let mut row = base.clone();
        if i < 52 {
            row["end_spawn"] = json!({"role":name(i+1),"chance":0.5,
                "direction":[-1,0],"offset":[2,-3],"speed":123,"max_speed":246});
        }
        v["bodies"][name(i)] = row;
    }
    let mut d = install(v.clone()).unwrap();
    scope(&mut d).unwrap();
    let props = &d.fighter.actors.as_ref().unwrap()["@shot:48#mod.test.entities"].p;
    assert_eq!(props["ActorClassSpawnedAtDeath"].as_str(), Some("@shot:49#mod.test.entities"));
    assert_eq!(props["SpawnAtDeathChance"], Value::Num(0.5));
    assert_eq!(props["@end_y"], Value::Num(-3.));
    for role in ["@body:0", "@shot:47", "@shot:48", "@shot:49#mod.peer", "Native_C"] {
        let mut bad = v.clone();
        bad["bodies"]["@shot:48"]["end_spawn"]["role"] = json!(role);
        assert!(matches!(install(bad), Err(e) if e.contains("end_spawn")), "{role}");
    }
    for bad_link in [json!({"role":"@shot:31","chance":1}), json!({"role":"@shot:49","chance":1})] {
        let mut bad = v.clone();
        bad["bodies"]["@shot:52"]["end_spawn"] = bad_link;
        assert!(matches!(install(bad), Err(e) if e.contains("longer than 4")));
    }
    for (field, invalid) in [
        ("chance", json!(-0.1)),
        ("chance", json!(1.1)),
        ("direction", json!([1.1, 0])),
        ("offset", json!([0, -65536])),
        ("speed", json!(-1)),
        ("max_speed", json!(65536)),
        ("item_scale", json!(1)),
        ("inherit_scale", json!(true)),
    ] {
        let mut bad = v.clone();
        bad["bodies"]["@shot:48"]["end_spawn"][field] = invalid;
        assert!(matches!(install(bad), Err(e) if e.contains("end_spawn")), "{field}");
    }
    v["bodies"]["@body:0"]["end_spawn"] = json!({"role":"@shot:31","chance":1});
    assert!(matches!(install(v), Err(e) if e.contains("requires a shot")));
}

#[test]
fn a_timer_can_be_inert_and_a_stationary_shot_can_arm_late() {
    let mut v = source();
    let row = &mut v["bodies"]["@shot:31"];
    row["settings"] = json!({"HitBoxDamage":{},"HitBoxOn?":false,"EnableProjectileMovement":false,"MaxLifetime":0.5});
    let cs = row["components"].as_object_mut().unwrap();
    for name in ["HurtBox", "HitBox2D", "Comp_Actor_Destructible"] {
        cs.remove(name);
    }
    let hit = cs.remove("HitBox").unwrap();
    install(v.clone()).unwrap();
    v["bodies"]["@shot:31"]["settings"]["HitDelay"] = json!(0.1);
    assert!(matches!(install(v.clone()), Err(e) if e.contains("HitDelay")));
    v["bodies"]["@shot:31"]["settings"]["HitBoxOn?"] = json!(true);
    assert!(matches!(install(v.clone()), Err(e) if e.contains("HitBox")));
    let mut point = v.clone();
    point["bodies"]["@shot:31"]["settings"]["PointHit"] = json!(true);
    install(point.clone()).unwrap();
    point["bodies"]["@shot:31"]["components"]["HitBox"] = hit.clone();
    assert!(matches!(install(point), Err(e) if e.contains("PointHit")));
    v["bodies"]["@shot:31"]["components"]["HitBox"] = hit;
    install(v.clone()).unwrap();
    v["bodies"]["@shot:31"]["settings"]["CanBeReflected"] = json!(true);
    assert!(matches!(install(v), Err(e) if e.contains("HurtBox")));
}

#[test]
fn flight_cues_have_a_single_stop_and_need_no_homing() {
    let mut v = source();
    let shot = &mut v["bodies"]["@shot:31"];
    shot["settings"]["FlightStop"] = json!("pkg_stop");
    assert!(matches!(install(v.clone()), Err(e) if e.contains("FlightLoop")));
    v["bodies"]["@shot:31"]["settings"]["FlightLoop"] = json!("pkg_start");
    install(v.clone()).unwrap();
    let shot = &mut v["bodies"]["@shot:31"];
    shot["settings"]["LocalMinDistance"] = json!(500.);
    shot["settings"]["HomingLoop"] = json!("pkg_second");
    shot["components"]["ProjectileMovement"] = json!({
        "bIsHomingProjectile":true,"HomingAccelerationMagnitude":123,"MaxSpeed":200
    });
    assert!(matches!(install(v), Err(e) if e.contains("conflicts with HomingLoop")));
}

#[test]
fn homing_options_require_a_moving_shot_and_valid_cues() {
    let mut v = source();
    let shot = &mut v["bodies"]["@shot:31"];
    shot["components"]["ProjectileMovement"] = json!({
        "bIsHomingProjectile":true,"HomingAccelerationMagnitude":123,"MaxSpeed":200
    });
    shot["settings"]["HomingLoop"] = json!("pkg_loop");
    shot["settings"]["TargetFrontOnly"] = json!(true);
    assert!(matches!(install(v.clone()), Err(e) if e.contains("LocalMinDistance")));
    v["bodies"]["@shot:31"]["settings"]["LocalMinDistance"] = json!(500.);
    install(v.clone()).unwrap();
    for (key, bad) in
        [("HomingLoop", json!("pkg_#bad")), ("EnableProjectileMovement", json!(false)), ("LocalMinDistance", json!(-1))]
    {
        let mut invalid = v.clone();
        invalid["bodies"]["@shot:31"]["settings"][key] = bad;
        assert!(install(invalid).is_err(), "{key}");
    }
    let mut missing = v.clone();
    let cfg = missing["bodies"]["@shot:31"]["settings"].as_object_mut().unwrap();
    cfg.remove("HomingLoop");
    cfg.insert("HomingStop".into(), json!("pkg_stop"));
    assert!(matches!(install(missing), Err(e) if e.contains("HomingLoop")));
    v["bodies"]["@shot:31"]["components"]["ProjectileMovement"] = json!({});
    assert!(install(v).is_err());
}

#[test]
fn platform_overrides_must_supply_the_channel_and_response_used_by_the_projectile() {
    let shot = |profile: &str, row: Json| {
        let mut v = source();
        v["bodies"]["@shot:31"]["components"]["Capsule"]["BodyInstance"] = json!({
            "CollisionProfileName": profile,
            "CollisionResponses": {"ResponseArray": [row]}
        });
        install(v)
    };
    for profile in ["ProjectileNavNoPlatform", "ProjectileNavPlatform"] {
        shot(profile, json!({"Channel":"Platform", "Response":"ECR_Ignore"})).unwrap();
        for (row, field) in [
            (json!({"Response":"ECR_Ignore"}), "Channel"),
            (json!({"Channel":"Platform"}), "Response"),
            (json!({"Channel":"Pawn", "Response":"ECR_Ignore"}), "Channel"),
        ] {
            let Err(why) = shot(profile, row) else { panic!("accepted invalid {field} for {profile}") };
            assert!(why.contains(&format!("ResponseArray[0].{field}")), "{why}");
        }
    }
    let block = json!({"Channel":"Platform", "Response":"ECR_Block"});
    shot("ProjectileNavPlatform", block.clone()).unwrap();
    assert!(matches!(shot("ProjectileNavNoPlatform", block), Err(e) if e.contains("Platform ECR_Ignore")));
}

#[test]
fn spawners_reject_ignored_motion_and_qualify_the_local_class_only() {
    let site = |role: &str, values: Json| {
        let mut d = install(source()).unwrap();
        let mut n: mvs_data::fighter::Notify = serde_json::from_value(json!({
            "cls":"AnimNotify_Spawner_C","t":0,"dur":1,"state":true,"tick":"Queued","track":0,"p":values
        }))
        .unwrap();
        n.p.insert("ActorClass".into(), Value::Str(role.into()));
        d.def.seq_notifies.insert("Test".into(), vec![n]);
        d
    };
    for bad in [
        json!({"InitialSpeed":5}),
        json!({"AimOn":true}),
        json!({"AttachToActor":true}),
        json!({"Socket":"Head"}),
        json!({"Transforms":{"Translation":{"X":1}}}),
    ] {
        assert!(validate_spawners(&site("@body:0", bad)).is_err());
    }
    for bad in
        [json!({"InitialSpeed":-1}), json!({"Transforms":{"Scale3D":{"X":1,"Y":2,"Z":1}}}), json!({"Socket":"Missing"})]
    {
        assert!(validate_spawners(&site("@shot:31", bad)).is_err());
    }
    validate_spawners(&site("@shot:31", json!({"AttachToActor":true}))).unwrap();
    validate_spawners(&site("@shot:31", json!({"LifetimeSeconds":0.25}))).unwrap();
    for (role, invalid) in [
        ("@shot:31", json!({"EndSpawnChance":1})),
        ("@shot:31", json!({"LifetimeSeconds":0})),
        ("@shot:31", json!({"LifetimeSeconds":61})),
        ("@body:0", json!({"LifetimeSeconds":1})),
    ] {
        assert!(validate_spawners(&site(role, invalid)).is_err());
    }
    let mut attached = site("@shot:31", json!({"AttachToActor":true}));
    let actor = attached.fighter.actors.as_mut().unwrap().get_mut("@shot:31").unwrap();
    actor.p.insert("HitDelay".into(), Value::Num(0.2));
    assert!(validate_spawners(&attached).unwrap_err().contains("HitDelay"));
    let mut d = site("@shot:31", json!({"AimOn":true}));
    let notes = &mut d.def.seq_notifies["Test"];
    let mut activate = notes[0].clone();
    activate.cls = "AnimNotify_ActivateSpawned_C".into();
    activate.p =
        serde_json::from_value(json!({"SpawnedActorClass":"ProjectileAimer_C","ActivateAllObjects":true})).unwrap();
    notes.push(activate);
    validate_spawners(&d).unwrap();
    scope(&mut d).unwrap();
    let notes = &d.def.seq_notifies["Test"];
    assert_eq!(notes[0].p["ActorClass"].as_str(), Some("@shot:31#mod.test.entities"));
    assert_eq!(notes[1].p["SpawnedActorClass"].as_str(), Some("ProjectileAimer_C"));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn developer_projection_binds_all_registered_sources_without_native_aliases() {
    use crate::actors::classes::ProjectileClass;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native = mvs_data::char_data(&store, "tomandjerry").unwrap();
    let actors = Objects::project(&native).bodies;
    assert_eq!(actors.len(), 14);
    assert!(!actors.contains_key("Cheese_SpawnedActor_C"));
    let mut body_count = 0;
    let mut names = vec![];
    let mut source = json!({"bodies":{}});
    for (index, (name, body)) in actors.into_iter().enumerate() {
        let kind = if ProjectileClass::ALL.iter().any(|c| c.name() == name) {
            "@shot"
        } else {
            body_count += 1;
            "@body"
        };
        let role = format!("{kind}:{index}");
        source["bodies"][&role] = serde_json::to_value(body).unwrap();
        names.push((name, role));
    }
    assert_eq!(body_count, 5);
    let mut links = 0;
    for (_, role) in &names {
        let row = &mut source["bodies"][role];
        if let Some(parent) = row.get_mut("parent") {
            let original = parent.as_str().unwrap();
            let (_, local) = names.iter().find(|(key, _)| key == original).unwrap();
            *parent = json!(local);
            links += 1;
        }
    }
    assert_eq!(links, 3);
    let mut d = crate::package::body("mod.test.entities", Default::default());
    d.def.abilities.clone_from(&native.def.abilities);
    d.fighter.buffs.clone_from(&native.fighter.buffs);
    serde_json::from_value::<Objects>(source).unwrap().install(&mut d).unwrap();
    for (name, role) in names {
        let raw = &native.fighter.actors.as_ref().unwrap()[&name];
        let actor = &d.fighter.actors.as_ref().unwrap()[&role];
        assert_eq!(actor.components.get(super::PASSIVE), raw.components.get(super::PASSIVE), "{name}");
        for key in ["TriggerAbilityOnSpawnIndex", "TriggerAbilityIndex", "Ak Death Location", "PolymorphScaleUp?"] {
            assert_eq!(actor.p.get(key), raw.p.get(key), "{name}.{key}");
        }
        if role.starts_with("@shot:") {
            for key in ["Capsule", "HitBox", "HitBox2D", "HurtBox"] {
                let expected = raw.components[key].as_obj();
                let actual = actor.components[key].as_obj();
                let info = |p| crate::fighter::traces::body_info(p, None).unwrap();
                assert_eq!(info(expected), info(actual), "{name}.{key}");
                let types = crate::combat::spawned_hits::actor_body_types;
                assert_eq!(types(expected), types(actual), "{name}.{key}");
            }
        }
    }
    scope(&mut d).unwrap();
    assert!(d.fighter.actors.unwrap().keys().all(|k| k.ends_with("#mod.test.entities")));
}
