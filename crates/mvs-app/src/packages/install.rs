//! Installed library. Copy into a private staging directory and validate before publication.
use super::{Catalog, catalog::Header};
use mvs_release::zip;
use mvs_ui::launcher::{FighterAction, FighterName, FighterRow, FighterSwap, FighterView, words::fighters as words};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

const LIMIT: u64 = 1 << 30;
const FILE_LIMIT: u64 = super::rig::GLB_BYTES as u64;
const COUNT: u64 = zip::Package::RECORDS;
/// Keep pending packages and replacement backups on the fighters' volume, even through a linked mods folder.
const SCRATCH: &str = if cfg!(windows) { r"mods\.fighter-install" } else { "mods/.fighter-install" };
const OLD_SCRATCH: &str = "fighter-install";
fn io(e: std::io::Error) -> String {
    e.to_string()
}

/// A symbolic link or a junction. Not a file OneDrive keeps online, which also carries a reparse tag.
fn link(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}
/// A folder itself, no link to one.
fn folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !link(&m))
}

// Either a menu or an online check can be first to notice a damaged list.
static RECOVERED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub(crate) fn take_recovery(data: &Path) -> bool {
    RECOVERED.lock().unwrap_or_else(PoisonError::into_inner).remove(data)
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Settings {
    pub(super) on: bool,
    pub(super) enabled: BTreeSet<String>,
}
impl Settings {
    /// None: a malformed list, including ids the launcher cannot display or turn off.
    fn read(data: &Path) -> Result<Option<Self>, String> {
        match fs::read(data.join("fighters.json")) {
            Ok(b) => Ok(serde_json::from_slice::<Self>(&b)
                .ok()
                .filter(|s| s.enabled.iter().all(|id| mvs_data::is_package_key(id)))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(Self::default())),
            Err(e) => Err(format!("fighters.json: {e}")),
        }
    }
    /// Repair a malformed list just as the launcher would. Stop this request before
    /// trying to join with a different roster and keep the notice for the next menu.
    pub(super) fn load(data: &Path) -> Result<Self, String> {
        let (settings, note) = Self::for_view(data)?;
        if let Some(note) = note {
            RECOVERED.lock().unwrap_or_else(PoisonError::into_inner).insert(data.to_owned());
            return Err(note.into());
        }
        Ok(settings)
    }
    /// Ordinary refresh is read-only. Recheck a damaged file under
    /// the writer lock before moving it aside.
    fn for_view(data: &Path) -> Result<(Self, Option<&'static str>), String> {
        if let Some(s) = Self::read(data)? {
            return Ok((s, None));
        }
        let _writer = writer(data)?;
        Self::open(data)
    }
    /// Called under the writer lock. Keep earlier backups when the list is damaged again.
    fn open(data: &Path) -> Result<(Self, Option<&'static str>), String> {
        if let Some(s) = Self::read(data)? {
            return Ok((s, None));
        }
        let mut backup = data.join("fighters.bad.json");
        let mut next = 2;
        loop {
            match fs::symlink_metadata(&backup) {
                Ok(m) if m.is_file() => {
                    backup = data.join(format!("fighters.bad.{next}.json"));
                    next += 1;
                }
                Ok(_) => return Err(format!("{}: {}", backup.display(), std::io::ErrorKind::AlreadyExists)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(io(e)),
            }
        }
        fs::rename(data.join("fighters.json"), backup).map_err(io)?;
        Ok((Self::default(), Some(words::DAMAGED)))
    }
    pub(super) fn save(&self, data: &Path) -> Result<(), String> {
        fs::create_dir_all(data).map_err(io)?;
        let tmp = data.join("fighters.json.tmp");
        fs::write(&tmp, serde_json::to_vec(self).map_err(|e| e.to_string())?).map_err(io)?;
        fs::rename(tmp, data.join("fighters.json")).map_err(io)
    }
}

fn lock_file(dir: &Path, name: &str) -> Result<fs::File, String> {
    fs::create_dir_all(dir).map_err(io)?;
    if !folder(dir) {
        return Err(format!("{} is not a folder", dir.display()));
    }
    fs::File::options().create(true).truncate(false).read(true).write(true).open(dir.join(name)).map_err(io)
}

/// Settings remain editable with the mods drive disconnected.
fn writer(data: &Path) -> Result<fs::File, String> {
    lock_writer(&data.join(OLD_SCRATCH))
}

/// Profiles can share a mods folder. Mutations there also take its writer,
/// always after the profile's. Staging uses a separate shared lock.
fn library_writer(data: &Path) -> Result<fs::File, String> {
    lock_writer(&data.join(SCRATCH))
}

fn lock_writer(dir: &Path) -> Result<fs::File, String> {
    let file = lock_file(dir, "writer")?;
    file.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => "Another launcher is changing fighters. Please try again.".to_string(),
        std::fs::TryLockError::Error(e) => io(e),
    })?;
    Ok(file)
}

/// An old copy from another operation may contain the player's only edits. Give it
/// a fresh directory on the same volume, outside the roster and future recovery scans.
fn keep_backup(path: &Path, id: &str) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(m) if !m.is_dir() || link(&m) => return Err(std::io::ErrorKind::AlreadyExists.into()),
        Ok(_) => {}
    }
    for i in 1..=10_000 {
        let slot = path.with_file_name(format!("recovered-{i}"));
        match fs::create_dir(&slot) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        let backup = slot.join(id);
        if let Err(e) = fs::rename(path, &backup) {
            let _ = fs::remove_dir(&slot);
            return Err(e);
        }
        eprintln!("Custom fighters: kept a backup at {}", backup.display());
        return Ok(());
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Restore only the expected fighter and leave manually named copies alone.
fn restore(
    data: &Path,
    path: &Path,
    id: &str,
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let library = data.join(crate::launcher::folders::FIGHTERS);
    let dest = library.join(id);
    let vacant = || match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(matches!(check_destination(data, id), Ok(None))),
        Err(e) => Err(e),
        Ok(_) => Ok(false),
    };
    if !vacant()? || managed(path, id).is_err() {
        return keep_backup(path, id);
    }
    fs::create_dir_all(&library)?;
    match rename(path, &dest) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            // A legacy backup can be on a different drive. Copy and validate exactly as
            // for a new install before publishing, then keep the original out of the roster.
            let p = stage(data, path).map_err(std::io::Error::other)?;
            if p.id == id && vacant()? {
                fs::rename(&p.package, &dest)?;
            }
            keep_backup(path, id)
        }
        result => result,
    }
}

/// Only unfinished staging folders can be discarded.
fn recover(data: &Path, scratch: &Path) {
    let library = data.join(crate::launcher::folders::FIGHTERS);
    if !folder(scratch) || (library.exists() && !folder(&library)) {
        return;
    }
    let entries: Vec<_> = fs::read_dir(scratch).into_iter().flatten().flatten().collect();
    for entry in entries {
        let (path, name) = (entry.path(), entry.file_name());
        let Some(name) = name.to_str().filter(|_| folder(&path)) else { continue };
        let done = if let Some(id) = name.strip_prefix("old-").filter(|id| mvs_data::is_package_key(id)) {
            restore(data, &path, id, |from, to| fs::rename(from, to))
        } else if name.starts_with("pending-") {
            fs::remove_dir_all(&path)
        } else {
            continue;
        };
        if let Err(e) = done {
            eprintln!("Custom fighters: {}: {e}", path.display());
        }
    }
}

fn safe(name: &str) -> Result<PathBuf, String> {
    let mut path = PathBuf::new();
    let parts = zip::parts(name)?;
    if parts.len() > 4 {
        return Err("Too many nested folders".into());
    }
    for part in parts {
        let stem = part.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
        if part.len() > 140
            || part.ends_with(['.', ' '])
            || stem.is_empty()
            || matches!(stem.as_str(), "CON" | "AUX" | "NUL" | "PRN")
            || matches!(stem.as_bytes(), [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9'])
            || !part.bytes().all(|c| c.is_ascii_alphanumeric() || b"._- ".contains(&c))
        {
            return Err(format!("Invalid fighter file name {part}"));
        }
        path.push(part);
    }
    Ok(path)
}

struct CopyBudget {
    left: u64,
    count: u64,
}
impl CopyBudget {
    fn one(&mut self) -> Result<(), String> {
        self.count += 1;
        if self.count > COUNT {
            return Err("Fighter exceeds 4,096 files and folders".into());
        }
        Ok(())
    }
    fn file(&mut self, root: &Path, name: &str, size: u64) -> Result<fs::File, String> {
        self.one()?;
        if size > FILE_LIMIT || size > self.left {
            return Err("Fighter exceeds 128 MiB in one file or 1 GiB in total".into());
        }
        self.left -= size;
        let dest = root.join(safe(name)?);
        fs::create_dir_all(dest.parent().ok_or("Empty file name")?).map_err(io)?;
        fs::File::create_new(dest).map_err(io)
    }

    fn folder(&mut self, src: &Path, rel: &Path, to: &Path) -> Result<(), String> {
        for entry in fs::read_dir(src.join(rel)).map_err(io)? {
            let entry = entry.map_err(io)?;
            let child = rel.join(entry.file_name());
            let name = child.to_str().ok_or("Invalid file name")?;
            safe(name)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(io)?;
            if link(&meta) {
                return Err("Links are not allowed".into());
            }
            if meta.is_dir() {
                self.one()?;
                self.folder(src, &child, to)?;
            } else if meta.is_file() {
                let mut out = self.file(to, name, meta.len())?;
                let mut input = fs::File::open(entry.path()).map_err(io)?.take(meta.len() + 1);
                if std::io::copy(&mut input, &mut out).map_err(io)? != meta.len() {
                    return Err("File changed during installation".into());
                }
            } else {
                return Err("Links are not allowed".into());
            }
        }
        Ok(())
    }
}

struct Pending {
    stage: PathBuf,
    package: PathBuf,
    id: String,
    name: FighterName,
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage);
    }
}
fn name(h: &Header) -> FighterName {
    FighterName { name: h.name.clone(), creator: h.creator.clone(), version: h.version }
}
/// The launcher only mutates its own id-named fighter directories. A
/// manually named folder is still playable and may be toggled.
fn managed(path: &Path, id: &str) -> Result<FighterName, String> {
    if folder(path)
        && let Ok(row) = Header::read(path.join("fighter.toml"))
        && row.id == id
    {
        return Ok(name(&row));
    }
    Err(format!("Check the fighter folder for {id} before changing it."))
}

fn check_destination(data: &Path, id: &str) -> Result<Option<FighterName>, String> {
    let root = data.join(crate::launcher::folders::FIGHTERS);
    if !root.try_exists().map_err(io)? {
        return Ok(None);
    }
    if !folder(&root) || root.join("fighter.toml").try_exists().map_err(io)? {
        return Err("Expected a fighters folder containing one directory per fighter.".into());
    }
    let dest = root.join(id);
    let current = dest.try_exists().map_err(io)?.then(|| managed(&dest, id)).transpose()?;
    for entry in fs::read_dir(&root).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path != dest && folder(&path) && Header::read(path.join("fighter.toml")).is_ok_and(|h| h.id == id) {
            return Err(format!("Move the manual copy of {id} out of the fighters folder before installing it."));
        }
    }
    Ok(current)
}

fn stage(data: &Path, source: &Path) -> Result<Pending, String> {
    super::rig::cache_at(data);
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let scratch = data.join(SCRATCH);
    fs::create_dir_all(&scratch).map_err(io)?;
    if !folder(&scratch) {
        return Err("Invalid installation folder".into());
    }
    let dir = scratch.join(format!("pending-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&dir).map_err(io)?;
    let mut p = Pending { stage: dir.clone(), package: dir.clone(), id: String::new(), name: Default::default() };
    let mut budget = CopyBudget { left: LIMIT, count: 0 };
    let meta = fs::symlink_metadata(source).map_err(io)?;
    if link(&meta) {
        return Err("Links are not allowed".into());
    }
    if meta.is_dir() {
        if dir.canonicalize().map_err(io)?.starts_with(source.canonicalize().map_err(io)?) {
            return Err("Choose one fighter folder".into());
        }
        budget.folder(source, Path::new(""), &dir)?;
    } else if meta.is_file() && meta.len() <= LIMIT {
        let mut package = zip::Package::open(source)?;
        let entries = package.files();
        // Count levels inside the fighter, excluding a single ZIP wrapper.
        let wrapper = entries
            .iter()
            .find_map(|e| {
                let (top, rest) = e.name.split_once(['/', '\\'])?;
                (rest == "fighter.toml").then_some(&e.name[..=top.len()])
            })
            .filter(|prefix| entries.iter().all(|e| e.name.starts_with(prefix)));
        if let Some(prefix) = wrapper {
            safe(prefix)?;
        }
        for row in &entries {
            let name = row.name.strip_prefix(wrapper.unwrap_or("")).unwrap_or(&row.name);
            let mut out = budget.file(&dir, name, row.size)?;
            package.extract(row.index, row.size, &mut out)?;
        }
    } else {
        return Err("Choose a folder or a ZIP up to 1 GiB".into());
    }
    let list = Catalog::strict(&dir)?;
    let [row] = list.rows.as_slice() else { return Err("Expected one fighter.toml in this package".into()) };
    p.package = row.file.parent().ok_or("Missing fighter folder")?.to_owned();
    p.name = name(row);
    p.id = row.id.clone();
    check_destination(data, &p.id)?;
    row.check_all()?;
    Ok(p)
}

/// The installed fighters, and what is wrong with those not listed.
type Listed = Result<(Vec<FighterRow>, Vec<String>), String>;
type FileStamp = (PathBuf, u64, Option<SystemTime>);
#[derive(Default, PartialEq)]
struct Stamp {
    files: Vec<FileStamp>,
    portraits: std::collections::BTreeMap<FileStamp, mvs_fighter_format::author::Files>,
}

/// Watch the files the list reads, including a portrait that finishes copying after its manifest.
fn stamp(root: &Path, previous: Option<&Stamp>) -> Stamp {
    let mut stamp = Stamp::default();
    let mut record = |path: PathBuf| {
        if let Ok(meta) = fs::symlink_metadata(&path) {
            stamp.files.push((path, meta.len(), meta.modified().ok()));
        }
    };
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            record(path.join("fighter.toml"));
            let portrait = path.join("fighter.portrait.png");
            let map = path.join("files.toml");
            if let Ok(meta) = fs::symlink_metadata(&map) {
                let key = (map, meta.len(), meta.modified().ok());
                let paths = previous.and_then(|s| s.portraits.get(&key)).cloned().unwrap_or_else(|| {
                    mvs_fighter_format::author::Files::read(&portrait).unwrap_or_default().only("fighter.portrait.png")
                });
                if let Ok(file) = paths.resolve(&portrait) {
                    record(file);
                }
                stamp.portraits.insert(key, paths);
            } else {
                record(portrait);
            }
        } else {
            record(path);
        }
    }
    stamp.files.sort_unstable();
    stamp
}

struct Scan {
    stamp: Stamp,
    result: Option<Listed>,
}

fn list(folder: &Path) -> Listed {
    if !folder.exists() {
        return Ok(Default::default());
    }
    let c = Catalog::headers(folder, None)?;
    // Only the small roster PNG, read by the scan worker. Missing art never blocks installation.
    let mut budget = super::portrait::PICTURES;
    let rows = c.rows.into_iter().enumerate().map(|(i, row)| FighterRow {
        managed: row.file.parent().is_some_and(|p| p == folder.join(&row.id)),
        portrait: if i < mvs_ui::launcher::FIGHTER_PICTURES {
            row.portrait()
                .and_then(|path| super::portrait::read_png(&path, &mut budget))
                .ok()
                .flatten()
                .map(std::sync::Arc::new)
        } else {
            None
        },
        on: false,
        name: row.name,
        version: row.version,
        id: row.id,
        creator: row.creator,
        page: row.page,
    });
    Ok((rows.collect(), c.warnings))
}

#[derive(Default)]
pub(crate) struct Library {
    pub view: FighterView,
    worker: Option<mpsc::Receiver<Result<Pending, String>>>,
    scan: Option<mpsc::Receiver<Scan>>,
    stamp: Option<Stamp>,
    last_scan: Option<Instant>,
    scan_note: String,
    pending: Option<Pending>,
    /// Held while this launcher may have files in the scratch folder: another one's start leaves them.
    lock: Option<fs::File>,
}
impl Library {
    /// The launcher's start: what an earlier one left is cleared, unless another runs.
    pub fn open(data: &Path) -> Self {
        let mut library = Self::default();
        let scratch = data.join(SCRATCH);
        let old = data.join(OLD_SCRATCH);
        if (folder(&scratch) || folder(&old))
            && let Ok(f) = lock_file(&scratch, "lock")
        {
            if f.try_lock().is_ok() {
                if let Ok(_writer) = writer(data)
                    && let Ok(_library) = library_writer(data)
                {
                    recover(data, &scratch);
                    // An earlier launcher may have stopped halfway through a replacement.
                    if folder(&old)
                        && let Ok(legacy) = lock_file(&old, "lock")
                        && legacy.try_lock().is_ok()
                    {
                        recover(data, &old);
                    }
                }
                let _ = f.unlock();
            }
            library.lock = f.lock_shared().ok().map(|()| f);
        }
        library
    }

    /// The setting as it is now on the page's rows.
    fn show_settings(&mut self, data: &Path) {
        match Settings::for_view(data) {
            Err(e) => self.view.note = e,
            Ok((s, note)) => {
                self.view.on = s.on;
                // Version zero cannot occur in a package. After a successful
                // scan, keep an unavailable id visible until switched off:
                // the online roster must never silently omit it.
                let mut missing = s.enabled;
                self.view.rows.retain_mut(|r| {
                    r.on = missing.remove(&r.id);
                    r.on || r.version != 0
                });
                if self.scan.is_none() {
                    self.view.rows.extend(missing.into_iter().filter(|id| mvs_data::is_package_key(id)).map(|id| {
                        FighterRow {
                            managed: false,
                            portrait: None,
                            name: id.clone(),
                            id,
                            on: true,
                            version: 0,
                            creator: String::new(),
                            page: String::new(),
                        }
                    }));
                }
                if let Some(note) = note {
                    self.view.note = note.into();
                }
            }
        }
    }

    /// Reads the installed fighters again, on a worker; the rows shown stay until it is done (`poll`).
    pub fn refresh(&mut self, data: &Path) {
        self.begin_scan(data, None);
        self.show_settings(data);
    }

    /// While the tab stays open, check twice per second without decoding unchanged portraits.
    pub fn watch(&mut self, data: &Path) {
        if self.scan.is_some()
            || self.worker.is_some()
            || self.pending.is_some()
            || self.last_scan.is_some_and(|t| t.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        let previous = self.stamp.take();
        self.begin_scan(data, previous);
    }

    fn begin_scan(&mut self, data: &Path, previous: Option<Stamp>) {
        let folder = data.join(crate::launcher::folders::FIGHTERS);
        let (tx, rx) = mpsc::channel();
        self.view.folder = folder.display().to_string();
        self.scan = Some(rx);
        std::thread::spawn(move || {
            let stamp = stamp(&folder, previous.as_ref());
            let result = (previous.as_ref() != Some(&stamp)).then(|| list(&folder));
            let _ = tx.send(Scan { stamp, result });
        });
    }
    pub fn add(&mut self, data: &Path, path: PathBuf) {
        if self.pending.is_some() || self.worker.is_some() {
            return;
        }
        if self.lock.is_none() {
            match lock_file(&data.join(SCRATCH), "lock").and_then(|f| f.lock_shared().map(|()| f).map_err(io)) {
                Ok(f) => self.lock = Some(f),
                Err(e) => {
                    self.view.note = e;
                    return;
                }
            }
        }
        let data = data.to_owned();
        let (tx, rx) = mpsc::channel();
        self.view.note = mvs_ui::launcher::words::FIGHTER_CHECK.into();
        self.view.checking = true;
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(stage(&data, &path));
        });
    }
    pub fn poll(&mut self, data: &Path) {
        self.poll_scan(data);
        let Some(rx) = &self.worker else { return };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Fighter load failed".to_owned()),
            Ok(r) => r,
        };
        self.worker = None;
        self.view.checking = false;
        match result {
            Err(e) => self.view.note = e,
            Ok(p) => {
                let dest = data.join(crate::launcher::folders::FIGHTERS).join(&p.id);
                self.view.note.clear();
                if dest.exists() {
                    // (an installed one that no longer reads is named by its id)
                    let old = Header::read(dest.join("fighter.toml"))
                        .map_or_else(|_| FighterName { name: p.id.clone(), ..Default::default() }, |h| name(&h));
                    self.view.replace = Some(FighterSwap { old, new: p.name.clone() });
                    self.pending = Some(p);
                } else {
                    self.pending = Some(p);
                    self.change(data, FighterAction::Confirm);
                }
            }
        }
    }
    fn poll_scan(&mut self, data: &Path) {
        let Some(rx) = &self.scan else { return };
        let scan = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Scan { stamp: Stamp::default(), result: Some(Err("Fighter load failed".into())) },
            Ok(r) => r,
        };
        self.scan = None;
        self.last_scan = Some(Instant::now());
        self.stamp = Some(scan.stamp);
        let Some(listed) = scan.result else { return };
        if self.view.note == self.scan_note {
            self.view.note.clear();
        }
        self.scan_note.clear();
        match listed {
            Err(e) => {
                self.stamp = None;
                self.scan_note = e;
            }
            Ok((rows, warnings)) => {
                self.view.rows = rows;
                self.scan_note = warnings.into_iter().take(3).collect::<Vec<_>>().join(" ");
                self.show_settings(data);
            }
        }
        if self.view.note.is_empty() {
            self.view.note.clone_from(&self.scan_note);
        }
    }
    pub fn change(&mut self, data: &Path, a: FighterAction) {
        let folder_changes = matches!(a, FighterAction::Confirm | FighterAction::Remove(_));
        let confirm = matches!(a, FighterAction::Confirm);
        self.view.note = self.apply(data, a).unwrap_or_else(|e| e);
        if confirm && self.view.replace.is_none() {
            // A new installation has no confirmation prompt for retry.
            // Release its staging folder even if the writer was busy.
            self.pending = None;
        }
        if folder_changes {
            self.refresh(data);
        } else {
            self.show_settings(data);
        }
    }
    /// The note to show, empty when all went well.
    fn apply(&mut self, data: &Path, a: FighterAction) -> Result<String, String> {
        if matches!(a, FighterAction::Cancel) {
            self.pending = None;
            self.view.replace = None;
            return Ok(String::new());
        }
        let _writer = writer(data)?;
        let _library =
            matches!(a, FighterAction::Confirm | FighterAction::Remove(_)).then(|| library_writer(data)).transpose()?;
        let folder = data.join(crate::launcher::folders::FIGHTERS);
        let (mut s, note) = Settings::open(data)?;
        match a {
            FighterAction::Master => s.on = !s.on,
            FighterAction::Toggle(id) if mvs_data::is_package_key(&id) => {
                if !s.enabled.remove(&id) {
                    s.enabled.insert(id);
                }
            }
            FighterAction::Remove(id) if mvs_data::is_package_key(&id) => {
                let target = folder.join(&id);
                if !self::folder(&folder) || self.view.rows.iter().any(|r| r.id == id && r.version == 0) {
                    return Err("Invalid fighters folder".into());
                }
                managed(&target, &id)?;
                fs::remove_dir_all(target).map_err(io)?;
                s.enabled.remove(&id);
                self.view.rows.retain(|r| r.id != id);
            }
            FighterAction::Confirm => {
                let confirmed = self.view.replace.take().map(|swap| swap.old);
                let p = self.pending.take().ok_or("Nothing to install")?;
                fs::create_dir_all(&folder).map_err(io)?;
                let dest = folder.join(&p.id);
                let old = data.join(SCRATCH).join(format!("old-{}", p.id));
                let current = check_destination(data, &p.id)?;
                let replacing = current.is_some();
                if !self::folder(&folder) || !self::folder(&data.join(SCRATCH)) || current != confirmed {
                    return Err("The fighters folder changed. Please try again.".into());
                }
                keep_backup(&old, &p.id).map_err(io)?;
                if replacing {
                    fs::rename(&dest, &old).map_err(io)?;
                }
                if let Err(e) = fs::rename(&p.package, &dest) {
                    if replacing {
                        if fs::symlink_metadata(&dest).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                            fs::rename(&old, &dest).map_err(io)?;
                        } else {
                            keep_backup(&old, &p.id).map_err(io)?;
                        }
                    }
                    return Err(io(e));
                }
                if replacing {
                    // Only the copy the player just confirmed replacing.
                    let _ = fs::remove_dir_all(old);
                } else {
                    s.enabled.insert(p.id.clone());
                }
            }
            _ => return Err("Invalid fighter action".into()),
        }
        s.save(data)?;
        Ok(note.unwrap_or_default().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Data(PathBuf);
    impl Data {
        fn new(name: &str) -> Self {
            let data = std::env::temp_dir().join(format!("mvs-fighter-{name}-{}", std::process::id()));
            fs::create_dir(&data).unwrap();
            Self(data)
        }
        fn zip(&self, creator: &str) -> PathBuf {
            let text = format!("format=2\nid='{ID}'\nversion=1\nname='Zip'\ncreator='{creator}'\nspeed=1400\n");
            let entry = zip::Entry { name: "fighter.toml".into(), data: text.into_bytes(), executable: false };
            let path = self.0.join(format!("{creator}.zip"));
            fs::write(&path, zip::write(&[entry]).unwrap()).unwrap();
            path
        }
        fn package(&self, name: &str, id: &str, creator: &str) -> PathBuf {
            let dir = self.put(name);
            let text = format!("format=2\nid='{id}'\nversion=1\nname='Test'\ncreator='{creator}'\nspeed=1400\n");
            fs::write(dir.join("fighter.toml"), text).unwrap();
            dir
        }
        fn put(&self, name: &str) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("kept.txt"), name).unwrap();
            dir
        }
    }
    impl Drop for Data {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    const ID: &str = "mod.test.zip";

    fn wait(lib: &mut Library, data: &Path) {
        while lib.worker.is_some() || lib.scan.is_some() {
            lib.poll(data);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    #[ignore = "needs MVS_LIBRARY_DATA, MVS_LIBRARY_SHOTS and a GPU"]
    fn draw_library_tabs() {
        use mvs_render::gpu::{Gpu, TexDesc, TexKind, TexViews};
        use mvs_ui::launcher::{LauncherUi, Model, Screen, draw::Pointer};
        let data = PathBuf::from(std::env::var_os("MVS_LIBRARY_DATA").unwrap());
        let out = PathBuf::from(std::env::var_os("MVS_LIBRARY_SHOTS").unwrap());
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        let folder = data.join(crate::launcher::folders::FIGHTERS);
        m.fighters.folder = folder.display().to_string();
        m.fighters.rows = list(&folder).unwrap().0;
        let settings = Settings::load(&data).unwrap();
        m.fighters.on = settings.on;
        for row in &mut m.fighters.rows {
            row.on = settings.enabled.contains(&row.id);
        }
        m.mods.folder = data.join(crate::launcher::folders::COSMETICS).display().to_string();
        m.mods.use_mods = true;
        m.mods.rows = [("Midnight Hoodie", "12.4 MB"), ("Arcade Sounds", "3.7 MB")]
            .into_iter()
            .map(|(name, size)| mvs_ui::launcher::mods::ModRow {
                name: name.into(),
                file: format!("{name}.pak"),
                size: size.into(),
                on: true,
                ..Default::default()
            })
            .collect();
        m.mods.on = m.mods.rows.len();
        let gpu = Gpu::new(None, false).unwrap();
        let target = gpu
            .texture(
                &TexDesc {
                    kind: TexKind::D2,
                    size: [1100, 660, 1],
                    mips: 1,
                    format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
                    views: TexViews { rtv: true, srv: true, ..Default::default() },
                },
                &[],
            )
            .unwrap();
        let mut ui = LauncherUi::new(&gpu).unwrap();
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        ui.open_mods(true);
        let enabled = m.fighters.on;
        for (i, name) in ["fighters", "cosmetics", "fighters-off", "cosmetics-off"].into_iter().enumerate() {
            m.fighters.on = enabled && i < 2;
            m.mods.use_mods = i < 2;
            m.mods.applied = mvs_ui::launcher::mods::Applied::Pending;
            ui.set_cosmetic_tab(i % 2 == 1);
            for t in [0., 1., 1.] {
                ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], i as f64 * 2. + t).unwrap();
            }
            let pixels = gpu.read_texture(&target).unwrap();
            mvs_render::image::write_png(&out.join(format!("{name}.png")), 1100, 660, &pixels).unwrap();
        }
    }

    #[test]
    fn partially_migrated_rosters_never_overwrite_an_existing_folder() {
        let d = Data::new("migration");
        d.put("fighters/keep");
        d.put("fighters/move");
        d.put("mods/fighters/keep");
        for _ in 0..2 {
            let m = crate::launcher::mods::Mods::new(&d.0);
            assert_eq!(m.view(false, false).notes.len(), 1);
            for (file, expected) in [
                ("mods/fighters/keep", "mods/fighters/keep"),
                ("fighters/keep", "fighters/keep"),
                ("mods/fighters/move", "fighters/move"),
            ] {
                assert_eq!(fs::read_to_string(d.0.join(file).join("kept.txt")).unwrap(), expected);
            }
        }
    }

    #[test]
    fn open_tab_follows_external_fighter_copies_edits_and_removal() {
        let d = Data::new("watch");
        let data = &d.0;
        let mut lib = Library::open(data);
        let check = |lib: &mut Library| {
            lib.last_scan = None;
            lib.watch(data);
            wait(lib, data);
        };
        lib.refresh(data);
        wait(&mut lib, data);
        let dir = d.put("mods/fighters/manual");
        let file = dir.join("fighter.toml");
        fs::write(&file, "incomplete").unwrap();
        check(&mut lib);
        assert!(lib.view.rows.is_empty() && !lib.view.note.is_empty());
        for name in ["Test", "Renamed"] {
            fs::write(&file, format!("format=2\nid='{ID}'\nversion=1\nname='{name}'\nspeed=1400\n")).unwrap();
            check(&mut lib);
            assert!(lib.view.note.is_empty());
            assert_eq!(lib.view.rows[0].name, name);
            assert!(!lib.view.rows[0].managed);
        }
        fs::remove_file(file).unwrap();
        check(&mut lib);
        assert!(lib.view.rows.is_empty());
    }

    #[test]
    fn reject_links_and_keep_the_previous_fighter() {
        let d = Data::new("links");
        let data = d.0.as_path();
        let path = d.zip("a");
        let mut lib = Library::open(data);
        lib.add(data, path.clone());
        wait(&mut lib, data);
        assert!(lib.view.replace.is_none());
        assert_eq!((lib.view.rows.len(), lib.view.rows[0].on, lib.view.on), (1, true, false));
        let on = || super::super::library::catalog(data, false).unwrap();
        assert!(on().rows.is_empty());
        lib.change(data, FighterAction::Master);
        let mut bytes = fs::read(&path).unwrap();
        let index = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[index + 38..index + 42].copy_from_slice(&(0o120777_u32 << 16).to_le_bytes());
        fs::write(&path, &bytes).unwrap();
        assert!(stage(data, &path).is_err());
        assert_eq!(on().rows[0].id, ID);
        // turned off, and removed
        lib.change(data, FighterAction::Toggle(ID.into()));
        assert!(!lib.view.rows[0].on && on().rows.is_empty());
        lib.change(data, FighterAction::Remove(ID.into()));
        assert!(lib.view.rows.is_empty() && !data.join(crate::launcher::folders::FIGHTERS).join(ID).exists());
    }

    #[test]
    fn missing_fighter_can_be_disabled_or_reinstalled_without_changing_other_picks() {
        let d = Data::new("missing");
        let data = d.0.as_path();
        let other = "mod.test.other";
        let dir = d.put("mods/fighters/manual");
        fs::write(dir.join("fighter.toml"), format!("format=2\nid='{other}'\nversion=1\nname='Other'\nspeed=500\n"))
            .unwrap();
        let enabled = BTreeSet::from([other.to_owned(), ID.to_owned()]);
        Settings { on: true, enabled: enabled.clone() }.save(data).unwrap();
        let mut lib = Library::open(data);
        lib.refresh(data);
        wait(&mut lib, data);
        assert!(lib.view.rows.iter().any(|r| r.id == ID && r.version == 0 && r.on));
        assert!(super::super::library::online_catalog(data).is_err());
        lib.change(data, FighterAction::Toggle(ID.into()));
        assert_eq!(lib.view.rows.len(), 1);
        assert_eq!(super::super::library::online_catalog(data).unwrap().rows[0].id, other);
        lib.add(data, d.zip("Alex"));
        wait(&mut lib, data);
        assert_eq!(Settings::load(data).unwrap().enabled, enabled);
        assert!(lib.view.rows.iter().any(|r| r.id == ID && r.version == 1 && r.on));
        assert_eq!(super::super::library::online_catalog(data).unwrap().rows.len(), 2);
    }

    #[test]
    fn install_keeps_manual_copies_and_an_unrelated_destination() {
        let d = Data::new("manual");
        let data = d.0.as_path();
        let other = d.put("mods/fighters/manual");
        let fighter = format!("format=2\nid='{ID}'\nversion=1\nname='Source'\nspeed=1400\n");
        fs::write(other.join("fighter.toml"), &fighter).unwrap();
        let archive = d.zip("Alex");
        assert!(stage(data, &archive).is_err());
        assert_eq!(fs::read_to_string(other.join("fighter.toml")).unwrap(), fighter);
        let destination = d.put(&format!("mods/fighters/{ID}"));
        let mut lib = Library::open(data);
        assert!(lib.apply(data, FighterAction::Remove(ID.into())).is_err());
        assert!(destination.join("kept.txt").exists());
        assert!(stage(data, &archive).is_err());
    }

    #[test]
    fn a_folder_install_can_be_disabled_and_updated_without_reenabling_it() {
        let d = Data::new("update");
        let data = d.0.as_path();
        let src = d.put("source");
        fs::write(src.join("fighter.toml"), format!("format=2\nid='{ID}'\nversion=1\nname='Folder'\nspeed=500\n"))
            .unwrap();
        let mut lib = Library::open(data);
        lib.add(data, src.clone());
        assert!(lib.view.checking);
        wait(&mut lib, data);
        assert!(!lib.view.checking);
        lib.change(data, FighterAction::Master);
        lib.change(data, FighterAction::Toggle(ID.into()));
        lib.add(data, d.zip("Sam"));
        wait(&mut lib, data);
        lib.change(data, FighterAction::Cancel);
        assert_eq!(lib.view.rows[0].name, "Folder");
        lib.add(data, d.zip("Sam"));
        wait(&mut lib, data);
        lib.change(data, FighterAction::Confirm);
        wait(&mut lib, data);
        assert!(!lib.view.rows[0].on);
        assert_eq!(lib.view.rows[0].creator, "Sam");
        assert!(src.join("fighter.toml").exists());
    }

    #[test]
    fn mapped_zip_and_folder_keep_the_same_fighter_and_portrait() {
        let d = Data::new("mapped");
        let text = format!("format=2\nid='{ID}'\nversion=1\nname='Test'\nspeed=500\n");
        let picture = include_bytes!("../../../../examples/lab-fighters/squall/fighter.png");
        let path = "art/menu/heads/main.png";
        let map = format!("'fighter.portrait.png'='{path}'");
        let src = d.put("source");
        fs::write(src.join("fighter.toml"), &text).unwrap();
        fs::write(src.join("fighter.portrait.png"), picture).unwrap();
        let fingerprint = |folder: &Path| {
            let h = Header::read(folder.join("fighter.toml")).unwrap();
            let entry = h.load(true).unwrap();
            (h.play().unwrap(), entry.digest)
        };
        let flat = fingerprint(&src);
        let zip = d.0.join("wrapped.zip");
        let entries = [("fighter.toml", text.as_bytes()), ("files.toml", map.as_bytes()), (path, picture.as_slice())]
            .into_iter()
            .map(|(name, data)| zip::Entry { name: format!("Example/{name}"), data: data.to_vec(), executable: false })
            .collect::<Vec<_>>();
        fs::write(&zip, zip::write(&entries).unwrap()).unwrap();
        let pending = stage(&d.0, &zip).unwrap();
        assert_eq!(fingerprint(&pending.package), flat);
        let copy = stage(&d.0, &pending.package).unwrap();
        assert_eq!(fingerprint(&copy.package), flat);
        let folder = d.0.join("installed");
        fs::create_dir(&folder).unwrap();
        let dest = folder.join(ID);
        fs::rename(&copy.package, &dest).unwrap();
        assert!(list(&folder).unwrap().0[0].portrait.is_some());
        let before = stamp(&folder, None);
        assert!(before == stamp(&folder, Some(&before)));
        fs::write(dest.join(path), b"broken").unwrap();
        assert!(before != stamp(&folder, Some(&before)));
        fs::write(src.join("files.toml"), "'fighter.portrait.png'='../main.png'").unwrap();
        assert!(Header::read(src.join("fighter.toml")).unwrap().play().is_err());
    }

    #[test]
    #[ignore = "requires MVS_FIGHTER_ZIP and MVS_FIGHTER_ORIGINAL"]
    fn check_reorganized_download() {
        let d = Data::new("external-zip");
        let zip = PathBuf::from(std::env::var_os("MVS_FIGHTER_ZIP").unwrap());
        let original = PathBuf::from(std::env::var_os("MVS_FIGHTER_ORIGINAL").unwrap());
        let pending = stage(&d.0, &zip).unwrap();
        let check = |root: &Path| {
            let h = Header::read(root.join("fighter.toml")).unwrap();
            let entry = h.load(true).unwrap();
            (entry.play, entry.digest, entry.visual)
        };
        assert_eq!(check(&original), check(&pending.package));
    }

    #[test]
    fn names_are_plain() {
        for bad in ["../test", r"C:\test", "NUL.txt", "NUL .txt", "a/con  .toml", "COM1 .glb", "a/b/c/d/e"] {
            assert!(safe(bad).is_err(), "{bad}");
        }
        safe("moves/nullify.toml").unwrap();
        safe("moves/comb.toml").unwrap();
    }

    #[test]
    fn budget_counts_folders_and_bytes() {
        let d = Data::new("budget");
        let mut b = CopyBudget { left: LIMIT, count: 0 };
        assert!(b.file(&d.0, "a", FILE_LIMIT + 1).is_err());
        b.left = 5;
        assert!(b.file(&d.0, "a", 6).is_err());
        b.count = COUNT - 1;
        fs::create_dir_all(d.0.join("from/one/two")).unwrap();
        assert!(b.folder(&d.0.join("from"), Path::new(""), &d.0.join("to")).unwrap_err().contains("4,096"));
    }

    #[test]
    fn concurrent_launchers_serialize_changes_and_recheck_replacements() {
        let d = Data::new("writers");
        let data = d.0.as_path();
        let mut a = Library::open(data);
        let mut b = Library::open(data);
        let busy = writer(data).unwrap();
        a.add(data, d.zip("Alex"));
        wait(&mut a, data);
        assert!(a.pending.is_none() && !data.join(crate::launcher::folders::FIGHTERS).join(ID).exists());
        assert!(b.apply(data, FighterAction::Master).is_err());
        assert!(!data.join("fighters.json").exists());
        drop(busy);
        a.add(data, d.zip("Alex"));
        wait(&mut a, data);
        b.change(data, FighterAction::Master);
        assert!(Settings::load(data).unwrap().enabled.contains(ID));
        a.add(data, d.zip("Sam"));
        b.add(data, d.zip("Taylor"));
        wait(&mut a, data);
        wait(&mut b, data);
        assert!(a.view.replace.is_some() && b.view.replace.is_some());
        a.apply(data, FighterAction::Confirm).unwrap();
        assert!(b.apply(data, FighterAction::Confirm).is_err());
        assert_eq!(managed(&data.join(crate::launcher::folders::FIGHTERS).join(ID), ID).unwrap().creator, "Sam");
        assert!(Settings::load(data).unwrap().on);

        b.add(data, d.zip("Robin"));
        wait(&mut b, data);
        let manual = d.put("mods/fighters/manual");
        fs::copy(
            data.join(crate::launcher::folders::FIGHTERS).join(ID).join("fighter.toml"),
            manual.join("fighter.toml"),
        )
        .unwrap();
        assert!(b.apply(data, FighterAction::Confirm).is_err());
        assert_eq!(managed(&data.join(crate::launcher::folders::FIGHTERS).join(ID), ID).unwrap().creator, "Sam");
    }

    #[test]
    fn a_replace_names_both_fighters() {
        let d = Data::new("replace");
        let data = d.0.as_path();
        let mut lib = Library::open(data);
        lib.add(data, d.zip("Alex"));
        wait(&mut lib, data);
        // A crash left an older backup and the first recovery slot is in use.
        d.package(&format!("{SCRATCH}/old-{ID}"), ID, "Saved");
        d.package(&format!("{SCRATCH}/recovered-1/{ID}"), ID, "Earlier");
        lib.add(data, d.zip("Sam"));
        wait(&mut lib, data);
        let swap = lib.view.replace.clone().unwrap();
        assert_eq!((swap.old.creator.as_str(), swap.new.creator.as_str()), ("Alex", "Sam"));
        assert_eq!(words::named(words::NEW, &swap.new), "New: Zip, version 1, by Sam");
        lib.change(data, FighterAction::Confirm);
        wait(&mut lib, data);
        assert_eq!(lib.view.rows[0].creator, "Sam");
        assert!(!data.join(SCRATCH).join(format!("old-{ID}")).exists());
        for (i, creator) in [(1, "Earlier"), (2, "Saved")] {
            let backup = data.join(SCRATCH).join(format!("recovered-{i}")).join(ID);
            assert_eq!(managed(&backup, ID).unwrap().creator, creator);
        }
    }

    #[test]
    fn linked_mods_keep_staging_replacements_and_recovery_on_the_install_volume() {
        let d = Data::new("linked-mods");
        let data = &d.0;
        let peer = Data::new("shared-library");
        let away = peer.put("mods");
        let link = data.join("mods");
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([&link, &away])
                .output()
                .unwrap()
                .status
                .success()
        );
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(&away, &link).unwrap();

        let mut lib = Library::open(data);
        lib.add(data, d.zip("Alex"));
        wait(&mut lib, data);
        let installed = away.join("fighters").join(ID);
        assert_eq!(managed(&installed, ID).unwrap().creator, "Alex");
        lib.add(data, d.zip("Sam"));
        wait(&mut lib, data);
        let stage = lib.pending.as_ref().unwrap().stage.canonicalize().unwrap();
        assert_eq!(stage.parent().and_then(Path::parent), Some(away.canonicalize().unwrap().as_path()));
        // The second profile must leave the pending install alone. Its own settings
        // stay writable while the first profile holds the library writer.
        let mut other = Library::open(&peer.0);
        assert!(stage.exists());
        let profile = writer(data).unwrap();
        let shared = library_writer(data).unwrap();
        other.apply(&peer.0, FighterAction::Master).unwrap();
        assert!(Settings::load(&peer.0).unwrap().on);
        assert!(!Settings::load(data).unwrap().on);
        assert!(other.apply(&peer.0, FighterAction::Remove(ID.into())).is_err());
        assert_eq!(managed(&installed, ID).unwrap().creator, "Alex");
        drop((profile, shared, other));
        lib.change(data, FighterAction::Confirm);
        wait(&mut lib, data);
        assert_eq!(managed(&installed, ID).unwrap().creator, "Sam");
        drop(lib);

        let backup = away.join(".fighter-install").join(format!("old-{ID}"));
        fs::rename(&installed, &backup).unwrap();
        let shared = library_writer(&peer.0).unwrap();
        drop(Library::open(data));
        assert!(backup.exists() && !installed.exists());
        drop(shared);
        drop(Library::open(data));
        assert_eq!(managed(&installed, ID).unwrap().creator, "Sam");
        assert!(!backup.exists());
        fs::remove_dir(&link).or_else(|_| fs::remove_file(&link)).unwrap();
    }

    #[test]
    fn legacy_recovery_across_volumes_validates_the_copy_before_publication() {
        let d = Data::new("legacy-cross-volume");
        let data = &d.0;
        let old = d.package(&format!("{OLD_SCRATCH}/old-{ID}"), ID, "Saved");
        let dest = data.join(crate::launcher::folders::FIGHTERS).join(ID);
        let retry = || restore(data, &old, ID, |_, _| Err(std::io::ErrorKind::CrossesDevices.into()));
        let manifest = old.join("fighter.toml");
        let valid = fs::read_to_string(&manifest).unwrap();
        // The manifest reads, but a required moves file is missing.
        fs::write(&manifest, format!("{valid}moves=true\n")).unwrap();
        assert!(managed(&old, ID).is_ok());
        assert!(retry().is_err());
        assert!(old.is_dir() && !dest.exists());
        fs::write(&manifest, valid).unwrap();
        retry().unwrap();
        let saved = data.join(OLD_SCRATCH).join("recovered-1").join(ID);
        assert!(!old.exists());
        for path in [dest, saved] {
            assert_eq!(managed(&path, ID).unwrap().creator, "Saved");
            assert!(path.join("kept.txt").is_file());
        }
        assert!(fs::read_dir(data.join(SCRATCH)).unwrap().next().is_none());
    }

    #[test]
    fn recovery_keeps_both_generations_of_the_same_fighter() {
        let d = Data::new("recover-both");
        d.package(&format!("{SCRATCH}/old-{ID}"), ID, "Recent");
        d.package(&format!("{OLD_SCRATCH}/old-{ID}"), ID, "Earlier");
        let library = d.0.join(crate::launcher::folders::FIGHTERS);
        let earlier = d.0.join(OLD_SCRATCH).join("recovered-1").join(ID);
        for _ in 0..2 {
            drop(Library::open(&d.0));
            assert_eq!(managed(&library.join(ID), ID).unwrap().creator, "Recent");
            assert_eq!(managed(&earlier, ID).unwrap().creator, "Earlier");
            assert_eq!(list(&library).unwrap().0.len(), 1);
        }
    }

    #[test]
    fn recovery_preserves_a_backup_beside_an_unrelated_destination_or_manual_copy() {
        for kind in ["file", "wrong-id", "manual"] {
            let d = Data::new(&format!("recover-{kind}"));
            d.package(&format!("{SCRATCH}/old-{ID}"), ID, "Saved");
            let library = d.0.join(crate::launcher::folders::FIGHTERS);
            fs::create_dir_all(&library).unwrap();
            let dest = library.join(ID);
            let other = "mod.test.other";
            match kind {
                "file" => fs::write(&dest, b"keep").unwrap(),
                "wrong-id" => {
                    d.package(&format!("mods/fighters/{ID}"), other, "Other");
                }
                _ => {
                    d.package("mods/fighters/custom", ID, "Manual");
                }
            }
            let backup = d.0.join(SCRATCH).join("recovered-1").join(ID);
            for _ in 0..2 {
                drop(Library::open(&d.0));
                assert_eq!(managed(&backup, ID).unwrap().creator, "Saved");
                match kind {
                    "file" => assert_eq!(fs::read(&dest).unwrap(), b"keep"),
                    "wrong-id" => assert_eq!(managed(&dest, other).unwrap().creator, "Other"),
                    _ => {
                        assert!(!dest.exists());
                        assert_eq!(managed(&library.join("custom"), ID).unwrap().creator, "Manual");
                        assert_eq!(list(&library).unwrap().0.len(), 1);
                    }
                }
            }
        }
    }

    #[test]
    fn a_start_clears_what_a_crash_left() {
        let d = Data::new("recover");
        let data = d.0.as_path();
        let scratch = data.join(SCRATCH);
        let (lost, kept) = ("mod.test.lost", "mod.test.kept");
        d.package(&format!("{OLD_SCRATCH}/old-mod.test.legacy"), "mod.test.legacy", "Legacy");
        let outside = d.put("outside");
        let leave = || {
            d.put(&format!("{SCRATCH}/pending-1"));
            d.package(&format!("{SCRATCH}/old-{lost}"), lost, "Lost");
            d.package(&format!("{SCRATCH}/old-{kept}"), kept, "Saved");
        };
        leave();
        d.put(&format!("mods/fighters/{kept}"));
        for other in ["old-shaggy", "notes"] {
            d.put(&format!("{SCRATCH}/{other}"));
        }
        let link = scratch.join("pending-link");
        #[cfg(windows)]
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &outside])
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&outside, &link).is_ok();
        assert!(linked);

        let first = Library::open(data);
        assert!(data.join(crate::launcher::folders::FIGHTERS).join("mod.test.legacy/kept.txt").is_file());
        assert_eq!(
            fs::read_to_string(data.join(crate::launcher::folders::FIGHTERS).join(lost).join("kept.txt")).unwrap(),
            format!("{SCRATCH}/old-{lost}")
        );
        assert_eq!(
            fs::read_to_string(data.join(crate::launcher::folders::FIGHTERS).join(kept).join("kept.txt")).unwrap(),
            format!("mods/fighters/{kept}")
        );
        for gone in ["pending-1".to_owned(), format!("old-{lost}"), format!("old-{kept}")] {
            assert!(!scratch.join(gone).exists());
        }
        assert_eq!(managed(&scratch.join("recovered-1").join(kept), kept).unwrap().creator, "Saved");
        assert!(scratch.join("notes").exists() && scratch.join("old-shaggy").exists());
        assert!(outside.join("kept.txt").exists() && fs::symlink_metadata(&link).is_ok());

        // another launcher runs: nothing of it is touched, until it has closed
        leave();
        let second = Library::open(data);
        assert!(scratch.join("pending-1").exists());
        drop((first, second));
        drop(Library::open(data));
        assert!(!scratch.join("pending-1").exists());
        fs::remove_dir(&link).or_else(|_| fs::remove_file(&link)).unwrap();
    }

    #[test]
    fn a_blocked_mods_folder_does_not_block_settings_or_repair() {
        let d = Data::new("blocked-mods");
        let data = &d.0;
        fs::write(data.join("mods"), b"unavailable").unwrap();
        Settings { on: true, enabled: BTreeSet::from([ID.to_owned()]) }.save(data).unwrap();
        let mut lib = Library::open(data);
        lib.refresh(data);
        wait(&mut lib, data);
        assert!(lib.view.rows.iter().any(|r| r.id == ID && r.version == 0 && r.on));
        lib.change(data, FighterAction::Toggle(ID.into()));
        assert!(Settings::load(data).unwrap().enabled.is_empty());
        lib.change(data, FighterAction::Master);
        assert!(!Settings::load(data).unwrap().on);
        fs::write(data.join("fighters.json"), b"broken").unwrap();
        assert!(matches!(Settings::load(data), Err(note) if note == words::DAMAGED));
        assert!(take_recovery(data));
        assert_eq!(fs::read(data.join("fighters.bad.json")).unwrap(), b"broken");
        assert!(!Settings::load(data).unwrap().on);
        assert_eq!(fs::read(data.join("mods")).unwrap(), b"unavailable");
    }

    #[test]
    fn concurrent_game_reads_keep_the_damaged_list_and_report_one_reset() {
        let d = Data::new("game-settings");
        let data = d.0.as_path();
        let file = data.join("fighters.json");
        fs::write(&file, b"broken").unwrap();
        fs::write(data.join("fighters.bad.json"), b"previous").unwrap();
        let busy = writer(data).unwrap();
        assert!(Settings::load(data).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"broken");
        assert!(!take_recovery(data));
        drop(busy);
        let attempts = std::thread::scope(|scope| {
            let other = scope.spawn(|| Settings::load(data));
            [Settings::load(data), other.join().unwrap()]
        });
        assert_eq!(attempts.iter().filter(|r| matches!(r, Err(note) if note == words::DAMAGED)).count(), 1);
        assert_eq!(fs::read(data.join("fighters.bad.json")).unwrap(), b"previous");
        assert_eq!(fs::read(data.join("fighters.bad.2.json")).unwrap(), b"broken");
        let restored = Settings::load(data).unwrap();
        assert!(!restored.on && restored.enabled.is_empty());
        assert!(!take_recovery(&data.join("other-profile")));
        assert!(take_recovery(data));
        assert!(!take_recovery(data));
    }

    #[test]
    fn an_id_the_launcher_cannot_turn_off_is_kept_in_the_backup() {
        let d = Data::new("invalid-id");
        let data = d.0.as_path();
        let list = br#"{"on":true,"enabled":["mod.test.valid","bad-id"]}"#;
        fs::write(data.join("fighters.json"), list).unwrap();
        assert!(matches!(Settings::load(data), Err(note) if note == words::DAMAGED));
        assert_eq!(fs::read(data.join("fighters.bad.json")).unwrap(), list);
        assert!(take_recovery(data));
        let settings = Settings::load(data).unwrap();
        assert!(!settings.on && settings.enabled.is_empty());
    }

    #[test]
    fn a_failed_backup_does_not_discard_or_report_a_reset() {
        let d = Data::new("failed-backup");
        let data = d.0.as_path();
        fs::write(data.join("fighters.json"), b"broken").unwrap();
        fs::create_dir(data.join("fighters.bad.json")).unwrap();
        assert!(Settings::load(data).is_err());
        assert_eq!(fs::read(data.join("fighters.json")).unwrap(), b"broken");
        assert!(!take_recovery(data));
    }

    #[test]
    fn a_damaged_setting_is_kept_aside() {
        let d = Data::new("settings");
        let data = d.0.as_path();
        fs::write(data.join("fighters.json"), b"{\"on\":tru").unwrap();
        let mut lib = Library::open(data);
        lib.refresh(data);
        assert_eq!(lib.view.note, words::DAMAGED);
        wait(&mut lib, data);
        assert_eq!(lib.view.note, words::DAMAGED);
        lib.change(data, FighterAction::Master);
        assert!(lib.view.on);
        assert_eq!(fs::read(data.join("fighters.bad.json")).unwrap(), b"{\"on\":tru");
    }
}
