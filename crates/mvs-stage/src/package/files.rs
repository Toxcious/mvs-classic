//! Portable paths and bounded reads. Package references resolve by exact key in memory, never by
//! joining data supplied by a manifest, scene, audio definition or JSON include to the file system.

use super::{Files, MANIFEST};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub const MAX_FILES: usize = 512;
pub const MAX_BYTES: usize = 2 << 30;
pub const MAX_FILE: usize = 512 << 20;

/// Archive preflight and unpacked stages share the same per-file limits.
pub fn file_limit(name: &str) -> Option<usize> {
    if name.len() > 220 || name.split('/').count() > 13 || !name.split('/').all(component) {
        return None;
    }
    match name {
        MANIFEST => Some(16 << 10),
        n if n.ends_with(".json") => Some(12 << 20),
        n if n.ends_with(".wasm") || source_note(n) => Some(1 << 20),
        n if [".wav", ".glb", ".png", ".json.zst"].iter().any(|s| n.ends_with(s)) => Some(MAX_FILE),
        _ => None,
    }
}

fn source_note(name: &str) -> bool {
    [".md", ".txt", ".wat"].iter().any(|s| name.ends_with(s))
}

pub(super) fn component(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    !stem.is_empty()
        && !name.ends_with(['.', ' '])
        && !matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        && !matches!(stem.as_bytes(), [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9'])
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || b" ._-".contains(&c))
}

pub(super) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can redirect a path outside the stage.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

pub(super) fn regular(path: &Path, limit: usize) -> Result<Arc<[u8]>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || linked(&meta) || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(format!("expected a nonempty regular file of at most {limit} bytes"));
    }
    let mut buffer = Vec::with_capacity(meta.len() as usize + 1);
    fs::File::open(path).and_then(|f| f.take(meta.len() + 1).read_to_end(&mut buffer)).map_err(|e| e.to_string())?;
    if buffer.len() as u64 != meta.len() {
        return Err("file changed while reading".into());
    }
    Ok(buffer.into())
}

pub(super) fn header(folder: &Path) -> Result<Arc<[u8]>, String> {
    regular(&folder.join(MANIFEST), 16 << 10).map_err(|why| format!("{MANIFEST}: {why}"))
}

/// Only paths discovered by the bounded directory walk can be opened.
pub(super) type Pending = BTreeMap<String, (PathBuf, usize)>;

pub(super) fn index(folder: &Path) -> Result<(Files, Pending), String> {
    let meta = fs::symlink_metadata(folder).map_err(|e| e.to_string())?;
    if !meta.is_dir() || linked(&meta) || mvs_pak::mods::manifest_kind(folder) != Some("stage") {
        return Err("expected one stage.toml in a regular folder".into());
    }
    let mut tree =
        Tree { pending: Pending::new(), files: Files::new(), paths: BTreeSet::new(), left: MAX_BYTES, count: 0 };
    tree.visit(folder, "", 0)?;
    Ok((tree.files, tree.pending))
}

struct Tree {
    pending: Pending,
    files: Files,
    paths: BTreeSet<String>,
    left: usize,
    count: usize,
}

impl Tree {
    fn visit(&mut self, folder: &Path, prefix: &str, depth: usize) -> Result<(), String> {
        let entries = fs::read_dir(folder).map_err(|e| e.to_string())?;
        for item in entries {
            let item = item.map_err(|e| e.to_string())?;
            let part = item.file_name().into_string().map_err(|_| "invalid stage file name")?;
            let name = format!("{prefix}{part}");
            if !component(&part) || name.len() > 220 || !self.paths.insert(name.to_ascii_lowercase()) {
                return Err(format!("invalid or repeated stage path {name}"));
            }
            if self.paths.len() > MAX_FILES * 2 {
                return Err("too many stage files or folders".into());
            }
            let meta = item.metadata().map_err(|e| format!("{name}: {e}"))?;
            if linked(&meta) {
                return Err(format!("linked stage path {name}"));
            }
            if meta.is_dir() && depth < 12 {
                self.visit(&item.path(), &format!("{name}/"), depth + 1)?;
            } else if meta.is_file() {
                self.file(name, item.path())?;
            } else {
                return Err(format!("unsupported stage path {name}"));
            }
        }
        Ok(())
    }

    fn file(&mut self, name: String, path: PathBuf) -> Result<(), String> {
        self.count += 1;
        if self.count > MAX_FILES {
            return Err(format!("more than {MAX_FILES} stage files"));
        }
        let limit = file_limit(&name).ok_or_else(|| format!("{name}: unsupported stage file"))?;
        if name != MANIFEST {
            // Count creator notes and script sources without reading or publishing them.
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let size = meta.len();
            if linked(&meta) || !meta.is_file() || size > limit.min(self.left) as u64 {
                return Err(format!("{name}: unsupported or oversized file"));
            }
            self.left -= size as usize;
            if !source_note(&name) {
                if size == 0 {
                    return Err(format!("{name}: empty file"));
                }
                self.pending.insert(name, (path, size as usize));
            }
            return Ok(());
        }
        let bytes = regular(&path, limit.min(self.left)).map_err(|why| format!("{name}: {why}"))?;
        self.left -= bytes.len();
        self.files.insert(name, bytes);
        Ok(())
    }
}
