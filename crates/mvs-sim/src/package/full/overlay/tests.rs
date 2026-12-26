//! A synthetic two-bone layer and a projection from the local import.

use super::*;
use crate::package::full::{geometry::Geometry, graph::Graph, hooks::Hooks};
use serde_json::json;

const ID: &str = "mod.test.overlay";

fn overlay() -> Overlay {
    serde_json::from_str(r#"{"node":"Dial","mask":"hand"}"#).unwrap()
}

fn body() -> CharData {
    let mut d = crate::package::body(ID, Default::default());
    let clips = ["PackageBody", "Left", "Right"].map(|name| {
        json!({
            "name":name,"frames":1,"length":1,"rate":1,"root_motion":false
        })
    });
    let geo = json!({
        "mesh_scale":1,"mesh_z":0,
        "shapes":[
            {"kind":"hurt","name":"Body","bone":"Root","radius":2},
            {"kind":"hit","name":"Hand","bone":"Tip","radius":1}
        ],
        "clips":clips,
        "skel":{
            "bones":[
                {"name":"Root","rest":[0,0,0,0,0,0,1,1,1,1]},
                {"name":"Tip","parent":0,"rest":[0,0,0,0,0,0,1,1,1,1]}
            ],
            "attachments":[
                {"bone":0,"location":[0,0,0],"rotation":[0,0,0,1]},
                {"bone":1,"location":[0,0,0],"rotation":[0,0,0,1]}
            ],
            "masks":{"hand":[1]},
            "clips":[
                {"name":"PackageBody","channels":[0,0]},
                {"name":"Left","channels":[0,0]},
                {"name":"Right","channels":[0,0]}
            ]
        }
    });
    let mut words = [0f32, 0., 0., 0., 0., 1., 0., 0., 0., 1.].repeat(3);
    for x in [0., 1., -1.] {
        words.extend([0., 0., 0., 0., 0., 0., 1., 1., 1., 1.]);
        words.extend([x, 0., 0., 0., 0., 0., 1., 1., 1., 1.]);
    }
    let samples: Vec<_> = words.into_iter().flat_map(f32::to_le_bytes).collect();
    serde_json::from_value::<Geometry>(geo).unwrap().install(&mut d, &samples).unwrap();
    let tracks = [("Body", "PackageBody"), ("A", "Left"), ("B", "Right")].map(|(slot, clip)| {
        json!({
            "slot":slot,"segments":[{"anim":clip,"animType":"AnimSequence","start":0,"a0":0,"a1":1,"rate":1,"loops":1}]
        })
    });
    d.fighter.montages.insert(
        "Reach".into(),
        serde_json::from_value(json!({
            "name":"Reach","length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,
            "blendOutTriggerTime":0,"rateScale":1,"sections":[],"notifies":[],"slots":tracks
        }))
        .unwrap(),
    );
    let mut g = serde_json::to_value(Graph::project(&d)).unwrap();
    g["slots"] = json!({
        "inputs":{"toggle":"moving"},
        "nodes":[
            {"node":"Body","slot":"Body","always":true},
            {"node":"First","slot":"A","always":true},
            {"node":"Second","slot":"B","always":true}
        ],
        "graph":{"root":0,"nodes":[
            {"k":"other","node":"Layer","kind":"AnimNode_LayeredBoneBlend","poses":[1,2]},
            {"k":"slot","node":"Body","slot":"Body","src":3},
            {"k":"bool","node":"Dial","in":"toggle","value":false,"blend":[0.1,0.1],"poses":[4,5]},
            {"k":"src","node":"Base","kind":"AnimNode_LinkedAnimLayer"},
            {"k":"slot","node":"First","slot":"A","src":1},
            {"k":"slot","node":"Second","slot":"B","src":1}
        ]},
        "layer":d.fighter.slot_holds.layer
    });
    serde_json::from_value::<Graph>(g).unwrap().install(&mut d).unwrap();
    d.fighter.actors = Some(Default::default());
    d.fighter.buffs = Some(Default::default());
    serde_json::from_str::<Hooks>("{}").unwrap().install(&mut d).unwrap();
    d
}

#[test]
fn mask_needs_the_layer_branch_tracks_and_samples() {
    let check = |edit: fn(&mut CharData), field: &str| {
        let mut d = body();
        edit(&mut d);
        let err = overlay().install(&mut d).unwrap_err();
        assert!(err.contains(field), "{err}");
        assert!(initial(&d).is_none());
    };
    check(|d| d.boxes.skel = None, "geometry.skel");
    check(|d| d.boxes.skel.as_mut().unwrap().masks.clear(), "mask");
    check(|d| d.boxes.skel.as_mut().unwrap().shape_bone[1] = 0, "mask");
    check(
        |d| {
            d.boxes.skel.as_mut().unwrap().clips.shift_remove("Left");
        },
        "Left",
    );
    check(
        |d| {
            d.boxes.skel.as_mut().unwrap().clips.shift_remove("PackageBody");
        },
        "PackageBody",
    );
    check(|d| d.fighter.montages["Reach"].slots[2].additive = Some(true), "both");
    check(|d| d.fighter.montages.clear(), "montage");
    check(|d| d.fighter.slot_holds.graph.root = 1, "LayeredBoneBlend");
    check(
        |d| {
            let Node::Slot { src, .. } = &mut d.fighter.slot_holds.graph.nodes[4] else { unreachable!() };
            *src = 3;
        },
        "slots",
    );
    let mut o = overlay();
    o.fallback_idle.push("Right".into());
    assert!(o.install(&mut body()).unwrap_err().contains("fallback_idle"));
    let mut d = body();
    overlay().install(&mut d).unwrap();
    assert!(initial(&d).unwrap().w.is_empty());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn masked_pose_updates_only_the_selected_bones_and_rewinds() {
    use crate::{
        MatchSetup,
        fighter::anim::montages::new_instance,
        package::{Definition, lab_world},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
        state::hash_of,
    };
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let mut d = body();
    overlay().install(&mut d).unwrap();
    def.0 = std::sync::Arc::new(d);
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let f = w.players[0];
    let hooks = w.fighter(f).hooks.char;
    let update = hooks.anim_update.unwrap();
    let layer = hooks.pose.unwrap();
    let key = w.lit("Reach");
    let clip = w.lit("PackageBody");
    let m = new_instance(&mut w, f, key, true);
    let pawn = w.fighter_mut(f);
    pawn.montages.montage = Some(m);
    pawn.anim.anim = clip;
    pawn.body.vx = 0.;
    update(&mut w, f, 1., false);
    let tip = |w: &World| {
        let mut row = [0f32; 10];
        assert!(layer(w, f, &mut row));
        assert_eq!(row[2], 0.);
        row[6]
    };
    assert_eq!(tip(&w), -100.);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let replay = |w: &mut World| {
        w.fighter_mut(f).body.vx = 1.;
        update(w, f, 1., true);
        assert_eq!(tip(w), -100.);
        update(w, f, 0., false);
        assert_eq!(tip(w), -100.);
        update(w, f, 1., false);
        assert!((-100.0..0.).contains(&tip(w)));
        for _ in 0..6 {
            update(w, f, 1., false);
        }
        assert_eq!(tip(w), 100.);
        hash_of(w)
    };
    let hash = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(tip(&w), -100.);
    assert_eq!(hash, replay(&mut w));
    match_reset(&mut w, f);
    let CharState::Package(v) = &w.fighter(f).cs else { unreachable!() };
    assert!(v.overlay.as_ref().unwrap().w.is_empty());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn imported_layer_declares_only_its_missing_alternate_idles() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &data.chars["tomandjerry"];
    let mut d = crate::package::body(ID, Default::default());
    d.boxes = source.boxes.clone();
    d.def = source.def.clone();
    d.def_extra = source.def_extra.clone();
    d.fighter.montages.clone_from(&source.fighter.montages);
    let selectors = [
        ("Moving", "moving"),
        ("IsFalling", "falling"),
        ("WithJerry", "visible:jerrymesh"),
        ("AimDirection", "axis_y"),
        ("AimDirectionInverted", "mirror_y"),
        ("AnimGraphNode_TwoWayBlend", "word:0"),
        ("RocketControlBool", "word:1"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    Graph::project_with_slots(source, selectors).install(&mut d).unwrap();
    let build =
        |fallback_idle| Overlay { node: "AnimGraphNode_BlendListByBool_1".into(), mask: "arms".into(), fallback_idle };
    assert!(build(vec![]).install(&mut d).unwrap_err().contains("fallback_idle"));
    let a = &source.def.anim_sets.as_ref().unwrap()["noJerry"];
    let fallback = vec![a.alt_enter.clone().unwrap(), a.alt_loop.clone().unwrap()];
    build(fallback).install(&mut d).unwrap();
}
