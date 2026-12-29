//! A game started directly uses the same cosmetic selection and import worker as Play.
//! Keep the store's base usable if that profile cannot supply its layer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mvs_import::mods::{matches_open_store, mods_current, profile_paks};
use mvs_store::Store;
use mvs_ui::launcher::{import_view::ImportEvent, words};

use super::{ImportRequest, Worker, WorkerOp, serve, store_dir};
use crate::launcher::setup_os;

/// Only the game launched without cosmetics and its picture workers inherit this choice.
pub(crate) const BASE_ONLY: &str = "MVS_PLAY_WITHOUT_COSMETICS";

pub(super) fn selected(data: &Path) -> Result<Vec<PathBuf>, String> {
    let root = data.join("mods");
    if matches!(root.try_exists(), Ok(false)) {
        return Ok(Vec::new());
    }
    profile_paks(&root, Some(data))
}

/// Recheck after opening. A launcher might have applied another profile to a shared
/// store, or a folder might have acquired a manifest between Play and the game.
pub(crate) fn open(dir: &Path, data: &Path) -> mvs_store::Result<Store> {
    open_for_play(dir, data, std::env::var_os(BASE_ONLY).is_some())
}

fn open_for_play(dir: &Path, data: &Path, base_only: bool) -> mvs_store::Result<Store> {
    let store = Store::open(dir)?;
    if base_only {
        return Ok(store.base());
    }
    match selected(data) {
        Ok(mods) if matches_open_store(&store, &mods) => return Ok(store),
        Ok(_) => eprintln!("mvs: cosmetic layer does not match the enabled paks, using the base store"),
        Err(e) => eprintln!("mvs: {e}, using the base store"),
    }
    Ok(store.base())
}

fn request(data: &Path, dir: &Path) -> Option<ImportRequest> {
    let mods = selected(data).ok()?;
    if mods.is_empty() || mods_current(dir, &mods) {
        return None;
    }
    // A developer's --store can be shared by other builds. Only the player's own
    // configured store, with the original import's setup, can be rebuilt here.
    let root = setup_os::data_root(&mvs_settings::Settings::load(data), data);
    let store = store_dir(&root);
    if store.canonicalize().ok()? != dir.canonicalize().ok()?
        || !store.symlink_metadata().ok()?.is_dir()
        || !store.join("store.json").is_file()
        || serve::read_setup(&root).is_none()
    {
        return None;
    }
    let layer = mvs_import::mods::layer_dir(&store);
    if layer.try_exists().ok()? && !layer.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    Some(ImportRequest { data_root: root, mod_data: Some(data.to_owned()), mods, ..Default::default() })
}

/// Run only on a normal Play with this data folder's game lock, before opening the store.
pub fn prepare(data: &Path, dir: &Path) {
    if std::env::var_os(BASE_ONLY).is_some() {
        return;
    }
    let Some(req) = request(data, dir) else { return };
    let mut worker = match Worker::start(WorkerOp::Mods, &req) {
        Ok(worker) => worker,
        Err(e) => {
            eprintln!("mvs: cosmetic import: {e}");
            return;
        }
    };
    while !worker.ended() {
        for event in worker.poll() {
            if let ImportEvent::Failed { say } = event {
                eprintln!("mvs: cosmetic import: {}", words::say(&say));
            }
        }
        if !worker.ended() {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn direct_play_refreshes_only_the_configured_store_and_ignores_a_stale_layer() {
    use std::fs;

    use mvs_store::layer::{LAYER_FORMAT, LayerManifest, LayerMod, layer_dir, write_layer};

    let data = std::env::temp_dir().join(format!("mvs-direct-cosmetics-{}", std::process::id()));
    let dir = store_dir(&data);
    let folder = data.join("mods/Looks");
    fs::create_dir_all(&folder).unwrap();
    let pak = folder.join("red.pak");
    fs::write(&pak, b"red").unwrap();
    fs::create_dir_all(layer_dir(&dir)).unwrap();
    let base = mvs_store::Manifest {
        format: mvs_store::STORE_FORMAT,
        build_id: "example".into(),
        catalog: None,
        catalog_version: None,
        kinds: Default::default(),
    };
    mvs_store::manage::write_manifest(&dir, &base).unwrap();
    assert!(request(&data, &dir).is_none());
    let record = serve::SetupRecord { build_id: base.build_id.clone(), paks: "test".into(), checked_at: String::new() };
    fs::write(serve::setup_file(&data), serde_json::to_vec(&record).unwrap()).unwrap();
    let req = request(&data, &dir).unwrap();
    assert_eq!(req.mods, std::slice::from_ref(&pak));
    assert!(req.store.is_none());
    assert!(request(&data, &folder).is_none());
    let (bytes, hash) = mvs_pak::mods::hash_file(&pak).unwrap();
    let layer = LayerManifest {
        format: LAYER_FORMAT,
        build_id: base.build_id,
        mods: vec![LayerMod { file: "red.pak".into(), bytes, hash, modified: 0, source: None, relaunch: false }],
        base: Default::default(),
        kinds: Default::default(),
    };
    write_layer(&layer_dir(&dir), &layer).unwrap();
    let mut req = request(&data, &dir).expect("verify a layer without path hints once");
    // A launcher with an explicit store can verify the old layer without a local beta setup.
    req.store = Some(dir.clone());
    req.data_root = data.join("no-setup");
    assert_eq!(serve::serve(WorkerOp::Mods, &req, &serve::Out::default(), &Default::default()), 0);
    assert!(request(&data, &dir).is_none());
    assert!(open(&dir, &data).unwrap().mods_layer().is_some());
    assert!(open_for_play(&dir, &data, true).unwrap().mods_layer().is_none());
    let profile = data.join("mods.json");
    fs::create_dir(&profile).unwrap();
    assert!(selected(&data).is_err());
    assert!(request(&data, &dir).is_none());
    assert!(open_for_play(&dir, &data, true).unwrap().mods_layer().is_none());
    assert!(Store::open(&dir).unwrap().mods_layer().is_some());
    fs::remove_dir(&profile).unwrap();
    fs::write(folder.join("fighter.toml"), b"[").unwrap();
    assert!(request(&data, &dir).is_none());
    assert!(open(&dir, &data).unwrap().mods_layer().is_none());
    assert!(Store::open(&dir).unwrap().mods_layer().is_some());
    fs::remove_dir_all(&data).unwrap();
}
