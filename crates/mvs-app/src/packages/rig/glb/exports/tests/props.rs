//! A single synthetic triangle exercises the same binary reader, converter, store and mesh reader as a prop.

use super::*;

fn triangle(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut bin = Vec::new();
    for v in [0_f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1.] {
        bin.extend(v.to_le_bytes());
    }
    bin.extend([0, 1, 2, 0]);
    let mut doc = json!({
        "asset":{"version":"2.0"},
        "buffers":[{"byteLength":76}],
        "bufferViews":[
            {"buffer":0,"byteLength":36},
            {"buffer":0,"byteOffset":36,"byteLength":36},
            {"buffer":0,"byteOffset":72,"byteLength":3}
        ],
        "accessors":[
            {"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
            {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
            {"bufferView":2,"componentType":5121,"count":3,"type":"SCALAR"}
        ],
        "nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2}]}]
    });
    change(&mut doc);
    let mut json = serde_json::to_vec(&doc).unwrap();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut raw = b"glTF".to_vec();
    raw.extend(2u32.to_le_bytes());
    raw.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
    raw.extend((json.len() as u32).to_le_bytes());
    raw.extend(b"JSON");
    raw.extend(json);
    raw.extend((bin.len() as u32).to_le_bytes());
    raw.extend(b"BIN\0");
    raw.extend(bin);
    raw
}

#[test]
fn props_are_independent_hashed_assets_and_can_accompany_a_body() {
    with_stores("props", |store, other| {
        let prop = triangle(|_| {});
        let file = store.dir().join("tool.glb");
        std::fs::write(&file, &prop).unwrap();
        let spec: Library = serde_json::from_value(json!({"props":{"tool":"tool.glb"}})).unwrap();
        assert_eq!(spec.locals().collect::<Vec<_>>(), ["tool"]);
        let read = |s: &Library, mut budget| {
            let mut hash = Sha256::new();
            let source = s.read(store.dir(), &mut hash, &mut budget)?;
            Ok::<_, String>((source, hash.finalize(), budget))
        };
        assert!(read(&spec, prop.len() - 1).unwrap_err().contains("budget"));
        let (source, hash, left) = read(&spec, prop.len()).unwrap();
        assert_eq!(left, 0);
        std::fs::write(&file, triangle(|v| v["nodes"][0]["name"] = json!("changed"))).unwrap();
        assert_ne!(hash, read(&spec, 1 << 20).unwrap().1);
        let mut refs = Cosmetics::new("mod.test.prop", &hash.into()).unwrap();
        let library = source.compile(&refs).unwrap();
        assert!(library.rig.is_none());
        library.publish(&store, &mut refs).unwrap();
        let path = refs.expand("mesh", "$asset/tool").unwrap();
        let mesh = MeshInfo::shared(&store, &path).unwrap();
        assert_eq!(mesh.path, path);
        assert!(mesh.skeleton.is_none());
        assert_eq!(mesh.slots.len(), 1);
        assert_eq!(mesh.sections[0].count, 3);
        assert_eq!(store.kind("mesh").unwrap().byte_size(&path), Some(library.byte_size().unwrap()));
        assert!(MeshInfo::shared(&other, &path).is_err());
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/rivet");
        std::fs::copy(folder.join("fighter.glb"), store.dir().join("fighter.glb")).unwrap();
        let combined = Library { props: spec.props, ..super::library() };
        let (raw, digest, _) = read(&combined, 2 << 20).unwrap();
        let mut both = Cosmetics::new("mod.test.prop", &digest.into()).unwrap();
        let all = raw.compile(&both).unwrap();
        all.publish(&store, &mut both).unwrap();
        assert!(all.rig.is_some() && all.props.contains_key("tool"));
        assert_ne!(path, both.expand("mesh", "$asset/tool").unwrap());
    });
}

#[test]
fn static_files_cannot_smuggle_skin_data_or_out_of_range_indices() {
    let raw = triangle(|_| {});
    assert!(Input::parse(&raw).is_err());
    for bad in [
        triangle(|s| s["skins"] = json!([{"joints":[0]}])),
        triangle(|s| s["nodes"][0]["translation"] = json!([0, 1, 0])),
        triangle(|s| s["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"] = json!(0)),
        triangle(|s| s["meshes"][0]["primitives"][0]["targets"] = json!([{}])),
        triangle(|s| s["accessors"][2]["count"] = json!(9)),
        triangle(|s| s["buffers"][0]["uri"] = json!("file.bin")),
    ] {
        assert!(geometry::prop(&bad, "prop").is_err());
    }
    let mut bad = raw;
    let i = bad.len() - 2;
    bad[i] = 3;
    assert!(geometry::prop(&bad, "prop").err().unwrap().contains("index out of bounds"));
}

#[test]
fn prop_files_must_be_local_bounded_and_distinct() {
    let invalid = |v| {
        let spec: Library = serde_json::from_value(v).unwrap();
        spec.read(Path::new("."), &mut Sha256::new(), &mut 0).unwrap_err()
    };
    assert!(invalid(json!({"props":{"a":"../x.glb"}})).contains("local"));
    assert!(invalid(json!({"props":{"a":"a.glb","b":"A.glb"}})).contains("repeated"));
    assert!(invalid(json!({"glb":"body.glb","props":{"p":"a.glb"}})).contains("together"));
    let props = (0..33).map(|i| (format!("p{i}"), format!("p{i}.glb"))).collect::<BTreeMap<_, _>>();
    assert!(invalid(json!({"props":props})).contains("32 props"));
}
