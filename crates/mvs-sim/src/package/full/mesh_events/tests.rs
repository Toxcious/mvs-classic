//! A prop lives on its owner's montage. Its composite cuts are view clips,
//! independent of the body clips sampled by combat.
use super::{super::timeline::Timeline, *};
use serde_json::{Value as Json, json};

fn source() -> Json {
    json!({
        "normal_ground":[], "normal_air":[], "special_ground":[], "special_air":[],
        "branch_groups":{}, "sequences":{},
        "montages":{"Step":{
            "name":"Step","length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,
            "blendOutTriggerTime":-1,"rateScale":1,
            "sections":[{"name":"Begin","t":0,"next":"None"}],
            "slots":[{"slot":"FullBody","segments":[{"anim":"PackageBody","animType":"AnimSequence",
              "start":0,"a0":0,"a1":1,"rate":1,"loops":1}]}],
            "notifies":[
                {"cls":SPAWN,"t":0,"dur":0.8,"state":true,"tick":"Queued","track":0,
                 "p":{"Mesh":"Fan","Animation":"Idle"}},
                {"cls":CHANGE,"t":0.2,"dur":0.1,"state":true,"tick":"Queued","track":1,
                 "p":{"Mesh":"Fan","Animation":"Spin","LoopAnimation":true,"MeshIndex":0}}
            ]
        }},
        "mesh_events":{"composites":{"Spin":{"length":1,"rateScale":1,"segments":[
            {"anim":"Turn","animType":"AnimSequence","start":0,"a0":0,"a1":0.25,"rate":1,"loops":2},
            {"anim":"Turn","animType":"AnimSequence","start":0.5,"a0":0,"a1":0.5,"rate":-1,"loops":1}
        ]}}}
    })
}

fn install(v: Json) -> Result<CharData, String> {
    let mut d = crate::package::body("mod.test.mesh", Default::default());
    serde_json::from_value::<Timeline>(v).unwrap().install(&mut d)?;
    Ok(d)
}

#[test]
fn timeline_installs_composite_without_body_samples() {
    let d = install(source()).unwrap();
    assert!(!d.boxes.anims.contains_key("Turn"));
    let c = &d.fighter.mesh_composites.as_ref().unwrap()["Spin"];
    assert_eq!(c.segments[0].loops, 2.);
    assert_eq!(c.segments[1].rate, -1.);
    let mut direct = source();
    direct.as_object_mut().unwrap().remove("mesh_events");
    assert!(install(direct).unwrap().fighter.mesh_composites.is_none());
}

#[test]
fn changes_need_a_live_unambiguous_mesh_and_valid_settings() {
    for (path, bad, part) in [
        ("/0/p/Mesh", json!("None"), "Mesh"),
        ("/1/p/Mesh", json!("Unknown"), "active spawn"),
        ("/1/p/Animation", json!("None"), "Animation"),
        ("/1/p/MeshIndex", json!(1), "MeshIndex"),
        ("/1/t", json!(0.8), "active spawn"),
        ("/1/tick", json!("BranchingPoint"), "queued"),
    ] {
        let mut v = source();
        *v["montages"]["Step"]["notifies"].pointer_mut(path).unwrap() = bad;
        let Err(e) = install(v) else { panic!("accepted {path}") };
        assert!(e.contains("Step.notifies") && e.contains(part), "{e}");
    }
    let mut v = source();
    let notes = v["montages"]["Step"]["notifies"].as_array_mut().unwrap();
    notes.insert(0, notes[0].clone());
    assert!(matches!(install(v), Err(e) if e.contains("overlapping")));
}

#[test]
fn simultaneous_change_before_spawn_can_only_repeat_the_starting_pose() {
    let mut v = source();
    let notes = v["montages"]["Step"]["notifies"].as_array_mut().unwrap();
    notes.swap(0, 1);
    notes[0]["t"] = json!(0);
    notes[1]["p"] = notes[0]["p"].clone();
    notes[1]["p"].as_object_mut().unwrap().remove("MeshIndex");
    install(v.clone()).unwrap();
    v["montages"]["Step"]["notifies"][1]["p"]["LoopAnimation"] = json!(false);
    assert!(matches!(install(v), Err(e) if e.contains("after spawning")));
}

#[test]
fn reject_hidden_nested_and_unbounded_composites() {
    for (path, bad) in [
        ("/length", json!(2)),
        ("/segments/0/anim", json!("Spin")),
        ("/segments/0/anim", json!("Step")),
        ("/segments/0/loops", json!(1025)),
        ("/segments/0/animType", json!("AnimComposite")),
        ("/segments/1/start", json!(0.6)),
        ("/segments/1/rate", json!(0)),
    ] {
        let mut v = source();
        *v["mesh_events"]["composites"]["Spin"].pointer_mut(path).unwrap() = bad;
        assert!(matches!(install(v), Err(e) if e.contains("composites.Spin")), "{path}");
    }
    let mut v = source();
    v["mesh_events"]["composites"]["Unused"] = v["mesh_events"]["composites"]["Spin"].clone();
    assert!(matches!(install(v), Err(e) if e.contains("unused")));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn imported_mesh_events_retain_their_clocks() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native = mvs_data::char_data(&store, "tomandjerry").unwrap();
    let mut d = (*native).clone();
    let events = MeshEvents::project(&d);
    assert!(!events.is_empty());
    d.fighter.mesh_composites = None;
    for n in d.fighter.montages.values().flat_map(|m| &m.notifies) {
        if matches!(n.cls.as_str(), SPAWN | CHANGE) {
            super::super::settings::check("mesh", n).unwrap();
        }
    }
    events.install(&mut d).unwrap();
    assert_eq!(
        serde_json::to_value(&native.fighter.mesh_composites).unwrap(),
        serde_json::to_value(&d.fighter.mesh_composites).unwrap()
    );
}

#[test]
#[ignore = "needs MVS_STORE"]
fn queued_change_replays_on_its_owner_and_expires_with_the_spawn() {
    use crate::{
        MatchSetup, World,
        fighter::anim::{advance_montage, start_montage},
        package::{Definition, lab_world},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
        state::hash_of,
    };
    const ID: &str = "mod.test.mesh";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    serde_json::from_value::<Timeline>(source()).unwrap().install(std::sync::Arc::make_mut(&mut def.0)).unwrap();
    let setup = MatchSetup {
        players: [0, 1]
            .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
            .into(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let (f, other) = (w.players[0], w.players[1]);
    let step = w.lit("Step");
    start_montage(&mut w, f, step, &0, None);
    for _ in 0..5 {
        advance_montage(&mut w, f, 0, 1.);
    }
    let mesh = &w.fighter(f).montages.montage_meshes[0];
    assert_eq!(w.names.str(mesh.anim), "Idle");
    assert!(!mesh.looping);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let replay = |w: &mut World| {
        for _ in 0..10 {
            advance_montage(w, f, 0, 1.);
        }
        let mesh = &w.fighter(f).montages.montage_meshes[0];
        assert_eq!(w.names.str(mesh.anim), "Spin");
        assert!(mesh.looping);
        assert!(w.fighter(other).montages.montage_meshes.is_empty());
        hash_of(w)
    };
    let hash = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(hash, replay(&mut w));
    for _ in 0..36 {
        advance_montage(&mut w, f, 0, 1.);
    }
    assert!(w.fighter(f).montages.montage_meshes.is_empty());
}
