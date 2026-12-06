//! A mod's slot material or sub-mesh that does not load: the beta's import fails the entry, the mod import leaves it
//! out with a line of its report; a fighter entry's reads name PGI_GlobalData, not every CharacterData it
//! imports. Over the beta's paks (`MVS_PAKS`, else the tree's `content/local.json` "paks"); skipped without
//! them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mvs_pak::{BuildPaths, PakSet, pak_files_in, setup};
use mvs_uasset::PackageCache;
use mvs_uasset::package::FileSource;

use super::{WORLD_GRID, slot_refs, slot_refs_from, sub_mesh_info};
use crate::catalog::Catalog;
use crate::fighter_port::FIGHTER_PORT;
use crate::kind::{Cx, LeftOut, Shared};
use crate::kinds::gamedata::fighter::body::pawn_class_of;
use crate::kinds::gamedata::fighter::character_data_of_key;
use crate::reads::StoreReads;

/// No package of the beta holds these.
const MISSING_MAT: &str = "/Game/Panda_Main/Characters/Steven/NoSuch_DummyMat2.NoSuch_DummyMat2";
const MISSING_MESH: &str = "/Game/Panda_Main/Characters/TomAndJerry/NoSuch_SkelMesh.NoSuch_SkelMesh";
const MOD_MESH: &str = "/Game/Panda_Main/Characters/Steven/WatermelonSteven_SkelMesh.WatermelonSteven_SkelMesh";
const SKIN: &str = "/Game/Panda_Main/Characters/TomAndJerry/Skins/TomAndJerry_S00";

fn paks_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MVS_PAKS") {
        return Some(PathBuf::from(d));
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/local.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(local).ok()?).ok()?;
    let d = PathBuf::from(v.get("paks")?.as_str()?);
    d.is_dir().then_some(d)
}

/// Runs `f` with a context over the beta's paks (no catalog, no store), its `Shared` given; false without the paks.
fn with_cx(shared: &Shared, f: impl FnOnce(&Cx<'_>)) -> bool {
    let Some(dir) = paks_dir() else {
        eprintln!("no beta paks: skipped");
        return false;
    };
    let key = setup::key_from_exe(&setup::exe_beside_paks(&dir)).expect("the key");
    let set = Arc::new(PakSet::open(&pak_files_in(&dir).expect("the paks"), &key).expect("the paks open"));
    let paths = Arc::new(BuildPaths::from_paks(&set).expect("the mounts"));
    let cache = PackageCache::new(set.clone() as Arc<dyn FileSource>, paths.clone(), 1 << 28);
    let catalog = Catalog::default();
    let reads = StoreReads::none();
    f(&Cx { paks: &set, paths: &paths, cache: &cache, catalog: &catalog, shared, store: &reads });
    true
}

#[test]
fn the_betas_import_fails_on_a_slot_material_or_sub_mesh_that_does_not_load() {
    with_cx(&Shared::default(), |cx| {
        assert!(slot_refs(cx, &[MISSING_MAT.to_owned()], "skin").is_err());
        assert!(sub_mesh_info(cx, MISSING_MESH, SKIN).is_err());
        assert!(cx.left_out().is_none());
    });
}

#[test]
fn a_mod_import_binds_a_null_slot_and_leaves_the_sub_mesh_out_with_a_line_each() {
    let shared = Shared::default();
    shared.put(LeftOut::default());
    with_cx(&shared, |cx| {
        let refs = slot_refs_from(cx, &[MISSING_MAT.to_owned(), MISSING_MAT.to_owned()], "skin", MOD_MESH).unwrap();
        let grid = format!("{WORLD_GRID}?ctx=skin");
        assert_eq!(refs, vec![Some(grid.clone()), Some(grid)]);
        assert!(sub_mesh_info(cx, MISSING_MESH, SKIN).unwrap().is_none());
        let lines = cx.left_out().unwrap().lines();
        // (one line per object and what names it)
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!((lines[0].path.as_str(), lines[0].from.as_str()), (MISSING_MAT, MOD_MESH));
        assert!(lines[0].reason.contains("default material"), "{}", lines[0].reason);
        assert_eq!((lines[1].path.as_str(), lines[1].from.as_str()), (MISSING_MESH, SKIN));
        assert!(lines[1].reason.contains("not drawn"), "{}", lines[1].reason);
    });
}

#[test]
fn a_fighters_pawn_class_reads_pgi_global_data_not_every_character_data() {
    let (key, port) = FIGHTER_PORT
        .iter()
        .find(|(k, p)| p.pawn.is_none() && character_data_of_key(k, p).is_some())
        .expect("a fighter whose pawn the CharacterData gives");
    with_cx(&Shared::default(), |cx| {
        let (pawn, reads) = mvs_pak::deps::record(|| pawn_class_of(cx, port, character_data_of_key(key, port)));
        pawn.expect("its pawn class");
        let keys: Vec<&str> = reads.iter().collect();
        assert!(keys.iter().any(|k| k.ends_with("/pgi_globaldata")), "{keys:?}");
        assert!(!keys.iter().any(|k| k.contains("/character_")), "{keys:?}");
    });
}
