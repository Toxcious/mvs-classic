//! Synthetic two-joint bind and both short-form example rigs.

use super::super::{Input, Skeleton};
use serde_json::json;

fn model() -> Vec<u8> {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut doc = serde_json::to_vec(&json!({
        "asset":{"version":"2.0"}, "buffers":[{"byteLength":128}],
        "bufferViews":[{"buffer":0, "byteLength":128}],
        "accessors":[{"bufferView":0, "type":"MAT4", "componentType":5126, "count":2}],
        "meshes":[{"primitives":[{"attributes":{}, "indices":0}]}],
        "skins":[{"joints":[0,1], "inverseBindMatrices":0}],
        "nodes":[
            {"name":"base", "translation":[1,2,3], "rotation":[0,0,h,h], "children":[1]},
            {"name":"tip", "translation":[0,1,0], "scale":[1,2,1]},
            {"mesh":0, "skin":0},
            {"children":[0,2]}
        ]
    }))
    .unwrap();
    doc.resize(doc.len().next_multiple_of(4), b' ');
    let mut bytes = b"glTF".to_vec();
    let len = doc.len() as u32;
    for word in [2, 28 + len + 128, len] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(b"JSON");
    bytes.extend(doc);
    bytes.extend(128u32.to_le_bytes());
    bytes.extend(b"BIN\0");
    // Column-major. The root rotates a quarter turn around +Z, then translates.
    for x in [
        0f32, -1., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., -2., 1., -3., 1., 0., -0.5, 0., 0., 1., 0., 0., 0., 0., 0.,
        1., 0., -2., 0., -3., 1.,
    ] {
        bytes.extend(x.to_le_bytes());
    }
    bytes
}

#[test]
fn bind_is_checked_in_joint_world_space() {
    let mut bytes = model();
    let mut src = Input::parse(&bytes).unwrap();
    Skeleton::from(&src, "test").unwrap();
    src.doc.skins[0].inverse_bind_matrices = None;
    assert!(Skeleton::from(&src, "test").err().unwrap().contains("base"));
    let z = bytes.len() - 8;
    bytes[z..z + 4].copy_from_slice(&0f32.to_le_bytes());
    let src = Input::parse(&bytes).unwrap();
    assert!(Skeleton::from(&src, "test").err().unwrap().contains("tip"));
}

#[test]
fn ancestor_transforms_and_ambiguous_hierarchies_fail() {
    let bytes = model();
    for ancestor in [
        json!({"children":[0], "translation":[1,0,0]}),
        json!({"children":[2], "scale":[2,1,1]}),
        json!({"children":[0], "matrix":[1,0,0,0,0,1,0,0,0,0,1,0,1,0,0,1]}),
        json!({"children":[0,1]}),
        json!({"children":[0,3]}),
        json!({"children":[100]}),
    ] {
        let mut src = Input::parse(&bytes).unwrap();
        src.doc.nodes[3] = serde_json::from_value(ancestor.clone()).unwrap();
        assert!(Skeleton::from(&src, "test").is_err(), "{ancestor}");
    }
}

#[test]
fn example_rest_poses_and_implicit_identity_binds() {
    for bytes in [
        include_bytes!("../../../../../../../../examples/lab-fighters/rivet/fighter.glb").as_slice(),
        include_bytes!("../../../../../../../../examples/lab-fighters/squall/fighter.glb").as_slice(),
    ] {
        let mut src = Input::parse(bytes).unwrap();
        let skeleton = Skeleton::from(&src, "test").unwrap();
        src.doc.skins[0].inverse_bind_matrices = None;
        assert_eq!(Skeleton::from(&src, "test").unwrap().value, skeleton.value);
    }
}
