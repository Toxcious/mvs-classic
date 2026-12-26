//! Validation, sender isolation and rollback of a counted ally bonus.
use super::{super::Status, *};
use serde_json::json;

fn source() -> serde_json::Value {
    json!({
        "shared":[SPEED],
        "follow":{"duration":8,"speed_duration":1,"delay":0.1,"limit":3,"max_stacks":5,"damage":3,"knockback":1.1,
                  "icon":"Icon","start_text":"Begin","hit_text":"Hit"},
        "perks":{
            "one":{"buffs":[PULL],"spawnOnAllies":false},
            "two":{"buffs":[SPLIT],"spawnOnAllies":false}
        }
    })
}

fn install(value: serde_json::Value) -> Result<CharData, String> {
    let source: Status = serde_json::from_value(value).map_err(|why| why.to_string())?;
    let mut d = crate::package::body("mod.test.sender", Default::default());
    source.install(&mut d)?;
    Ok(d)
}

#[test]
fn markers_and_grant_are_scoped_and_exclusive_to_their_roles() {
    let d = install(source()).unwrap();
    assert!(supports_follow(&d));
    assert!(!d.fighter.pawn.contains_key(SHARED_GRANT));
    let mut shared = source();
    shared["follow"]["shared_grant"] = json!(true);
    assert_eq!(install(shared.clone()).unwrap().fighter.pawn[SHARED_GRANT].as_bool(), Some(true));
    shared["follow"]["shared_grant"] = json!("true");
    assert!(install(shared).is_err());
    let perks = d.perks.as_ref().unwrap();
    for (id, suffix) in [("one", "pull"), ("two", "split")] {
        let class = format!("@status.mod.test.sender.#{suffix}");
        assert_eq!(perks.perks[&format!("mod.test.sender#{id}")].buffs, vec![class.clone()]);
        assert!(perks.buffs.contains_key(&class));
        assert_eq!(BuffClass::registered(&class), None);
    }
    let class = "@status.mod.test.sender.#follow_hit";
    assert!(d.fighter.buffs.as_ref().unwrap().contains_key(class));
    assert_eq!(BuffClass::registered(class), Some(BuffClass::PackageHitCounter));
    assert_eq!(BuffClass::registered("@status.mod.test.sender.follow_hit"), None);
    for class in [SPEED, GRANT, PULL, SPLIT, class] {
        assert!(!super::super::direct(class));
        let mut bad = source();
        bad["perks"]["one"]["buffs"][0] = json!(class);
        bad["perks"]["one"]["spawnOnAllies"] = json!(true);
        assert!(install(bad).unwrap_err().contains("one"));
    }
}

#[test]
fn reject_invalid_durations_limits_speed_dependencies_and_foreign_markers() {
    for (field, value) in [
        ("limit", json!(0)),
        ("limit", json!(6)),
        ("delay", json!(8.0)),
        ("duration", json!(0.0)),
        ("speed_duration", json!(0.0)),
        ("damage", json!(-1)),
        ("knockback", json!(-1)),
        ("icon", json!("#")),
    ] {
        let mut bad = source();
        bad["follow"][field] = value;
        assert!(install(bad).unwrap_err().contains(field));
    }
    let mut bad = source();
    bad["shared"] = json!([]);
    assert!(install(bad.clone()).unwrap_err().contains(SPEED));
    bad["follow"].as_object_mut().unwrap().remove("speed_duration");
    install(bad.clone()).unwrap();
    bad["perks"]["one"]["buffs"] = json!(["@status.mod.other.#pull"]);
    assert!(install(bad).unwrap_err().contains("one"));
}

#[test]
#[cfg(feature = "package-parity")]
#[ignore = "needs MVS_STORE"]
fn ally_grant_is_sender_owned_counts_only_after_delay_and_rewinds() {
    use crate::{
        MatchSetup,
        combat::buffs::{Def, buff_damage_mod, buff_signal, tick_buffs},
        events::UiStateOp,
        package::{Definition, lab_world},
        registry::signals::{BuffSignal, BuffSignalArg},
        setup::{MatchPlayer, TeamStyle},
        snapshot::SnapshotRing,
        state::hash_of,
    };
    const ID: &str = "mod.test.sender";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (json, samples) = crate::package::full::reference_source(&data.chars["shaggy"]);
    let mut doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let s = &mut doc["status"];
    s["shared"].as_array_mut().unwrap().push(SPEED.into());
    s["follow"] = source()["follow"].take();
    s["perks"] = source()["perks"].take();
    let json = serde_json::to_vec(&doc).unwrap();
    let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    let player = |id: &str, team, perk: Option<&str>| MatchPlayer {
        character: Some(id.into()),
        team: Some(team),
        perks: perk.map(|key| format!("{ID}#{key}")).into_iter().collect(),
        ..Default::default()
    };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![
            player(ID, 0, Some("one")),
            player("shaggy", 0, None),
            player(ID, 1, Some("two")),
            player("shaggy", 1, None),
        ],
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let (owner, ally, other) = (w.players[0], w.players[1], w.players[2]);
    assert!(pull(&w, owner) && !split(&w, owner) && split(&w, other) && !pull(&w, other));
    grant_follow(&mut w, owner, other);
    grant_follow(&mut w, owner, owner);
    assert!(!has_follow(&w, owner, other) && !has_follow(&w, owner, owner));
    grant_follow(&mut w, owner, ally);
    remove_follow(&mut w, other, ally);
    add_follow_stack(&mut w, other, ally);
    let b = grant(&w, owner, ally).unwrap();
    assert!(!has_follow(&w, other, ally));
    assert!(buff_of(&w, ally, w.lit(SPEED)).is_some());
    let hit = |w: &mut World| {
        buff_signal(w, ally, BuffSignal::HitEnemy, BuffSignalArg { victim: Some(other), ..Default::default() })
    };
    hit(&mut w);
    assert_eq!(buff(&w, b).unwrap().stacks.to_bits(), 0.0_f32.to_bits());
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let replay = |w: &mut World| {
        for _ in 0..to_int32(latent_frames(0.1)) {
            tick_buffs(w, ally, false);
        }
        let class = buff(w, b).unwrap().cls;
        assert!(
            w.fighter(ally).controls.ui_state_ops.iter().any(|op| matches!(op, UiStateOp::Add(v) if v.id == class))
        );
        add_follow_stack(w, owner, ally);
        hit(w);
        assert_eq!(buff(w, b).unwrap().stacks.to_bits(), 2.0_f32.to_bits());
        let mods = buff_damage_mod(w, Def::of(settings(w, b)), false, 2.0).unwrap();
        assert_eq!(mods.v[3].unwrap().to_bits(), 3.0_f32.to_bits());
        assert_eq!(mods.v[4].unwrap().to_bits(), 1.1_f32.to_bits());
        hit(w);
        assert!(!has_follow(w, owner, ally));
        assert!(
            w.fighter(ally).controls.ui_state_ops.iter().any(|op| matches!(op, UiStateOp::Remove(id) if *id == class))
        );
        hash_of(w)
    };
    let hash = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(hash, replay(&mut w));
    grant_follow(&mut w, owner, ally);
    remove_follow(&mut w, owner, ally);
    assert!(!has_follow(&w, owner, ally));
    assert!(buff_of(&w, ally, w.lit(SPEED)).is_some());
}
