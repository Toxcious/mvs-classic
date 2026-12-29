//! Exact, previously approved packages used by saved matches. Replay headers contain
//! references only. The package readers check the revision again before playback.

use crate::replay::{REPLAY_DIR, file};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const ROOT: &str = "replay-mods";
const MARK: &str = "approved-v1";
const FILES: &str = "files";

fn io(e: io::Error) -> String {
    e.to_string()
}

// Even a malformed or foreign replay can only name a direct child with a fixed-width hex name.
fn slot(kind: &str, id: &str, key: &str) -> String {
    let mut hash = Sha256::new();
    for field in [kind, id, key] {
        hash.update((field.len() as u64).to_le_bytes());
        hash.update(field.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir() && !linked(&m))
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // A junction is a reparse point too.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn marked(dir: &Path, name: &str) -> bool {
    let path = dir.join(MARK);
    if !directory(dir) || !path.symlink_metadata().is_ok_and(|m| m.is_file() && !linked(&m) && m.len() == 64) {
        return false;
    }
    let mut bytes = Vec::new();
    File::open(path).and_then(|f| f.take(65).read_to_end(&mut bytes)).is_ok() && bytes == name.as_bytes()
}

// An alias is one hop inside this archive. Every costume combination gets its own approval,
// even when several of them can read the same physical fighter.
const ALIAS: &str = "shared";

fn alias(dir: &Path) -> Option<String> {
    let path = dir.join(ALIAS);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || linked(&meta) || meta.len() != 64 {
        return None;
    }
    let mut name = String::new();
    File::open(path).ok()?.take(65).read_to_string(&mut name).ok()?;
    (name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

fn find(root: &Path, name: &str) -> Option<PathBuf> {
    let dir = root.join(name);
    if !directory(root) || !marked(&dir, name) {
        return None;
    }
    let files = if let Some(base) = alias(&dir) {
        let target = root.join(&base);
        if !marked(&target, &base) {
            return None;
        }
        target.join(FILES)
    } else {
        dir.join(FILES)
    };
    directory(&files).then_some(files)
}

pub(crate) fn lookup(data: &Path, kind: &str, id: &str, key: &str) -> Option<PathBuf> {
    find(&data.join(ROOT), &slot(kind, id, key))
}

pub(crate) fn publish(
    data: &Path,
    kind: &str,
    id: &str,
    key: &str,
    verify: impl Fn(&Path) -> Result<(), String>,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(existing) = lookup(data, kind, id, key)
        && verify(&existing).is_ok()
    {
        return Ok(());
    }
    let name = slot(kind, id, key);
    commit(data, &name, |tmp| {
        let files = tmp.join(FILES);
        write(&files)?;
        verify(&files)
    })
}

fn owned(dir: &Path, name: &str) -> bool {
    marked(dir, name)
        && dir.read_dir().is_ok_and(|mut entries| {
            entries.all(|entry| {
                entry.is_ok_and(|e| {
                    let path = e.path();
                    let n = e.file_name();
                    n == MARK || (n == FILES && directory(&path)) || (n == ALIAS && alias(dir).is_some())
                })
            })
        })
}

fn commit(data: &Path, name: &str, write: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    snapshot(data, name, true, write)
}

fn snapshot(
    data: &Path,
    name: &str,
    repair: bool,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    fs::create_dir_all(data).map_err(io)?;
    let root = data.canonicalize().map_err(io)?.join(ROOT);
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && directory(&root) => {}
        Err(e) => return Err(io(e)),
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dest = root.join(name);
    let tmp = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!(".writing-{}-{n}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io(e)),
        }
    };
    let result = (|| {
        write(&tmp)?;
        let mut mark = File::create_new(tmp.join(MARK)).map_err(io)?;
        mark.write_all(name.as_bytes()).and_then(|()| mark.sync_all()).map_err(io)?;
        drop(mark);
        if !repair || !owned(&dest, name) {
            return fs::rename(&tmp, &dest).map_err(io);
        }
        // An earlier copy was damaged. Keep it until the replacement has been fully checked.
        let old = tmp.with_extension("old");
        fs::rename(&dest, &old).map_err(io)?;
        if let Err(e) = fs::rename(&tmp, &dest) {
            let _ = fs::rename(&old, &dest);
            return Err(io(e));
        }
        let _ = fs::remove_dir_all(old);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}

#[cfg(feature = "custom-fighters")]
pub(crate) fn remember_fighter(
    data: &Path,
    id: &str,
    key: &str,
    play: &str,
    source: &Path,
    verify: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    // The selected rigs contribute to the replay revision. Reuse an existing full folder
    // only after loading it for this exact choice, including the selected looks and sounds.
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = data.join(ROOT);
    let name = slot("fighter", id, key);
    if let Some(existing) = find(&root, &name)
        && verify(&existing).is_ok()
    {
        return Ok(());
    }
    let base = slot("models", id, play);
    let copy = |tmp: &Path| {
        if !directory(source) {
            return Err("Missing or linked mod folder".into());
        }
        let source = source.canonicalize().map_err(io)?;
        if tmp.starts_with(&source) {
            return Err("A mod cannot contain the replay archive".into());
        }
        let files = tmp.join(FILES);
        crate::launcher::managed::copy_fighter(&source, &files)?;
        verify(&files)
    };
    if let Some(shared) = find(&root, &base) {
        if verify(&shared).is_err() {
            // Different art or sound with identical gameplay. Keep both versions.
            return commit(data, &name, copy);
        }
    } else if root.join(&base).exists() {
        return commit(data, &name, copy);
    } else {
        // A second process can have the same gameplay with different models. Its first
        // physical copy must stay put for the selections that already refer to it.
        if let Err(e) = snapshot(data, &base, false, copy) {
            let Some(shared) = find(&root, &base) else { return Err(e) };
            if verify(&shared).is_err() {
                return commit(data, &name, copy);
            }
        }
    }
    commit(data, &name, |tmp| fs::write(tmp.join(ALIAS), &base).map_err(io))
}

pub(crate) fn remember_bytes(
    data: &Path,
    kind: &str,
    id: &str,
    key: &str,
    files: &[(&str, &[u8])],
) -> Result<(), String> {
    if kind != "rule"
        || !matches!(files, [("mode.toml" | "mutator.toml", _)] | [("mode.toml" | "mutator.toml", _), ("rule.wasm", _)])
        || files[0].1.len() > 64 << 10
        || files.get(1).is_some_and(|(_, bytes)| bytes.len() > 256 << 10)
    {
        return Err("Unexpected replay rule files".into());
    }
    publish(
        data,
        kind,
        id,
        key,
        |dir| {
            for (name, bytes) in files {
                let path = dir.join(name);
                let meta = path.symlink_metadata().map_err(io)?;
                if !meta.is_file()
                    || linked(&meta)
                    || meta.len() != bytes.len() as u64
                    || fs::read(&path).map_err(io)? != *bytes
                {
                    return Err("Damaged replay rule".into());
                }
            }
            Ok(())
        },
        |dir| {
            fs::create_dir(dir).map_err(io)?;
            for (name, bytes) in files {
                File::create_new(dir.join(name)).and_then(|mut f| f.write_all(bytes)).map_err(io)?;
            }
            Ok(())
        },
    )
}

/// A running game may have an unfinished recording. Only the last one to exit can
/// reclaim versions, after its background replay writers have all finished.
pub struct Session {
    data: PathBuf,
    lock: File,
}

impl Session {
    pub fn start(data: &Path) -> Option<Self> {
        if !data.join("mods").exists() && !data.join(ROOT).exists() {
            return None;
        }
        let path = data.join(".replay-mods.lock");
        if path.symlink_metadata().is_ok_and(|m| !m.is_file() || linked(&m)) {
            return None;
        }
        let lock = File::options().create(true).truncate(false).read(true).write(true).open(path).ok()?;
        lock.try_lock_shared().ok()?;
        Some(Self { data: data.to_owned(), lock })
    }

    pub fn finish(self) {
        if self.lock.unlock().is_ok() && self.lock.try_lock().is_ok() && directory(&self.data.join(ROOT)) {
            let _ = prune(&self.data);
        }
    }
}

/// A missing drive, corrupt recording or newer format may still need a snapshot.
/// Leave everything in place on an incomplete scan.
fn prune(data: &Path) -> Option<()> {
    let recordings = data.join(REPLAY_DIR);
    if !directory(&recordings) {
        return None;
    }
    let mut keep = BTreeSet::new();
    for entry in recordings.read_dir().ok()? {
        let path = entry.ok()?.path();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(file::EXT)) {
            continue;
        }
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || linked(&meta) {
            return None;
        }
        let h = file::read_header(&path).ok()?;
        if let Some(stage) = h.stage_package {
            keep.insert(slot("stage", &stage.id, &stage.digest));
        }
        for f in h.dependencies.fighters {
            let name = slot("fighter", &f.id, &f.revision);
            let dir = data.join(ROOT).join(&name);
            if marked(&dir, &name)
                && let Some(base) = alias(&dir)
            {
                keep.insert(base);
            }
            keep.insert(name);
        }
        for r in h.dependencies.rules {
            keep.insert(slot("rule", &r.id, &r.revision));
        }
    }
    for entry in data.join(ROOT).read_dir().ok()? {
        let entry = entry.ok()?;
        let Ok(name) = entry.file_name().into_string() else { continue };
        let dir = entry.path();
        if name.len() == 64
            && name.bytes().all(|b| b.is_ascii_hexdigit())
            && !keep.contains(&name)
            && owned(&dir, &name)
        {
            let _ = fs::remove_dir_all(&dir);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn only_a_verified_private_copy_is_published() {
        let data = std::env::temp_dir().join(format!("mvs-copy-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let package = data.join("mod");
        fs::create_dir(&package).unwrap();
        fs::write(package.join("fighter.toml"), "original").unwrap();
        let key = "a".repeat(64);
        let find = || lookup(&data, "fighter", "a", &key);
        assert!(remember_fighter(&data, "a", &key, "play", &package, |_| Err("changed".into())).is_err());
        assert_eq!(find(), None);
        remember_fighter(&data, "a", &key, "play", &package, |_| Ok(())).unwrap();
        fs::write(package.join("fighter.toml"), "edited").unwrap();
        let base = slot("models", "a", "play");
        let concurrent = snapshot(&data, &base, false, |tmp| {
            fs::create_dir(tmp.join(FILES)).map_err(io)?;
            fs::write(tmp.join(FILES).join("fighter.toml"), "edited").map_err(io)
        });
        assert!(concurrent.is_err());
        assert_eq!(fs::read_to_string(find().unwrap().join("fighter.toml")).unwrap(), "original");
        assert_eq!(lookup(&data, "rule", "a", &key), None);
        assert_eq!(lookup(&data, "fighter", "../a", &key), None);
        assert!(remember_bytes(&data, "rule", "a", &key, &[("../other", b"no")]).is_err());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn cleanup_requires_exclusive_access_and_readable_recordings() {
        let data = std::env::temp_dir().join(format!("mvs-cleanup-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let files = data.join(REPLAY_DIR);
        fs::create_dir(&files).unwrap();
        let key = "b".repeat(64);
        remember_bytes(&data, "rule", "a", &key, &[("mode.toml", b"rule")]).unwrap();
        let cached = lookup(&data, "rule", "a", &key).unwrap();
        fs::write(cached.join("mode.toml"), b"broken").unwrap();
        remember_bytes(&data, "rule", "a", &key, &[("mode.toml", b"rule")]).unwrap();
        assert_eq!(fs::read(cached.join("mode.toml")).unwrap(), b"rule");
        let a = Session::start(&data).unwrap();
        let b = Session::start(&data).unwrap();
        a.finish();
        assert!(cached.exists());
        let unreadable = files.join("cut.mvsreplay");
        fs::write(&unreadable, b"incomplete").unwrap();
        b.finish();
        assert!(cached.exists());
        fs::remove_file(unreadable).unwrap();
        Session::start(&data).unwrap().finish();
        assert!(!cached.exists());
        fs::remove_dir_all(data).unwrap();
    }
}
