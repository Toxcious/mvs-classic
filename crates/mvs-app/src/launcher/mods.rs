//! (the port's own) The launcher's mods: the mods folder (`<data>/mods`) and its list (`<data>/mods.json`), kept in
//! line with the folder by a periodic check, the switches and the order the Mods page changes, and the files a
//! player adds (a `.pak`, or a `.zip` whose `.pak` and `.sig` files are taken out), copied on a thread of their own.
//! The layer itself is the mod import's (`mvs_import::mods`, run by the worker's `mods` op): this module says which
//! paks it gets.
//!
//! Every file here is the player's, read as untrusted: a zip or a pak that does not read is a note, never a panic.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Instant, SystemTime};

mod transaction;

use super::folders;
use mvs_pak::mods::{Cosmetics, ModList, ModReport, display_name, mod_paks};
use mvs_ui::launcher::mods::{Applied, ModFile, ModRow, ModsView, on_count, rows};
use mvs_ui::launcher::{FighterName, FighterSwap, Note, Tone, words as w};
pub(super) use transaction::recover as recover_cosmetic;

/// The folder is looked at this often, s.
const SCAN_EVERY: f64 = 0.5;
/// Maximum bytes accepted for one cosmetic pak.
pub(super) const PAK_MOST: u64 = 8 << 30;
/// The files of a zip left in it that a note names, at most.
const LEFT_NAMED: usize = 8;

/// One file's facts as last seen: its size and time, which a change of tells the layer to be built again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    file: String,
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
    relaunch: bool,
}

/// A pak as an apply took it, including sidecars which change whether it can be used.
pub type Stamp = Vec<(PathBuf, u64, Option<SystemTime>, bool)>;

/// The stamp of `paks` as they are now.
pub fn stamp(paks: &[PathBuf]) -> Stamp {
    paks.iter()
        .map(|p| {
            let meta = std::fs::metadata(p).ok();
            (
                p.clone(),
                meta.as_ref().map_or(0, std::fs::Metadata::len),
                meta.and_then(|m| m.modified().ok()),
                mvs_import::mods::is_relaunch(p),
            )
        })
        .collect()
}

/// The mods folder and its list.
#[derive(Debug)]
pub struct Mods {
    dir: PathBuf,
    file: PathBuf,
    pub list: ModList,
    /// Settings could not be read or safely backed up. Never save defaults over them.
    read_only: bool,
    seen: Vec<Seen>,
    /// Resolve a linked root once per scan. Keep the profile-relative paths for worker stamps.
    root: PathBuf,
    cached: Vec<PathBuf>,
    /// Diagnostics recomputed with the current inventory, including disputed switches.
    issues: Vec<Note>,
    report: Option<ModReport>,
    rows: Vec<ModRow>,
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
    adding: Option<(Receiver<Added>, Note)>,
    replacements: VecDeque<Replacement>,
}

/// Keep the saved spelling for display and the actual path and stamp for the mod layer.
fn look(file: &str, path: &Path) -> Option<Seen> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let relaunch = mvs_import::mods::is_relaunch(path);
    Some(Seen {
        file: file.to_owned(),
        path: path.to_owned(),
        bytes: meta.len(),
        modified: meta.modified().ok(),
        relaunch,
    })
}

fn issues(found: &Cosmetics) -> Vec<Note> {
    let mut notes = Vec::new();
    for file in &found.loose {
        notes.push(Note::new(w::loose_manifest(file), Tone::Warn));
    }
    for (folder, kind) in &found.manifests {
        match *kind {
            "ambiguous" => notes.push(Note::new(w::ambiguous_manifest(folder), Tone::Warn)),
            "fighter" if !cfg!(feature = "custom-fighters") => {
                notes.push(Note::new(w::unsupported_manifest(folder, kind), Tone::Warn));
            }
            _ => {}
        }
    }
    for (_, a, b) in &found.conflicts {
        notes.push(Note::new(w::cosmetic_conflict(&a.display().to_string(), &b.display().to_string()), Tone::Warn));
    }
    for path in &found.deep {
        notes.push(Note::new(w::deep_pak(path), Tone::Warn));
    }
    notes.sort_by(|a, b| a.text.cmp(&b.text));
    notes
}

/// A file's name as the player gave it (the path's last part).
pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// A ZIP's files stay private until the last installer and its replacement dialog finish.
#[derive(Default)]
pub(super) struct Drops {
    queue: std::collections::VecDeque<Vec<PathBuf>>,
    current: std::collections::VecDeque<PathBuf>,
    worker: Option<Receiver<Result<Picked, String>>>,
    archive: Option<super::archive::Batch>,
    cleanup: Option<Receiver<()>>,
    approved: Option<(PathBuf, super::content::Stamp)>,
    #[cfg(feature = "custom-fighters")]
    fighter_result: Option<String>,
    multiple: bool,
    append: bool,
    pub content: super::content::Content,
}

use mvs_settings::ModTab;

impl Drops {
    pub fn queue(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.queue.push_back(files);
        }
    }

    pub fn busy(&self) -> bool {
        self.cleanup.is_some()
            || self.worker.is_some()
            || !self.queue.is_empty()
            || !self.current.is_empty()
            || self.archive.is_some()
    }

    pub fn poll(
        &mut self,
        data: &Path,
        ui: &mut mvs_ui::launcher::LauncherUi,
        #[cfg(feature = "custom-fighters")] fighters: &mut crate::packages::install::Library,
        mods: &mut Mods,
    ) {
        if let Some((path, stamp)) = self.content.poll(data, ui.mods_open() && !self.busy()) {
            self.approved = Some((path.clone(), stamp));
            self.queue.push_front(vec![path]);
        }
        if let Some(tab) = self.advance(
            data,
            #[cfg(feature = "custom-fighters")]
            fighters,
            mods,
        ) {
            ui.set_mod_tab(tab);
            if ui.mods_open() {
                ui.open_mods(true);
            }
        }
    }

    fn advance(
        &mut self,
        data: &Path,
        #[cfg(feature = "custom-fighters")] fighters: &mut crate::packages::install::Library,
        mods: &mut Mods,
    ) -> Option<ModTab> {
        if let Some(rx) = &self.cleanup {
            if matches!(rx.try_recv(), Err(TryRecvError::Empty)) {
                return None;
            }
            self.cleanup = None;
        }
        if mods.adding() || self.content.busy() {
            return None;
        }
        #[cfg(feature = "custom-fighters")]
        if fighters.view.checking || fighters.view.replace.is_some() {
            return None;
        }
        #[cfg(feature = "custom-fighters")]
        if let Some(name) = self.fighter_result.take()
            && let Some(mut note) = fighters.install_note.take()
        {
            if note.tone == Tone::Bad {
                note.text = w::mod_not_added(&name, &note.text);
            }
            mods.notes.push(note);
        }
        if let Some(rx) = &self.worker {
            let item = match rx.try_recv() {
                Ok(item) => item,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err(w::library::WORKER.into()),
            };
            self.worker = None;
            if !self.append {
                mods.notes.clear();
                self.append = true;
            }
            return match item {
                Ok(Picked::Folder(tab, path)) => {
                    if tab == ModTab::Fighters {
                        #[cfg(feature = "custom-fighters")]
                        if self.multiple || self.archive.as_ref().is_some_and(|b| b.files.len() + b.failed.len() > 1) {
                            self.fighter_result = Some(file_name(&path));
                            fighters.add_unchecked(data, path);
                        } else {
                            fighters.add(data, path);
                        }
                        #[cfg(not(feature = "custom-fighters"))]
                        {
                            mods.notes.push(Note::new(w::library::FIGHTERS_OFF, Tone::Bad));
                            return Some(ModTab::Cosmetics);
                        }
                    } else {
                        self.content.install(tab, path);
                    }
                    Some(tab)
                }
                Ok(Picked::Paks(files)) => {
                    mods.append(&files);
                    Some(ModTab::Cosmetics)
                }
                Ok(Picked::Cosmetic(file)) => {
                    mods.append(&[file]);
                    Some(ModTab::Cosmetics)
                }
                Ok(Picked::Archive(batch, remember)) => {
                    if let Some((path, stamp)) = remember {
                        self.content.remember_archive(path, stamp);
                    }
                    mods.notes.extend(batch.failed.iter().map(|message| Note::new(message, Tone::Bad)));
                    if !batch.left.is_empty() {
                        let mut names: Vec<_> = batch.left.iter().take(LEFT_NAMED).cloned().collect();
                        if names.len() < batch.left.len() {
                            names.push("…".to_string());
                        }
                        mods.notes.push(Note::new(w::zip_left(&names), Tone::Plain));
                    }
                    let empty = batch.files.is_empty();
                    for file in batch.files.iter().rev() {
                        self.current.push_front(file.clone());
                    }
                    self.archive = Some(batch);
                    empty.then_some(ModTab::Cosmetics)
                }
                Err(why) => {
                    mods.notes.push(Note::new(why, Tone::Bad));
                    Some(ModTab::Cosmetics)
                }
            };
        }
        if let Some(batch) = &self.archive
            && !self.current.front().is_some_and(|p| batch.files.contains(p))
        {
            let finished = self.archive.take();
            let (tx, rx) = channel();
            self.cleanup = Some(rx);
            std::thread::spawn(move || {
                drop(finished);
                let _ = tx.send(());
            });
            return None;
        }
        if self.current.is_empty() {
            let files = self.queue.pop_front()?;
            self.multiple = files.len() > 1;
            self.current = files.into();
            self.append = false;
        }
        if let Some(file) = self.current.pop_front() {
            let (tx, rx) = channel();
            self.worker = Some(rx);
            let expected = if self.approved.as_ref().is_some_and(|(path, _)| *path == file) {
                self.approved.take().map(|(_, stamp)| stamp)
            } else {
                None
            };
            let data = data.to_owned();
            std::thread::spawn(move || {
                let result =
                    classify_checked(&data, &file, expected).map_err(|why| w::mod_not_added(&file_name(&file), &why));
                let _ = tx.send(result);
            });
        }
        None
    }
}

#[derive(Debug)]
enum Picked {
    Folder(ModTab, PathBuf),
    Cosmetic(PathBuf),
    Paks(Vec<PathBuf>),
    Archive(super::archive::Batch, Option<(PathBuf, super::content::Stamp)>),
}

#[cfg(test)]
fn classify(data: &Path, path: &Path) -> Result<Picked, String> {
    classify_checked(data, path, None)
}

fn classify_checked(data: &Path, path: &Path, expected: Option<super::content::Stamp>) -> Result<Picked, String> {
    let stamp = || path.symlink_metadata().ok().filter(|m| m.is_file()).map(super::content::Stamp::from);
    if expected.is_some() && stamp() != expected {
        return Err(w::library::CHANGED.into());
    }
    use mvs_pak::mods::{manifest, manifest_kind};
    if let (Ok(root), Ok(file)) = (data.join("mods").canonicalize(), path.canonicalize())
        && file.starts_with(&root)
    {
        let own_manifest = file.file_name().and_then(|f| f.to_str()).and_then(manifest).is_some();
        let private = file
            .ancestors()
            .skip(if own_manifest { 2 } else { 1 })
            .take_while(|dir| *dir != root)
            .any(|dir| manifest_kind(dir).is_some());
        if private {
            return Err(w::library::PRIVATE.into());
        }
    }
    let folder = if path.is_dir() {
        Some(path)
    } else if path.file_name().and_then(|f| f.to_str()).and_then(manifest).is_some() {
        path.parent()
    } else {
        None
    };
    if let Some(dir) = folder {
        if same_file(dir, &data.join("mods")) {
            return Err(w::library::AMBIGUOUS.into());
        }
        let tab = match manifest_kind(dir) {
            None if path.is_dir() && dir.symlink_metadata().is_ok_and(|m| m.is_dir()) => {
                let mut files = std::fs::read_dir(dir)
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pak")))
                    .collect::<Vec<_>>();
                files.sort();
                if files.is_empty() {
                    return Err(w::not_a_mod(&file_name(path)));
                }
                return Ok(Picked::Paks(files));
            }
            Some("stage") => ModTab::Stages,
            Some("mutator" | "mode") => ModTab::Rules,
            Some("fighter") => ModTab::Fighters,
            _ => return Err(w::library::AMBIGUOUS.into()),
        };
        return Ok(Picked::Folder(tab, dir.to_owned()));
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        let before = stamp();
        let batch = super::archive::unpack(data, path)?;
        if before != stamp() || (expected.is_some() && expected != before) {
            return Err(w::library::CHANGED.into());
        }
        let remember = before
            .filter(|_| expected.is_none() && path.parent() == Some(&data.join("mods")))
            .map(|s| (path.to_owned(), s));
        return Ok(Picked::Archive(batch, remember));
    }
    Ok(Picked::Cosmetic(path.to_owned()))
}

impl Mods {
    pub fn adding(&self) -> bool {
        self.adding.is_some() || !self.replacements.is_empty()
    }

    /// The mods of the data folder `data`: its list read (none: every mod on), the folder looked at.
    pub fn new(data: &Path) -> Mods {
        let file = data.join("mods.json");
        let dir = data.join(folders::COSMETICS);
        // Restore any interrupted pair before a scan can drop its position and switch.
        let recovery = super::managed::recover_cosmetics(data).err();
        let (list, read_only, mut migration) = match folders::profile(data) {
            Ok((list, note)) => {
                let mut notes: Vec<_> = note.into_iter().collect();
                notes.extend(folders::migrate(data, &list));
                (list, false, notes)
            }
            Err(e) => (
                ModList { use_mods: false, mods: Vec::new() },
                true,
                vec![Note::new(w::library::cosmetics_unreadable(&e.to_string()), Tone::Bad)],
            ),
        };
        if let Some(reason) = recovery {
            migration.push(Note::new(reason, Tone::Warn));
        }
        let mut m = Mods {
            dir,
            list,
            read_only,
            file,
            seen: Vec::new(),
            root: PathBuf::new(),
            cached: Vec::new(),
            issues: Vec::new(),
            report: None,
            rows: Vec::new(),
            notes: Vec::new(),
            changes: 0,
            answered: 0,
            failed: None,
            migration,
            conflicts: Vec::new(),
            last_scan: None,
            adding: None,
            replacements: VecDeque::new(),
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
        self.refresh_rows();
        self.cached.clear();
        if self.list.use_mods {
            for entry in self.list.mods.iter().filter(|m| m.on) {
                if let Some(item) = self.seen.iter().find(|item| item.file == entry.file)
                    && let Ok(rel) = item.path.strip_prefix(&self.root)
                {
                    self.cached.push(self.dir.join(rel));
                }
            }
        }
    }

    /// Only for the launcher's per-frame status. Recheck ownership with `paks` before applying.
    pub fn cached_paks(&self) -> Vec<PathBuf> {
        self.cached.clone()
    }

    /// One inventory supplies rows, diagnostics and the switch-to-file mapping. If the
    /// library is offline, preserve the profile without applying a stale path.
    pub fn rescan(&mut self) -> bool {
        self.last_scan = Some(Instant::now());
        // The worker briefly moves the previous pak into its backup. Scanning
        // now would forget its switch and load order. Poll rescans on completion.
        if self.read_only || self.adding.is_some() {
            return false;
        }
        let Some((root, found)) =
            self.dir.canonicalize().ok().and_then(|root| Cosmetics::read(&root, &self.list).map(|found| (root, found)))
        else {
            if self.seen.is_empty() && self.conflicts.len() == self.list.mods.len() {
                return false;
            }
            self.seen.clear();
            self.issues.clear();
            self.conflicts = self.list.mods.iter().map(|m| m.file.clone()).collect();
            self.changed();
            return true;
        };
        let mut changed = found.reconcile(&mut self.list, transaction::waiting(&root));
        if changed {
            self.save();
        }
        let mut seen = Vec::new();
        let mut conflicts = Vec::new();
        for entry in &self.list.mods {
            if let Some(item) = found.path(&entry.file).and_then(|path| look(&entry.file, path)) {
                seen.push(item);
            } else {
                conflicts.push(entry.file.clone());
            }
        }
        self.issues = issues(&found);
        changed |= seen != self.seen || conflicts != self.conflicts;
        self.root = root;
        self.conflicts = conflicts;
        self.seen = seen;
        if changed {
            self.changed();
        }
        changed
    }

    /// The periodic check, and an add that ended; true when the list or a file changed.
    pub fn poll(&mut self) -> bool {
        let mut done = false;
        if let Some((rx, _)) = &self.adding {
            match rx.try_recv() {
                Ok(added) => {
                    self.notes.extend(added.notes);
                    self.replacements.extend(added.replacements);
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
        self.refresh_rows();
    }

    /// The report can contain thousands of files. Resolve overlaps only on inventory, order or report changes.
    fn refresh_rows(&mut self) {
        let files: Vec<ModFile> =
            self.seen.iter().map(|s| ModFile { file: s.file.clone(), bytes: s.bytes, relaunch: s.relaunch }).collect();
        self.rows = rows(&self.visible(), &files, self.report.as_ref());
    }

    /// Pause or resume cosmetics without changing any individual switches or their order.
    pub fn set_use(&mut self, on: bool) {
        if !self.read_only && self.list.use_mods != on {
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

    /// Continue the same drop without losing the previous files' results.
    fn append(&mut self, paths: &[PathBuf]) {
        self.start_copy(paths.to_vec(), None);
    }

    /// The caller keeps the unpacked ZIP alive while a replacement is waiting.
    pub fn replace(&mut self, accept: bool) {
        if self.adding.is_none()
            && let Some(review) = self.replacements.pop_front()
            && accept
        {
            self.start_copy(vec![review.from.clone()], Some(review));
        }
    }

    fn start_copy(&mut self, paths: Vec<PathBuf>, approved: Option<Replacement>) {
        if self.read_only {
            return;
        }
        let names: Vec<String> = paths.iter().map(|p| file_name(p)).collect();
        let progress = Note::new(w::mods_adding(&names), Tone::Plain);
        let dir = self.dir.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(add_files(&dir, &paths, approved.as_ref()));
        });
        self.adding = Some((rx, progress));
    }

    /// Waits for the add going on and takes it in (tests).
    #[cfg(test)]
    fn finish_add(&mut self) {
        if let Some((rx, _)) = self.adding.take() {
            let added = rx.recv().unwrap();
            self.notes.extend(added.notes);
            self.replacements.extend(added.replacements);
            self.rescan();
        }
    }

    /// The page's view: `stale` the layer's state answer (the state op's `mods_stale`), `applying` a mods run going
    /// on.
    pub fn view(&self, stale: bool, applying: bool) -> ModsView {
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
        notes.extend(self.issues.iter().cloned());
        let visible = self.visible();
        ModsView {
            use_mods: self.list.use_mods,
            folder: self.dir.display().to_string(),
            rows: self.rows.clone(),
            replace: self.replacements.front().filter(|_| self.adding.is_none()).map(Replacement::prompt),
            applied,
            notes,
            on: on_count(&visible),
        }
    }
}

#[derive(Debug, Default)]
struct Added {
    notes: Vec<Note>,
    replacements: VecDeque<Replacement>,
}

type FileStamp = (u64, Option<SystemTime>, u64);

/// The exact paths and both sides of the prompt. A missing signature matters too.
#[derive(Debug, PartialEq, Eq)]
struct Replacement {
    from: PathBuf,
    to: PathBuf,
    old: [Option<FileStamp>; 2],
    new: [Option<FileStamp>; 2],
}

impl Replacement {
    fn prompt(&self) -> FighterSwap {
        let detail = |pair: [Option<FileStamp>; 2]| {
            let path = if pair[0].is_some() { self.to.clone() } else { self.to.with_extension("sig") };
            let size = pair.into_iter().flatten().map(|(bytes, ..)| bytes).fold(0_u64, u64::saturating_add);
            FighterName { name: w::cosmetic_copy(&file_name(&path), size), ..Default::default() }
        };
        FighterSwap { old: detail(self.old), new: detail(self.new) }
    }
}

/// The files added to the mods folder. Look again under the writer lock on confirmation.
fn add_files(dir: &Path, paths: &[PathBuf], approved: Option<&Replacement>) -> Added {
    let locked = || {
        fs::create_dir_all(dir).map_err(io)?;
        let locks = super::managed::lock(dir.parent().unwrap_or(dir))?;
        let root = dir.canonicalize().map_err(io)?;
        Ok::<_, String>((locks, root))
    };
    let mut result = Added::default();
    let (_locks, root) = match locked() {
        Ok(pair) => pair,
        Err(e) => {
            result.notes.push(Note::new(w::mod_not_added(&dir.display().to_string(), &e), Tone::Bad));
            return result;
        }
    };
    for p in paths {
        let name = file_name(p);
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")) {
            result.notes.push(Note::new(w::not_a_mod(&name), Tone::Warn));
        } else if let Err(why) = add_pak(&root, p, approved, &mut result) {
            result.notes.push(Note::new(w::mod_not_added(&name, &why), Tone::Bad));
        }
    }
    result
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

/// NTFS can give an incoming signature the old signature's creation time on rename.
/// The file index stays with the staged file on the same volume.
#[cfg(windows)]
fn file_id(file: &fs::File) -> Result<u64, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the File owns the handle through the call and info is writable.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(|e| e.to_string())?;
    Ok(u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow))
}

#[cfg(unix)]
fn file_id(file: &fs::File) -> Result<u64, String> {
    Ok(super::archive::identity(&file.metadata().map_err(io)?))
}

/// Only a regular file can be replaced. Refuse links, including on the optional signature.
fn file_stamp(path: &Path) -> Result<Option<FileStamp>, String> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            #[cfg(windows)]
            let id = {
                use std::os::windows::fs::OpenOptionsExt;
                use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES};
                let file = fs::File::options()
                    .access_mode(FILE_READ_ATTRIBUTES.0)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                    .open(path)
                    .map_err(io)?;
                file_id(&file)?
            };
            #[cfg(unix)]
            let id = super::archive::identity(&meta);
            Ok(Some((meta.len(), meta.modified().ok(), id)))
        }
        Ok(_) => Err(io(std::io::ErrorKind::InvalidInput.into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

fn pair(p: &Path) -> Result<[Option<FileStamp>; 2], String> {
    Ok([file_stamp(p)?, file_stamp(&p.with_extension("sig"))?])
}

fn add_pak(dir: &Path, p: &Path, approved: Option<&Replacement>, result: &mut Added) -> Result<(), String> {
    let name = file_name(p);
    if !mvs_pak::mods::plain_name(&name) || name.starts_with('.') {
        return Err(io(std::io::ErrorKind::InvalidInput.into()));
    }
    if p.parent().is_some_and(|folder| !same_file(folder, dir) && mvs_pak::mods::manifest_kind(folder).is_some()) {
        return Err(w::library::PRIVATE.into());
    }
    let to = super::managed::destination(dir, &name)?;
    super::managed::visit_slots(dir, |slot| recover_cosmetic(dir, slot, Some(&name)))?;
    if same_file(p, &to) {
        return Ok(());
    }
    let new = pair(p)?;
    let (bytes, ..) = new[0].ok_or_else(|| io(std::io::ErrorKind::NotFound.into()))?;
    for (path, stamp) in [p, &p.with_extension("sig")].into_iter().zip(new) {
        if let Some((n, ..)) = stamp
            && n > PAK_MOST
        {
            return Err(w::pak_too_large(&file_name(path), &w::size(n)));
        }
    }
    // The profile compares names without regard to case even on a case-sensitive drive.
    // Refuse to add a second spelling that would hide the installed copy.
    #[cfg(unix)]
    {
        let signature = file_name(&to.with_extension("sig"));
        for item in dir.read_dir().map_err(io)? {
            let entry = item.map_err(io)?.file_name();
            if let Some(actual) = entry.to_str()
                && [&name, &signature]
                    .into_iter()
                    .any(|wanted| actual != wanted.as_str() && actual.eq_ignore_ascii_case(wanted))
            {
                return Err(w::cosmetic_conflict(actual, &name));
            }
        }
    }
    let old = pair(&to)?;
    let replacing = old.iter().any(Option::is_some);
    let review = Replacement { from: p.to_owned(), to, old, new };
    if let Some(expected) = approved {
        if expected != &review {
            return Err(w::library::CHANGED.into());
        }
    } else if replacing {
        result.replacements.push_back(review);
        return Ok(());
    }
    transaction::publish(dir, &review)?;
    let said = if replacing { w::mod_replaced(&display_name(&name)) } else { w::mod_added(&display_name(&name)) };
    result.notes.push(Note::new(said, Tone::Ok));
    if bytes >= 2 << 30 {
        result.notes.push(Note::new(w::large_mod(bytes), Tone::Warn));
    }
    Ok(())
}

/// Whether two paths name one file (a pak added from the mods folder itself).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp(tag: &str) -> PathBuf {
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
        assert_eq!(m.cached_paks(), paks);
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
        assert!(m.cached_paks().is_empty());
        assert!(m.paks().0.is_empty() && m.view(false, false).on == 0);
        assert!(!ModList::load(&data.join("mods.json")).use_mods);
        let mut m = Mods::new(&data);
        m.toggle_use();
        assert_eq!(m.paks().0, paks);
        assert_eq!(m.cached_paks(), paks);
        assert_eq!(ModList::load(&data.join("mods.json")), back);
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
            if let Some(tab) = drops.advance(&data, &mut fighters, &mut mods) {
                assert_eq!(tab, ModTab::Cosmetics);
                started += 1;
                let notes = mods.view(false, false).notes;
                assert_eq!(notes.len(), if started == 4 { 1 } else { started });
                assert_eq!(notes.last().unwrap().tone, if started == 1 { Tone::Bad } else { Tone::Plain });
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
    fn single_drop_routes_all_categories_and_reserves_private_assets() {
        use std::fs;
        let data = temp("pick");
        let private = data.join("mods/fighters/old/assets");
        fs::create_dir_all(&private).unwrap();
        fs::write(private.join("../fighter.toml"), b"bad").unwrap();
        fs::write(private.join("inner.pak"), b"private").unwrap();
        assert!(classify(&data, &private.join("inner.pak")).is_err());
        let dir = data.join("example");
        fs::create_dir(&dir).unwrap();
        for (name, expected) in [
            ("fighter.toml", ModTab::Fighters),
            ("stage.toml", ModTab::Stages),
            ("mode.toml", ModTab::Rules),
            ("mutator.toml", ModTab::Rules),
        ] {
            let path = dir.join(name);
            fs::write(&path, "bad").unwrap();
            assert!(matches!(classify(&data,&path),Ok(Picked::Folder(tab,p)) if tab==expected && p==dir));
            fs::remove_file(path).unwrap();
        }
        let archive = data.join("mod.ZIP");
        fs::write(&archive, b"initial").unwrap();
        let old = archive.metadata().unwrap().into();
        fs::write(&archive, zip_of(&[("test.pak", b"new")])).unwrap();
        assert_eq!(classify_checked(&data, &archive, Some(old)).unwrap_err(), w::library::CHANGED);
        fs::write(
            &archive,
            zip_of(&[("a/stage.toml", b"bad"), ("a/inner.pak", b"private"), ("b/skin.pak", b"public")]),
        )
        .unwrap();
        {
            let Picked::Archive(batch, _) = classify(&data, &archive).unwrap() else { panic!() };
            assert_eq!(batch.files.len(), 2);
            assert!(batch.files.iter().any(|p| p.join("inner.pak").exists()));
            assert!(batch.files.iter().any(|p| p.ends_with("skin.pak")));
        }
        fs::write(dir.join("stage.toml"), b"").unwrap();
        fs::write(dir.join("fighter.toml"), b"").unwrap();
        assert!(classify(&data, &dir).is_err());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn only_ordinary_folders_supply_cosmetics() {
        use std::fs;
        let data = temp("manifest");
        let root = data.join("mods");
        for name in ["fighter", "stage", "mode", "mutator", "both"] {
            let folder = root.join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("private.pak"), b"private").unwrap();
            fs::write(folder.join(format!("{name}.toml")), b"bad").unwrap();
        }
        fs::write(root.join("both/fighter.toml"), b"").unwrap();
        fs::write(root.join("both/mode.toml"), b"").unwrap();
        fs::write(root.join("fighter.toml"), b"").unwrap();
        fs::write(root.join("ok.pak"), b"ok").unwrap();
        let m = Mods::new(&data);
        assert_eq!(m.paks().0, [root.join("ok.pak")]);
        let notes = m.view(false, false).notes;
        for text in [w::loose_manifest("fighter.toml"), w::ambiguous_manifest("both")] {
            assert!(notes.iter().any(|n| n.text == text));
        }
        assert_eq!(
            notes.iter().any(|n| n.text == w::unsupported_manifest("fighter", "fighter")),
            !cfg!(feature = "custom-fighters")
        );
        fs::remove_dir_all(data).unwrap();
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
            assert_eq!(m.list.mods[0].file, "cosmetics/cosmetics.pak");
            assert_eq!(m.list.mods[1].file, "fighters/fighters.pak");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn migration_preserves_load_order_settings_sidecars_and_conflicts() {
        use std::fs;
        let data = temp("migration");
        let root = data.join("mods");
        fs::create_dir_all(root.join("cosmetics/Skin")).unwrap();
        fs::write(root.join("cosmetics/Skin/look.pak"), b"skin").unwrap();
        fs::write(root.join("cosmetics/Skin/readme.txt"), b"info").unwrap();
        fs::write(root.join("cosmetics/voice.pak"), b"voice").unwrap();
        fs::write(root.join("cosmetics/voice.sig"), b"sig").unwrap();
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
            assert!(root.join("cosmetics/Skin/readme.txt").is_file() && m.dir().join("voice.sig").is_file());
            assert!(root.join("keep.txt").is_file() && !root.join("cosmetics/voice.pak").exists());
            assert_eq!(fs::read(root.join("cosmetics/same.pak")).unwrap(), b"new");
            assert_eq!(fs::read(root.join("same.pak")).unwrap(), b"old");
            assert_eq!(m.view(false, false).notes.len(), 1);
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
            assert_eq!(m.paks().0, [root.join("Voice.pak"), root.join("Skin.pak")]);
            for ext in ["pak", "sig", "utoc", "ucas"] {
                assert_eq!(fs::read(root.join(format!("Skin.{ext}"))).unwrap(), b"loose");
                assert_eq!(fs::read(to.join(format!("Skin.{ext}"))).unwrap(), b"nested");
            }
        }
        let mut m = Mods::new(&data);
        m.toggle("cosmetics/Skin.pak");
        m.toggle("Skin.pak");
        let m = Mods::new(&data);
        assert_eq!(m.paks().0, [to.join("Skin.pak"), root.join("Voice.pak")]);
        for file in folders::with_sidecars(&to.join("Skin.pak")).unwrap() {
            fs::remove_file(file).unwrap();
        }
        let m = Mods::new(&data);
        assert_eq!(m.list.mods.len(), 2);
        assert_eq!(m.paks().0, [root.join("Voice.pak")]);
        assert_eq!(fs::read(root.join("Skin.pak")).unwrap(), b"loose");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn damaged_cosmetic_settings_are_backed_up_before_switches_are_reset() {
        use std::fs;
        let data = temp("damaged-list");
        fs::create_dir_all(data.join("mods/cosmetics")).unwrap();
        fs::write(data.join("mods/Flat.pak"), b"new").unwrap();
        fs::write(data.join("mods/cosmetics/Old.pak"), b"old").unwrap();
        fs::write(data.join("mods.json"), b"{").unwrap();
        fs::write(data.join("mods.bad-1.json"), b"prior").unwrap();
        for restart in 0..2 {
            let m = Mods::new(&data);
            assert!(!m.list.use_mods && m.paks().0.is_empty());
            assert_eq!(m.list.mods.len(), 2);
            assert!(m.list.mods.iter().all(|e| !e.on));
            assert_eq!(ModList::read(&data.join("mods.json")).unwrap(), m.list);
            assert_eq!(fs::read(data.join("mods.bad-1.json")).unwrap(), b"prior");
            assert_eq!(fs::read(data.join("mods.bad-2.json")).unwrap(), b"{");
            assert!(!data.join("mods.bad-3.json").exists());
            assert_eq!(m.view(false, false).notes.iter().any(|n| n.text.contains("mods.bad-2.json")), restart == 0);
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn unreadable_cosmetic_settings_are_never_replaced_by_a_default_scan() {
        use std::fs;
        let data = temp("unreadable-list");
        fs::create_dir_all(data.join("mods/cosmetics")).unwrap();
        fs::write(data.join("mods/cosmetics/Old.pak"), b"keep").unwrap();
        let profile = data.join("mods.json");
        fs::create_dir(&profile).unwrap();
        let mut m = Mods::new(&data);
        assert!(profile.is_dir() && !m.view(false, false).notes.is_empty());
        assert!(data.join("mods/cosmetics/Old.pak").is_file());
        fs::remove_dir(&profile).unwrap();
        let disabled = br#"{"mods":[{"file":"Old.pak","on":false}]}"#;
        fs::write(&profile, disabled).unwrap();
        m.rescan();
        m.toggle_use();
        assert!(m.paks().0.is_empty());
        assert_eq!(fs::read(&profile).unwrap(), disabled);
        assert!(Mods::new(&data).paks().0.is_empty());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_partial_upgrade_from_the_old_launcher_reunites_only_unclaimed_sidecars() {
        use std::fs;
        let data = temp("previous-partial");
        let root = data.join("mods");
        let old = root.join("cosmetics");
        fs::create_dir_all(old.join("cosmetics")).unwrap();
        fs::write(root.join("Skin.pak"), b"flat").unwrap();
        fs::write(old.join("Skin.sig"), b"flat signature").unwrap();
        fs::write(old.join("Skin.utoc"), b"flat table").unwrap();
        fs::write(old.join("Other.pak"), b"nested").unwrap();
        fs::write(old.join("cosmetics/Other.ucas"), b"nested files").unwrap();
        fs::write(old.join("unrelated.sig"), b"unrelated").unwrap();
        fs::write(root.join("Pair.pak"), b"first").unwrap();
        fs::write(old.join("Pair.pak"), b"second").unwrap();
        fs::write(old.join("Pair.sig"), b"second signature").unwrap();
        fs::write(root.join("Twin.pak"), b"loose").unwrap();
        fs::write(old.join("cosmetics/Twin.pak"), b"nested").unwrap();
        fs::write(old.join("Twin.sig"), b"already moved").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"cosmetics/Other.pak","on":false},{"file":"cosmetics/Pair.pak"},{"file":"cosmetics/Twin.pak"}]}"#,
        )
        .unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(m.migration.is_empty(), "{:?}", m.migration);
            assert_eq!(fs::read(root.join("Skin.sig")).unwrap(), b"flat signature");
            assert_eq!(fs::read(root.join("Skin.utoc")).unwrap(), b"flat table");
            assert_eq!(fs::read(old.join("Other.ucas")).unwrap(), b"nested files");
            assert_eq!(fs::read(old.join("unrelated.sig")).unwrap(), b"unrelated");
            assert_eq!(fs::read(old.join("Pair.sig")).unwrap(), b"second signature");
            assert!(!root.join("Pair.sig").exists());
            assert_eq!(fs::read(old.join("Twin.sig")).unwrap(), b"already moved");
            assert!(!root.join("Twin.sig").exists());
            assert!(!m.list.mods[0].on);
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn an_interrupted_move_keeps_sidecars_for_the_retry() {
        use std::fs;
        let data = temp("partial-move");
        let root = data.join("mods");
        let old = root.join("cosmetics");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("Skin.pak"), b"skin").unwrap();
        fs::write(root.join("Skin.sig"), b"already moved").unwrap();
        fs::write(old.join("Skin.ucas"), b"original").unwrap();
        fs::write(root.join("Skin.ucas"), b"block").unwrap();
        let m = Mods::new(&data);
        assert!(!m.migration.is_empty());
        assert_eq!(m.paks().0, [old.join("Skin.pak")]);
        assert_eq!(fs::read(root.join("Skin.ucas")).unwrap(), b"block");
        fs::remove_file(root.join("Skin.ucas")).unwrap();
        for _ in 0..2 {
            let m = Mods::new(&data);
            assert!(m.migration.is_empty(), "{:?}", m.migration);
            assert_eq!(m.paks().0, [root.join("Skin.pak")]);
            assert_eq!(fs::read(root.join("Skin.sig")).unwrap(), b"already moved");
            assert_eq!(fs::read(root.join("Skin.ucas")).unwrap(), b"original");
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
        fs::write(to.join("Skin.pak"), b"nested").unwrap();
        fs::write(root.join("Skin.pak"), b"loose").unwrap();
        fs::write(root.join("A.pak"), b"a").unwrap();
        fs::write(root.join("B.pak"), b"b").unwrap();
        fs::write(
            data.join("mods.json"),
            br#"{"mods":[{"file":"A.pak"},{"file":"Skin.pak","on":false},{"file":"B.pak"}]}"#,
        )
        .unwrap();
        let mut m = Mods::new(&data);
        let view = m.view(false, false);
        assert!(!view.notes.is_empty());
        assert_eq!(view.on, 2);
        assert_eq!(view.rows.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(), ["A.pak", "B.pak"]);
        assert_eq!(m.list.mods.len(), 3);
        m.move_to("B.pak", 0);
        assert_eq!(m.list.mods[1].file, "Skin.pak");
        let active = [root.join("B.pak"), root.join("A.pak")];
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
        assert_eq!(fs::read(root.join("Skin.pak")).unwrap(), b"nested");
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
                let m = Mods::new(&data);
                assert_eq!(m.view(false, false).notes.len(), 1);
                assert_eq!(m.list.mods.len(), 1);
                assert_eq!(m.list.mods[0].on, old.unwrap_or(true));
                assert!(m.paks().0.is_empty());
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
            assert_eq!(m.paks().0, [root.join("Skin.pak")]);
            assert_eq!(fs::read(root.join("Skin.pak")).unwrap(), b"loose");
            assert_eq!(fs::read(to.join("Skin.pak")).unwrap(), b"nested");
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
            assert_eq!(fs::read(data.join("mods/Skin.pak")).unwrap(), b"only");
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
        fs::create_dir_all(root.join("cosmetics/Skin")).unwrap();
        fs::write(root.join("cosmetics/Skin/look.pak"), b"skin").unwrap();
        fs::write(root.join("Skin"), b"block").unwrap();
        fs::write(root.join("voice.pak"), b"voice").unwrap();
        let list = br#"{"mods":[{"file":"Skin/look.pak","on":false},{"file":"voice.pak","on":true}]}"#;
        fs::write(data.join("mods.json"), list).unwrap();
        let order = |m: &Mods| m.list.mods.iter().map(|m| (m.file.clone(), m.on)).collect::<Vec<_>>();
        let want = [("Skin/look.pak".to_owned(), false), ("voice.pak".to_owned(), true)];
        let mut m = Mods::new(&data);
        assert_eq!(m.view(false, false).notes.len(), 1);
        assert_eq!(order(&m), want);
        // A blocked move can still read the old copy.
        m.toggle("Skin/look.pak");
        assert_eq!(m.paks().0, [root.join("cosmetics/Skin/look.pak"), root.join("voice.pak")]);
        m.toggle("Skin/look.pak");
        fs::remove_file(root.join("Skin")).unwrap();
        let m = Mods::new(&data);
        assert!(m.migration.is_empty() && m.dir().join("Skin/look.pak").is_file());
        assert_eq!(order(&m), want);
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_shared_mods_folder_keeps_each_profiles_switches_and_legacy_paths() {
        use std::fs;
        let data = temp("junction");
        let other = temp("junction-other");
        let away = temp("junction-away");
        fs::create_dir(away.join("cosmetics")).unwrap();
        fs::write(away.join("cosmetics/voice.pak"), b"voice").unwrap();
        fs::write(data.join("mods.json"), br#"{"mods":[{"file":"voice.pak","on":false}]}"#).unwrap();
        for profile in [&data, &other] {
            #[cfg(windows)]
            {
                let made = std::process::Command::new("cmd")
                    .args(["/c", "mklink", "/J"])
                    .args([profile.join("mods"), away.clone()])
                    .output()
                    .unwrap();
                assert!(made.status.success(), "{made:?}");
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&away, profile.join("mods")).unwrap();
        }
        let mut m = Mods::new(&data);
        assert!(m.migration.is_empty(), "{:?}", m.migration);
        assert!(!m.list.mods[0].on && away.join("cosmetics/voice.pak").is_file());
        let enabled = Mods::new(&other);
        assert_eq!(enabled.paks().0, [other.join("mods/cosmetics/voice.pak")]);
        assert_eq!(enabled.cached_paks(), enabled.paks().0);
        assert!(Mods::new(&data).paks().0.is_empty());
        m.toggle_use();
        m.toggle_use();
        assert!(Mods::new(&data).paks().0.is_empty());
        assert_eq!(Mods::new(&other).paks().0, enabled.paks().0);
        assert!(away.join("cosmetics/voice.pak").is_file());
        for profile in [data, other] {
            #[cfg(windows)]
            fs::remove_dir(profile.join("mods")).unwrap();
            #[cfg(unix)]
            fs::remove_file(profile.join("mods")).unwrap();
            fs::remove_dir_all(profile).unwrap();
        }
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
            assert!(!old.exists() && data.join("mods/mod.test.old/fighter.toml").is_file());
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
                ui.set_mod_tab(if initial { mvs_settings::ModTab::Cosmetics } else { mvs_settings::ModTab::Fighters });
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
                assert_eq!(ui.mod_tab() == mvs_settings::ModTab::Cosmetics, is_cosmetic);
                assert!(ui.mods_open());
            }
            assert!(lib.view.on && lib.view.rows.iter().all(|r| r.on && r.version == 1));
            assert!(data.join("mods/mod.test.drop/fighter.toml").is_file());
            assert_eq!(fs::read(data.join("mods/skin.pak")).unwrap(), b"skin");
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
        // A manifest added between scans reserves the pak immediately.
        let manifest = mods.dir.join("skin/mode.toml");
        std::fs::write(&manifest, b"new owner").unwrap();
        assert!(mods.paks().0.is_empty());
        std::fs::remove_file(manifest).unwrap();
        std::fs::remove_file(file).unwrap();
        mods.last_scan = None;
        assert!(mods.poll());
        assert!(mods.view(false, false).rows.is_empty());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_copy_never_writes_through_a_link_or_discards_another_copy_in_progress() {
        use std::fs;
        let data = temp("copy-links");
        let root = data.join("mods");
        fs::create_dir(&root).unwrap();
        fs::write(data.join("skin.pak"), b"new").unwrap();
        fs::write(data.join("skin.sig"), b"new sig").unwrap();
        fs::write(data.join("outside"), b"keep").unwrap();
        for file in ["skin.pak.part", "skin.sig.part", "skin.sig", "skin.pak"] {
            let link = root.join(file);
            #[cfg(unix)]
            std::os::unix::fs::symlink(data.join("outside"), &link).unwrap();
            #[cfg(windows)]
            if std::os::windows::fs::symlink_file(data.join("outside"), &link).is_err() {
                if !file.ends_with(".part") {
                    continue;
                }
                fs::hard_link(data.join("outside"), &link).unwrap();
            }
            let result = add_files(&root, &[data.join("skin.pak")], None);
            if file.ends_with(".part") {
                // Older launchers may have left these behind. Never reuse or remove them.
                assert_eq!(result.notes[0].tone, Tone::Ok);
                fs::remove_file(root.join("skin.pak")).unwrap();
                fs::remove_file(root.join("skin.sig")).unwrap();
            } else {
                assert_eq!(result.notes[0].tone, Tone::Bad);
            }
            assert_eq!(fs::read(data.join("outside")).unwrap(), b"keep");
            assert_eq!(fs::read(&link).unwrap(), b"keep");
            fs::remove_file(link).unwrap();
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_zip_gives_its_paks_only() {
        use std::fs;
        let data = temp("zip");
        let archive = data.join("outfit.zip");
        let bytes = zip_of(&[
            ("Steve/Outfit.pak", b"pak bytes"),
            ("Steve/Outfit.sig", b"sig"),
            ("Steve/README.txt", b"read me"),
        ]);
        fs::write(&archive, &bytes).unwrap();
        let mut mods = Mods::new(&data);
        {
            let Picked::Archive(batch, _) = classify(&data, &archive).unwrap() else { panic!() };
            assert_eq!(batch.left, ["Steve/README.txt"]);
            mods.append(&batch.files);
            assert!(mods.adding());
            mods.finish_add();
        }
        assert_eq!(fs::read(mods.dir.join("Outfit.pak")).unwrap(), b"pak bytes");
        assert!(mods.dir.join("Outfit.sig").is_file() && !mods.dir.join("README.txt").exists());
        for malformed in [
            bytes[..bytes.len() / 2].to_vec(),
            zip_of(&[("text.txt", b"-")]),
            zip_of(&[("a/Twin.pak", b"x"), ("b/twin.PAK", b"y")]),
            zip_of(&[("good.pak", b"x"), ("../evil.pak", b"-")]),
        ] {
            fs::write(&archive, &malformed).unwrap();
            assert!(classify(&data, &archive).is_err());
        }
        assert_eq!(mods.list.mods.len(), 1);
        assert!(!data.join("evil.pak").exists());
        let pak = data.join("Outfit.pak");
        fs::write(&pak, b"newer").unwrap();
        mods.append(std::slice::from_ref(&pak));
        mods.finish_add();
        assert!(mods.view(false, false).replace.is_some());
        assert_eq!(fs::read(mods.dir.join("Outfit.pak")).unwrap(), b"pak bytes");
        mods.replace(true);
        mods.finish_add();
        assert!(!mods.dir.join("Outfit.sig").exists());
        assert_eq!(fs::read(mods.dir.join("Outfit.pak")).unwrap(), b"newer");
        let backup = fs::read_dir(mods.dir.join(".mod-install")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read(backup.join("Outfit.pak")).unwrap(), b"pak bytes");
        assert_eq!(fs::read(backup.join("Outfit.sig")).unwrap(), b"sig");
        assert_eq!(mods.notes.last().unwrap().text, w::mod_replaced("Outfit"));
        fs::remove_dir_all(data).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn conflicting_case_cannot_hide_a_cosmetic() {
        let data = temp("case-conflict");
        let root = data.join("mods");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Voice.pak"), b"old").unwrap();
        fs::write(data.join("voice.pak"), b"new").unwrap();
        let added = add_files(&root, &[data.join("voice.pak")], None);
        assert_eq!(added.notes[0].tone, Tone::Bad);
        assert_eq!(fs::read(root.join("Voice.pak")).unwrap(), b"old");
        assert!(!root.join("voice.pak").exists());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_scan_during_replacement_preserves_the_saved_switch() {
        let data = temp("scan-mid-copy");
        let mut mods = Mods::new(&data);
        fs::create_dir_all(mods.dir()).unwrap();
        let pak = mods.dir.join("Voice.pak");
        fs::write(&pak, b"old").unwrap();
        mods.rescan();
        mods.toggle("Voice.pak");
        let (tx, rx) = channel();
        mods.adding = Some((rx, Note::default()));
        fs::rename(&pak, data.join("backup.pak")).unwrap();
        mods.last_scan = None;
        assert!(!mods.poll());
        fs::write(&pak, b"new voice").unwrap();
        tx.send(Added::default()).unwrap();
        assert!(mods.poll());
        assert!(!mods.list.mods[0].on);
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn cosmetic_replacement_checks_both_files_after_confirmation() {
        use std::fs;
        let data = temp("confirm-change");
        fs::create_dir(data.join("mods")).unwrap();
        let pak = data.join("Skin.pak");
        let sig = data.join("mods/Skin.sig");
        fs::write(&pak, b"new").unwrap();
        fs::write(pak.with_extension("sig"), b"new sig").unwrap();
        fs::write(&sig, b"loose").unwrap();
        let mut mods = Mods::new(&data);
        mods.append(std::slice::from_ref(&pak));
        mods.finish_add();
        assert!(mods.view(false, false).replace.is_some());
        fs::write(&sig, b"manual edit").unwrap();
        mods.replace(true);
        mods.finish_add();
        assert_eq!(mods.notes.last().unwrap().tone, Tone::Bad);
        assert_eq!(fs::read(&sig).unwrap(), b"manual edit");
        assert!(!mods.dir.join("Skin.pak").exists());
        fs::remove_dir_all(data).unwrap();
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn mixed_zip_keeps_the_installed_cosmetic_until_confirmed() {
        use std::fs;
        let data = temp("mixed-confirm");
        let archive = data.join("drop.zip");
        fs::write(
            &archive,
            zip_of(&[
                ("bot/fighter.toml", b"format=2\nid='mod.test.bot'\nversion=1\nname='Bot'\nspeed=1400\n"),
                ("sound/Voice.pak", b"new voice"),
                ("sound/Voice.sig", b"new sig"),
            ]),
        )
        .unwrap();
        fs::create_dir(data.join("mods")).unwrap();
        let pak = data.join("mods/Voice.pak");
        let sig = pak.with_extension("sig");
        fs::write(&pak, b"original").unwrap();
        fs::write(&sig, b"original sig").unwrap();
        let mut mods = Mods::new(&data);
        mods.toggle("Voice.pak");
        let mut fighters = crate::packages::install::Library::open(&data);
        let mut drops = Drops::default();
        for accept in [false, true] {
            drops.queue(vec![archive.clone()]);
            let start = Instant::now();
            let mut asked = false;
            while drops.busy() || mods.adding() || fighters.view.checking {
                drops.advance(&data, &mut fighters, &mut mods);
                mods.poll();
                fighters.poll(&data);
                if fighters.view.replace.is_some() {
                    fighters.change(&data, mvs_ui::launcher::FighterAction::Cancel);
                }
                if mods.view(false, false).replace.is_some() {
                    assert!(!asked);
                    asked = true;
                    assert_eq!(fs::read(&pak).unwrap(), b"original");
                    assert_eq!(fs::read(&sig).unwrap(), b"original sig");
                    mods.replace(accept);
                }
                assert!(start.elapsed().as_secs() < 30, "{:?}", mods.notes);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(asked && !mods.list.mods[0].on);
            if accept {
                assert_eq!(fs::read(&pak).unwrap(), b"new voice");
                assert_eq!(fs::read(&sig).unwrap(), b"new sig");
            } else {
                assert_eq!(fs::read(&pak).unwrap(), b"original");
                assert_eq!(fs::read(&sig).unwrap(), b"original sig");
            }
        }
        drop(fighters);
        fs::remove_dir_all(data).unwrap();
    }

    /// One drag operation publishes separate mods without enabling a new fighter, stage or mode.
    #[cfg(feature = "custom-fighters")]
    #[test]
    fn a_mixed_archive_publishes_separate_mods_and_keeps_gameplay_off() {
        use std::fs;
        let data = temp("mixed");
        let source = data.join("platform");
        mvs_stage::package::landing(&source, "landing", "Landing").unwrap();
        let archive = data.join("download.zip");
        fs::write(
            &archive,
            zip_of(&[
                ("bot/fighter.toml", b"format=2\nid='mod.test.bot'\nversion=1\nname='Bot'\nspeed=1400\n"),
                ("level/stage.toml", &fs::read(source.join("stage.toml")).unwrap()),
                ("level/layout.json", &fs::read(source.join("layout.json")).unwrap()),
                (
                    "round/mode.toml",
                    b"format=1\nid='points'\nversion='1'\nname='Points'\ntarget=3\nzone='switch'\nhold=15\n",
                ),
                ("Voice.pak", b"cosmetic"),
            ]),
        )
        .unwrap();
        let mut mods = Mods::new(&data);
        let mut fighters = crate::packages::install::Library::open(&data);
        let mut drops = Drops::default();
        drops.queue(vec![archive]);
        let start = Instant::now();
        loop {
            drops.content.poll(&data, false);
            drops.advance(&data, &mut fighters, &mut mods);
            mods.poll();
            fighters.poll(&data);
            if !drops.busy()
                && !drops.content.busy()
                && !mods.adding()
                && !fighters.view.checking
                && !fighters.view.rows.is_empty()
            {
                break;
            }
            assert!(start.elapsed().as_secs() < 30, "{:?} {}", mods.notes, fighters.view.note);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!fighters.view.rows[0].on);
        let mut view = mvs_ui::launcher::Model::default();
        drops.content.show(&mut view);
        assert!(view.stages.rows.iter().any(|r| r.id == "landing" && !r.on && r.managed), "{:?}", view.stages);
        assert!(view.rules.rows.iter().any(|r| r.id == "points" && !r.on && r.managed), "{:?}", view.rules);
        assert_eq!(mods.list.mods.len(), 1);
        assert!(mods.list.mods[0].on);
        assert_eq!(mods.list.mods[0].file, "Voice.pak");
        drop(fighters);
        fs::remove_dir_all(data).unwrap();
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
