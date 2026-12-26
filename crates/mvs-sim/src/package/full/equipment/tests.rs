//! Attachment callbacks keep physical ownership separate from temporary visibility.
use super::*;
use serde_json::json;

#[test]
fn cue_names_reject_empty_private_and_invalid_package_keys() {
    for key in ["", "  ", "#private", "line\nbreak", "pkg_", "pkg_bad/name"] {
        assert!(!cue_name(key));
    }
    assert!(!cue_name(&"x".repeat(193)));
    assert!(!cue_name(&format!("pkg_{}", "a".repeat(93))));
    assert!(cue_name("pkg_valid-1"));
    assert!(cue_name("generic_event"));
}

#[test]
fn attachment_requires_local_tags_slots_and_sampled_sockets() {
    let mut d = crate::package::body("mod.test.gear", Default::default());
    d.def.sub_meshes.push("gear".into());
    let install = |source, d: &mut CharData| serde_json::from_value::<Attachment>(source).unwrap().install(d);
    for (field, bad) in [
        ("tag", json!({"tag":"missing"})),
        ("cooldown_slot", json!({"tag":"gear","cooldown_slot":-1})),
        ("reach", json!({"tag":"gear","wall":{"probe":"socket:tap","anchor":"socket:center","reach":40.}})),
        ("anchor", json!({"tag":"gear","wall":{"probe":"socket:tap","anchor":"socket:center","reach":100.}})),
        ("cues", json!({"tag":"gear","cues":{"socket":"tap","started":"release","complete":"ready"}})),
        (
            "taunt",
            json!({"tag":"gear","taunt":{"priority":0,"aerial":false,"attack":{
            "RequiredButtonInput":4,"RequiredDirectionInput":5,"AttackMontage":"Unknown",
            "Conditions":[],"AllowPreAttackRotation":true}}}),
        ),
    ] {
        let why = install(bad, &mut d).unwrap_err();
        assert!(why.contains(field), "{why}");
        assert!(!installed(&d));
    }
    install(json!({"tag":"gear"}), &mut d).unwrap();
    assert!(installed(&d));
    assert!(!has_cooldown(&d));
    let mut names = Names::default();
    bind(&mut names, &d);
    let owner = names.get(&d.key).unwrap();
    for name in ["@attached", "@detached"] {
        assert!(names.conditions.contains_key(&(owner, names.get(name).unwrap())));
    }
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn attachment_visibility_and_steering_are_independent_and_rewindable() {
    use crate::{
        MatchSetup,
        package::{Definition, lab_world, reference_source},
        setup::MatchPlayer,
        state::hash_of,
    };
    use std::sync::Arc;
    const ID: &str = "mod.test.gear";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    let d = Arc::make_mut(&mut def.0);
    let montage = d.fighter.montages.keys().next().unwrap().clone();
    // The animation fixture does not need any native ability slots.
    let slot = i32::try_from(d.def.abilities.len()).unwrap();
    d.def.abilities.push(mvs_data::def::AbilityDef {
        cooldown: 1.,
        icon: None,
        max_count: 1.,
        start_count: 1.,
        count_cooldown: 0.,
        count_spent_per_trigger: 1.,
        count_refreshed_per_cooldown: 1.,
        cooldown_always_visible: false,
        ally_cooldown_visible: false,
        foe_cooldown_visible: false,
        alternate_cooldowns: None,
        static_ability_cooldown: false,
        static_ammo_cooldown: false,
        refresh_cooldown_on_respawn: false,
    });
    let source = json!({"tag":"rockmesh","cooldown_slot":slot,"taunt":{"priority":0,"aerial":false,"attack":{
        "RequiredButtonInput":4,"RequiredDirectionInput":5,"AttackMontage":montage,
        "Conditions":[],"AllowPreAttackRotation":true}}});
    serde_json::from_value::<Attachment>(source).unwrap().install(d).unwrap();
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let (f, other) = (w.players[0], w.players[1]);
    let tag = w.lit("rockmesh");
    set_attached(&mut w, f, true);
    let saved = w.clone();
    anim::set_sub_mesh(&mut w, f, tag, false);
    assert!(attached(&w, f));
    assert!(w.fighter(f).branching.override_packs.is_some());
    set_attached(&mut w, f, false);
    assert!(!attached(&w, f));
    set_aim(&mut w, f, -0.75);
    set_control(&mut w, f, true);
    set_mirror(&mut w, f, true);
    assert!(!mirror(&w, f));
    set_facing_override(&mut w, f, true);
    assert!(mirror(&w, f) && control(&w, f));
    assert_eq!(aim(&w, f), -0.75);
    assert_eq!(aim(&w, other), 0.);
    ability_cooldown_updated(&mut w, f, slot, false);
    assert!(!attached(&w, f));
    ability_cooldown_updated(&mut w, f, slot + 1, true);
    assert!(!attached(&w, f));
    ability_cooldown_updated(&mut w, f, slot, true);
    assert!(attached(&w, f));
    assert!(!w.fighter(f).pose.sub_hidden.contains(&tag));
    assert!(w.fighter(f).branching.override_packs.is_none());
    set_attached(&mut w, f, false);
    recover(&mut w, f, tag);
    assert!(attached(&w, f));
    assert_ne!(hash_of(&w), hash_of(&saved));
    w.clone_from(&saved);
    assert_eq!(hash_of(&w), hash_of(&saved));
    assert_eq!(aim(&w, f), 0.);
    assert!(attached(&w, f) && !control(&w, f));
}
