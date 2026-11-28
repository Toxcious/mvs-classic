//! The look fields of a mod's SkinData and CharacterData over the beta's, read through the mod layer's package cache:
//! the Sonic test mod over Finn. Skipped when the mod (`MVS_MODS`, else the tree's `.dev/mods`) or the beta's paks
//! are absent. The mod is read in place, never copied.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mvs_import::json::props_json;
use mvs_import::mods::looks::{CHARACTER_LOOKS, SKIN_LOOKS};
use mvs_import::mods::mods_over;
use mvs_pak::{BuildPaths, PakSet, pak_files_in, setup};
use mvs_uasset::PackageCache;
use mvs_uasset::package::FileSource;
use mvs_uasset::typed::member_name;
use mvs_uasset::value::{Props, TextValue, Value};

const SONIC: &str = "sonic/Sonic_Pv3.5.pak";
const FINN_SKIN: &str = "/Game/Panda_Main/Characters/Finn/Skins/Finn_S00";
const FINN: &str = "/Game/Panda_Main/Characters/Finn/character_Finn";
const SHAGGY: &str = "/Game/Panda_Main/Characters/Shaggy/character_Shaggy";

fn paks_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MVS_PAKS") {
        return Some(PathBuf::from(d));
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/local.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(local).ok()?).ok()?;
    let d = PathBuf::from(v.get("paks")?.as_str()?);
    d.is_dir().then_some(d)
}

fn sonic() -> Option<PathBuf> {
    let dir = std::env::var_os("MVS_MODS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.dev/mods"));
    let p = dir.join(SONIC);
    p.is_file().then_some(p)
}

/// The top-level export of the package at `path`, as `cache` reads it.
fn top(cache: &PackageCache, path: &str) -> Props {
    let pkg = cache.package(path).expect("reads").expect("in the paks");
    let i = pkg.exports.iter().position(|e| e.outer == 0).expect("a top-level export");
    cache.object(&pkg, i).props.clone()
}

fn field<'p>(p: &'p Props, name: &str) -> Option<&'p Value> {
    p.iter().find(|(k, _)| member_name(k) == name).map(|(_, v)| v)
}

/// The fields of `p` but `looks`, as JSON.
fn rest(
    cache: &PackageCache,
    p: &Props,
    looks: &[(&str, mvs_import::mods::looks::Take, mvs_import::mods::looks::Part)],
) -> String {
    let kept: Props = p
        .iter()
        .filter(|(k, _)| !looks.iter().any(|(n, _, _)| member_name(k) == *n))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    format!("{:?}", props_json(cache, &kept))
}

#[test]
fn sonic_gives_finn_its_names_and_keeps_the_betas_gameplay() {
    let (Some(dir), Some(m)) = (paks_dir(), sonic()) else {
        eprintln!("no beta paks or no Sonic mod: skipped");
        return;
    };
    let key = setup::key_from_exe(&setup::exe_beside_paks(&dir)).expect("the key");
    let beta = Arc::new(PakSet::open(&pak_files_in(&dir).expect("the paks"), &key).expect("the paks open"));
    let paths = Arc::new(BuildPaths::from_paks(&beta).expect("the mounts"));
    let (paks, overlay) = mods_over(&beta, std::slice::from_ref(&m)).expect("the mod opens");
    let overlay = overlay.expect("Sonic gives a SkinData and a CharacterData");
    let modded = PackageCache::new(paks as Arc<dyn FileSource>, paths.clone(), 1 << 30).with_overlay(overlay.clone());
    let plain = PackageCache::new(beta as Arc<dyn FileSource>, paths, 1 << 30);

    // a package no mod gives is the beta's object, field for field
    let (a, b) = (top(&modded, SHAGGY), top(&plain, SHAGGY));
    assert_eq!(format!("{:?}", props_json(&modded, &a)), format!("{:?}", props_json(&plain, &b)));

    // the skin's name is the mod's new source string (its key's table entry was made from "Finn"); the rest is the
    // beta's
    let (skin, beta_skin) = (top(&modded, FINN_SKIN), top(&plain, FINN_SKIN));
    match field(&skin, "DisplayName") {
        Some(Value::Text(TextValue::Invariant { source })) => {
            assert_eq!(source.as_deref(), Some("Sonic (Black Knight)"))
        }
        other => panic!("the skin's name: {other:?}"),
    }
    assert_eq!(rest(&modded, &skin, SKIN_LOOKS), rest(&plain, &beta_skin, SKIN_LOOKS));

    // the fighter's name under the mod's own key, its franchise; the skin list and every other field the beta's
    let (finn, beta_finn) = (top(&modded, FINN), top(&plain, FINN));
    let name = field(&finn, "DisplayName").map(|v| format!("{v:?}")).unwrap_or_default();
    assert!(name.contains("Sonic"), "the fighter's name: {name}");
    assert_eq!(rest(&modded, &finn, CHARACTER_LOOKS), rest(&plain, &beta_finn, CHARACTER_LOOKS));
    let taken = overlay.taken();
    assert!(taken.values().any(|f| f.contains("DisplayName")), "{taken:?}");
}
