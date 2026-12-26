use std::fs;

use super::*;
use crate::{KindRecord, Manifest, STORE_FORMAT, layer, write_manifest, writer::PackWriter};

const ID: &str = "mod.test.demo";

fn package() -> Cosmetics {
    Cosmetics::new(ID, &[0xab; 32]).unwrap()
}

fn with_store(name: &str, check: impl FnOnce(Store)) {
    let dir = std::env::temp_dir().join(format!("mvs-store-cosmetics-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let record = |file: &str, count| KindRecord {
        version: 1,
        file: file.into(),
        entries: count,
        bytes: 0,
        failed: 0,
        partial: false,
        reads: IndexMap::new(),
    };
    let mut writer = PackWriter::create(&dir.join("test.pack")).unwrap();
    writer.add("one", "test/base", b"first").unwrap();
    writer.add("two", "test/base", b"second").unwrap();
    writer.add(&format!("{}taken", package().prefix), "test/base", b"reserved").unwrap();
    writer.finish().unwrap();
    let kinds = ["mesh", "fighter", "gamedata", "shader", "texture", "animation", "skeleton"]
        .map(|kind| (kind.into(), record("test.pack", 3)))
        .into();
    let m = Manifest { format: STORE_FORMAT, build_id: "test".into(), catalog: None, catalog_version: None, kinds };
    write_manifest(&dir, &m).unwrap();
    let mods = layer::layer_dir(&dir);
    fs::create_dir(&mods).unwrap();
    let mut writer = PackWriter::create(&mods.join("layer.pack")).unwrap();
    writer.add("one", "test/layer", b"layer").unwrap();
    writer.finish().unwrap();
    let overlay = layer::LayerManifest {
        format: layer::LAYER_FORMAT,
        build_id: m.build_id,
        mods: Vec::new(),
        base: m.kinds.into_iter().map(|(k, rec)| (k, rec.file)).collect(),
        kinds: [("mesh".into(), record("layer.pack", 1))].into(),
    };
    layer::write_layer(&mods, &overlay).unwrap();
    check(Store::open(&dir).unwrap());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn mip_chain_checks_every_extent_offset_and_block_count() {
    with_store("mip-chain", |store| {
        let mut assets = package();
        // BC1: 12x4 (3 blocks), 6x2 (2), 3x1 (1), 1x1 (1).
        let chain = Cosmetics::texture_2d(0, true, 12, 4, 4, &[17; 56]).unwrap();
        assert_eq!(&chain[30..42], &[6, 0, 2, 0, 90, 0, 0, 0, 16, 0, 0, 0]);
        assert_eq!(&chain[54..66], &[1, 0, 1, 0, 114, 0, 0, 0, 8, 0, 0, 0]);
        for pos in [7, 12, 14, 16, 18, 30, 42, 44, 58, 62] {
            let mut bad = chain.clone();
            bad[pos] ^= 2;
            assert!(assets.glb_texture(&store, "cloth", Arc::new(bad)).is_err());
        }
        let path = assets.glb_texture(&store, "cloth", Arc::new(chain)).unwrap();
        assert_eq!(store.kind("texture").unwrap().byte_size(&path), Some(122));
    });
    assert!(Cosmetics::texture_2d(0, false, 6, 4, 1, &[0; 16]).is_none());
    assert!(Cosmetics::texture_2d(7, false, 5, 1, 2, &[0; 28]).is_some());
    assert!(Cosmetics::texture_2d(7, false, 5, 1, 4, &[0; 36]).is_none());
    assert!(Cosmetics::texture_2d(7, false, 0, 0, 1, &[]).is_none());
}

#[test]
fn converted_assets_are_scoped_and_weighed() {
    with_store("converted", |store| {
        let mut assets = package();
        let skeleton = assets.generated_path("rig").unwrap();
        let json =
            serde_json::json!({"path": skeleton, "bones":["root"], "parents":[-1], "pose":[0,0,0,0,0,0,1,1,1,1]});
        assert!(assets.glb_skeleton(&store, "other", &json).is_err());
        assert_eq!(assets.glb_skeleton(&store, "rig", &json).unwrap(), skeleton);
        assert_eq!(assets.expand("skeleton", "$asset/rig").unwrap(), skeleton);
        assert_eq!(assets.source("skeleton", &skeleton), None);
        let pack = store.kind("skeleton").unwrap();
        assert_eq!(pack.byte_size(&skeleton), Some(pack.bytes(&skeleton).unwrap().len()));
        assert!(assets.glb_mesh(&store, "body", Arc::new(vec![0; 8])).is_err());
        assert!(assets.glb_clip(&store, "first", Arc::new(b"MVA3".to_vec())).is_err());
        let mut texture = b"MVTX".to_vec();
        texture.extend([1, 0, 7, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 1, 0, 30, 0, 0, 0, 4, 0, 0, 0]);
        assert!(assets.glb_texture(&store, "flat", Arc::new(texture.clone())).is_err());
        texture.extend([20, 40, 80, 255]);
        let path = assets.glb_texture(&store, "flat", Arc::new(texture)).unwrap();
        let textures = store.kind("texture").unwrap();
        assert_eq!(textures.byte_size(&path), Some(34));
        drop(assets);
        assert!(!pack.has(&skeleton));
        assert!(textures.byte_size(&path).is_none());
    });
}

#[test]
fn shared_bindings_follow_layer_without_changing_the_index() {
    with_store("lifetime", |store| {
        let mesh = store.kind("mesh").unwrap();
        let fighter = store.kind("fighter").unwrap();
        let prepare = || {
            let mut assets = package();
            let path = assets.alias(&store, "mesh", "body/main", "one").unwrap();
            let draws = assets.set_draws(&store, &serde_json::json!({"body": path})).unwrap();
            (assets, path, draws)
        };
        let ((first, path, draws), (second, _, _)) = std::thread::scope(|scope| {
            let other = scope.spawn(prepare);
            (prepare(), other.join().unwrap())
        });
        assert_eq!(path, format!("/UserModel/{ID}/{}/body/main", "ab".repeat(32)));
        assert_eq!(draws, format!("/UserModel/{ID}/{}/{ID}.{ID}", "ab".repeat(32)));
        assert_eq!(Cosmetics::draws_path(ID, &path).as_ref(), Some(&draws));
        assert!(Cosmetics::draws_path("mod.test.other", &path).is_none());
        assert!(Cosmetics::draws_path(ID, &path.replace("ab", "xx")).is_none());
        assert!(Cosmetics::draws_path(ID, &path.replace("body", "..")).is_none());
        assert_eq!(first.expand("mesh", "$asset/body/main").unwrap(), path);
        assert_eq!(first.source("mesh", &path), Some("one"));
        assert!(first.source("fighter", &path).is_none());
        assert!(first.expand("mesh", &path).is_err());
        assert!(first.expand("image", "$asset/body/main").is_err());
        assert!(first.expand("mesh", "$asset/missing").is_err());
        assert!(package().alias(&store, "mesh", "body/main", "two").is_err());
        assert!(package().set_draws(&store, &serde_json::json!({})).is_err());
        drop(second);
        assert_eq!(mesh.bytes(&path).unwrap(), b"layer");
        assert_eq!(mesh.content_type(&path), Some("test/layer"));
        assert_eq!(mesh.record(&path).unwrap().size, 5);
        assert_eq!(mesh.len(), 3);
        assert!(!mesh.paths().any(|p| p == path));
        assert!(!store.base().kind("mesh").unwrap().has(&path));
        assert_eq!(fighter.content_type(&draws), Some("application/json"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fighter.bytes(&draws).unwrap()).unwrap()["body"], path);
        drop(first);
        assert!(!mesh.has(&path));
        assert!(mesh.bytes(&path).is_err());
        assert!(!fighter.has(&draws));
        assert_eq!(mesh.bytes("one").unwrap(), b"layer");
    });
}

#[test]
fn rejects_overrides_chains_and_other_kinds() {
    with_store("invalid", |store| {
        let mut assets = package();
        for id in ["base", "mod.demo", "mod.test..a", "mod.test/a.b", "mod.Test.a"] {
            assert!(Cosmetics::new(id, &[0; 32]).is_err());
        }
        for kind in ["gamedata", "shader", "fighter"] {
            assert!(assets.alias(&store, kind, "asset", "one").is_err());
        }
        for local in ["", "/", "../other", "x//y", r"x\y", "x.y", "taken"] {
            assert!(assets.alias(&store, "mesh", local, "one").is_err());
        }
        assert!(assets.alias(&store, "mesh", "body", "missing").is_err());
        let path = assets.alias(&store, "mesh", "body", "two").unwrap();
        assert!(assets.alias(&store, "mesh", "body", "one").is_err());
        assert!(assets.alias(&store, "mesh", "other", &path).is_err());
        let mesh = store.kind("mesh").unwrap();
        assert!(mesh.attach_visual(&path, &Arc::new(vec![1])).is_err());
        assert_eq!(mesh.bytes(&path).unwrap(), b"second");
        let mut next = Cosmetics::new(ID, &[0; 32]).unwrap();
        assert!(next.source("mesh", &path).is_none());
        let other = next.alias(&store, "mesh", "body", "one").unwrap();
        assert_ne!(other, path);
        assert_eq!(mesh.bytes(&other).unwrap(), b"layer");
    });
}
