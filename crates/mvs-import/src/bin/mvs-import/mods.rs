//! The mod layer's commands: `mods` (a store's layer from a mods folder) and `layer-check` (a layer against the same
//! kinds imported whole over the same mods).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use mvs_import::kind::Progress;
use mvs_import::lock::MachineLock;
use mvs_import::mods::{apply_mods, profile_paks, read_report};
use mvs_import::run::{Budget, ImportOptions};
use mvs_store::layer::{NEVER_LAYERED, layer_dir, read_layer};
use mvs_store::manage::read_manifest;
use mvs_store::{Pack, Store, dev_store_dir};

use super::{Res, open_paks, progress_line, take_num, take_opt};

/// A missing folder must not turn a profile apply into a request to clear the layer.
pub fn folder(args: &mut Vec<String>, flag: &str) -> Res<Option<PathBuf>> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    if args.get(i + 1).is_none_or(|s| s.is_empty() || s.starts_with("--")) {
        return Err(format!("{flag} needs a folder"));
    }
    Ok(take_opt(args, flag).map(PathBuf::from))
}

/// With no arguments the mods command explicitly clears the layer.
pub fn list_of(mods_dir: Option<&Path>, data: Option<&Path>) -> Res<Vec<PathBuf>> {
    let profile = data.map(|d| d.join("mods"));
    let Some(dir) = mods_dir.or(profile.as_deref()) else { return Ok(Vec::new()) };
    if let Some(data) = data
        && !data.is_dir()
    {
        return Err(format!("cannot read the data folder {}", data.display()));
    }
    // A loose manifest cannot take over a player's library. An explicit path
    // into a package must not let its private paks escape as cosmetics either.
    if Some(dir) != profile.as_deref() && inside_package(dir)? {
        return Err(format!("{} is a package, choose its mods folder", dir.display()));
    }
    profile_paks(dir, data)
}

fn inside_package(dir: &Path) -> Res<bool> {
    let path = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    let library = |p: &Path| p.file_name().is_some_and(|s| s.eq_ignore_ascii_case("mods"));
    let owned = |p: &Path| mvs_pak::mods::manifest_kind(p).is_some();
    if let Some(root) = path.ancestors().skip(1).find(|p| library(p)) {
        return Ok(path.ancestors().take_while(|&p| p != root).any(owned));
    }
    Ok(!library(&path) && owned(&path))
}

pub fn cmd_mods(paks: Option<PathBuf>, args: &mut Vec<String>) -> Res<()> {
    let store = folder(args, "--store")?.unwrap_or_else(dev_store_dir);
    let mods_dir = folder(args, "--mods")?;
    let data = folder(args, "--data")?;
    let mut opts = ImportOptions { store, threads: take_num(args, "--threads")?, ..Default::default() };
    if let Some(mb) = take_num(args, "--budget")? {
        let mut b = Budget::now();
        b.cache = mb << 20;
        opts.budget = Some(b);
    }
    if !args.is_empty() {
        return Err(format!("mods: unknown arguments {args:?}"));
    }
    let _lock = MachineLock::take(|pid| eprintln!("waiting for the import of process {pid} (the machine's lock)"))
        .map_err(|e| format!("the machine's import lock: {e}"))?;
    let beta = open_paks(paks)?;
    let mods = list_of(mods_dir.as_deref(), data.as_deref())?;
    let t0 = Instant::now();
    let last = Mutex::new(Vec::new());
    let progress = |p: Progress<'_>| progress_line(&last, t0, p);
    let report = apply_mods(&beta, &mods, &opts, &progress).map_err(|e| e.to_string())?;
    let apply = t0.elapsed().as_secs_f64();
    if mods.is_empty() {
        println!("no mods: the layer of {} deleted; {apply:.1} s", opts.store.display());
        return Ok(());
    }
    for m in &report.mods {
        println!("{} ({} bytes, {}..)", m.file, m.bytes, m.hash.get(..12).unwrap_or(""));
        if let Some(why) = &m.refused {
            println!("  REFUSED: {why}");
            continue;
        }
        let mut parts: Vec<(&str, usize)> = Vec::new();
        for (_, part) in &m.files {
            match parts.iter_mut().find(|(p, _)| p == part) {
                Some(e) => e.1 += 1,
                None => parts.push((part, 1)),
            }
        }
        let parts: Vec<String> = parts.iter().map(|(p, n)| format!("{p} {n}")).collect();
        println!("  {} files: {}", m.files.len(), parts.join(", "));
        for t in &m.changes {
            println!("  changes {} ({}): {}", t.name, t.key, t.parts.join(", "));
        }
        for (path, fields) in &m.looks {
            let took = if fields.is_empty() { "none differ".to_string() } else { fields.join(", ") };
            println!("  look fields taken ({took}), the rest stays the beta's: {path}");
        }
        for g in &m.gameplay {
            println!("  gameplay, ignored: {g}");
        }
        for (path, by) in &m.overridden {
            println!("  overridden by {by}: {path}");
        }
        for f in &m.failures {
            println!("  FAIL {} {}: {}", f.kind, f.path, f.reason);
        }
        for l in &m.left_out {
            println!("  left out {}: {}", l.path, l.reason);
        }
    }
    let layer = layer_dir(&opts.store);
    if let Ok(Some(l)) = read_layer(&layer) {
        for (k, r) in &l.kinds {
            println!("layer {k}: {} entries, {} failed", r.entries, r.failed);
        }
    }
    let saved = read_report(&opts.store).is_some_and(|r| r == report);
    println!("apply {apply:.1} s; report {}", if saved { "written" } else { "NOT WRITTEN" });
    Ok(())
}

#[test]
fn profile_selection_excludes_private_paks_even_with_invalid_manifests() {
    for arg in ["--store", "--data", "--mods"] {
        assert!(folder(&mut vec![arg.to_owned()], arg).is_err());
        assert!(folder(&mut vec![arg.to_owned(), "--threads".into()], arg).is_err());
    }
    let data = std::env::temp_dir().join(format!("mvs-import-profile-{}", std::process::id()));
    let root = data.join("mods");
    let package = root.join("Landing");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(root.join("a.pak"), []).unwrap();
    std::fs::write(root.join("b.pak"), []).unwrap();
    std::fs::write(package.join("private.pak"), []).unwrap();
    std::fs::write(package.join("stage.toml"), b"[").unwrap();
    std::fs::create_dir_all(package.join("assets")).unwrap();
    std::fs::write(package.join("assets/nested.pak"), []).unwrap();
    std::fs::write(root.join("stage.toml"), b"[").unwrap();
    let mut list = mvs_pak::mods::ModList::default();
    list.mods.push(mvs_pak::mods::ModEntry { file: "a.pak".into(), on: false });
    list.save(&data.join("mods.json")).unwrap();
    assert_eq!(list_of(None, Some(&data)).unwrap(), [root.join("b.pak")]);
    assert_eq!(list_of(Some(&root), Some(&data)).unwrap(), [root.join("b.pak")]);
    assert_eq!(list_of(Some(&root), None).unwrap(), [root.join("a.pak"), root.join("b.pak")]);
    assert!(list_of(Some(&package), Some(&data)).is_err());
    assert!(list_of(Some(&package), None).is_err());
    assert!(list_of(Some(&package.join("assets")), None).is_err());
    assert!(list_of(None, None).unwrap().is_empty());
    list.use_mods = false;
    list.save(&data.join("mods.json")).unwrap();
    assert!(list_of(None, Some(&data)).unwrap().is_empty());
    std::fs::write(data.join("mods.json"), b"{").unwrap();
    assert!(list_of(None, Some(&data)).unwrap_err().contains("mods.json"));
    assert_eq!(std::fs::read(data.join("mods.json")).unwrap(), b"{");
    std::fs::remove_dir_all(&data).unwrap();
}

/// The bytes of every entry of a kind of the store in `dir` as its manifest names it, base only.
fn base_pack(dir: &Path, kind: &str) -> Res<Option<Pack>> {
    let m = read_manifest(dir).map_err(|e| e.to_string())?.ok_or_else(|| format!("no store in {}", dir.display()))?;
    match m.kinds.get(kind) {
        None => Ok(None),
        Some(r) => Pack::open(kind, dir.join(&r.file)).map(Some).map_err(|e| e.to_string()),
    }
}

pub fn cmd_layer_check(args: &mut Vec<String>) -> Res<()> {
    let store = take_opt(args, "--store").map(PathBuf::from).ok_or("layer-check: --store <dir>")?;
    let whole = take_opt(args, "--whole").map(PathBuf::from).ok_or("layer-check: --whole <dir>")?;
    if !args.is_empty() {
        return Err(format!("layer-check: unknown arguments {args:?}"));
    }
    let layer_at = layer_dir(&store);
    let l = read_layer(&layer_at).map_err(|e| e.to_string())?.ok_or("no layer in the store")?;
    let opened = Store::open(&store).map_err(|e| e.to_string())?;
    if opened.mods_layer().is_none() {
        return Err("the store's layer is not current for it (Store::open ignores it)".into());
    }
    let mut bad = 0usize;
    for k in NEVER_LAYERED {
        let prefix = format!("{k}@");
        let file_of_kind = |e: std::fs::DirEntry| e.file_name().to_string_lossy().starts_with(&prefix);
        if l.kinds.contains_key(*k) || layer_at.read_dir().is_ok_and(|mut d| d.any(|e| e.is_ok_and(file_of_kind))) {
            println!("BAD {k}: in the layer");
            bad += 1;
        }
    }
    // every look kind of the whole store against the base and the layer
    let wm = read_manifest(&whole).map_err(|e| e.to_string())?.ok_or("no whole store")?;
    for (kind, wr) in &wm.kinds {
        if NEVER_LAYERED.contains(&kind.as_str()) {
            continue;
        }
        let w = Pack::open(kind, whole.join(&wr.file)).map_err(|e| e.to_string())?;
        let base = base_pack(&store, kind)?;
        let layer = match l.kinds.get(kind) {
            Some(r) => Some(Pack::open(kind, layer_at.join(&r.file)).map_err(|e| e.to_string())?),
            None => None,
        };
        let seen = opened.kind(kind).map_err(|e| e.to_string())?;
        let (mut same, mut changed, mut missing, mut wrong, mut extra) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for p in w.paths() {
            let wb = w.bytes(p).map_err(|e| e.to_string())?;
            let bb = base.as_ref().filter(|b| b.has(p)).map(|b| b.bytes(p)).transpose().map_err(|e| e.to_string())?;
            let lb = layer.as_ref().filter(|x| x.has(p)).map(|x| x.bytes(p)).transpose().map_err(|e| e.to_string())?;
            let ok = match (bb.as_deref() == Some(wb.as_slice()), lb) {
                (_, Some(lb)) if lb == wb => {
                    changed += 1;
                    true
                }
                (_, Some(_)) => {
                    wrong += 1;
                    if wrong <= 5 {
                        println!("  WRONG {kind} {p}: the layer's entry is not the whole import's");
                    }
                    false
                }
                (true, None) => {
                    same += 1;
                    true
                }
                (false, None) => {
                    missing += 1;
                    if missing <= 5 {
                        println!("  MISSING {kind} {p}: changed by the mods, not in the layer");
                    }
                    false
                }
            };
            // what the game reads: the layer's entry, else the base's
            if ok && seen.bytes(p).map_err(|e| e.to_string())? != wb {
                println!("  STORE {kind} {p}: Store::open does not give the whole import's entry");
                bad += 1;
            }
        }
        // the base's entries the whole import has not (an item the mods take out of the kind's list) stay in the game
        let dropped = base.as_ref().map_or(0, |b| b.paths().filter(|p| !w.has(p)).count());
        if dropped > 0 {
            println!("  {kind}: {dropped} entries of the base the whole import has not (kept from the base)");
        }
        if let Some(x) = &layer {
            for p in x.paths().filter(|p| !w.has(p)) {
                extra += 1;
                if extra <= 5 {
                    println!("  EXTRA {kind} {p}: in the layer, not in the whole import");
                }
            }
        }
        let fails = missing + wrong + extra;
        bad += fails;
        if layer.is_some() || fails > 0 {
            println!(
                "{kind}: {} in the layer, {changed} equal the whole import's, {same} the base's; {missing} missing, {wrong} wrong, {extra} extra",
                layer.as_ref().map_or(0, Pack::len)
            );
        }
    }
    if bad == 0 { Ok(()) } else { Err(format!("layer-check: {bad} differences")) }
}

/// Every kind two stores both hold, entry for entry: the same paths, content types and bytes (a pack's file is not
/// the same from run to run: its entries lie in the order the threads finished them).
pub fn cmd_same_entries(args: &mut Vec<String>) -> Res<()> {
    let a = take_opt(args, "--store").map(PathBuf::from).ok_or("same-entries: --store <dir>")?;
    let b = take_opt(args, "--other").map(PathBuf::from).ok_or("same-entries: --other <dir>")?;
    let kinds: Vec<String> = std::iter::from_fn(|| take_opt(args, "--kind")).collect();
    if !args.is_empty() {
        return Err(format!("same-entries: unknown arguments {args:?}"));
    }
    let ma = read_manifest(&a).map_err(|e| e.to_string())?.ok_or("no store at --store")?;
    let mb = read_manifest(&b).map_err(|e| e.to_string())?.ok_or("no store at --other")?;
    let mut bad = 0usize;
    for (kind, ra) in &ma.kinds {
        if !kinds.is_empty() && !kinds.contains(kind) {
            continue;
        }
        let Some(rb) = mb.kinds.get(kind) else {
            println!("{kind}: not in --other");
            continue;
        };
        let pa = Pack::open(kind, a.join(&ra.file)).map_err(|e| e.to_string())?;
        let pb = Pack::open(kind, b.join(&rb.file)).map_err(|e| e.to_string())?;
        let mut diff = 0usize;
        if !pa.paths().eq(pb.paths()) {
            println!("  {kind}: the paths differ ({} and {})", pa.len(), pb.len());
            diff += 1;
        }
        for p in pa.paths().filter(|p| pb.has(p)) {
            let same = pa.content_type(p) == pb.content_type(p)
                && pa.bytes(p).map_err(|e| e.to_string())? == pb.bytes(p).map_err(|e| e.to_string())?;
            if !same {
                diff += 1;
                if diff <= 5 {
                    println!("  {kind} {p}: differs");
                }
            }
        }
        println!(
            "{kind}: {} entries, {}",
            pa.len(),
            if diff == 0 { "same".to_string() } else { format!("{diff} DIFFER") }
        );
        bad += diff;
    }
    if bad == 0 { Ok(()) } else { Err(format!("same-entries: {bad} differences")) }
}
