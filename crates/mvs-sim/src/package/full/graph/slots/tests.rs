//! The slot compiler and a store-backed projection of a multi-branch graph.
use super::super::Graph;
use super::*;
use serde_json::json;

fn example() -> (CharData, Slots, Vec<Vec<String>>) {
    let mut d = crate::package::body("mod.test.slots", Default::default());
    d.fighter.montages.insert(
        "Step".into(),
        serde_json::from_value(json!({
            "name":"Step","length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,
            "blendOutTriggerTime":0,"rateScale":1,"sections":[],"notifies":[],
            "slots":[{"slot":"Walk","segments":[
                {"anim":"Move","animType":"Sequence","start":0,"a0":0,"a1":1,"rate":1,"loops":1}
            ]}]
        }))
        .unwrap(),
    );
    let slots = Slots {
        passthrough: Vec::new(),
        layer: d.fighter.slot_holds.layer.clone(),
        nodes: serde_json::from_value(json!([
            {"node":"Still","slot":"Rest","always":false},
            {"node":"Moving","slot":"Walk","always":false}
        ]))
        .unwrap(),
        graph: serde_json::from_value(json!({
            "root":0,"nodes":[
                {"k":"bool","node":"Choose","in":"action","value":false,"blend":[0.05,0.12],"poses":[1,2]},
                {"k":"slot","node":"Moving","slot":"Walk","src":3},
                {"k":"slot","node":"Still","slot":"Rest","src":3},
                {"k":"src","node":"Base","kind":"AnimNode_LinkedAnimLayer"}
            ]
        }))
        .unwrap(),
        inputs: [("action".into(), "moving".into())].into(),
    };
    (d, slots, vec![vec!["Rest".into(), "Walk".into()]])
}

#[test]
fn timing_track_does_not_replace_the_base_pose_or_hold_it() {
    use crate::fighter::anim::slot_blend::{SlotGraphIn, SlotPart, slot_graph_parts};
    struct Input;
    impl SlotGraphIn for Input {
        fn who(&self) -> &str {
            "test"
        }
        fn warn(&self, msg: &str) {
            panic!("{msg}")
        }
        fn input(&self, _: &str) -> crate::Real {
            1.
        }
        fn layered(&self, _: &str, _: &str) -> bool {
            false
        }
    }
    let (mut d, mut slots, stages) = example();
    d.fighter.montages["Step"].slots[0].slot = "Footstep".into();
    assert!(slots.checked(&d, &stages).is_err());
    slots.passthrough.push("Footstep".into());
    assert!(slots.checked(&d, &[vec!["Footstep".into()]]).is_err());
    slots.install(&mut d, &stages).unwrap();
    let h = &d.fighter.slot_holds;
    super::super::install_stages(&stages, &mut d.fighter.montages, &h.nodes).unwrap();
    let m = &d.fighter.montages["Step"];
    assert_eq!(m.holds_source, None);
    let mut parts = Vec::new();
    slot_graph_parts(&h.graph, None, &Input, &mut |slot| m.slots.iter().any(|t| t.slot == slot), &mut parts, None);
    assert_eq!(parts, [(SlotPart::Loco, 1.)]);
}

#[test]
fn timing_tracks_cannot_hide_a_bad_pose_declaration() {
    let (mut d, mut slots, stages) = example();
    let mut track = d.fighter.montages["Step"].slots[0].clone();
    track.slot = "Cue".into();
    d.fighter.montages["Step"].slots.push(track);
    for bad in [vec!["Cue", "Cue"], vec!["Cue", "Walk"], vec!["Cue", "Unused"], vec!["Cue", ""]] {
        slots.passthrough = bad.into_iter().map(String::from).collect();
        assert!(slots.checked(&d, &stages).is_err());
    }
    slots.passthrough = vec!["Cue".into()];
    slots.checked(&d, &stages).unwrap();
    slots.inputs["action"] = "false".into();
    assert!(slots.checked(&d, &stages).unwrap_err().contains("outside the base walk"));
}

#[test]
fn shared_source_retains_order_and_checks_partial_holds() {
    let (mut d, mut slots, stages) = example();
    assert!(slots.checked(&d, &[]).is_err());
    assert!(slots.checked(&d, &[vec!["Walk".into()]]).is_err());
    slots.nodes[1].always = true;
    assert!(slots.checked(&d, &stages).is_err());
    slots.nodes[1].always = false;
    slots.layer["AirState"].reinit = true;
    slots.install(&mut d, &stages).unwrap();
    let h = &d.fighter.slot_holds;
    assert_eq!(h.nodes[0].slot, "Rest");
    assert!(h.layer["AirState"].reinit);
    super::super::install_stages(&stages, &mut d.fighter.montages, &h.nodes).unwrap();
    assert_eq!(d.fighter.montages["Step"].holds_source, None);
}

#[test]
fn selectors_need_declared_tags_and_attached_words() {
    let (mut d, mut slots, stages) = example();
    d.def.sub_meshes.push("Prop".into());
    for bad in ["missing", "word:1024", "word:-1", "word:01", "visible:Prop", "visible:prop"] {
        slots.inputs["action"] = bad.into();
        assert!(slots.checked(&d, &stages).is_err(), "{bad}");
    }
    d.def.sub_meshes.push("prop".into());
    slots.checked(&d, &stages).unwrap();
    slots.inputs.clear();
    assert!(slots.checked(&d, &stages).is_err());
    slots.inputs.insert("action".into(), "word:3".into());
    slots.install(&mut d, &stages).unwrap();
    assert!(check_words(&d, 3).is_err());
    check_words(&d, 4).unwrap();
}

#[test]
fn fixed_lists_keep_both_structural_cuts_but_only_one_live_track() {
    let (d, mut slots, stages) = example();
    // The only montage plays Walk, child zero. A true input overrides the false default.
    slots.inputs["action"] = "true".into();
    slots.checked(&d, &stages).unwrap();
    assert!(slots.checked(&d, &[vec!["Walk".into()]]).is_err());
    slots.inputs["action"] = "false".into();
    assert!(slots.checked(&d, &stages).unwrap_err().contains("outside the base walk"));
    slots.inputs.clear();
    let Node::Bool { input, .. } = &mut slots.graph.nodes[0] else { unreachable!() };
    *input = None;
    assert!(slots.checked(&d, &stages).unwrap_err().contains("outside the base walk"));
    let Node::Bool { value, .. } = &mut slots.graph.nodes[0] else { unreachable!() };
    *value = true;
    slots.checked(&d, &stages).unwrap();
    // The unused branch must still be structurally valid.
    let Node::Slot { src, .. } = &mut slots.graph.nodes[2] else { unreachable!() };
    *src = 0;
    assert!(slots.checked(&d, &stages).unwrap_err().contains("cycle"));
}

#[test]
fn two_way_blends_check_only_tracks_with_nonzero_pose_weight() {
    let (d, mut slots, stages) = example();
    let two = |alpha, a, b, input| Node::Two {
        node: "Choose".into(),
        input,
        ty: "Float".into(),
        alpha,
        a,
        b,
        scale_bias: None,
    };
    slots.inputs.clear();
    for (alpha, a, b, live) in [
        (0., 2, 1, false),
        (0.00001, 2, 1, false),
        (0.00002, 2, 1, true),
        (0.5, 1, 2, true),
        (0.99999, 1, 2, false),
        (1., 1, 2, false),
    ] {
        slots.graph.nodes[0] = two(alpha, a, b, None);
        assert_eq!(slots.checked(&d, &stages).is_ok(), live, "{alpha}");
    }
    slots.graph.nodes[0] = two(0., 2, 1, Some("action".into()));
    slots.inputs.insert("action".into(), "true".into());
    slots.checked(&d, &stages).unwrap();
    slots.inputs["action"] = "false".into();
    assert!(slots.checked(&d, &stages).unwrap_err().contains("outside the base walk"));
    slots.inputs["action"] = "axis_y".into();
    slots.checked(&d, &stages).unwrap();
}

#[test]
fn bad_links_settings_and_unreachable_nodes_are_rejected() {
    let (d, mut slots, stages) = example();
    for i in [-1, 0, 4] {
        let Node::Slot { src, .. } = &mut slots.graph.nodes[1] else { unreachable!() };
        *src = i;
        assert!(slots.checked(&d, &stages).is_err());
    }
    let (_, mut slots, _) = example();
    slots.graph.nodes.push(Node::Src { node: "extra".into(), kind: "AnimNode_LinkedAnimLayer".into() });
    assert!(slots.checked(&d, &stages).is_err());
    slots.graph.nodes.pop();
    slots.graph.nodes[3] =
        Node::Other { node: "player".into(), kind: "AnimNode_SequencePlayer".into(), poses: Vec::new() };
    assert!(slots.checked(&d, &stages).is_err());
    let (_, mut slots, _) = example();
    let Node::Bool { blend, .. } = &mut slots.graph.nodes[0] else { unreachable!() };
    blend.pop();
    assert!(slots.checked(&d, &stages).is_err());
}

#[test]
fn live_tracks_cannot_exist_only_on_the_skipped_layer() {
    let (d, mut slots, stages) = example();
    slots.inputs.clear();
    let layer = |poses| Node::Other { node: "Layer".into(), kind: "AnimNode_LayeredBoneBlend".into(), poses };
    slots.graph.nodes[0] = layer(vec![2, 1]);
    assert!(slots.checked(&d, &stages).unwrap_err().contains("outside the base walk"));
    slots.graph.nodes[0] = layer(vec![1, 2]);
    let inputs = slots.checked(&d, &stages).unwrap();
    assert_eq!(inputs["Layer"].as_str(), Some("false"));
}

#[test]
fn repeated_paths_are_bounded_even_in_a_short_acyclic_graph() {
    let mut tree: Vec<_> = (1..=10).map(|i| Branch::Blend(i, i)).collect();
    tree.push(Branch::Source);
    assert!(stages::check(&tree, 0, &[], &BTreeMap::new()).is_err());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn conditional_slots_roundtrip_from_store() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &data.chars["tomandjerry"];
    // Test only the graph compiler. A script supplies the two control words
    // in a match. The local fixture contains no copy of either fighter.
    let inputs = [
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
    let json = serde_json::to_vec(&Graph::project_with_slots(source, inputs)).unwrap();
    let graph: Graph = serde_json::from_slice(&json).unwrap();
    let mut d = crate::package::body("mod.test.conditional", Default::default());
    d.fighter.montages.clone_from(&source.fighter.montages);
    d.boxes.anims.clone_from(&source.boxes.anims);
    d.def.anim.run_base_speed = source.def.anim.run_base_speed;
    d.def.sub_meshes.clone_from(&source.def.sub_meshes);
    d.def.taunts.clone_from(&source.def.taunts);
    graph.install(&mut d).unwrap();
    check_words(&d, 2).unwrap();
    let mut expected = source.fighter.slot_holds.clone();
    expected.class.clear();
    assert_eq!(serde_json::to_vec(&d.fighter.slot_holds).unwrap(), serde_json::to_vec(&expected).unwrap());
    for (name, m) in &d.fighter.montages {
        assert_eq!(m.holds_source, source.fighter.montages[name].holds_source, "{name}");
    }
}
