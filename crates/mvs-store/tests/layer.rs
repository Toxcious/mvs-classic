//! The mod layer laid over a store: the layer's entry wins per kind and path, a stale or broken layer is ignored, the
//! sim's kinds never come from it.

use std::path::{Path, PathBuf};

use mvs_store::layer::{LAYER_FORMAT, LAYER_MANIFEST, LayerManifest, layer_dir, write_layer};
use mvs_store::manage::write_manifest;
use mvs_store::writer::PackWriter;
use mvs_store::{KindRecord, Manifest, STORE_FORMAT, Store};

fn tmp_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pack(dir: &Path, file: &str, entries: &[(&str, &str)]) -> KindRecord {
    let mut w = PackWriter::create(&dir.join(file)).unwrap();
    for (p, text) in entries {
        w.add(p, "application/json", text.as_bytes()).unwrap();
    }
    let s = w.finish().unwrap();
    KindRecord {
        version: 1,
        file: file.into(),
        entries: s.entries,
        bytes: s.bytes,
        failed: 0,
        partial: false,
        reads: Default::default(),
    }
}

/// A base of two kinds (`fighter`, `gamedata`) and a layer giving both an entry over the base's and one of its own.
fn store(dir: &Path) -> Manifest {
    let base = Manifest {
        format: STORE_FORMAT,
        build_id: "b1".into(),
        catalog: None,
        catalog_version: None,
        kinds: [
            (
                "fighter".to_string(),
                pack(dir, "fighter@1-a.pack", &[("/F/A.A", "\"beta a\""), ("/F/C.C", "\"beta c\"")]),
            ),
            ("gamedata".to_string(), pack(dir, "gamedata@1-a.pack", &[("/G/A.A", "\"beta g\"")])),
        ]
        .into_iter()
        .collect(),
    };
    write_manifest(dir, &base).unwrap();
    let layer = layer_dir(dir);
    std::fs::create_dir_all(&layer).unwrap();
    let m = LayerManifest {
        format: LAYER_FORMAT,
        build_id: "b1".into(),
        mods: Vec::new(),
        base: base.kinds.iter().map(|(k, r)| (k.clone(), r.file.clone())).collect(),
        kinds: [
            (
                "fighter".to_string(),
                pack(&layer, "fighter@1-m.pack", &[("/F/A.A", "\"mod a\""), ("/F/B.B", "\"mod b\"")]),
            ),
            ("gamedata".to_string(), pack(&layer, "gamedata@1-m.pack", &[("/G/A.A", "\"mod g\"")])),
        ]
        .into_iter()
        .collect(),
    };
    write_layer(&layer, &m).unwrap();
    base
}

fn text(s: &Store, kind: &str, path: &str) -> String {
    String::from_utf8(s.kind(kind).unwrap().bytes(path).unwrap()).unwrap()
}

#[test]
fn the_layer_wins_per_path_and_never_for_the_sim() {
    let dir = tmp_dir("layer-wins");
    let base = store(&dir);
    let s = Store::open(&dir).unwrap();
    assert!(s.mods_layer().is_some());
    // the manifest stays the base's: online play's compatibility id and the replays' id are made from it alone
    let json = |m: &Manifest| serde_json::to_string(m).unwrap();
    assert_eq!(json(s.manifest()), json(&base));
    let f = s.kind("fighter").unwrap();
    assert_eq!(f.paths().collect::<Vec<_>>(), ["/F/A.A", "/F/B.B", "/F/C.C"]);
    assert_eq!(f.len(), 3);
    assert!(f.has("/F/B.B"));
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"mod a\"");
    assert_eq!(text(&s, "fighter", "/F/B.B"), "\"mod b\"");
    assert_eq!(text(&s, "fighter", "/F/C.C"), "\"beta c\"");
    assert_eq!(f.record("/F/B.B").unwrap().size, 7);
    assert_eq!(f.content_type("/F/B.B"), Some("application/json"));
    assert_eq!(text(&s, "gamedata", "/G/A.A"), "\"beta g\"");
    // the base alone, for a look kind a match's shapes are made from: no entry is the layer's
    let b = s.base();
    assert!(b.mods_layer().is_none());
    assert_eq!(text(&b, "fighter", "/F/A.A"), "\"beta a\"");
    assert_eq!(b.kind("fighter").unwrap().paths().collect::<Vec<_>>(), ["/F/A.A", "/F/C.C"]);
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"mod a\"", "the layered store is as it was");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stale_or_broken_layer_is_ignored() {
    let dir = tmp_dir("layer-stale");
    let mut base = store(&dir);
    // the base's fighter rebuilt: the layer is not over it
    base.kinds.insert("fighter".into(), pack(&dir, "fighter@1-b.pack", &[("/F/A.A", "\"beta a2\"")]));
    write_manifest(&dir, &base).unwrap();
    let s = Store::open(&dir).unwrap();
    assert!(s.mods_layer().is_none());
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"beta a2\"");
    assert!(!s.kind("fighter").unwrap().has("/F/B.B"));

    // a manifest that does not read
    store(&dir);
    std::fs::write(layer_dir(&dir).join(LAYER_MANIFEST), b"{ not json").unwrap();
    let s = Store::open(&dir).unwrap();
    assert!(s.mods_layer().is_none());
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"beta a\"");

    // a layer pack gone: the base alone for that kind
    store(&dir);
    std::fs::remove_file(layer_dir(&dir).join("fighter@1-m.pack")).unwrap();
    let s = Store::open(&dir).unwrap();
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"beta a\"");

    // no layer
    store(&dir);
    std::fs::remove_dir_all(layer_dir(&dir)).unwrap();
    let s = Store::open(&dir).unwrap();
    assert!(s.mods_layer().is_none());
    assert_eq!(text(&s, "fighter", "/F/A.A"), "\"beta a\"");
    std::fs::remove_dir_all(&dir).unwrap();
}
