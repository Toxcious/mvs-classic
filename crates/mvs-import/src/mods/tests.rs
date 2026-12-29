use std::path::PathBuf;

use mvs_store::KindRecord;
use mvs_store::manage::write_manifest;

use super::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mvs-import-mods-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn record(file: &str) -> KindRecord {
    KindRecord {
        version: 1,
        file: file.into(),
        entries: 0,
        bytes: 0,
        failed: 0,
        partial: false,
        reads: Default::default(),
    }
}

/// A base store naming one kind outside the registry (no version check) and its layer built from `mods`.
fn store_with_layer(dir: &Path, mods: &[PathBuf]) {
    let base = Manifest {
        format: mvs_store::STORE_FORMAT,
        build_id: "b1".into(),
        catalog: None,
        catalog_version: None,
        kinds: [("probe".to_string(), record("probe@1-a.pack"))].into_iter().collect(),
    };
    write_manifest(dir, &base).unwrap();
    let layer = layer_dir(dir);
    std::fs::create_dir_all(&layer).unwrap();
    let infos: Vec<ModInfo> = mods
        .iter()
        .map(|p| {
            let (bytes, hash) = mvs_pak::mods::hash_file(p).unwrap();
            ModInfo { file: p.file_name().unwrap().to_string_lossy().into_owned(), bytes, hash, ..Default::default() }
        })
        .collect();
    let m = LayerManifest {
        format: LAYER_FORMAT,
        build_id: "b1".into(),
        mods: mods.iter().zip(&infos).map(|(p, i)| layer_mod(p, i)).collect(),
        base: [("probe".to_string(), "probe@1-a.pack".to_string())].into_iter().collect(),
        kinds: Default::default(),
    };
    write_layer(&layer, &m).unwrap();
}

#[test]
fn a_layer_is_current_until_a_mod_or_the_base_changes() {
    let dir = tmp("current");
    let mods_dir = dir.join("modsfolder");
    std::fs::create_dir_all(&mods_dir).unwrap();
    let a = mods_dir.join("a_P.pak");
    let b = mods_dir.join("b_P.pak");
    std::fs::write(&a, b"first mod").unwrap();
    std::fs::write(&b, b"second").unwrap();
    let store = dir.join("store");
    std::fs::create_dir_all(&store).unwrap();
    store_with_layer(&store, &[a.clone(), b.clone()]);
    assert!(mods_current(&store, &[a.clone(), b.clone()]));
    let opened = mvs_store::Store::open(&store).unwrap();
    assert!(matches_open_store(&opened, &[a.clone(), b.clone()]));
    assert!(!matches_open_store(&opened, &[]));
    // Two folders can provide paks with the same leaf name, length and archive timestamp.
    let other = dir.join("a_P.pak");
    std::fs::write(&other, b"other mod").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(a.metadata().unwrap().modified().unwrap())
        .unwrap();
    assert!(!mods_current(&store, &[other.clone(), b.clone()]));
    assert!(!matches_open_store(&opened, &[other, b.clone()]));
    std::fs::write(b.with_extension("utoc"), []).unwrap();
    assert!(!mods_current(&store, &[a.clone(), b.clone()]));
    std::fs::remove_file(b.with_extension("utoc")).unwrap();
    // A previous layer is checked against its own manifest. A fresh open must reject a missing layer pack.
    let mut broken = read_layer(&layer_dir(&store)).unwrap().unwrap();
    broken.kinds.insert("probe".into(), record("missing.pack"));
    write_layer(&layer_dir(&store), &broken).unwrap();
    assert!(!mods_current(&store, &[a.clone(), b.clone()]));
    assert!(!matches_open_store(&mvs_store::Store::open(&store).unwrap(), &[a.clone(), b.clone()]));
    assert!(matches_open_store(&opened, &[a.clone(), b.clone()]));
    store_with_layer(&store, &[a.clone(), b.clone()]);
    // another order, another set
    assert!(!mods_current(&store, &[b.clone(), a.clone()]));
    assert!(!mods_current(&store, std::slice::from_ref(&a)));
    // no mods: stale while the layer is there
    assert!(!mods_current(&store, &[]));

    // the same bytes written again: the write time moves, the hash holds
    std::fs::write(&a, b"first mod").unwrap();
    let f = std::fs::File::options().write(true).open(&a).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    drop(f);
    assert!(mods_current(&store, &[a.clone(), b.clone()]));
    // other bytes of the same length
    std::fs::write(&a, b"first moe").unwrap();
    let f = std::fs::File::options().write(true).open(&a).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(10)).unwrap();
    drop(f);
    assert!(!mods_current(&store, &[a.clone(), b.clone()]));

    // the base's kind rebuilt
    store_with_layer(&store, &[a.clone(), b.clone()]);
    assert!(mods_current(&store, &[a.clone(), b.clone()]));
    let mut base = read_manifest(&store).unwrap().unwrap();
    base.kinds.insert("probe".into(), record("probe@1-b.pack"));
    write_manifest(&store, &base).unwrap();
    assert!(!mods_current(&store, &[a.clone(), b.clone()]));
    // a kind more in the base
    store_with_layer(&store, &[a.clone(), b.clone()]);
    let mut base = read_manifest(&store).unwrap().unwrap();
    base.kinds.insert("other".into(), record("other@1-a.pack"));
    write_manifest(&store, &base).unwrap();
    assert!(!mods_current(&store, &[a.clone(), b.clone()]));
    // a layer that does not read
    store_with_layer(&store, &[a.clone(), b.clone()]);
    std::fs::write(layer_dir(&store).join(mvs_store::layer::LAYER_MANIFEST), b"{").unwrap();
    assert!(!mods_current(&store, &[a, b]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_legacy_paks_once_before_remembering_their_paths() {
    let dir = tmp("hints");
    let file = dir.join("a.pak");
    let mods = std::slice::from_ref(&file);
    std::fs::write(&file, b"ours").unwrap();
    store_with_layer(&dir, mods);
    let layer = layer_dir(&dir);
    let mut m = read_layer(&layer).unwrap().unwrap();
    m.mods[0].source = None;
    write_layer(&layer, &m).unwrap();
    let other = dir.join("folder/a.pak");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"else").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(file.metadata().unwrap().modified().unwrap())
        .unwrap();
    assert!(!refresh_hints(&dir, &[other]).unwrap());
    assert!(!mods_current(&dir, mods));
    assert!(read_layer(&layer).unwrap().unwrap().mods[0].source.is_none());
    let lock = StoreLock::take(&dir).unwrap();
    assert!(refresh_hints(&dir, mods).is_err());
    drop(lock);
    assert!(refresh_hints(&dir, mods).unwrap());
    assert!(mods_current(&dir, mods));
    assert_eq!(read_layer(&layer).unwrap().unwrap().mods[0].source, source_hint(&file));
    assert!(matches_open_store(&mvs_store::Store::open(&dir).unwrap(), mods));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(windows)]
#[test]
fn a_locked_pak_leaves_the_other_cosmetics_applied_until_it_can_be_retried() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tmp("locked");
    let mods = [dir.join("good.pak"), dir.join("busy.pak")];
    std::fs::write(&mods[0], b"good").unwrap();
    std::fs::write(&mods[1], b"busy").unwrap();
    store_with_layer(&dir, &mods);
    let layer = layer_dir(&dir);
    let mut m = read_layer(&layer).unwrap().unwrap();
    let busy = std::fs::File::options().read(true).share_mode(0).open(&mods[1]).unwrap();
    let refused = view::pak_info(&mods[1]);
    assert!(refused.refused.is_some());
    assert_eq!(refused.bytes, 4);
    m.mods[1] = layer_mod(&mods[1], &refused);
    write_layer(&layer, &m).unwrap();
    assert!(mods_current(&dir, &mods));
    assert!(matches_open_store(&mvs_store::Store::open(&dir).unwrap(), &mods));
    drop(busy);
    assert!(!mods_current(&dir, &mods));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_mods_delete_the_layer() {
    let dir = tmp("clear");
    let m = dir.join("x_P.pak");
    std::fs::write(&m, b"mod").unwrap();
    store_with_layer(&dir, std::slice::from_ref(&m));
    std::fs::write(layer_dir(&dir).join("fighter@1-a.pack"), b"pack").unwrap();
    assert!(layer_dir(&dir).is_dir());
    clear_layer(&dir).unwrap();
    assert!(!layer_dir(&dir).exists());
    assert!(mods_current(&dir, &[]));
    // the base stays
    assert!(read_manifest(&dir).unwrap().is_some());
    // no layer to delete
    clear_layer(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_sim_kinds_never_read_a_mod() {
    for k in KINDS {
        let sim = k.side() == Side::Sim;
        assert_eq!(sim, k.id() == "gamedata", "{}", k.id());
        assert_eq!(sim, mvs_store::layer::NEVER_LAYERED.contains(&k.id()), "{}", k.id());
    }
}

#[test]
fn an_entry_is_reached_by_a_file_or_a_layer_entry_it_read() {
    let entries = vec![
        ("/A.A".to_string(), Reads::from_keys(["game/a/tex", "@material:/M.M"])),
        ("/B.B".to_string(), Reads::from_keys(["game/b/mesh", "@fighter:*"])),
        ("/C.C".to_string(), Reads::from_keys(["game/c/mesh"])),
    ];
    let deps = crate::deps::decode(&crate::deps::encode(&entries, &[])).unwrap();
    let changed: HashSet<&str> = ["game/c/mesh"].into_iter().collect();
    let none = IndexMap::new();
    assert!(!reached(&deps, "/A.A", &changed, &none));
    assert!(!reached(&deps, "/B.B", &changed, &none));
    assert!(reached(&deps, "/C.C", &changed, &none));
    assert!(!reached(&deps, "/D.D", &changed, &none));
    assert_eq!(
        mods_of(["game/c/mesh", "game/x"].into_iter(), &[("game/c/mesh".to_string(), 1)].into_iter().collect()),
        [1]
    );
    assert_eq!(folder("game/a/tex"), "game/a");
}
