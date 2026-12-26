use super::*;
use mvs_view::anim;
use serde_json::json;
use sha2::Digest;

mod props;

fn library() -> Library {
    serde_json::from_value(json!({
        "glb": "fighter.glb",
        "mesh": "body",
        "skeleton": "bones",
        "clips": { "clips/rest": "idle" },
        "textures": { "paint": {"index":0,"srgb":true}, "mask": {"index":0,"srgb":false} }
    }))
    .unwrap()
}

fn source(spec: &Library, limit: usize) -> Result<LibrarySource, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/rivet");
    let mut budget = limit;
    let mut hash = Sha256::new();
    let data = spec.read(&dir, &mut hash, &mut budget)?;
    assert_eq!(limit - budget, data.bytes.as_ref().unwrap().len());
    assert_ne!(hash.finalize(), Sha256::new().finalize());
    Ok(data)
}

#[test]
fn mesh_and_clips_share_the_revision_specific_skeleton() {
    let src = source(&library(), 1 << 20).unwrap();
    let compile = |rev| {
        let names = Cosmetics::new("mod.test.rig", &[rev; 32]).unwrap();
        let data = src.clone().compile(&names).unwrap();
        let path = |name| names.generated_path(name).unwrap();
        let rig = data.rig.as_ref().unwrap();
        let mesh = MeshInfo::read(&rig.mesh.1, &path("body")).unwrap();
        let skeleton = mesh.skeleton.unwrap();
        assert_eq!(skeleton.path, path("bones"));
        assert_eq!(rig.skeleton.1["path"], skeleton.path);
        let clip = data.clips["clips/rest"].as_ref().clone();
        let set = anim::Clips::embedded(skeleton, vec![(path("clips/rest"), clip)]).unwrap();
        assert!(set.get(&path("clips/rest")).is_some());
        assert_eq!(data.textures["paint"][7], 1);
        assert_eq!(data.textures["mask"][7], 0);
        data
    };
    let a = compile(1);
    let b = compile(2);
    assert_ne!(a.rig.unwrap().mesh.1, b.rig.unwrap().mesh.1);
    assert_ne!(a.clips, b.clips);
}

#[test]
fn library_requires_local_glb_and_unique_names() {
    for name in ["../fighter.glb", "C:/fighter.glb", "dir\\fighter.glb", "CON.glb", "fighter.mvm1", "fighter.glb:other"]
    {
        let spec = Library { glb: Some(name.into()), ..library() };
        assert!(source(&spec, 1 << 20).unwrap_err().contains("library.glb"), "{name}");
    }
    let spec = Library { skeleton: Some("body".into()), ..library() };
    assert!(source(&spec, 1 << 20).unwrap_err().contains("repeated"));
    assert!(source(&library(), 10).unwrap_err().contains("budget"));
    let names = Cosmetics::new("mod.test.rig", &[1; 32]).unwrap();
    let raw = LibrarySource {
        sources: BTreeMap::new(),
        spec: library(),
        bytes: Some(Arc::new(b"MVM1".to_vec())),
        props: BTreeMap::new(),
    };
    assert!(raw.compile(&names).unwrap_err().contains("glTF"));
}

#[test]
fn library_rejects_missing_sources() {
    let names = Cosmetics::new("mod.test.rig", &[2; 32]).unwrap();
    let mut spec = library();
    spec.clips.insert("extra".into(), "not_here".into());
    assert!(source(&spec, 1 << 20).unwrap().compile(&names).unwrap_err().contains("unknown GLB animation"));
    spec.clips.remove("extra");
    spec.textures.get_mut("mask").unwrap().index = 99999;
    assert!(source(&spec, 1 << 20).unwrap().compile(&names).unwrap_err().contains("unknown GLB texture"));
}

#[test]
fn library_bounds_include_duplicate_sources_and_exact_input_bytes() {
    let mut spec = library();
    let size = source(&spec, 1 << 20).unwrap().bytes.unwrap().len();
    assert!(source(&spec, size).is_ok());
    assert!(source(&spec, size - 1).unwrap_err().contains("budget"));

    spec.clips.insert("again".into(), "idle".into());
    assert!(source(&spec, size).unwrap_err().contains("reuse"));
    spec.clips.remove("again");
    spec.textures.get_mut("mask").unwrap().srgb = true;
    assert!(source(&spec, size).unwrap_err().contains("reuse"));

    spec.textures = (0..1024).map(|index| (format!("map{index}"), Texture { index, srgb: true })).collect();
    spec.clips = (0..512).map(|index| (format!("clip{index}"), format!("animation{index}"))).collect();
    // The source counts are bounded before opening the file. References are
    // resolved against the GLB only when encoding the qualified library.
    assert!(source(&spec, size).is_ok());
    spec.clips.insert("last".into(), "one more".into());
    assert!(source(&spec, size).unwrap_err().contains("512 clips"));
    spec.clips.remove("last");
    spec.textures.insert("last".into(), Texture { index: 1024, srgb: true });
    assert!(source(&spec, size).unwrap_err().contains("1024 textures"));
}

pub(super) fn with_stores(case: &str, check: impl FnOnce(Store, Store)) {
    use mvs_store::{KindRecord, Manifest, STORE_FORMAT, write_manifest, writer::PackWriter};
    let root = std::env::temp_dir().join(format!("mvs-glb-library-{case}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    // An indexed material stands in for the imported recipe. The GLB only
    // publishes generated geometry, animation and pixels.
    let mut writer = PackWriter::create(&root.join("library.pack")).unwrap();
    writer.add("surface", "test/material", b"surface recipe").unwrap();
    let summary = writer.finish().unwrap();
    let kinds = ["mesh", "skeleton", "animation", "texture", "material"]
        .map(|kind| {
            let rec = KindRecord {
                version: 1,
                file: "library.pack".into(),
                entries: summary.entries,
                bytes: summary.bytes,
                failed: 0,
                partial: false,
                reads: Default::default(),
            };
            (kind.to_owned(), rec)
        })
        .into();
    let manifest =
        Manifest { format: STORE_FORMAT, build_id: "test".into(), catalog: None, catalog_version: None, kinds };
    write_manifest(&root, &manifest).unwrap();
    check(Store::open(&root).unwrap(), Store::open(&root).unwrap());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn published_library_round_trips_through_one_store() {
    with_stores("body", |store, other| {
        let mut names = Cosmetics::new("mod.test.rig", &[9; 32]).unwrap();
        let data = source(&library(), 1 << 20).unwrap().compile(&names).unwrap();
        data.publish(&store, &mut names).unwrap();
        let surface = names.alias(&store, "material", "coat", "surface").unwrap();
        let resolve = |kind, name| names.expand(kind, name).unwrap();
        let body = resolve("mesh", "$asset/body");
        let skeleton = resolve("skeleton", "$asset/bones");
        let idle = resolve("animation", "$asset/clips/rest");
        let paint = resolve("texture", "$asset/paint");
        let mask = resolve("texture", "$asset/mask");

        let mesh = MeshInfo::shared(&store, &body).unwrap();
        let clips = anim::Clips::load(&store, [("rest", idle.as_str())]).unwrap();
        let clip = &clips.clips[clips.get("rest").unwrap()];
        assert_eq!(mesh.path, body);
        assert_eq!(clip.anim.path, idle);
        assert_eq!(clip.anim.skeleton, skeleton);
        assert_eq!(mesh.skeleton.as_ref().unwrap().path, skeleton);
        assert_eq!(clips.skeletons[clip.skel].entry.path, skeleton);
        assert_eq!(mesh.bones(), clips.skeletons[clip.skel].entry.bones.as_slice());
        assert!(MeshInfo::shared(&other, &body).is_err());
        assert!(anim::Clips::load(&other, [("rest", idle.as_str())]).is_err());

        let instance = mvs_view::MaterialRef {
            path: resolve("material", "$asset/coat").into(),
            textures: vec![("BaseColor".into(), paint.clone().into()), ("Mask".into(), mask.clone().into())],
            ..Default::default()
        };
        assert_eq!(store.kind("material").unwrap().bytes(&instance.path).unwrap(), b"surface recipe");
        assert!(other.kind("material").unwrap().bytes(&surface).is_err());
        assert!(names.expand("material", "$asset/paint").is_err());
        let textures = store.kind("texture").unwrap();
        for ((_, path), srgb) in instance.textures.iter().zip([1, 0]) {
            let pixels = textures.bytes(path).unwrap();
            assert!(pixels.starts_with(b"MVTX"));
            assert_eq!(pixels[7], srgb);
            assert_eq!(&pixels[30..], &data.textures["paint"][30..]);
        }

        let entries =
            [("mesh", &body), ("skeleton", &skeleton), ("animation", &idle), ("texture", &paint), ("texture", &mask)];
        let mut bytes = 0;
        for (kind, path) in entries {
            let pack = store.kind(kind).unwrap();
            let size = pack.bytes(path).unwrap().len();
            assert_eq!(pack.byte_size(path), Some(size));
            bytes += size;
            assert!(!pack.paths().any(|key| key == path));
            assert!(!other.kind(kind).unwrap().has(path));
        }
        assert_eq!(bytes, data.byte_size().unwrap());
        assert!(data.publish(&store, &mut names).is_err());
        drop(names);
        for (kind, path) in entries {
            assert!(!store.kind(kind).unwrap().has(path));
        }
        assert!(!store.kind("material").unwrap().has(&surface));
    });
}
