//! Publish complete stage and rule directories on the mods drive.
//! Replacement keeps the old directory available for recovery until publication succeeds.

use mvs_pak::mods::{manifest, manifest_kind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn io(e: std::io::Error) -> String {
    e.to_string()
}

/// Share the fighter installer's writer locks. Profiles may share one mods drive.
pub(super) fn lock(data: &Path) -> Result<(fs::File, fs::File), String> {
    #[cfg(feature = "custom-fighters")]
    {
        crate::packages::install::lock_migration(data)
    }
    #[cfg(not(feature = "custom-fighters"))]
    {
        let acquire = |dir: &Path| {
            fs::create_dir_all(dir).map_err(io)?;
            if !dir.symlink_metadata().map_err(io)?.is_dir() {
                return Err(format!("Invalid lock directory {}", dir.display()));
            }
            let path = dir.join("writer");
            if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
                return Err(format!("Invalid lock file {}", path.display()));
            }
            let file =
                fs::File::options().read(true).write(true).create(true).truncate(false).open(path).map_err(io)?;
            file.try_lock().map_err(|e| e.to_string())?;
            Ok(file)
        };
        Ok((acquire(&data.join("fighter-install"))?, acquire(&data.join("mods/.fighter-install"))?))
    }
}

const WORK: &str = ".mod-install";

pub(super) fn destination(root: &Path, target: &str) -> Result<PathBuf, String> {
    if target.starts_with('.')
        || target.chars().any(char::is_control)
        || target.contains(['<', '>', '"', '|', '?', '*'])
        || mvs_release::zip::parts(target)? != [target]
    {
        return Err(format!("Invalid mod folder {target}"));
    }
    Ok(root.join(target))
}

fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io(e)),
    }
}

fn directory(path: &Path) -> Result<(), String> {
    let meta = path.symlink_metadata().map_err(io)?;
    if !meta.is_dir() || meta.is_symlink() || path.canonicalize().map_err(io)? != path {
        return Err(format!("Expected a regular directory at {}", path.display()));
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
struct Version {
    kind: String,
    id: String,
    revision: String,
}

fn version(dir: &Path) -> Result<Version, String> {
    directory(dir)?;
    let kind = manifest_kind(dir).ok_or("Missing mod manifest")?;
    let (id, revision) = match kind {
        "stage" => {
            let item = mvs_stage::package::load(dir)?;
            (item.id, item.revision)
        }
        "mode" | "mutator" => {
            let item = crate::rules::load(dir)?;
            (item.id, item.revision)
        }
        _ => return Err(format!("{} needs one stage or rule manifest", dir.display())),
    };
    Ok(Version { kind: kind.into(), id, revision })
}

/// Recheck sibling claims under the shared lock. A manual copy can appear after the prompt,
/// and a broken layout or guest can still have a valid ID.
fn unique(root: &Path, dest: &Path, item: &Version) -> Result<(), String> {
    for entry in root.read_dir().map_err(io)? {
        let entry = entry.map_err(io)?;
        let path = entry.path();
        if path == dest
            || entry.file_name().to_string_lossy().starts_with('.')
            || !entry.file_type().map_err(io)?.is_dir()
        {
            continue;
        }
        let claim = match (item.kind.as_str(), manifest_kind(&path)) {
            ("stage", Some("stage")) => mvs_stage::package::id(&path),
            ("mode" | "mutator", Some("mode" | "mutator")) => crate::rules::id(&path),
            _ => continue,
        };
        if claim.is_ok_and(|id| id == item.id) {
            return Err(format!("{} already uses {}", path.display(), item.id));
        }
    }
    Ok(())
}

/// Keep each previous copy under its own name, outside every mod scan and on the same volume.
pub(super) fn slot(root: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let work = root.join(WORK);
    if !exists(&work)? {
        fs::create_dir(&work).map_err(io)?;
    }
    directory(&work)?;
    for _ in 0..10_000 {
        let path = work.join(format!("install-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io(e)),
        }
    }
    Err("No free installation directory".into())
}

struct CopyBudget {
    entries: usize,
    file: u64,
    bytes: u64,
}

/// Keep a replay copy under the same byte bounds as an installed fighter package.
#[cfg(feature = "custom-fighters")]
pub(crate) fn copy_fighter(source: &Path, dest: &Path) -> Result<(), String> {
    CopyBudget {
        entries: mvs_release::zip::Package::RECORDS as usize * 2,
        file: crate::packages::install::FILE_LIMIT,
        bytes: crate::packages::install::LIMIT,
    }
    .copy(source, dest, 0)
}

impl CopyBudget {
    fn copy(&mut self, source: &Path, dest: &Path, depth: usize) -> Result<(), String> {
        directory(source)?;
        fs::create_dir(dest).map_err(io)?;
        directory(dest)?;
        for entry in source.read_dir().map_err(io)? {
            let entry = entry.map_err(io)?;
            let name = entry.file_name().into_string().map_err(|_| "Invalid mod file name")?;
            self.entries = self.entries.checked_sub(1).ok_or("Too many files in this mod")?;
            if mvs_release::zip::parts(&name)? != [name.as_str()] || (depth > 0 && manifest(&name).is_some()) {
                return Err(format!("Invalid mod file {name}"));
            }
            let from = entry.path();
            let to = dest.join(name);
            let meta = from.symlink_metadata().map_err(io)?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return Err(format!("Linked mod file {}", from.display()));
            }
            if meta.is_dir() && depth < 12 {
                self.copy(&from, &to, depth + 1)?;
            } else if meta.is_file() && meta.len() <= self.file.min(self.bytes) {
                let mut input = fs::File::open(&from).map_err(io)?.take(meta.len() + 1);
                let mut output = fs::File::create_new(&to).map_err(io)?;
                if std::io::copy(&mut input, &mut output).map_err(io)? != meta.len() {
                    return Err(format!("{} changed during installation", from.display()));
                }
                self.bytes -= meta.len();
            } else {
                return Err(format!("Linked, oversized or unsupported mod file {}", from.display()));
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    target: String,
    old: Version,
}

impl Receipt {
    /// Record the destination and exact old revision before moving anything out of the library.
    fn save(&self, slot: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let mut file = fs::File::create_new(slot.join("receipt.json")).map_err(io)?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(io)
    }

    fn load(slot: &Path) -> Result<Self, String> {
        let path = slot.join("receipt.json");
        let meta = path.symlink_metadata().map_err(io)?;
        if !meta.is_file() || meta.len() > 4096 {
            return Err(format!("Invalid installation record at {}", slot.display()));
        }
        serde_json::from_reader(fs::File::open(path).map_err(io)?.take(4097)).map_err(|e| e.to_string())
    }
}

/// A present target always wins. The old copy becomes a permanent backup once the new one appears.
fn finish(root: &Path, slot: &Path, only: Option<&str>) -> Result<(), String> {
    let old = slot.join("old");
    if !exists(&old)? {
        return if only.is_none() { super::mods::recover_cosmetic(root, slot, None) } else { Ok(()) };
    }
    // Report damaged receipts on startup. A later action only settles a known copy of its own mod.
    let receipt = match Receipt::load(slot) {
        Ok(record) if only.is_none_or(|name| record.target == name) => record,
        Err(reason) if only.is_none() => return Err(reason),
        _ => return Ok(()),
    };
    let target = destination(root, &receipt.target)?;
    if version(&old)? != receipt.old {
        return Err(format!("The saved mod changed at {}", old.display()));
    }
    let dest = if exists(&target)? {
        slot.join("backup")
    } else {
        unique(root, &target, &receipt.old)?;
        target
    };
    if exists(&dest)? {
        return Err(format!("{} already exists", dest.display()));
    }
    fs::rename(&old, dest).map_err(io)
}

pub(super) fn recover(data: &Path) -> Result<(), String> {
    recover_with(data, |root, slot| finish(root, slot, None))
}

/// Before the launcher's first cosmetic scan, leave stage and rule recovery to their worker.
pub(super) fn recover_cosmetics(data: &Path) -> Result<(), String> {
    recover_with(data, |root, slot| super::mods::recover_cosmetic(root, slot, None))
}

fn recover_with(data: &Path, visit: impl Fn(&Path, &Path) -> Result<(), String>) -> Result<(), String> {
    if !exists(&data.join("mods").join(WORK))? {
        return Ok(());
    }
    let _locks = lock(data)?;
    let root = data.join("mods").canonicalize().map_err(io)?;
    visit_slots(&root, |slot| visit(&root, slot))
}

/// Another profile could have been interrupted since this launcher's initial scan.
/// Settle its pending backup before replacing the current target.
fn recover_pending(root: &Path, only: Option<&str>) -> Result<(), String> {
    visit_slots(root, |slot| finish(root, slot, only))
}

pub(super) fn visit_slots(root: &Path, mut visit: impl FnMut(&Path) -> Result<(), String>) -> Result<(), String> {
    let work = root.join(WORK);
    if !exists(&work)? {
        return Ok(());
    }
    directory(&work)?;
    let mut errors = Vec::new();
    for item in work.read_dir().map_err(io)? {
        let item = item.map_err(io)?;
        if item.file_name().to_string_lossy().starts_with("install-")
            && item.file_type().map_err(io)?.is_dir()
            && let Err(reason) = directory(&item.path()).and_then(|()| visit(&item.path()))
        {
            errors.push(format!("{}: {reason}", item.path().display()));
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}

pub(super) fn publish(
    data: &Path,
    source: &Path,
    target: &str,
    expected: Option<&str>,
    revision: &str,
) -> Result<(), String> {
    use mvs_stage::package::{MAX_BYTES, MAX_FILE, MAX_FILES};
    let _locks = lock(data)?;
    let root = data.join("mods").canonicalize().map_err(io)?;
    let dest = destination(&root, target)?;
    recover_pending(&root, Some(target))?;
    if !source.symlink_metadata().map_err(io)?.is_dir() {
        return Err("Choose a regular mod folder".into());
    }
    let source = source.canonicalize().map_err(io)?;
    let new = version(&source)?;
    if new.revision != revision || source == dest || root.join(WORK).starts_with(&source) {
        return Err(format!("Check the source of {target} before installing"));
    }
    let mut budget = if new.kind == "stage" {
        CopyBudget { entries: MAX_FILES * 2, file: MAX_FILE as u64, bytes: MAX_BYTES as u64 }
    } else {
        CopyBudget { entries: 4096, file: 256 << 10, bytes: 512 << 10 }
    };
    let slot = slot(&root)?;
    let staged = slot.join("new");
    let result = (|| {
        budget.copy(&source, &staged, 0)?;
        if version(&staged)? != new {
            return Err(format!("{target} changed while copying"));
        }
        unique(&root, &dest, &new)?;
        if let Some(previous) = expected {
            let old = version(&dest)?;
            if old.revision != previous || old.kind != new.kind || old.id != new.id {
                return Err(format!("Check the existing copy of {target} before replacing it"));
            }
            Receipt { target: target.into(), old }.save(&slot)?;
            fs::rename(&dest, slot.join("old")).map_err(io)?;
        }
        if exists(&dest)? {
            return Err(format!("{} already exists", dest.display()));
        }
        fs::rename(&staged, &dest).map_err(io)
    })();
    // Also undo a failed second rename. Never delete an old copy, even if recovery fails.
    if expected.is_some() {
        directory(&slot)?;
        finish(&root, &slot, None)?;
    }
    if result.is_err() && directory(&slot).is_ok() && directory(&staged).is_ok() {
        let _ = fs::remove_dir_all(&staged);
    }
    let _ = fs::remove_dir(&slot);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(data: &Path, name: &str) -> (PathBuf, String) {
        let dir = data.join(name);
        mvs_stage::package::landing(&dir, "landing", name).unwrap();
        let revision = mvs_stage::package::load(&dir).unwrap().revision;
        (dir, revision)
    }

    #[test]
    fn replacement_rechecks_ownership_and_keeps_the_previous_files() {
        let data = std::env::temp_dir().join(format!("mvs-stage-manager-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let (original, one) = example(&data, "First");
        let (updated, two) = example(&data, "Second");
        let target = "stage-landing";
        let dest = data.join("mods").join(target);
        fs::write(original.join("notes.txt"), "keep").unwrap();
        assert!(publish(&data, &original, "../outside", None, &one).is_err());
        assert!(publish(&data, &original, target, None, &two).is_err());
        assert!(!dest.exists());
        publish(&data, &original, target, None, &one).unwrap();
        assert!(publish(&data, &updated, target, None, &two).is_err());
        assert!(publish(&data, &updated, target, Some(&two), &two).is_err());
        assert_eq!(fs::read(dest.join("notes.txt")).unwrap(), b"keep");
        publish(&data, &updated, target, Some(&one), &two).unwrap();
        assert!(publish(&data, &original, target, Some(&one), &one).is_err());
        recover(&data).unwrap();
        assert_eq!(mvs_stage::package::load(&dest).unwrap().revision, two);
        let backups: Vec<_> = data
            .join("mods")
            .join(WORK)
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().path().join("backup"))
            .filter(|path| path.is_dir())
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(backups.iter().any(|path| path.join("notes.txt").is_file()));
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_bad_receipt_is_local_and_another_manual_owner_blocks_installation() {
        let data = std::env::temp_dir().join(format!("mvs-stage-local-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let (original, one) = example(&data, "First");
        let root = data.join("mods");
        let old = root.join(WORK).join("install-damaged/old");
        fs::create_dir_all(&old).unwrap();
        assert!(recover(&data).is_err());
        let (manual, _) = example(&root, "Manual");
        let target = "stage-landing";
        assert!(publish(&data, &original, target, None, &one).unwrap_err().contains("Manual"));
        fs::rename(&manual, data.join("Manual")).unwrap();
        publish(&data, &original, target, None, &one).unwrap();
        assert!(old.is_dir());
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn interrupted_replacement_restores_only_a_vacant_target() {
        let data = std::env::temp_dir().join(format!("mvs-stage-restore-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let (original, one) = example(&data, "First");
        let target = "stage-landing";
        publish(&data, &original, target, None, &one).unwrap();
        let root = data.join("mods").canonicalize().unwrap();
        let dest = root.join(target);
        for occupied in [false, true] {
            let slot = slot(&root).unwrap();
            Receipt { target: target.into(), old: version(&dest).unwrap() }.save(&slot).unwrap();
            fs::rename(&dest, slot.join("old")).unwrap();
            if occupied {
                fs::create_dir(&dest).unwrap();
                fs::write(dest.join("unrelated"), "keep").unwrap();
            }
            recover(&data).unwrap();
            recover(&data).unwrap();
            if occupied {
                assert_eq!(fs::read(dest.join("unrelated")).unwrap(), b"keep");
                assert_eq!(version(&slot.join("backup")).unwrap().revision, one);
            } else {
                assert_eq!(version(&dest).unwrap().revision, one);
            }
        }
        fs::remove_dir_all(&data).unwrap();
    }
}
