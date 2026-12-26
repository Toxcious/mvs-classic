//! (the port's own) The launcher's mods: the mods folder (`<data>/mods/cosmetics`) and its list (`<data>/mods.json`), kept in
//! line with the folder by a periodic check, the switches and the order the Mods page changes, and the files a
//! player adds (a `.pak`, or a `.zip` whose `.pak` and `.sig` files are taken out), copied on a thread of their own.
//! The layer itself is the mod import's (`mvs_import::mods`, run by the worker's `mods` op): this module says which
//! paks it gets.
//!
//! Every file here is the player's, read as untrusted: a zip or a pak that does not read is a note, never a panic.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Instant, SystemTime};

use super::folders;
use mvs_pak::mods::{ModList, ModReport, display_name, mod_paks, scan};
use mvs_release::zip;
use mvs_ui::launcher::mods::{Applied, ModFile, ModsView, on_count, rows};
use mvs_ui::launcher::{Note, Tone, words as w};

/// The folder is looked at this often, s.
const SCAN_EVERY: f64 = 0.5;
/// A `.pak` added (copied, or taken out of a zip) is at most this large, and a zip's mod files together at most
/// `ZIP_MOST`. The bounds are this port's choice: the largest of the user's test mods is 6.4 MB, and a fighter's
/// whole look with its sounds stays well under 1 GB.
const PAK_MOST: u64 = 2 << 30;
const ZIP_MOST: u64 = 4 << 30;
/// The files of a zip left in it that a note names, at most.
const LEFT_NAMED: usize = 8;

/// One file's facts as last seen: its size and time, which a change of tells the layer to be built again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    file: String,
    bytes: u64,
    modified: Option<SystemTime>,
    relaunch: bool,
}

/// A pak as an apply took it: its path, size and time. Two lists equal: the layer was built from these files as they
/// are.
pub type Stamp = Vec<(PathBuf, u64, Option<SystemTime>)>;

/// The stamp of `paks` as they are now.
pub fn stamp(paks: &[PathBuf]) -> Stamp {
    paks.iter()
        .map(|p| {
            let meta = std::fs::metadata(p).ok();
            (p.clone(), meta.as_ref().map_or(0, std::fs::Metadata::len), meta.and_then(|m| m.modified().ok()))
        })
        .collect()
}

/// The mods folder and its list.
#[derive(Debug)]
pub struct Mods {
    dir: PathBuf,
    file: PathBuf,
    pub list: ModList,
    seen: Vec<Seen>,
    /// The folders inside the mods folder's folders that hold a `.pak` (too deep to be listed).
    deep: Vec<String>,
    report: Option<ModReport>,
    /// What the last add did, and a list that could not be saved.
    notes: Vec<Note>,
    /// The list's or the files' changes so far, and the count the last state answer was asked at: the layer's state
    /// is not known for the changes after it.
    changes: u64,
    answered: u64,
    /// The last apply failed: why.
    pub failed: Option<String>,
    migration: Vec<Note>,
    /// Saved keys awaiting a successful move or resolution of a duplicate.
    conflicts: Vec<String>,
    last_scan: Option<Instant>,
    /// Current copy and its transient progress line. Completed notes stay visible meanwhile.
    adding: Option<(Receiver<Vec<Note>>, Note)>,
}

/// The `.pak` files of the mods folder and of the folders in it (`Folder/Name.pak`), and the folders one deeper that
/// hold a `.pak`.
fn look(dir: &Path) -> (Vec<Seen>, Vec<String>) {
    let mut seen = Vec::new();
    let mut deep = Vec::new();
    let is_pak = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"));
    let paks = |d: &Path, prefix: &str, seen: &mut Vec<Seen>| -> Vec<(String, PathBuf)> {
        let mut folders = Vec::new();
        let Ok(rd) = std::fs::read_dir(d) else { return folders };
        for ent in rd.flatten() {
            let path = ent.path();
            let Ok(name) = ent.file_name().into_string() else { continue };
            let Ok(meta) = ent.metadata() else { continue };
            if meta.is_dir() {
                folders.push((name, path));
            } else if is_pak(&path) {
                let relaunch = ["utoc", "ucas"].iter().any(|ext| path.with_extension(ext).is_file());
                let file = format!("{prefix}{name}");
                seen.push(Seen { file, bytes: meta.len(), modified: meta.modified().ok(), relaunch });
            }
        }
        folders
    };
    for (folder, path) in paks(dir, "", &mut seen) {
        for (inner, ipath) in paks(&path, &format!("{folder}/"), &mut seen) {
            let holds = std::fs::read_dir(&ipath).is_ok_and(|rd| rd.flatten().any(|e| is_pak(&e.path())));
            if holds {
                deep.push(format!("{folder}/{inner}"));
            }
        }
    }
    seen.sort_by_key(|s| s.file.to_lowercase());
    deep.sort_by_key(|n| n.to_lowercase());
    (seen, deep)
}

/// A file's name as the player gave it (the path's last part).
fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Classify drops independently of the visible tab. Wait for the previous install or
/// replacement prompt so a second archive cannot bypass the fighter checker.
#[cfg(feature = "custom-fighters")]
#[derive(Default)]
pub(super) struct Drops {
    queue: std::collections::VecDeque<std::vec::IntoIter<PathBuf>>,
    worker: Option<Receiver<Picked>>,
    /// At least one cosmetic from the current drop already has notes.
    append: bool,
}

#[cfg(feature = "custom-fighters")]
impl Drops {
    pub fn queue(&mut self, files: Vec<PathBuf>) {
        self.queue.push_back(files.into_iter());
    }

    pub fn busy(&self) -> bool {
        self.worker.is_some() || !self.queue.is_empty()
    }

    pub fn poll(
        &mut self,
        data: &Path,
        ui: &mut mvs_ui::launcher::LauncherUi,
        fighters: &mut crate::packages::install::Library,
        mods: &mut Mods,
    ) {
        if let Some(cosmetic) = self.advance(data, fighters, mods) {
            ui.set_cosmetic_tab(cosmetic);
            if ui.mods_open() {
                ui.open_mods(true);
            }
        }
    }

    /// Start one file at a time, returning its tab when its type is known.
    fn advance(
        &mut self,
        data: &Path,
        fighters: &mut crate::packages::install::Library,
        mods: &mut Mods,
    ) -> Option<bool> {
        if mods.adding() || fighters.view.checking || fighters.view.replace.is_some() {
            return None;
        }
        if let Some(rx) = &self.worker {
            let item = match rx.try_recv() {
                Ok(item) => item,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    return None;
                }
            };
            self.worker = None;
            let cosmetic = matches!(item, Picked::Cosmetic(_));
            match item {
                Picked::Fighter(path) => fighters.add(data, path),
                Picked::Cosmetic(file) if self.append => mods.append(&[file]),
                Picked::Cosmetic(file) => {
                    mods.add(&[file]);
                    self.append = true;
                }
            }
            return Some(cosmetic);
        }
        if let Some(drop) = self.queue.front_mut() {
            if let Some(file) = drop.next() {
                let (tx, rx) = channel();
                self.worker = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(classify(file));
                });
            } else {
                self.queue.pop_front();
                self.append = false;
            }
        }
        None
    }
}

#[cfg(feature = "custom-fighters")]
#[derive(Debug, PartialEq, Eq)]
enum Picked {
    Fighter(PathBuf),
    Cosmetic(PathBuf),
}

/// Read only the ZIP directory on a worker. Installation still goes through the full package checks.
#[cfg(feature = "custom-fighters")]
fn classify(path: PathBuf) -> Picked {
    if path.is_dir() && path.join("fighter.toml").is_file() {
        return Picked::Fighter(path);
    }
    if path.file_name().is_some_and(|f| f == "fighter.toml")
        && let Some(parent) = path.parent().filter(|p| p.file_name().is_some())
    {
        return Picked::Fighter(parent.to_owned());
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        && zip::entries(&path)
            .is_ok_and(|entries| entries.iter().any(|e| e.name.rsplit(['/', '\\']).next() == Some("fighter.toml")))
    {
        return Picked::Fighter(path);
    }
    Picked::Cosmetic(path)
}

/// Keep removed files outside the scanned folder. A fresh directory avoids replacing an earlier backup.
fn retire(dir: &Path, file: &str) -> std::io::Result<()> {
    use std::{fs, io};
    let src = dir.join(file);
    let data = dir.parent().and_then(Path::parent).ok_or(io::ErrorKind::InvalidInput)?.canonicalize()?;
    let root = dir.canonicalize()?;
    let mods = data.join("mods").canonicalize()?;
    let name = src.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    if root.parent() != Some(&mods)
        || !root.file_name().is_some_and(|n| n.eq_ignore_ascii_case("cosmetics"))
        || !src.canonicalize()?.starts_with(&root)
        || !src.symlink_metadata()?.is_file()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let backup = data.join("removed-mods");
    fs::create_dir_all(&backup)?;
    if backup.canonicalize()? != backup {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for i in 1..=10000 {
        let dest = backup.join(i.to_string());
        match fs::create_dir(&dest) {
            Ok(()) => {
                let to = dest.join(name);
                return match fs::rename(&src, &to) {
                    // (the mods folder may be a link to another drive)
                    Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                        fs::copy(&src, &to).and_then(|_| fs::remove_file(&src))
                    }
                    moved => moved,
                };
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl Mods {
    pub fn adding(&self) -> bool {
        self.adding.is_some()
    }

    pub fn remove(&mut self, file: &str) {
        if self.adding() || !self.seen.iter().any(|e| e.file == file) || self.conflicts.iter().any(|key| key == file) {
            return;
        }
        self.notes.clear();
        if retire(&self.dir, file).is_err() {
            self.notes.push(Note::new(w::REMOVE_FAILED, Tone::Bad));
        }
        self.rescan();
    }

    /// The mods of the data folder `data`: its list read (none: every mod on), the folder looked at.
    pub fn new(data: &Path) -> Mods {
        let file = data.join("mods.json");
        let dir = data.join(folders::COSMETICS);
        let list = ModList::load(&file);
        let migration = folders::migrate(data, &list);
        let mut m = Mods {
            dir,
            list,
            file,
            seen: Vec::new(),
            deep: Vec::new(),
            report: None,
            notes: Vec::new(),
            changes: 0,
            answered: 0,
            failed: None,
            migration,
            conflicts: Vec::new(),
            last_scan: None,
            adding: None,
        };
        m.rescan();
        m.answered = m.changes;
        m
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The count of changes so far, for a state ask to name.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// A state answer asked at the count `at` came in: the changes up to it are known to the layer's state.
    pub fn answered(&mut self, at: u64) {
        self.answered = self.answered.max(at);
    }

    /// The list or a file changed since the state the launcher holds was asked.
    pub fn dirty(&self) -> bool {
        self.changes != self.answered
    }

    fn changed(&mut self) {
        self.changes += 1;
    }

    /// Before scanning drops a legacy cosmetics/name.pak key, carry its switch to the one
    /// remaining file. A player can also resolve a conflict while the launcher is open.
    fn reconcile(&mut self, old: &Path) -> bool {
        let list = &mut self.list.mods;
        let mut changed = false;
        for i in 0..list.len() {
            if self.last_scan.is_some() && !self.conflicts.contains(&list[i].file) {
                continue;
            }
            let Some(name) = folders::cosmetic_name(&list[i].file) else { continue };
            if !self.dir.join(name).is_file() || self.dir.join(&list[i].file).exists() || old.join(name).is_file() {
                continue;
            }
            if let Some(other) = list.iter().position(|m| m.file.eq_ignore_ascii_case(name)) {
                // Either key may be stale. Keep it off if either was off.
                if !list[i].on && list[other].on {
                    list[other].on = false;
                    changed = true;
                }
            } else {
                list[i].file = name.to_owned();
                changed = true;
            }
        }
        changed
    }

    /// The folder looked at again: the list brought in line (saved when it changed), a file of another size or
    /// time marks the layer as to build. True when something changed.
    pub fn rescan(&mut self) -> bool {
        let (seen, deep) = look(&self.dir);
        // A mod the migration could not move yet keeps its place and switch for the next start.
        let old = self.dir.parent().map(Path::to_path_buf).unwrap_or_default();
        let waits = |file: &str| {
            mvs_pak::mods::plain_name(file)
                && old.join(file).is_file()
                // For cosmetics/name.pak the old path is also the new loose pak's path.
                && folders::cosmetic_name(file).is_none_or(|name| old.join(name).is_file())
        };
        let mut changed = self.reconcile(&old);
        self.last_scan = Some(Instant::now());
        changed |= scan(&self.dir, &mut self.list, waits);
        // The list matches names ignoring case. A previous move may have changed a folder's
        // spelling (Fighters to fighters), which matters when opening a file on Linux.
        for entry in &mut self.list.mods {
            if let Some(found) = seen.iter().find(|s| s.file.eq_ignore_ascii_case(&entry.file))
                && found.file != entry.file
                && !self.dir.join(&entry.file).is_file()
                && !waits(&entry.file)
            {
                entry.file.clone_from(&found.file);
                changed = true;
            }
        }
        if changed {
            self.save();
        }
        let conflicts = if self.migration.is_empty() {
            Vec::new()
        } else {
            self.list.mods.iter().filter(|m| waits(&m.file)).map(|m| m.file.clone()).collect()
        };
        if conflicts != self.conflicts {
            self.conflicts = conflicts;
            changed = true;
        }
        if seen != self.seen {
            changed = true;
        }
        if changed {
            self.changed();
        }
        self.seen = seen;
        self.deep = deep;
        changed
    }

    /// The periodic check, and an add that ended; true when the list or a file changed.
    pub fn poll(&mut self) -> bool {
        let mut done = false;
        if let Some((rx, _)) = &self.adding {
            match rx.try_recv() {
                Ok(notes) => {
                    self.notes.extend(notes);
                    done = true;
                }
                Err(TryRecvError::Disconnected) => done = true,
                Err(TryRecvError::Empty) => {}
            }
        }
        if done {
            self.adding = None;
            return self.rescan();
        }
        if self.last_scan.is_none_or(|t| t.elapsed().as_secs_f64() >= SCAN_EVERY) {
            return self.rescan();
        }
        false
    }

    fn save(&mut self) {
        self.notes.retain(|n| n.tone != Tone::Bad || !n.text.starts_with(&w::mods_not_saved("")));
        if let Err(e) = self.list.save(&self.file) {
            self.notes.push(Note::new(w::mods_not_saved(&e.to_string()), Tone::Bad));
        }
    }

    /// The report of the layer in `store`, read again (after an apply).
    pub fn read_report(&mut self, store: &Path) {
        self.report = mvs_import::mods::read_report(store);
    }

    /// The "Use mods" switch set.
    pub fn set_use(&mut self, on: bool) {
        if self.list.use_mods != on {
            self.list.use_mods = on;
            self.changed();
            self.save();
        }
    }

    pub fn toggle_use(&mut self) {
        self.set_use(!self.list.use_mods);
    }

    pub fn toggle(&mut self, file: &str) {
        if let Some(e) = self.list.mods.iter_mut().find(|m| m.file == file) {
            e.on = !e.on;
            self.changed();
            self.save();
        }
    }

    /// Keep disputed files in the saved list. Only show and apply the ones with a known owner.
    fn visible(&self) -> Cow<'_, ModList> {
        if self.conflicts.is_empty() {
            return Cow::Borrowed(&self.list);
        }
        let mut list = self.list.clone();
        list.mods.retain(|m| !self.conflicts.contains(&m.file));
        Cow::Owned(list)
    }

    /// A drag counts only visible rows. Leave the other switches in their saved slots.
    pub fn move_to(&mut self, file: &str, to: usize) {
        let mut visible = self.visible().into_owned().mods;
        let Some(from) = visible.iter().position(|m| m.file == file) else { return };
        let to = to.min(visible.len() - 1);
        if from == to {
            return;
        }
        let e = visible.remove(from);
        visible.insert(to, e);
        let slots = self.list.mods.iter_mut().filter(|m| !self.conflicts.contains(&m.file));
        for (slot, entry) in slots.zip(visible) {
            *slot = entry;
        }
        self.changed();
        self.save();
    }

    /// The paks the layer is built from now (lowest priority first), and their mods' names.
    pub fn paks(&self) -> (Vec<PathBuf>, Vec<String>) {
        let paks: Vec<_> = mod_paks(&self.dir, &self.visible()).into_iter().filter(|p| p.is_file()).collect();
        let names = paks.iter().map(|p| display_name(&file_name(p))).collect();
        (paks, names)
    }

    /// The files `paths` added to the mods folder (made when missing) on a thread of their own: a `.pak` copied in,
    /// a `.zip`'s `.pak` and `.sig` files taken out; a note says it goes on, the notes of each say what it did when
    /// it is done (`poll`). Not while another add goes on.
    pub fn add(&mut self, paths: &[PathBuf]) {
        if self.adding.is_some() {
            return;
        }
        self.notes.clear();
        self.append(paths);
    }

    /// Continue the same drop without losing the previous files' results.
    fn append(&mut self, paths: &[PathBuf]) {
        let names: Vec<String> = paths.iter().map(|p| file_name(p)).collect();
        let progress = Note::new(w::mods_adding(&names), Tone::Plain);
        let (dir, paths) = (self.dir.clone(), paths.to_vec());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(add_files(&dir, &paths));
        });
        self.adding = Some((rx, progress));
    }

    /// Waits for the add going on and takes it in (tests).
    #[cfg(test)]
    fn finish_add(&mut self) {
        if let Some((rx, _)) = self.adding.take() {
            self.notes.extend(rx.recv().unwrap_or_default());
            self.rescan();
        }
    }

    /// The page's view: `stale` the layer's state answer (the state op's `mods_stale`), `applying` a mods run going
    /// on.
    pub fn view(&self, stale: bool, applying: bool) -> ModsView {
        let files: Vec<ModFile> =
            self.seen.iter().map(|s| ModFile { file: s.file.clone(), bytes: s.bytes, relaunch: s.relaunch }).collect();
        let applied = if applying {
            Applied::Applying
        } else if let Some(why) = &self.failed {
            Applied::Failed(why.clone())
        } else if stale || self.dirty() {
            Applied::Pending
        } else {
            Applied::Current
        };
        let mut notes = self.migration.clone();
        notes.extend(self.notes.iter().cloned());
        if let Some((_, progress)) = &self.adding {
            notes.push(progress.clone());
        }
        for n in &self.deep {
            notes.push(Note::new(w::deep_pak(n), Tone::Warn));
        }
        let visible = self.visible();
        ModsView {
            use_mods: self.list.use_mods,
            folder: self.dir.display().to_string(),
            rows: rows(&visible, &files, self.report.as_ref()),
            applied,
            notes,
            on: on_count(&visible),
        }
    }
}

/// The files `paths` added to the mods folder `dir`; the notes of what each did.
fn add_files(dir: &Path, paths: &[PathBuf]) -> Vec<Note> {
    if let Err(e) = std::fs::create_dir_all(dir) {
        return vec![Note::new(w::mod_not_added(&dir.display().to_string(), &e.to_string()), Tone::Bad)];
    }
    let mut notes = Vec::new();
    for p in paths {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        notes.extend(match ext.as_str() {
            "pak" => add_pak(dir, p),
            "zip" => add_zip(dir, p),
            _ => vec![Note::new(w::not_a_mod(&file_name(p)), Tone::Warn)],
        });
    }
    notes
}

/// A `.pak` copied into the folder (through a `.part` file, so the folder's look never takes half a file), at most
/// `PAK_MOST` bytes.
fn add_pak(dir: &Path, p: &Path) -> Vec<Note> {
    let name = file_name(p);
    let to = dir.join(&name);
    if same_file(p, &to) {
        return Vec::new();
    }
    match std::fs::metadata(p) {
        Ok(m) if m.len() > PAK_MOST => return vec![Note::new(w::pak_too_large(&name, &w::size(m.len())), Tone::Bad)],
        Ok(_) => {}
        Err(e) => return vec![Note::new(w::mod_not_added(&name, &e.to_string()), Tone::Bad)],
    }
    let had = to.exists();
    let part = dir.join(format!("{name}.part"));
    match std::fs::copy(p, &part).and_then(|_| replace(&part, &to)) {
        Ok(()) => {
            // (its .sig beside it, when there is one: the beta's own paks carry one; a mod does not need it)
            let sig = p.with_extension("sig");
            if sig.is_file() {
                let _ = std::fs::copy(&sig, to.with_extension("sig"));
            }
            let said = if had { w::mod_replaced(&display_name(&name)) } else { w::mod_added(&display_name(&name)) };
            vec![Note::new(said, Tone::Ok)]
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            vec![Note::new(w::mod_not_added(&name, &e.to_string()), Tone::Bad)]
        }
    }
}

/// A zip's `.pak` and `.sig` files taken out into the folder (by their own names, the zip's folders dropped), their
/// sizes checked against the zip's directory before any is unpacked and again while each inflates; a zip with two of
/// one name is refused whole; the rest of the zip named as left.
fn add_zip(dir: &Path, z: &Path) -> Vec<Note> {
    let zip_name = file_name(z);
    let entries = match zip::entries(z) {
        Ok(e) => e,
        Err(e) => return vec![Note::new(w::mod_not_added(&zip_name, &e), Tone::Bad)],
    };
    let mut take: Vec<(usize, String, u64)> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    let mut notes = Vec::new();
    for e in entries {
        let last = e.name.rsplit(['/', '\\']).next().unwrap_or(&e.name).to_string();
        let ext = Path::new(&last).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        // (a name the zip could not unpack safely is left: zip::parts refuses `..`, drives and the like)
        let safe = zip::parts(&e.name).is_ok() && !last.is_empty();
        if !safe || !(ext == "pak" || ext == "sig") {
            left.push(e.name);
        } else if take.iter().any(|(_, l, _)| l.eq_ignore_ascii_case(&last)) {
            // (two entries that would land on one file: which one is the mod is not known)
            return vec![Note::new(w::zip_twins(&zip_name, &last), Tone::Bad)];
        } else if e.size > PAK_MOST {
            notes.push(Note::new(w::zip_too_large(&last, &w::size(e.size)), Tone::Bad));
        } else {
            take.push((e.index, last, e.size));
        }
    }
    if !take.iter().any(|(_, l, _)| l.to_lowercase().ends_with(".pak")) {
        // A dropped fighter archive needs an explicit install through the package checker.
        #[cfg(feature = "custom-fighters")]
        if left.iter().any(|name| Path::new(name).file_name().is_some_and(|f| f == "fighter.toml")) {
            return vec![Note::new(w::fighters::WRONG_ZIP, Tone::Warn)];
        }
        notes.push(Note::new(w::zip_no_pak(&zip_name), Tone::Warn));
        return notes;
    }
    let total: u64 = take.iter().map(|t| t.2).sum();
    if total > ZIP_MOST {
        notes.push(Note::new(w::zip_total_too_large(&zip_name, &w::size(total)), Tone::Bad));
        return notes;
    }
    for (index, last, size) in &take {
        let to = dir.join(last);
        let had = to.exists();
        let part = dir.join(format!("{last}.part"));
        let done = std::fs::File::create(&part)
            .map_err(|e| e.to_string())
            .and_then(|mut f| zip::extract_entry(z, *index, *size, &mut f))
            .and_then(|()| replace(&part, &to).map_err(|e| e.to_string()));
        match done {
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                notes.push(Note::new(w::mod_not_added(last, &e), Tone::Bad));
            }
            Ok(()) if last.to_lowercase().ends_with(".pak") => {
                let n = display_name(last);
                notes.push(Note::new(if had { w::mod_replaced(&n) } else { w::mod_added(&n) }, Tone::Ok));
            }
            Ok(()) => {}
        }
    }
    if !left.is_empty() {
        let mut named: Vec<String> = left.iter().take(LEFT_NAMED).cloned().collect();
        if left.len() > LEFT_NAMED {
            named.push("\u{2026}".into());
        }
        notes.push(Note::new(w::zip_left(&named), Tone::Plain));
    }
    notes
}

/// Whether two paths name one file (a pak added from the mods folder itself).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// `part` renamed over `to` (a file there replaced in one step); when that fails the old file stays.
fn replace(part: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(part, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mvs-launcher-mods-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A zip of stored entries (no compression), each its name and bytes.
    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let mut c = flate2::Crc::new();
            c.update(data);
            let crc = c.sum();
            let at = out.len() as u32;
            let n = name.len() as u16;
            let len = data.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&n.to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&at.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let (cd_at, cd_len, count) = (out.len() as u32, central.len() as u32, entries.len() as u16);
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// The folder's look adds a mod dropped in (on, last), and one in a folder of its own; the switches and the
    /// order are saved to mods.json and read back; a mod taken out of the folder leaves the list; a mod too deep is
    /// named.
    #[test]
    fn the_list_follows_the_folder_and_is_saved() {
        let data = temp("list");
        let mut m = Mods::new(&data);
        assert!(m.list.mods.is_empty() && m.view(false, false).applied == Applied::Current);
        std::fs::create_dir_all(m.dir().join("shrek/inner")).unwrap();
        std::fs::write(m.dir().join("Luffy_P.pak"), b"luffy").unwrap();
        std::fs::write(m.dir().join("Sonic_Pv3.5.pak"), b"sonic").unwrap();
        std::fs::write(m.dir().join("shrek/ShrekV2_P.pak"), b"shrek").unwrap();
        std::fs::write(m.dir().join("shrek/inner/deep.pak"), b"deep").unwrap();
        let at = m.changes();
        assert!(m.rescan());
        assert_eq!(m.list.mods.len(), 3);
        assert_eq!(m.view(false, false).applied, Applied::Pending);
        // a state asked before the change does not clear it; one asked after it does
        m.answered(at);
        assert!(m.dirty());
        m.answered(m.changes());
        assert!(!m.dirty() && m.view(false, false).applied == Applied::Current);
        m.toggle("Luffy_P.pak");
        assert!(m.dirty());
        m.move_to("Sonic_Pv3.5.pak", 0);
        let back = ModList::load(&data.join("mods.json"));
        assert_eq!(
            back.mods.iter().map(|e| (e.file.as_str(), e.on)).collect::<Vec<_>>(),
            [("Sonic_Pv3.5.pak", true), ("Luffy_P.pak", false), ("shrek/ShrekV2_P.pak", true)]
        );
        let (paks, names) = m.paks();
        assert_eq!(names, ["Sonic_Pv3.5", "ShrekV2"]);
        assert_eq!(paks[1], m.dir().join("shrek").join("ShrekV2_P.pak"));
        let v = m.view(false, false);
        assert_eq!(v.rows[2].name, "ShrekV2");
        assert!(v.notes.iter().any(|n| n.text == w::deep_pak("shrek/inner")));
        // a file changed in place changes its stamp
        let before = stamp(&paks);
        std::fs::write(&paks[0], b"sonic, newer").unwrap();
        assert_ne!(stamp(&paks), before);
        m.set_use(false);
        assert!(m.paks().0.is_empty() && m.view(false, false).on == 0);
        assert!(!ModList::load(&data.join("mods.json")).use_mods);
        std::fs::remove_file(m.dir().join("Luffy_P.pak")).unwrap();
        m.rescan();
        assert_eq!(m.view(false, false).rows.len(), 2);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn a_drop_keeps_every_cosmetic_result_until_the_next_drop_starts() {
        use std::fs;
        let data = temp("drop-notes");
        let mut mods = Mods::new(&data);
        let mut fighters = crate::packages::install::Library::default();
        let mut drops = Drops::default();
        fs::write(data.join("bad.zip"), b"broken").unwrap();
        fs::write(data.join("Voice.pak"), b"voice").unwrap();
        fs::write(data.join("Skin.pak"), b"skin").unwrap();
        drops.queue(vec![data.join("bad.zip"), data.join("missing.pak"), data.join("Voice.pak")]);
        drops.queue(vec![data.join("Skin.pak")]);
        let start = Instant::now();
        let mut started = 0;
        let mut first_done = false;
        while drops.busy() || mods.adding() {
            if let Some(cosmetic) = drops.advance(&data, &mut fighters, &mut mods) {
                assert!(cosmetic);
                started += 1;
                let notes = mods.view(false, false).notes;
                assert_eq!(notes.len(), if started == 4 { 1 } else { started });
                assert_eq!(notes.last().unwrap().tone, Tone::Plain);
            }
            mods.poll();
            if started == 3 && !mods.adding() {
                let notes = mods.view(false, false).notes;
                assert_eq!(notes.iter().map(|n| n.tone).collect::<Vec<_>>(), [Tone::Bad, Tone::Bad, Tone::Ok]);
                assert!(notes[0].text.contains("bad.zip") && notes[1].text.contains("missing.pak"));
                assert_eq!(notes[2].text, w::mod_added("Voice"));
                first_done = true;
            }
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(first_done);
        assert_eq!(started, 4);
        let notes = mods.view(false, false).notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].text, w::mod_added("Skin"));
        fs::remove_dir_all(data).unwrap();
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn single_drop_routes_both_categories_without_extracting() {
        let data = temp("pick");
        let archive = data.join("mod.ZIP");
        for name in ["fighter.toml", "example/fighter.toml", "example\\fighter.toml"] {
            std::fs::write(&archive, zip_of(&[(name, b"unvalidated")])).unwrap();
            assert_eq!(classify(archive.clone()), Picked::Fighter(archive.clone()));
        }
        std::fs::write(&archive, zip_of(&[("test.pak", b"cosmetic")])).unwrap();
        for path in [archive, data.join("test.pak"), data.join("other.toml")] {
            assert_eq!(classify(path.clone()), Picked::Cosmetic(path));
        }
        assert_eq!(classify(data.join("fighter.toml")), Picked::Fighter(data.clone()));
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_preserves_legacy_subfolders_named_after_the_new_categories() {
        use std::fs;
        let data = temp("reserved");
        for name in ["fighters", "cosmetics"] {
            let dir = data.join("mods").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{name}.pak")), b"old").unwrap();
        }
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"cosmetics/cosmetics.pak","on":false},{"file":"fighters/fighters.pak","on":true}]}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert_eq!(m.list.mods.len(), 2);
            assert!(!m.list.mods[0].on);
            assert_eq!(m.list.mods[0].file, "cosmetics.pak");
            assert_eq!(m.list.mods[1].file, "fighters/fighters.pak");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_preserves_load_order_settings_sidecars_and_conflicts() {
        use std::fs;
        let data = temp("migration");
        let root = data.join("mods");
        fs::create_dir_all(root.join("Skin")).unwrap();
        fs::create_dir_all(root.join("cosmetics")).unwrap();
        fs::write(root.join("Skin/look.pak"), b"skin").unwrap();
        fs::write(root.join("Skin/readme.txt"), b"info").unwrap();
        fs::write(root.join("voice.pak"), b"voice").unwrap();
        fs::write(root.join("voice.sig"), b"sig").unwrap();
        fs::write(root.join("keep.txt"), b"other").unwrap();
        fs::write(root.join("same.pak"), b"old").unwrap();
        fs::write(root.join("cosmetics/same.pak"), b"new").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"use_mods":false,"mods":[{"file":"voice.pak","on":false},{"file":"Skin/look.pak","on":true}]}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(!m.list.use_mods);
            assert!(!m.list.mods[0].on);
            assert_eq!(m.list.mods[0].file, "voice.pak");
            assert_eq!(m.list.mods[1].file, "Skin/look.pak");
            assert_eq!(m.list.mods.len(), 3);
            assert!(m.dir().join("Skin/readme.txt").is_file() && m.dir().join("voice.sig").is_file());
            assert!(root.join("keep.txt").is_file() && !root.join("voice.pak").exists());
            assert_eq!(fs::read(m.dir().join("same.pak")).unwrap(), b"new");
            assert_eq!(fs::read(root.join("same.pak")).unwrap(), b"old");
            assert_eq!(m.migration.len(), 1);
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_keeps_both_same_named_paks_with_their_own_switches_and_sidecars() {
        use std::fs;
        let data = temp("same-name");
        let root = data.join("mods");
        let to = root.join("cosmetics");
        fs::create_dir_all(&to).unwrap();
        for ext in ["pak", "sig", "utoc", "ucas"] {
            fs::write(root.join(format!("Skin.{ext}")), b"loose").unwrap();
            let stem = if cfg!(windows) && ext == "sig" { "SKIN" } else { "Skin" };
            fs::write(to.join(format!("{stem}.{ext}")), b"nested").unwrap();
        }
        fs::write(root.join("Voice.pak"), b"voice").unwrap();
        let file = data.join("mods.json");
        fs::write(
            &file,
            br#"{"mods":[{"file":"cosmetics/Skin.pak","on":false},{"file":"Voice.pak"},{"file":"Skin.pak"}]}"#,
        )
        .unwrap();
        let saved = ModList::load(&file);
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(m.migration.is_empty(), "{:?}", m.migration);
            assert_eq!(m.list, saved);
            assert_eq!(m.paks().0, [to.join("Voice.pak"), to.join("Skin.pak")]);
            for ext in ["pak", "sig", "utoc", "ucas"] {
                assert_eq!(fs::read(to.join(format!("Skin.{ext}"))).unwrap(), b"loose");
                assert_eq!(fs::read(to.join(format!("cosmetics/Skin.{ext}"))).unwrap(), b"nested");
            }
        }
        let mut m = Mods::new(&data);
        m.toggle("cosmetics/Skin.pak");
        m.toggle("Skin.pak");
        let mut m = Mods::new(&data);
        assert_eq!(m.paks().0, [to.join("cosmetics/Skin.pak"), to.join("Voice.pak")]);
        m.remove("cosmetics/Skin.pak");
        let m = Mods::new(&data);
        assert_eq!(m.list.mods.len(), 2);
        assert_eq!(m.paks().0, [to.join("Voice.pak")]);
        assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"loose");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_partial_separation_keeps_the_loose_sidecars_for_the_retry() {
        use std::fs;
        let data = temp("partial-move");
        let root = data.join("mods");
        let to = root.join("cosmetics");
        let nested = to.join("cosmetics");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("Skin.pak"), b"loose").unwrap();
        fs::write(root.join("Skin.sig"), b"loose sig").unwrap();
        fs::write(root.join("Skin.utoc"), b"loose utoc").unwrap();
        fs::write(to.join("Skin.pak"), b"nested").unwrap();
        // One sidecar already moved, another one still blocked.
        fs::write(nested.join("Skin.sig"), b"nested sig").unwrap();
        fs::write(to.join("Skin.ucas"), b"nested ucas").unwrap();
        fs::write(nested.join("Skin.ucas"), b"block").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"cosmetics/Skin.pak","on":false},{"file":"Skin.pak"}]}"#,
        )
        .unwrap();
        let m = Mods::new(&data);
        assert!(!m.migration.is_empty());
        assert!(m.paks().0.is_empty());
        assert_eq!(fs::read(root.join("Skin.sig")).unwrap(), b"loose sig");
        assert_eq!(fs::read(root.join("Skin.utoc")).unwrap(), b"loose utoc");
        assert_eq!(fs::read(nested.join("Skin.ucas")).unwrap(), b"block");
        fs::remove_file(nested.join("Skin.ucas")).unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(m.migration.is_empty(), "{:?}", m.migration);
            assert_eq!(m.paks().0, [to.join("Skin.pak")]);
            assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"loose");
            assert_eq!(fs::read(to.join("Skin.sig")).unwrap(), b"loose sig");
            assert_eq!(fs::read(to.join("Skin.utoc")).unwrap(), b"loose utoc");
            assert_eq!(fs::read(nested.join("Skin.pak")).unwrap(), b"nested");
            assert_eq!(fs::read(nested.join("Skin.sig")).unwrap(), b"nested sig");
            assert_eq!(fs::read(nested.join("Skin.ucas")).unwrap(), b"nested ucas");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn resolving_a_conflict_with_the_library_open_keeps_the_disabled_copy_off() {
        use std::fs;
        let data = temp("resolve-live");
        let root = data.join("mods");
        let to = root.join("cosmetics");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("cosmetics"), b"block").unwrap();
        fs::write(to.join("Skin.pak"), b"nested").unwrap();
        fs::write(root.join("Skin.pak"), b"loose").unwrap();
        fs::write(root.join("A.pak"), b"a").unwrap();
        fs::write(root.join("B.pak"), b"b").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"A.pak"},{"file":"cosmetics/Skin.pak","on":false},{"file":"B.pak"}]}"#,
        )
        .unwrap();
        let mut m = Mods::new(&data);
        let view = m.view(false, false);
        assert!(!view.notes.is_empty());
        assert_eq!(view.on, 2);
        assert_eq!(view.rows.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(), ["A.pak", "B.pak"]);
        assert_eq!(m.list.mods.len(), 4);
        m.move_to("B.pak", 0);
        assert_eq!(m.list.mods[1].file, "cosmetics/Skin.pak");
        let active = [to.join("B.pak"), to.join("A.pak")];
        assert_eq!(m.paks().0, active);
        fs::rename(root.join("Skin.pak"), data.join("loose.pak")).unwrap();
        assert!(m.rescan());
        for m in [m, Mods::new(&data)] {
            let view = m.view(false, false);
            assert_eq!(view.on, 2);
            assert_eq!(view.rows.len(), 3);
            assert!(!view.rows.iter().find(|r| r.file == "Skin.pak").unwrap().on);
            assert_eq!(m.paks().0, active);
        }
        assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"nested");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_never_guesses_which_copy_an_ambiguous_switch_belongs_to() {
        use std::fs;
        for old in [None, Some(true), Some(false)] {
            let data = temp("ambiguous");
            let root = data.join("mods");
            let to = root.join("cosmetics");
            fs::create_dir_all(&to).unwrap();
            fs::write(root.join("Skin.pak"), b"old").unwrap();
            fs::write(to.join("Skin.pak"), b"new").unwrap();
            if let Some(on) = old {
                fs::write(data.join("mods.json"), format!(r#"{{"mods":[{{"file":"Skin.pak","on":{on}}}]}}"#)).unwrap();
            }
            for _ in 0..2 {
                let mut m = Mods::new(&data);
                assert_eq!(m.migration.len(), 1);
                assert_eq!(m.list.mods.len(), 1);
                assert_eq!(m.list.mods[0].on, old.unwrap_or(true));
                assert!(m.paks().0.is_empty());
                m.remove("Skin.pak");
                assert_eq!(fs::read(root.join("Skin.pak")).unwrap(), b"old");
                assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"new");
            }
            fs::remove_dir_all(data).unwrap();
        }
    }

    #[test]
    fn migration_keeps_a_saved_subfolder_switch_when_the_loose_file_is_new() {
        use std::fs;
        let data = temp("nested-only");
        let root = data.join("mods");
        let to = root.join("cosmetics");
        fs::create_dir_all(&to).unwrap();
        fs::write(root.join("Skin.pak"), b"loose").unwrap();
        fs::write(to.join("Skin.pak"), b"nested").unwrap();
        fs::write(data.join("mods.json"), br#"{"mods":[{"file":"cosmetics/Skin.pak","on":false}]}"#).unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert_eq!(m.list.mods.len(), 2);
            assert!(!m.list.mods[0].on);
            assert_eq!(m.paks().0, [to.join("Skin.pak")]);
            assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"loose");
            assert_eq!(fs::read(to.join("cosmetics/Skin.pak")).unwrap(), b"nested");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_stale_key_does_not_reenable_a_disabled_pak() {
        use std::fs;
        let data = temp("stale-key");
        let to = data.join("mods/cosmetics");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("Skin.pak"), b"only").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"Skin.pak"},{"file":"cosmetics/Skin.pak","on":false}]}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert_eq!(m.list.mods.len(), 1);
            assert!(!m.list.mods[0].on);
            assert!(m.paks().0.is_empty());
            assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"only");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_finds_mixed_case_category_folders_on_both_filesystems() {
        use std::fs;
        let data = temp("case");
        for name in ["Cosmetics", "Fighters"] {
            let dir = data.join("mods").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{name}.pak")), name.as_bytes()).unwrap();
        }
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"Fighters/Fighters.pak"},{"file":"Cosmetics/Cosmetics.pak","on":false}]}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(m.migration.is_empty(), "{:?}", m.migration);
            assert_eq!(m.list.mods.len(), 2);
            assert!(!m.list.mods[1].on);
            assert_eq!(fs::read(m.dir().join(&m.list.mods[1].file)).unwrap(), b"Cosmetics");
            let paks = m.paks().0;
            assert_eq!(paks.len(), 1);
            assert_eq!(fs::read(&paks[0]).unwrap(), b"Fighters");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_recovers_the_actual_spelling_of_an_already_moved_folder() {
        use std::fs;
        let data = temp("already-moved");
        let to = data.join("mods/cosmetics/fighters");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("Skin.pak"), b"skin").unwrap();
        fs::write(data.join("mods.json"), br#"{"mods":[{"file":"Fighters/Skin.pak"}]}"#).unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert_eq!(m.list.mods.len(), 1);
            let paks = m.paks().0;
            assert_eq!(paks.len(), 1);
            assert_eq!(fs::read(&paks[0]).unwrap(), b"skin");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_mod_that_could_not_move_keeps_its_place_and_switch() {
        use std::fs;
        let data = temp("waiting");
        let root = data.join("mods");
        fs::create_dir_all(root.join("Skin")).unwrap();
        fs::create_dir_all(root.join("cosmetics/Skin")).unwrap();
        fs::write(root.join("Skin/look.pak"), b"skin").unwrap();
        fs::write(root.join("voice.pak"), b"voice").unwrap();
        let list = br#"{"mods":[{"file":"Skin/look.pak","on":false},{"file":"voice.pak","on":true}]}"#;
        fs::write(data.join("mods.json"), list).unwrap();
        let order = |m: &Mods| m.list.mods.iter().map(|m| (m.file.clone(), m.on)).collect::<Vec<_>>();
        let want = [("Skin/look.pak".to_owned(), false), ("voice.pak".to_owned(), true)];
        let mut m = Mods::new(&data);
        assert_eq!(m.migration.len(), 1);
        assert_eq!(order(&m), want);
        // It is not in the folder yet, so turning it on does not name a missing pak.
        m.toggle("Skin/look.pak");
        assert_eq!(m.paks().0, [m.dir().join("voice.pak")]);
        m.toggle("Skin/look.pak");
        fs::remove_dir(root.join("cosmetics/Skin")).unwrap();
        let m = Mods::new(&data);
        assert!(m.migration.is_empty() && m.dir().join("Skin/look.pak").is_file());
        assert_eq!(order(&m), want);
        fs::remove_dir_all(data).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_mods_folder_on_another_drive_keeps_its_mods() {
        use std::fs;
        let data = temp("junction");
        let away = temp("junction-away");
        fs::write(away.join("voice.pak"), b"voice").unwrap();
        fs::write(data.join("mods.json"), br#"{"mods":[{"file":"voice.pak","on":false}]}"#).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([data.join("mods"), away.clone()])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let mut m = Mods::new(&data);
        assert!(m.migration.is_empty(), "{:?}", m.migration);
        assert!(!m.list.mods[0].on && away.join("cosmetics/voice.pak").is_file());
        m.remove("voice.pak");
        assert!(m.list.mods.is_empty() && data.join("removed-mods/1/voice.pak").is_file());
        fs::remove_dir(data.join("mods")).unwrap();
        fs::remove_dir_all(data).unwrap();
        fs::remove_dir_all(away).unwrap();
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn both_tabs_install_both_zip_types_and_migrate_the_old_roster() {
        use crate::packages::install::Library;
        use mvs_render::gpu::Gpu;
        use mvs_ui::launcher::LauncherUi;
        use std::fs;
        let Ok(gpu) = Gpu::new(None, false) else { return };
        let mut ui = LauncherUi::new(&gpu).unwrap();
        for initial in [false, true] {
            let data = temp(if initial { "drop-cosmetic" } else { "drop-fighter" });
            let old = data.join("fighters/mod.test.old");
            fs::create_dir_all(&old).unwrap();
            fs::write(old.join("fighter.toml"), b"format=2\nid='mod.test.old'\nversion=1\nname='Old'\nspeed=1400\n")
                .unwrap();
            fs::write(data.join("fighters.json"), br#"{"on":true,"enabled":["mod.test.old"]}"#).unwrap();
            let mut mods = Mods::new(&data);
            assert!(!old.exists() && data.join("mods/fighters/mod.test.old/fighter.toml").is_file());
            let mut lib = Library::open(&data);
            lib.refresh(&data);
            let fighter = data.join("fighter.zip");
            let cosmetic = data.join("cosmetic.zip");
            fs::write(
                &fighter,
                zip_of(&[("test/fighter.toml", b"format=2\nid='mod.test.drop'\nversion=1\nname='Drop'\nspeed=1400\n")]),
            )
            .unwrap();
            fs::write(&cosmetic, zip_of(&[("folder/skin.pak", b"skin")])).unwrap();
            let mut drops = Drops::default();
            for (file, is_cosmetic) in [(fighter, false), (cosmetic, true)] {
                ui.open_mods(true);
                ui.set_cosmetic_tab(initial);
                drops.queue(vec![file]);
                let start = Instant::now();
                loop {
                    drops.poll(&data, &mut ui, &mut lib, &mut mods);
                    mods.poll();
                    lib.poll(&data);
                    if !drops.busy() && !lib.view.checking && !mods.adding() && lib.view.rows.len() == 2 {
                        break;
                    }
                    assert!(start.elapsed().as_secs() < 10, "{}", lib.view.note);
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                assert_eq!(ui.cosmetic_tab(), is_cosmetic);
                assert!(ui.mods_open());
            }
            assert!(lib.view.on && lib.view.rows.iter().all(|r| r.on && r.version == 1));
            assert!(data.join("mods/fighters/mod.test.drop/fighter.toml").is_file());
            assert_eq!(fs::read(data.join("mods/cosmetics/skin.pak")).unwrap(), b"skin");
            drop(lib);
            fs::remove_dir_all(data).unwrap();
        }
    }

    #[test]
    fn open_library_picks_up_external_paks_without_a_manual_rescan() {
        let data = temp("watch");
        let mut mods = Mods::new(&data);
        std::fs::create_dir_all(mods.dir.join("skin")).unwrap();
        let file = mods.dir.join("skin/look.pak");
        std::fs::write(&file, b"test").unwrap();
        mods.last_scan = None;
        assert!(mods.poll());
        assert_eq!(mods.view(false, false).rows[0].file, "skin/look.pak");
        std::fs::remove_file(file).unwrap();
        mods.last_scan = None;
        assert!(mods.poll());
        assert!(mods.view(false, false).rows.is_empty());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn removal_only_moves_listed_paks_and_preserves_old_copies() {
        let data = temp("remove");
        let mut mods = Mods::new(&data);
        std::fs::create_dir_all(mods.dir.join("skin")).unwrap();
        let file = "skin/example.pak";
        std::fs::write(data.join("outside.pak"), b"keep").unwrap();
        for i in 1..=2u8 {
            std::fs::write(mods.dir.join(file), [i]).unwrap();
            mods.rescan();
            mods.remove("../outside.pak");
            mods.remove(file);
            assert!(mods.view(false, false).rows.is_empty());
            assert_eq!(std::fs::read(data.join(format!("removed-mods/{i}/example.pak"))).unwrap(), [i]);
        }
        assert_eq!(std::fs::read(data.join("removed-mods/1/example.pak")).unwrap(), [1]);
        assert!(data.join("outside.pak").exists());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn a_dropped_fighter_zip_points_to_the_checked_install() {
        let data = temp("fighter");
        let archive = data.join("fighter.zip");
        std::fs::write(&archive, zip_of(&[("test/fighter.toml", b"unvalidated")])).unwrap();
        let notes = add_zip(&data, &archive);
        assert_eq!(notes[0].text, w::fighters::WRONG_ZIP);
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
        std::fs::remove_dir_all(data).unwrap();
    }

    /// A zip's .pak and .sig are taken out by their own names, the rest named as left; a damaged zip and a zip
    /// with no .pak are notes; a zip with two paks of one name is refused; a file of another kind is refused.
    #[test]
    fn a_zip_gives_its_paks_only() {
        let data = temp("zip");
        let src = data.join("in");
        std::fs::create_dir_all(&src).unwrap();
        let z = zip_of(&[
            ("Steve/MinecraftSteve.pak", b"pak bytes"),
            ("Steve/MinecraftSteve.sig", b"sig"),
            ("Steve/README.txt", b"read me"),
            ("../evil.pak", b"no"),
        ]);
        std::fs::write(src.join("steve.zip"), &z).unwrap();
        std::fs::write(src.join("bad.zip"), &z[..z.len() / 2]).unwrap();
        std::fs::write(src.join("none.zip"), zip_of(&[("a.txt", b"a")])).unwrap();
        std::fs::write(src.join("twins.zip"), zip_of(&[("a/Twin.pak", b"big"), ("b/twin.PAK", b"small")])).unwrap();
        std::fs::write(src.join("photo.png"), b"png").unwrap();
        let mut m = Mods::new(&data);
        let all = ["steve.zip", "bad.zip", "none.zip", "twins.zip", "photo.png"].map(|f| src.join(f));
        m.add(&all);
        assert_eq!(m.view(false, false).notes.len(), 1, "a note while it goes on");
        m.finish_add();
        assert_eq!(std::fs::read(m.dir().join("MinecraftSteve.pak")).unwrap(), b"pak bytes");
        assert!(m.dir().join("MinecraftSteve.sig").is_file() && !m.dir().join("README.txt").exists());
        assert!(!data.join("evil.pak").exists() && !m.dir().join("evil.pak").exists());
        assert!(!m.dir().join("Twin.pak").exists() && !m.dir().join("twin.PAK").exists());
        let tones: Vec<Tone> = m.notes.iter().map(|n| n.tone).collect();
        assert_eq!(tones, [Tone::Ok, Tone::Plain, Tone::Bad, Tone::Warn, Tone::Bad, Tone::Warn]);
        assert!(m.notes[1].text.contains("Steve/README.txt") && m.notes[1].text.contains("../evil.pak"));
        assert_eq!(m.notes[4].text, w::zip_twins("twins.zip", "twin.PAK"));
        assert_eq!(m.list.mods.len(), 1);
        // a pak added again replaces the copy
        std::fs::write(src.join("MinecraftSteve.pak"), b"newer").unwrap();
        m.add(&[src.join("MinecraftSteve.pak")]);
        m.finish_add();
        assert_eq!(std::fs::read(m.dir().join("MinecraftSteve.pak")).unwrap(), b"newer");
        assert_eq!(m.notes[0].text, w::mod_replaced("MinecraftSteve"));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A failed apply shows on the page with its reason until the next apply clears it.
    #[test]
    fn a_failed_apply_is_shown() {
        let data = temp("failed");
        let mut m = Mods::new(&data);
        m.failed = Some("the mod layer is not built yet".into());
        assert_eq!(m.view(true, false).applied, Applied::Failed("the mod layer is not built yet".into()));
        assert_eq!(m.view(true, true).applied, Applied::Applying);
        let _ = std::fs::remove_dir_all(&data);
    }
}
