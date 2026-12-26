//! Pawn and actor montage checks at the full package boundary.
use super::*;
use mvs_data::fighter::ActorDef;
use serde_json::json;

fn owner() -> CharData {
    let mut d = body();
    d.fighter.actors = Some(
        ["@shot:0", "@body:1"]
            .into_iter()
            .map(|k| {
                (
                    k.to_owned(),
                    ActorDef { p: Default::default(), components: Default::default(), supers: None, ifaces: None },
                )
            })
            .collect(),
    );
    d
}

fn note(class: &str, fields: serde_json::Value) -> Notify {
    let mut n = state(class);
    n.p = serde_json::from_value(fields).unwrap();
    n
}

fn point() -> Notify {
    let mut n = note(POINT, json!({"NotifyName":"Launch"}));
    n.tick = NotifyTick::BranchingPoint;
    n.state = false;
    n.dur = 0.;
    n
}

fn actor_timeline(n: Notify) -> Timeline {
    let mut t = one();
    let mut actor = t.montages["Palm"].clone();
    actor.notifies.push(n);
    t.actor_montages.insert("Palm".into(), actor);
    t
}

#[test]
fn each_mesh_keeps_its_own_montage_and_marker() {
    let mut t = actor_timeline(point());
    let mut window = note(WINDOW, json!({"NotifyName":"Windup"}));
    window.tick = NotifyTick::BranchingPoint;
    t.montages["Palm"].notifies.push(window);
    let mut d = owner();
    t.install(&mut d).unwrap();
    assert_eq!(d.fighter.montages["Palm"].notifies[0].cls, WINDOW);
    assert_eq!(d.fighter.actor_montages.unwrap()["Palm"].notifies[0].cls, POINT);
    assert!(actor_timeline(point()).install(&mut body()).unwrap_err().contains("local scripted actor"));
    let mut bad = actor_timeline(state("AnimNotify_Spawner_C"));
    assert!(bad.install(&mut owner()).unwrap_err().contains("unsupported actor notify"));
    bad = actor_timeline(point());
    bad.actor_montages["Palm"].notifies = vec![point(); 33];
    assert!(bad.install(&mut owner()).unwrap_err().contains("32 marker events"));
}

#[test]
fn markers_require_a_name_and_a_branching_point() {
    let mut p = point();
    p.tick = NotifyTick::Queued;
    assert!(actor_timeline(p).install(&mut owner()).unwrap_err().contains("branching point"));
    for fields in [json!({}), json!({"NotifyName":"None"}), json!({"NotifyName":42})] {
        let mut p = point();
        p.p = serde_json::from_value(fields).unwrap();
        assert!(actor_timeline(p).install(&mut owner()).unwrap_err().contains(".NotifyName"));
    }
}

fn pawn(entries: Vec<Notify>) -> Result<(), String> {
    let mut t = one();
    t.montages["Palm"].notifies = entries;
    t.install(&mut owner())
}

fn activate(key: &str, slots: serde_json::Value) -> Notify {
    note(
        "AnimNotify_ActivateSpawned_C",
        json!({
            "SpawnedActorClass":key, "ActivateAllObjects":true, "ActivationConditions":slots
        }),
    )
}

#[test]
fn activation_selects_a_declared_class_and_unique_boolean_slots() {
    let slot = json!({"ConditionNumber":7,"ConditionValue":false});
    for key in ["@shot:0", "@body:1"] {
        pawn(vec![activate(key, json!([slot, {"ConditionNumber":0,"ConditionValue":true}]))]).unwrap();
    }
    for key in ["@shot:00", "@body:01", "@body:0", "@shot:53", "OtherActor_C"] {
        assert!(pawn(vec![activate(key, json!([]))]).unwrap_err().contains("SpawnedActorClass"));
    }
    for (slots, why) in [
        (json!([slot, slot]), "duplicate"),
        (json!([{"ConditionNumber":8,"ConditionValue":true}]), "ConditionNumber"),
        (json!([{"ConditionNumber":1}]), "ConditionValue"),
        (json!([{"ConditionNumber":1,"ConditionValue":1}]), "ConditionValue"),
    ] {
        assert!(pawn(vec![activate("@body:1", slots)]).unwrap_err().contains(why));
    }
    let no_pick = note("AnimNotify_ActivateSpawned_C", json!({"SpawnedActorClass":"@body:1"}));
    assert!(pawn(vec![no_pick]).unwrap_err().contains("ActivateAllObjects"));
}

#[test]
fn one_conditional_shot_can_override_an_earlier_aimer() {
    let first = note("AnimNotify_Spawner_C", json!({"ActorClass":"@shot:0","AimOn":true}));
    let mut second = note(
        "AnimNotify_ConditionalSpawner_C",
        json!({
            "ActorClass":"@shot:0","AimOn":true, "AimInfo":{"AimType":3}, "Conditions":["PlayerInAirCondition_C"]
        }),
    );
    second.t = 0.02;
    let mut fire = note("AnimNotify_ActivateSpawned_C", json!({"SpawnedActorClass":AIMER,"ActivateAllObjects":true}));
    fire.t = 0.05;
    let check = |second: Notify| pawn(vec![first.clone(), second, fire.clone()]);
    check(second.clone()).unwrap();
    assert!(pawn(vec![first.clone(), second.clone(), second.clone(), fire.clone()]).is_err());
    second.p.insert("ActorClass".into(), Value::Str("@body:1".into()));
    assert!(check(second.clone()).is_err());
    second.p.insert("ActorClass".into(), Value::Str("@shot:0".into()));
    second.p.insert("Conditions".into(), Value::Arr(vec![Value::Null]));
    assert!(check(second).is_err());
}

#[test]
fn only_a_running_shot_spawner_can_use_the_aimer() {
    let spawn =
        |actor, aim| note("AnimNotify_Spawner_C", json!({"ActorClass":actor, "AimOn":true, "AimInfo":{"AimType":aim}}));
    let shot = spawn("@shot:0", 0);
    let mut fire = note("AnimNotify_ActivateSpawned_C", json!({"SpawnedActorClass":AIMER,"ActivateAllObjects":true}));
    fire.t = 0.05;
    pawn(vec![shot.clone(), fire.clone()]).unwrap();
    for mut list in [
        vec![],
        vec![shot.clone(), shot.clone()],
        vec![spawn("@shot:0", 2)],
        vec![spawn("@body:1", 0)],
        vec![state("AnimNotify_AimItemThrow_C")],
    ] {
        list.push(fire.clone());
        assert!(pawn(list).unwrap_err().contains("SpawnedActorClass"));
    }
    fire.t = shot.dur;
    assert!(pawn(vec![shot, fire]).unwrap_err().contains("no active AimOn"));
    assert!(pawn(vec![spawn(AIMER, 0)]).unwrap_err().contains("ActorClass"));
}
