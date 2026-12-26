//! The alias selects the conversion, even if a second alias uses the
//! very same take as an ordinary clip.
use super::*;
use mvs_view::anim::{self, Clips, Pose, Rig};
use serde_json::json;
use sha2::Digest;

#[test]
fn additive_names_are_unique_local_clip_aliases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/rivet");
    let read = |aliases: &[&str]| {
        let spec: Library = serde_json::from_value(json!({
            "glb":"fighter.glb", "mesh":"body", "skeleton":"bones",
            "clips":{"normal":"idle","clips/glow":"idle"}, "additive":aliases
        }))
        .unwrap();
        let mut budget = 1 << 20;
        spec.read(&root, &mut Sha256::new(), &mut budget)
    };
    for bad in [&["idle"][..], &["body"], &["$asset/clips/glow"], &["clips/glow", "clips/glow"]] {
        assert!(read(bad).unwrap_err().contains("library.additive"));
    }
    assert!(read(&[]).unwrap_err().contains("repeated clips"));
    let assets = Cosmetics::new("mod.test.glow", &[1; 32]).unwrap();
    let imported = read(&["clips/glow"]).unwrap().compile(&assets).unwrap();
    let bytes = include_bytes!("../../../../../../../examples/lab-fighters/rivet/fighter.glb");
    let skeleton = Skeleton::from(&Input::parse(bytes).unwrap(), &assets.generated_path("bones").unwrap()).unwrap();
    let clips = imported.clips.iter().map(|(k, v)| (assets.generated_path(k).unwrap(), (**v).clone())).collect();
    let set = Clips::embedded(serde_json::from_value(skeleton.value).unwrap(), clips).unwrap();
    let clip = |alias| &set.clips[set.get(&assets.generated_path(alias).unwrap()).unwrap()];
    assert!(!clip("normal").additive);
    assert!(clip("clips/glow").additive);
    assert_eq!(clip("clips/glow").anim.additive_type, anim::ADDITIVE_LOCAL);
}

// A rotated, translated joint with non-uniform signed scale. Its second
// rotation is about a different axis and on the other quaternion hemisphere.
fn source() -> Vec<u8> {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut bin = Vec::new();
    for n in [
        0.,
        -1.,
        0.,
        0.,
        0.5,
        0.,
        0.,
        0.,
        0.,
        0.,
        -1.,
        0.,
        -1.,
        1.,
        3.,
        1.,
        0.,
        1.,
        0.,
        0.,
        h,
        h,
        0.5,
        0.,
        -0.75,
        3f32.sqrt() / 4.,
        1.,
        2.,
        3.,
        2.,
        0.,
        5.,
        2.,
        1.,
        -1.,
        3.,
        0.5,
        -2.,
    ] {
        bin.extend(n.to_le_bytes());
    }
    let mut doc = serde_json::to_vec(&json!({
        "asset":{"version":"2.0"}, "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0, "byteLength":bin.len()}],
        "accessors":[
            {"bufferView":0,"type":"MAT4","componentType":5126,"count":1},
            {"bufferView":0,"type":"SCALAR","componentType":5126,"count":2,"byteOffset":64},
            {"bufferView":0,"type":"VEC4","componentType":5126,"count":2,"byteOffset":72},
            {"bufferView":0,"type":"VEC3","componentType":5126,"count":2,"byteOffset":104},
            {"bufferView":0,"type":"VEC3","componentType":5126,"count":2,"byteOffset":128}
        ],
        "meshes":[{"primitives":[{"attributes":{}, "indices":0}]}],
        "skins":[{"joints":[0], "inverseBindMatrices":0}],
        "nodes":[
            {"name":"body","translation":[1,2,3],"rotation":[0,0,h,h],"scale":[2,1,-1]},
            {"mesh":0,"skin":0}
        ],
        "animations":[{"name":"glow",
            "channels":[
                {"sampler":0,"target":{"node":0,"path":"rotation"}},
                {"sampler":1,"target":{"node":0,"path":"translation"}},
                {"sampler":2,"target":{"node":0,"path":"scale"}}
            ],
            "samplers":[{"input":1,"output":2},{"input":1,"output":3},{"input":1,"output":4}]
        }]
    }))
    .unwrap();
    doc.resize(doc.len().next_multiple_of(4), b' ');
    let mut bytes = b"glTF".to_vec();
    for word in [2, (28 + doc.len() + bin.len()) as u32, doc.len() as u32] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(b"JSON");
    bytes.extend(doc);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(bin);
    bytes
}

fn close(a: &Pose, b: &Pose) {
    let dot = a.r.iter().zip(&b.r).map(|(x, y)| x * y).sum::<f32>();
    assert!((dot.abs() - 1.).abs() < 1e-5, "{a:?} {b:?}");
    for (x, y) in a.t.iter().chain(&a.s).zip(b.t.iter().chain(&b.s)) {
        assert!((x - y).abs() < 1e-5, "{a:?} {b:?}");
    }
}

#[test]
fn local_deltas_recover_the_take_on_its_rest_pose() {
    let raw = source();
    for only in [None, Some("translation"), Some("rotation"), Some("scale")] {
        let mut src = Input::parse(&raw).unwrap();
        if let Some(path) = only {
            src.doc.animations[0].channels.retain(|c| c.target.path == path);
        }
        let sk = Skeleton::from(&src, "bones").unwrap();
        let anim = &src.doc.animations[0];
        let mut budget = 4096;
        let (_, normal) = sk.clip(&src, anim, &mut budget).unwrap();
        let (_, delta) = sk.clip_as(&src, anim, "delta", true, &mut budget).unwrap();
        let mut set = Clips::embedded(
            serde_json::from_value(sk.value).unwrap(),
            vec![("glow".into(), normal), ("delta".into(), delta)],
        )
        .unwrap();
        let rig = Rig::bind(&set, sk.bones);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let rest = Pose { n: 1, t: vec![1., 2., 3.], r: vec![0., 0., h, h], s: vec![2., 1., -1.] };
        for time in [0., 0.25, 0.5, 1.] {
            let mut out = rest.clone();
            let mut target = Pose::new(1);
            anim::sample_clip(&mut set, 0, &rig, &rest, time, &mut target, -1);
            anim::apply_additive(&mut set, 1, &rig, &rest, time, &mut out, &mut Pose::new(1));
            close(&out, &target);
        }
    }
}

#[test]
fn additive_requires_tracks_and_bounded_deltas() {
    let mut raw = source();
    let last = raw.len() - 4;
    raw[last..].copy_from_slice(&1000f32.to_le_bytes());
    let mut src = Input::parse(&raw).unwrap();
    let sk = Skeleton::from(&src, "bones").unwrap();
    let mut budget = 4096;
    let clip = |s: &Input<'_>, budget: &mut usize| sk.clip_as(s, &s.doc.animations[0], "delta", true, budget);
    assert!(clip(&src, &mut budget).unwrap_err().contains("exceeds limits"));
    src.doc.animations[0].channels.clear();
    assert!(clip(&src, &mut budget).unwrap_err().contains("joint channel"));
}
