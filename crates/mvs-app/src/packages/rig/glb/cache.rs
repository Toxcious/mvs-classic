//! Optional disk cache for the launcher's installation pass and game.
//! Package paths cannot choose this directory or name a file in it.
//! Read only complete entries. A miss or damaged record takes the cold path.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static SERIAL: AtomicU64 = AtomicU64::new(0);
const SUFFIX: &str = ".glb1";

pub(in crate::packages) fn cache_at(data: &Path) {
    ROOT.get_or_init(|| data.join("fighter-cache"));
}

fn location(key: [u8; 32]) -> Option<PathBuf> {
    let dir = ROOT.get()?;
    fs::create_dir_all(dir).ok()?;
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    Some(dir.join(format!("{}{SUFFIX}", key.map(|x| format!("{x:02x}")).join(""))))
}

struct Pending {
    path: PathBuf,
    temp: PathBuf,
    writer: Option<BufWriter<File>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.writer.take();
        let _ = fs::remove_file(&self.temp);
    }
}

pub(super) struct Cache {
    reader: Option<BufReader<File>>,
    pending: Option<Pending>,
    key: [u8; 32],
    record: u32,
}

impl Cache {
    pub fn warm(key: [u8; 32]) -> Option<Self> {
        Self::open(key, location(key)?)
    }

    fn open(key: [u8; 32], path: PathBuf) -> Option<Self> {
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_file() || metadata.len() > 512 << 20 {
            return None;
        }
        let reader = Some(BufReader::new(File::open(path).ok()?));
        Some(Self { reader, pending: None, key, record: 0 })
    }

    pub fn cold(key: [u8; 32]) -> Self {
        Self::create(key, location(key))
    }

    fn create(key: [u8; 32], path: Option<PathBuf>) -> Self {
        let pending = path.and_then(|path| {
            let temp =
                path.with_extension(format!("{}-{}.tmp", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
            let writer = Some(BufWriter::new(File::create_new(&temp).ok()?));
            Some(Pending { path, temp, writer })
        });
        Self { reader: None, pending, key, record: 0 }
    }

    /// The caller sets both a per-record limit and a total budget. Hash the
    /// source revision, record number and bytes together to catch swaps.
    pub fn block(&mut self, limit: usize, build: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        let mut digest = Sha256::new();
        digest.update(self.key);
        digest.update(self.record.to_le_bytes());
        self.record += 1;
        if let Some(reader) = &mut self.reader {
            let mut size = [0; 4];
            let mut expected = [0; 32];
            reader.read_exact(&mut size).and_then(|_| reader.read_exact(&mut expected)).map_err(|e| e.to_string())?;
            let n = u32::from_le_bytes(size) as usize;
            if n > limit {
                return Err("oversized cached record".into());
            }
            let mut buf = vec![0; n];
            reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
            digest.update(&buf);
            if <[u8; 32]>::from(digest.finalize()) != expected {
                return Err("damaged cached record".into());
            }
            return Ok(buf);
        }
        let bytes = build()?;
        if let Some(w) = self.pending.as_mut().and_then(|p| p.writer.as_mut()) {
            digest.update(&bytes);
            if bytes.len() > limit
                || w.write_all(&(bytes.len() as u32).to_le_bytes())
                    .and_then(|_| w.write_all(&digest.finalize()))
                    .and_then(|_| w.write_all(&bytes))
                    .is_err()
            {
                self.pending = None;
            }
        }
        Ok(bytes)
    }

    pub fn publish(mut self) {
        let Some(mut pending) = self.pending.take() else { return };
        let Some(writer) = pending.writer.take() else { return };
        let Ok(file) = writer.into_inner() else { return };
        drop(file);
        if fs::rename(&pending.temp, &pending.path).is_ok()
            && let Some(root) = pending.path.parent()
        {
            trim(root);
        }
    }
}

// Bound old revisions left behind by F9 or a costume replacement.
fn trim(root: &Path) {
    let Ok(items) = fs::read_dir(root) else { return };
    let mut total = 0u64;
    let mut revisions = Vec::new();
    for item in items.flatten() {
        let name = item.file_name();
        let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(SUFFIX)) else { continue };
        if stem.len() != 64 || !stem.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(metadata) = item.path().symlink_metadata() else { continue };
        if !metadata.is_file() {
            continue;
        }
        total = total.saturating_add(metadata.len());
        revisions.push((metadata.modified().ok(), item.path(), metadata.len()));
    }
    revisions.sort_unstable();
    for (_, path, n) in revisions {
        if total <= 4 << 30 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Input, convert};
    use super::*;

    #[test]
    fn fresh_conversion_reopens_and_corruption_is_a_miss() {
        let dir = std::env::temp_dir().join(format!("fighter-cache-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("sample.glb1");
        let bytes = include_bytes!("../../../../../../examples/lab-fighters/squall/fighter.glb");
        let input = Input::parse(bytes).unwrap();
        let key = [42; 32];
        let mut writer = Cache::create(key, Some(file.clone()));
        let cold = convert(&input, None, key, &mut writer).unwrap();
        writer.publish();
        let mut reader = Cache::open(key, file.clone()).unwrap();
        let warm = convert(&input, None, key, &mut reader).unwrap();
        assert_eq!(cold.model.bytes, warm.model.bytes);
        assert_eq!(cold.model.textures, warm.model.textures);
        assert_eq!(cold.clips.len(), warm.clips.len());
        drop(reader);
        let mut corrupt = fs::read(&file).unwrap();
        *corrupt.last_mut().unwrap() ^= 1;
        fs::write(&file, corrupt).unwrap();
        let mut reader = Cache::open(key, file.clone()).unwrap();
        assert!(convert(&input, None, key, &mut reader).is_err());
        drop(reader);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
