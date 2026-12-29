//! Bring unambiguous installations into data/mods. Old paths remain readable, including
//! a shared library, a busy folder and an upgrade interrupted between two renames.
use mvs_pak::mods::{Cosmetics, ModList, manifest_kind};
use mvs_ui::launcher::{Note, Tone, words as w};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub(crate) const COSMETICS: &str = "mods";
#[cfg(feature = "custom-fighters")]
pub(crate) const FIGHTERS: &str = COSMETICS;

/// Keep damaged bytes before resetting switches. An unavailable file, library or
/// backup leaves the original profile untouched and the launcher read-only.
pub(super) fn profile(data: &Path) -> io::Result<(ModList, Option<Note>)> {
    let path = data.join("mods.json");
    match ModList::read(&path) {
        Ok(list) => return Ok((list, None)),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {}
        Err(e) => return Err(e),
    }
    let _locks = super::managed::lock(data).map_err(io::Error::other)?;
    if !kind(&path)?.is_some_and(|t| t.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = fs::read(&path)?;
    if let Ok(list) = serde_json::from_slice(&bytes) {
        return Ok((list, None));
    }
    let mut list = ModList { use_mods: false, mods: Vec::new() };
    let found = Cosmetics::read(&data.join(COSMETICS), &list).ok_or(io::ErrorKind::NotFound)?;
    found.reconcile(&mut list, |_| false);
    for item in &mut list.mods {
        item.on = false;
    }
    for i in 1..=999 {
        let name = format!("mods.bad-{i}.json");
        let mut saved = match fs::File::create_new(data.join(&name)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        saved.write_all(&bytes)?;
        saved.sync_all()?;
        if !kind(&path)?.is_some_and(|t| t.is_file()) || fs::read(&path)? != bytes {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        list.save(&path)?;
        return Ok((list, Some(Note::new(w::library::cosmetics_recovered(&name), Tone::Warn))));
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn kind(path: &Path) -> io::Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => Err(io::ErrorKind::InvalidInput.into()),
        Ok(meta) => Ok(Some(meta.file_type())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Keep each signature and IoStore pair beside its own pak. Never move a folder just
/// because it contains a cosmetic. The pak itself moves last as the restart marker.
pub(super) fn with_sidecars(pak: &Path) -> io::Result<Vec<PathBuf>> {
    let mut group = sidecars(pak, false)?;
    group.push(pak.to_owned());
    Ok(group)
}

fn sidecars(pak: &Path, unclaimed: bool) -> io::Result<Vec<PathBuf>> {
    let mut group = Vec::new();
    let stem = pak.file_stem().ok_or(io::ErrorKind::InvalidInput)?;
    for item in fs::read_dir(pak.parent().ok_or(io::ErrorKind::InvalidInput)?)? {
        let path = item?.path();
        if unclaimed && path.file_name().zip(pak.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
            return Ok(Vec::new());
        }
        if path.file_stem().is_some_and(|s| s == stem || (cfg!(windows) && s.eq_ignore_ascii_case(stem)))
            && path.extension().is_some_and(|e| ["sig", "utoc", "ucas"].iter().any(|ext| e.eq_ignore_ascii_case(ext)))
        {
            if !kind(&path)?.is_some_and(|t| t.is_file()) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            group.push(path);
        }
    }
    Ok(group)
}

fn backup(data: &Path, name: &str) -> io::Result<()> {
    let src = data.join(name);
    let dst = data.join(format!("{name}.before-flat"));
    if kind(&src)?.is_some() && kind(&dst)?.is_none() {
        let mut from = fs::File::open(src)?;
        let mut to = fs::File::create_new(dst)?;
        io::copy(&mut from, &mut to)?;
        to.sync_all()?;
    }
    Ok(())
}

fn vacant(path: &Path) -> io::Result<()> {
    if kind(path)?.is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(())
}

/// Journal before publication. A retry rebuilds the plan from entries still present,
/// never trusts paths from a previous run, and never needs to undo a completed rename.
fn publish(data: &Path, key: &str, sources: &[PathBuf], folder: &Path) -> io::Result<()> {
    let mut plan = Vec::new();
    for src in sources {
        let dest = folder.join(src.file_name().ok_or(io::ErrorKind::InvalidInput)?);
        vacant(&dest)?;
        plan.push((src, dest));
    }
    backup(data, "mods.json")?;
    backup(data, "fighters.json")?;
    let log = data.join("mods-upgrade.jsonl");
    if kind(&log)?.is_some_and(|t| !t.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut journal = fs::OpenOptions::new().append(true).create(true).open(log)?;
    serde_json::to_writer(&mut journal, &(key, &plan)).map_err(io::Error::other)?;
    journal.write_all(b"\n")?;
    journal.sync_all()?;
    if kind(folder)?.is_none() {
        fs::create_dir(folder)?;
    }
    for (src, dest) in plan {
        vacant(&dest)?;
        fs::rename(src, dest)?;
    }
    Ok(())
}

/// The previous launcher could move a sidecar to the category directory before
/// moving its pak. Only take files with no sibling pak, never from a package.
fn repair_sidecars(data: &Path, root: &Path, pak: &Path, key: &str) -> io::Result<()> {
    let legacy = root.join("cosmetics");
    let old = legacy.join(key);
    let source = old.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let plain = |dir: &Path| dir.symlink_metadata().is_ok_and(|m| m.is_dir()) && manifest_kind(dir).is_none();
    if !plain(&legacy) || (source != legacy && !plain(source)) {
        return Ok(());
    }
    let group = sidecars(&old, true)?;
    if group.is_empty() {
        return Ok(());
    }
    let folder = pak.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if (folder != root && !plain(folder)) || !kind(pak)?.is_some_and(|t| t.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    publish(data, key, &group, folder)
}

fn move_cosmetic(data: &Path, root: &Path, src: &Path, key: &str) -> io::Result<()> {
    let dest = root.join(key);
    let folder = dest.parent().ok_or(io::ErrorKind::InvalidInput)?;
    // Recheck both the source's ancestors and the target. A manifest arriving during
    // startup must not donate or acquire a private asset.
    for dir in src.ancestors().skip(1).take_while(|d| *d != root) {
        if !kind(dir)?.is_some_and(|ty| ty.is_dir()) || manifest_kind(dir).is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if folder != root && kind(folder)?.is_some_and(|t| !t.is_dir() || manifest_kind(folder).is_some()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if !kind(src)?.is_some_and(|t| t.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    publish(data, key, &with_sidecars(src)?, folder)?;
    // Empty category folders can disappear. Leave readmes and all other player files alone.
    for dir in src.ancestors().skip(1).take_while(|d| *d != root) {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

fn warn(notes: &mut Vec<Note>, src: &Path, e: impl std::fmt::Display) {
    notes.push(Note::new(w::move_failed(&src.display().to_string(), &e.to_string()), Tone::Warn));
}

#[cfg(feature = "custom-fighters")]
fn fighters(data: &Path, root: &Path, old: &Path, notes: &mut Vec<Note>) -> io::Result<()> {
    if !kind(old)?.is_some_and(|ty| ty.is_dir()) || manifest_kind(old).is_some() {
        return Ok(());
    }
    let mut moved = false;
    for item in fs::read_dir(old)? {
        let item = item?;
        let path = item.path();
        let Some(key) = item.file_name().to_str().map(str::to_owned) else { continue };
        if !key.starts_with('.') && item.file_type()?.is_dir() && manifest_kind(&path) == Some("fighter") {
            match publish(data, &key, std::slice::from_ref(&path), root) {
                Ok(()) => moved = true,
                Err(e) => warn(notes, &path, e),
            }
        }
    }
    if moved {
        let _ = fs::remove_dir(old);
    }
    Ok(())
}

fn run(data: &Path, list: &ModList, notes: &mut Vec<Note>) -> io::Result<()> {
    let root = data.join(COSMETICS);
    // Never reorganize a linked library. Different profiles can have different saved keys
    // for the same files, and a mounted drive may be temporarily offline.
    if fs::symlink_metadata(&root).is_ok_and(|m| m.is_symlink()) {
        return Ok(());
    }
    if !data.join("fighters").is_dir() && !root.join("fighters").is_dir() && !root.join("cosmetics").is_dir() {
        return Ok(());
    }
    let _locks = super::managed::lock(data).map_err(io::Error::other)?;
    if !kind(&root)?.is_some_and(|ty| ty.is_dir()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(feature = "custom-fighters")]
    for old in [data.join("fighters"), root.join("fighters")] {
        if let Err(e) = fighters(data, &root, &old, notes) {
            warn(notes, &old, e);
        }
    }
    if let Some(mut found) = Cosmetics::read(&root, list) {
        // A 0.5 installation may also contain a literal cosmetics/Name.pak. Move
        // the loose pak first so that the nested one can retain its original key.
        found.files.sort_by_key(|(_, path)| path.components().count());
        for (key, src) in &found.files {
            if *src == root.join(key) {
                // An interrupted move back to flat can have put a nested copy's sidecars
                // in the old loose location already. That copy still owns those files.
                let nested = format!("cosmetics/{key}");
                if found.path(&nested).is_some()
                    || found.conflicts.iter().any(|(k, _, _)| k.eq_ignore_ascii_case(&nested))
                {
                    continue;
                }
                if let Err(e) = repair_sidecars(data, &root, src, key) {
                    warn(notes, src, e);
                }
                continue;
            }
            if key.split_once('/').is_some_and(|(folder, _)| folder.eq_ignore_ascii_case("cosmetics"))
                && !list.mods.iter().any(|m| m.file.eq_ignore_ascii_case(key))
            {
                continue;
            }
            if let Err(e) = move_cosmetic(data, &root, src, key) {
                warn(notes, src, e);
            }
        }
    }
    Ok(())
}

pub(super) fn migrate(data: &Path, list: &ModList) -> Vec<Note> {
    let mut notes = Vec::new();
    if let Err(e) = run(data, list, &mut notes) {
        warn(&mut notes, data, e);
    }
    notes
}

#[cfg(all(test, feature = "custom-fighters"))]
mod tests {
    use super::*;

    #[test]
    fn both_old_fighter_locations_keep_private_assets_and_settings() {
        let data = std::env::temp_dir().join(format!("mvs-flat-upgrade-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        for path in ["fighters/first", "mods/fighters/second", "mods/fighters/blocked"] {
            fs::create_dir_all(data.join(path)).unwrap();
            fs::write(data.join(path).join("fighter.toml"), path).unwrap();
            fs::write(data.join(path).join("private.pak"), path).unwrap();
        }
        fs::write(data.join("mods/blocked"), b"keep").unwrap();
        fs::write(data.join("fighters.json"), b"settings").unwrap();
        for _ in 0..2 {
            assert_eq!(migrate(&data, &ModList::default()).len(), 1);
            assert_eq!(fs::read(data.join("mods/first/private.pak")).unwrap(), b"fighters/first");
            assert_eq!(fs::read(data.join("mods/second/private.pak")).unwrap(), b"mods/fighters/second");
            assert_eq!(fs::read(data.join("mods/blocked")).unwrap(), b"keep");
            assert!(data.join("mods/fighters/blocked/fighter.toml").is_file());
            assert_eq!(fs::read(data.join("fighters.json")).unwrap(), b"settings");
            assert_eq!(fs::read(data.join("fighters.json.before-flat")).unwrap(), b"settings");
            let log = fs::read_to_string(data.join("mods-upgrade.jsonl")).unwrap();
            assert_eq!(log.lines().count(), 2);
        }
        fs::remove_dir_all(data).unwrap();
    }
}
