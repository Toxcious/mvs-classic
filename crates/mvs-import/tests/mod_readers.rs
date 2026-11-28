//! The readers over the user's four test mods, each opened over the beta's paks: the texture, material, mesh, sound
//! and fighter entries each mod's packages reach are built, and the failures printed. Skipped when the mods folder or
//! the beta's paks are absent. The mods are read in place, never copied.
//!
//! A mod's gameplay packages (CharacterData, SkinData, DataTables, Blueprints) are read from the beta, as the mod layer
//! reads them (Sonic's CharacterData and SkinData were cooked for a later build): [`Layered`] hides them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexSet;
use lewton::audio::{PreviousWindowRight, read_audio_packet_generic};
use lewton::header::{read_header_ident, read_header_setup};
use lewton::samples::InterleavedSamples;
use mvs_data::sound::decode_medium;
use mvs_import::catalog::{Catalog, scan_catalog};
use mvs_import::kind::{Cx, Item, Kind, Shared};
use mvs_import::kinds::KINDS;
use mvs_import::reads::StoreReads;
use mvs_pak::{AesKey, BuildPaths, PakSet, pak_files_in, setup};
use mvs_store::dev_store_dir;
use mvs_uasset::PackageCache;
use mvs_uasset::package::FileSource;

/// The test mods' folder: `MVS_MODS`, else the tree's `.dev/mods`.
fn mods_dir() -> PathBuf {
    std::env::var_os("MVS_MODS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.dev/mods"))
}

fn paks_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MVS_PAKS") {
        return Some(PathBuf::from(d));
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/local.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(local).ok()?).ok()?;
    let d = PathBuf::from(v.get("paks")?.as_str()?);
    d.is_dir().then_some(d)
}

fn beta() -> Option<(Vec<PathBuf>, AesKey)> {
    let dir = paks_dir()?;
    let key = setup::key_from_exe(&setup::exe_beside_paks(&dir)).ok()?;
    Some((pak_files_in(&dir).ok()?, key))
}

/// The mod's pak (`<mods>/<folder>/<file>`), when the folder and the beta are at hand.
fn mod_and_beta(rel: &str) -> Option<(PathBuf, Vec<PathBuf>, AesKey)> {
    let p = mods_dir().join(rel);
    if !p.is_file() {
        eprintln!("no {}: skipped", p.display());
        return None;
    }
    let Some((files, key)) = beta() else {
        eprintln!("no beta paks (MVS_PAKS or content/local.json \"paks\"): skipped");
        return None;
    };
    Some((p, files, key))
}

/// The layered paks with a mod's gameplay packages read from the beta (by the lower-case package file, no extension).
struct Layered {
    set: Arc<PakSet>,
    beta: Arc<PakSet>,
    hidden: IndexSet<String>,
}

fn base_of(path: &str) -> String {
    let p = path.to_lowercase();
    match p.rfind('.') {
        Some(d) if !p[d..].contains('/') => p[..d].to_owned(),
        _ => p,
    }
}

impl FileSource for Layered {
    fn read_file(&self, path: &str) -> mvs_uasset::archive::Result<Option<Vec<u8>>> {
        if self.hidden.contains(&base_of(path)) { self.beta.read_file(path) } else { self.set.read_file(path) }
    }

    fn spelling(&self, path: &str) -> String {
        self.set.spelling(path)
    }
}

/// Whether a class is gameplay: read from the beta on every side.
fn gameplay(class: &str) -> bool {
    ["CharacterData", "SkinData", "DataTable", "BlueprintGeneratedClass", "Blueprint"]
        .iter()
        .any(|c| class.rsplit('.').next().is_some_and(|n| n.ends_with(c)))
}

/// One mod over the beta: its pak's index in the set, the catalog and what the kinds read.
struct Run {
    set: Arc<PakSet>,
    paths: Arc<BuildPaths>,
    cache: PackageCache,
    catalog: Catalog,
    shared: Shared,
    store: StoreReads,
    mod_pak: usize,
    /// The catalog's packages whose .uasset the mod holds.
    packages: IndexSet<String>,
}

impl Run {
    fn open(pak: &Path, files: &[PathBuf], key: &AesKey) -> Run {
        let beta = Arc::new(PakSet::open(files, key).unwrap());
        let mut all = files.to_vec();
        all.push(pak.to_path_buf());
        let set = Arc::new(PakSet::open(&all, key).unwrap());
        let paths = Arc::new(BuildPaths::from_paks(&set).unwrap());
        let (catalog, _) = scan_catalog(&set, &paths, &|_| {});
        let mod_pak = files.len();
        let in_mod = |file: &str| set.entry(file).is_some_and(|e| e.pak == mod_pak);
        let mut packages = IndexSet::new();
        let mut hidden = IndexSet::new();
        for e in catalog.exports() {
            let Some(file) = paths.package_file(e.package) else { continue };
            if !in_mod(&format!("{file}.uasset")) {
                continue;
            }
            packages.insert(e.package.to_owned());
            if gameplay(e.class) && beta.entry(&format!("{file}.uasset")).is_some() {
                hidden.insert(file.to_lowercase());
            }
        }
        eprintln!("{}: {} packages, gameplay from the beta: {hidden:?}", pak.display(), packages.len());
        let source = Arc::new(Layered { set: set.clone(), beta, hidden });
        let cache = PackageCache::new(source as Arc<dyn FileSource>, paths.clone(), 1 << 30);
        let store = StoreReads::open(&dev_store_dir()).unwrap();
        Run { set, paths, cache, catalog, shared: Shared::default(), store, mod_pak, packages }
    }

    fn cx(&self) -> Cx<'_> {
        Cx {
            paks: &self.set,
            paths: &self.paths,
            cache: &self.cache,
            catalog: &self.catalog,
            shared: &self.shared,
            store: &self.store,
        }
    }

    /// The mod's top-level exports of these classes (the class's last name).
    fn exports_of(&self, classes: &[&str]) -> Vec<Item> {
        self.catalog
            .exports()
            .filter(|e| self.packages.contains(e.package))
            .filter(|e| classes.iter().any(|c| e.class.rsplit('.').next() == Some(c)))
            .map(|e| Item::new(e.object_path()))
            .collect()
    }

    /// Builds each item; prints the failures. The paths that failed.
    fn build(&self, id: &str, items: &[Item]) -> Vec<String> {
        let kind = kind(id);
        let cx = self.cx();
        let mut failed = Vec::new();
        for i in items {
            if let Err(e) = kind.build(&cx, i) {
                eprintln!("  FAIL {id} {}: {e}", i.path);
                failed.push(i.path.clone());
            }
        }
        eprintln!("{id}: {} of {} built", items.len() - failed.len(), items.len());
        failed
    }

    /// The media whose .ubulk the mod holds.
    fn media(&self) -> Vec<Item> {
        let items = kind("sound").list(&self.cx()).unwrap();
        items
            .into_iter()
            .filter(|i| i.source.is_none())
            .filter(|i| {
                let file = self.paths.package_file(&i.path).unwrap();
                self.set.entry(&format!("{file}.ubulk")).is_some_and(|e| e.pak == self.mod_pak)
            })
            .collect()
    }
}

fn kind(id: &str) -> &'static dyn Kind {
    *KINDS.iter().find(|k| k.id() == id).unwrap()
}

const TEXTURES: &[&str] = &["Texture2D", "TextureCube"];
const MATERIALS: &[&str] = &["Material", "MaterialInstanceConstant"];
const MESHES: &[&str] = &["SkeletalMesh", "StaticMesh"];

/// Every look kind of one mod: the texture, material and mesh entries of its packages and the fighter entry of `key`
/// it covers; the paths that failed, by kind.
fn all_of(run: &Run, key: &str) -> Vec<(&'static str, Vec<String>)> {
    let items = kind("fighter").list(&run.cx()).unwrap();
    let fighter = items.into_iter().find(|i| mvs_import::kinds::fighter::key_of(&i.path) == Some(key)).unwrap();
    vec![
        ("texture", run.build("texture", &run.exports_of(TEXTURES))),
        ("material", run.build("material", &run.exports_of(MATERIALS))),
        ("mesh", run.build("mesh", &run.exports_of(MESHES))),
        ("fighter", run.build("fighter", &[fighter])),
    ]
}

#[test]
fn steve_builds_its_uptnl_mip_and_shared_code_materials() {
    let Some((pak, files, key)) = mod_and_beta("MinecraftSteve/MinecraftSteve.pak") else { return };
    let run = Run::open(&pak, &files, &key);
    let tex = run.exports_of(TEXTURES);
    let props: Vec<Item> = tex.iter().filter(|i| i.path.ends_with(".Bugs_Props_BaseColor")).cloned().collect();
    assert_eq!(props.len(), 1, "the mod's Bugs_Props_BaseColor");
    let bytes = kind("texture").build(&run.cx(), &props[0]).unwrap();
    assert!(bytes.len() > 64 << 20, "the .uptnl top mip is in the entry ({} bytes)", bytes.len());
    let mats: Vec<Item> = run
        .exports_of(MATERIALS)
        .into_iter()
        .filter(|i| {
            let n = i.path.rsplit('.').next().unwrap_or("");
            n == "Dummy" || n.starts_with("steveDummyMat")
        })
        .collect();
    assert_eq!(mats.len(), 6, "Dummy and steveDummyMat1..5");
    for m in &mats {
        let b = kind("material").build(&run.cx(), m).unwrap_or_else(|e| panic!("{}: {e}", m.path));
        let text = String::from_utf8_lossy(&b);
        assert!(text.contains("WorldGridMaterial"), "{}: the default material's entry", m.path);
    }
    let mut failed = all_of(&run, "bugs");
    // (its packages also reach Arya's and Stripe's entries)
    let items = kind("fighter").list(&run.cx()).unwrap();
    let others: Vec<Item> = items
        .into_iter()
        .filter(|i| matches!(mvs_import::kinds::fighter::key_of(&i.path), Some("arya" | "stripe")))
        .collect();
    assert_eq!(others.len(), 2);
    failed.push(("fighter", run.build("fighter", &others)));
    assert!(failed.iter().all(|(_, f)| f.is_empty()), "{failed:?}");
}

#[test]
fn luffy_and_shrek_build() {
    for (rel, key) in [("LuffyMod/Luffy_P.pak", "shaggy"), ("shrek/ShrekV2_P.pak", "superman")] {
        let Some((pak, files, k)) = mod_and_beta(rel) else { continue };
        let run = Run::open(&pak, &files, &k);
        let failed = all_of(&run, key);
        assert!(failed.iter().all(|(_, f)| f.is_empty()), "{rel}: {failed:?}");
    }
}

/// Sonic: the fighter entry over the mod's looks (its gameplay packages from the beta), and every medium it replaces
/// as a .ubulk alone, one decoded to PCM.
#[test]
fn sonic_builds_its_fighter_and_media() {
    let Some((pak, files, key)) = mod_and_beta("sonic/Sonic_Pv3.5.pak") else { return };
    let run = Run::open(&pak, &files, &key);
    let failed = all_of(&run, "finn");
    let media = run.media();
    assert!(media.len() > 200, "{} media in the mod", media.len());
    let failed_media = run.build("sound", &media);
    assert!(failed_media.is_empty(), "{} media failed", failed_media.len());

    // one medium decoded through its setup header
    let cx = run.cx();
    let sound = kind("sound");
    let entry = sound.build(&cx, &media[0]).unwrap();
    let m = decode_medium(&entry, &media[0].path).unwrap();
    let setup_item = Item { path: m.header.setup.clone(), source: Some(media[0].path.clone()) };
    let setup = sound.build(&cx, &setup_item).unwrap();
    let ident = read_header_ident(&m.header.ident).unwrap();
    let setup = read_header_setup(&setup, ident.audio_channels, (ident.blocksize_0, ident.blocksize_1)).unwrap();
    let mut pwr = PreviousWindowRight::new();
    let mut samples = 0usize;
    for i in 0..m.packets() {
        let s: InterleavedSamples<f32> = read_audio_packet_generic(&ident, &setup, m.packet(i), &mut pwr).unwrap();
        samples += s.samples.len();
    }
    let want = m.header.frames as usize * usize::from(m.header.channels);
    eprintln!("{}: {} frames, {samples} samples decoded", media[0].path, m.header.frames);
    assert!(samples >= want && want > 0, "{samples} samples for {want}");
    assert!(failed.iter().all(|(_, f)| f.is_empty()), "{failed:?}");
}
