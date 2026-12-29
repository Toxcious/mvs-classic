//! Stage and rule switches belong to a profile. Only an exact copy the player has approved
//! may run. The game makes the same decision at startup, even without the launcher.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use mvs_settings::ModTab;
use mvs_stage::package::{self, Package};
use mvs_ui::launcher::{
    FighterName, FighterSwap, LibraryAction, LibraryRow, LibraryView, Note, Tone,
    words::{self, library as w},
};
use serde::{Deserialize, Serialize};

use super::managed;
use crate::rules;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Profile {
    stages_off: bool,
    rules_off: bool,
    bridge_off: bool,
    copies: BTreeMap<String, Copy>,
    archives: BTreeMap<PathBuf, Stamp>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Copy {
    path: PathBuf,
    revision: String,
    on: bool,
    managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    materials_v1: Option<BTreeSet<String>>,
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

impl Profile {
    fn read(data: &Path) -> Result<Self, String> {
        match fs::read(data.join("content.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| w::DAMAGED.into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(io(e)),
        }
    }

    fn recover(data: &Path) -> Result<(Self, Option<Note>), String> {
        let problem = match Self::read(data) {
            Ok(profile) => return Ok((profile, None)),
            Err(e) if e == w::DAMAGED => e,
            Err(e) => return Err(e),
        };
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join(".content.lock"))
            .map_err(io)?;
        lock.try_lock().map_err(|e| e.to_string())?;
        if let Ok(profile) = Self::read(data) {
            return Ok((profile, None));
        }
        let src = data.join("content.json");
        if !src.symlink_metadata().map_err(io)?.is_file() {
            return Err(problem);
        }
        let mut from = fs::File::open(&src).map_err(io)?;
        let name =
            (1..=999).map(|i| format!("content.bad-{i}.json")).find(|f| !data.join(f).exists()).ok_or(w::DAMAGED)?;
        let mut to = fs::File::create_new(data.join(&name)).map_err(io)?;
        std::io::copy(&mut from, &mut to).map_err(io)?;
        to.sync_all().map_err(io)?;
        drop(from);
        let profile = Self::default();
        profile.save(data)?;
        Ok((profile, Some(Note::new(w::recovered(&name), Tone::Warn))))
    }

    fn save(&self, data: &Path) -> Result<(), String> {
        use std::io::Write;
        let temp = data.join(format!(".content-{}.part", std::process::id()));
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let mut file = fs::File::create_new(&temp).map_err(io)?;
        let result = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        result
            .and_then(|()| fs::rename(&temp, data.join("content.json")))
            .inspect_err(|_| {
                let _ = fs::remove_file(temp);
            })
            .map_err(io)
    }

    fn known(&self, item: &Item) -> Option<&Copy> {
        self.copies.get(&item.key()).filter(|c| c.path == item.path && c.revision == item.revision)
    }

    fn checked(&self, item: &Item) -> bool {
        if item.included { !self.bridge_off } else { self.known(item).is_some_and(|c| c.on) }
    }

    fn materials(&self, stage: &Package) -> Option<BTreeSet<String>> {
        let copy = self.copies.get(&format!("stage:{}", stage.id))?;
        if copy.revision != stage.revision || copy.path != real_path(stage.folder.as_deref()?) {
            return None;
        }
        copy.materials_v1.clone()
    }

    fn remember(&mut self, item: &Item, on: bool, managed: bool) {
        self.copies.insert(
            item.key(),
            Copy {
                path: item.path.clone(),
                revision: item.revision.clone(),
                on,
                managed,
                materials_v1: item.materials.clone(),
            },
        );
    }
}

/// A missing or unreadable profile can never activate a downloaded rule.
pub(crate) fn apply_rules(data: &Path, catalog: &mut rules::Catalog) {
    let profile = Profile::read(data).unwrap_or_default();
    for entry in &mut catalog.entries {
        entry.enabled = !profile.rules_off && entry.error.is_none() && profile.checked(&Item::rule(entry));
    }
}

/// Freeze the checked content before any menus, preview requests or matches are built.
pub fn activate(data: &Path) -> Result<(), String> {
    if let Err(why) = managed::recover(data) {
        eprintln!("{why}");
    }
    let profile = Profile::read(data).unwrap_or_default();
    activate_stages(data, &profile, &[])?;
    rules::activate(rules::scan_for_play(&data.join("mods"), |entry| {
        !profile.rules_off && profile.checked(&Item::rule(entry))
    }))
}

/// A picture job uses no rules and needs assets only for the maps in its batch.
/// Read all stage headers so a duplicate ID still excludes both copies.
pub(crate) fn activate_pictures(data: &Path, maps: &[String]) -> Result<(), String> {
    activate_stages(data, &Profile::read(data).unwrap_or_default(), maps)
}

fn stage_catalog(data: &Path, profile: &Profile, maps: &[String]) -> package::Catalog {
    package::scan_indexed(
        &data.join("mods"),
        |id, path| {
            !profile.stages_off
                && (maps.is_empty() || maps.iter().any(|map| map.strip_prefix(package::MAP_PREFIX) == Some(id)))
                && profile.copies.get(&format!("stage:{id}")).is_some_and(|c| c.on && c.path == real_path(path))
        },
        |stage| {
            let item = Item::stage(stage);
            !profile.stages_off && item.problem.is_empty() && profile.checked(&item)
        },
        |stage| profile.materials(stage),
        false,
    )
}

fn activate_stages(data: &Path, profile: &Profile, maps: &[String]) -> Result<(), String> {
    let catalog = stage_catalog(data, profile, maps);
    for (path, reason) in &catalog.errors {
        eprintln!("{}: {reason}", path.display());
    }
    package::activate_catalog(catalog)
}

#[derive(Clone, Debug)]
struct Item {
    id: String,
    name: String,
    version: String,
    author: String,
    kind: &'static str,
    revision: String,
    path: PathBuf,
    scripted: bool,
    included: bool,
    stage_bytes: usize,
    materials: Option<BTreeSet<String>>,
    problem: String,
}

impl Item {
    fn stage(p: &Package) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            version: p.version.clone(),
            author: p.author.clone(),
            kind: "stage",
            revision: p.revision.clone(),
            path: p.folder.as_deref().map(real_path).unwrap_or_default(),
            scripted: p.script.is_some(),
            included: p.included(),
            stage_bytes: p.source_bytes,
            materials: Some(p.scene.as_ref().map(|s| s.used_materials.clone()).unwrap_or_default()),
            problem: mvs_ui::menu::weather::check_layout(&p.layout).err().unwrap_or_default(),
        }
    }

    fn rule(r: &rules::Entry) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            version: r.version.clone(),
            author: r.author.clone(),
            kind: if r.mode { "mode" } else { "mutator" },
            revision: r.revision.clone(),
            path: real_path(&r.path),
            scripted: r.scripted,
            included: false,
            stage_bytes: 0,
            materials: None,
            problem: r.error.clone().unwrap_or_default(),
        }
    }

    fn load(path: &Path, tab: ModTab) -> Result<Self, String> {
        let item =
            if tab == ModTab::Stages { Self::stage(&package::load(path)?) } else { Self::rule(&rules::load(path)?) };
        if !item.problem.is_empty() {
            return Err(item.problem);
        }
        Ok(item)
    }

    fn name(&self) -> FighterName {
        FighterName {
            name: format!(
                "{}  ·  {}{}",
                self.name,
                self.version,
                if self.scripted { format!("  ·  {}", w::SCRIPT) } else { String::new() }
            ),
            creator: self.author.clone(),
            version: 0,
        }
    }

    fn tab(&self) -> ModTab {
        if self.kind == "stage" { ModTab::Stages } else { ModTab::Rules }
    }
    fn key(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }
    fn target(&self) -> Result<&str, String> {
        self.path.file_name().and_then(|n| n.to_str()).ok_or_else(|| w::CHANGED.into())
    }

    fn row(&self, p: &Profile) -> LibraryRow {
        let mut row = LibraryRow {
            id: self.id.clone(),
            name: self.name.clone(),
            detail: w::detail(self.kind, &self.version, &self.author),
            on: p.checked(self),
            included: self.included,
            managed: p.known(self).is_some_and(|x| x.managed),
            problem: self.problem.clone(),
        };
        if self.stage_bytes >= 128 << 20 {
            row.detail.push_str(&format!("  ·  {}", words::size(self.stage_bytes as u64)));
        }
        row
    }

    fn same(&self, other: &Self) -> bool {
        self.path == other.path && self.key() == other.key() && self.revision == other.revision
    }
}

fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Stamp {
    bytes: u64,
    changed: Option<SystemTime>,
}

impl From<fs::Metadata> for Stamp {
    fn from(m: fs::Metadata) -> Self {
        Self { bytes: m.len(), changed: m.modified().ok() }
    }
}

type Files = BTreeMap<PathBuf, Stamp>;

const STAMP_LIMIT: usize = 65536;

/// Check file names, lengths and write times off the window thread. These hints
/// only cache menu rows. Approval and game startup still check the actual bytes.
fn stamps(data: &Path) -> Files {
    fn add(files: &mut Files, path: PathBuf, depth: u8) {
        if depth > 14 || files.len() >= STAMP_LIMIT {
            return;
        }
        let Ok(m) = path.symlink_metadata() else { return };
        if m.file_type().is_symlink() {
            return;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return;
            }
        }
        let dir = m.is_dir();
        files.insert(path.clone(), m.into());
        if dir && let Ok(entries) = fs::read_dir(path) {
            for e in entries.flatten() {
                add(files, e.path(), depth + 1);
            }
        }
    }
    let mut files = Files::new();
    add(&mut files, data.join("content.json"), 0);
    if let Ok(entries) = fs::read_dir(data.join("mods")) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(t) = entry.file_type() else { continue };
            if (t.is_dir() && matches!(mvs_pak::mods::manifest_kind(&path), Some("stage" | "mode" | "mutator")))
                || (t.is_file() && is_zip(&path))
            {
                add(&mut files, path, 0);
            }
        }
    }
    files
}

fn is_zip(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))
}

struct Snapshot {
    files: Files,
    stages: BTreeMap<String, Item>,
}

impl Snapshot {
    fn new(files: Files, items: &[Item]) -> Self {
        let stages = items
            .iter()
            .filter(|i| i.tab() == ModTab::Stages && !i.included)
            .map(|i| (i.id.clone(), i.clone()))
            .collect();
        Self { files, stages }
    }

    fn unchanged(&self, files: &Files, id: &str, path: &Path) -> Option<&Item> {
        let item = self.stages.get(id)?;
        if self.files.len() >= STAMP_LIMIT
            || files.len() >= STAMP_LIMIT
            || !files.contains_key(path)
            || item.path != real_path(path)
        {
            return None;
        }
        let old = self.files.range(path.to_owned()..).take_while(|(p, _)| p.starts_with(path));
        let mut current = files.range(path.to_owned()..).take_while(|(p, _)| p.starts_with(path));
        for (p, s) in old {
            if s.changed.is_none() || current.next() != Some((p, s)) {
                return None;
            }
        }
        current.next().is_none().then_some(item)
    }
}

#[derive(Default)]
struct Inventory {
    items: Vec<Item>,
    stages: LibraryView,
    rules: LibraryView,
    offer: Option<(PathBuf, Stamp)>,
}

impl Inventory {
    fn scan(data: &Path, p: &Profile, files: &Files, previous: Option<&Snapshot>, recheck: Option<&str>) -> Self {
        let root = data.join("mods");
        let mut items = Vec::new();
        let mut reused = Vec::new();
        let catalog = package::scan_indexed(
            &root,
            |id, path| {
                if recheck != Some(id)
                    && let Some(item) = previous.and_then(|last| last.unchanged(files, id, path))
                {
                    reused.push(item.clone());
                    false
                } else {
                    true
                }
            },
            |stage| {
                items.push(Item::stage(stage));
                false
            },
            |stage| p.materials(stage),
            true,
        );
        items.extend(reused);
        items.sort_by(|a, b| b.included.cmp(&a.included).then_with(|| a.id.cmp(&b.id)));
        items.extend(rules::scan(&root).entries.iter().map(Item::rule));
        let mut inventory = Self { items, ..Default::default() };
        for (path, problem) in catalog.errors {
            inventory.stages.rows.push(LibraryRow {
                id: format!("!{}", path.display()),
                name: super::mods::file_name(&path),
                problem,
                ..Default::default()
            });
        }

        inventory
    }

    /// Build the rows once, after any changes to the switches have been saved.
    fn rows(&mut self, data: &Path, p: &Profile, files: &Files) {
        let root = data.join("mods");
        let mut claims = BTreeMap::new();
        for item in &self.items {
            *claims.entry((item.kind == "stage", &item.id)).or_insert(0usize) += 1;
        }
        self.stages.on = !p.stages_off;
        self.rules.on = !p.rules_off;
        for item in &self.items {
            let view = if item.tab() == ModTab::Stages { &mut self.stages } else { &mut self.rules };
            let mut row = item.row(p);
            if item.scripted {
                row.detail.push_str("  ·  ");
                row.detail.push_str(w::SCRIPT);
            }
            if !item.id.is_empty() && claims[&(item.kind == "stage", &item.id)] > 1 {
                row.problem = w::DUPLICATE.into();
                row.on = false;
                row.managed = false;
            } else if p.known(item).is_none() && p.copies.get(&item.key()).is_some_and(|old| old.on) {
                row.detail.push_str("  ·  ");
                row.detail.push_str(w::RECHECK);
            }
            view.rows.push(row);
        }
        self.offer = files
            .iter()
            .find(|(path, stamp)| {
                path.parent() == Some(root.as_path()) && is_zip(path) && p.archives.get(*path) != Some(*stamp)
            })
            .map(|(path, stamp)| (path.clone(), *stamp));
    }

    fn get(&self, tab: ModTab, id: &str) -> Result<Option<&Item>, String> {
        let mut matches = self.items.iter().filter(|row| row.tab() == tab && row.id == id);
        let first = matches.next();
        if matches.next().is_some() {
            return Err(w::DUPLICATE.into());
        }
        Ok(first)
    }

    fn view(&mut self, tab: ModTab) -> &mut LibraryView {
        if tab == ModTab::Stages { &mut self.stages } else { &mut self.rules }
    }
}

#[derive(Clone)]
struct Replace {
    old: Item,
    new: Item,
}

enum Request {
    Scan,
    Drop(PathBuf),
    Replace(Box<Replace>),
    Master,
    Toggle(Item),
    Archive(PathBuf, Stamp, bool),
}

#[derive(Default)]
struct Response {
    pending: Option<Replace>,
    install: Option<(PathBuf, Stamp)>,
    note: Option<Note>,
}

fn perform(
    data: &Path,
    p: &mut Profile,
    inventory: &Inventory,
    tab: ModTab,
    action: Request,
) -> Result<Response, String> {
    let mut result = Response::default();
    let mut install = |new: Item, confirmed: Option<&Item>| -> Result<(), String> {
        let old = inventory.get(tab, &new.id)?;
        if let Some(asked) = confirmed
            && !old.is_some_and(|item| item.same(asked))
        {
            return Err(w::CHANGED.into());
        }
        let mut target = format!("{}-{}", new.kind, new.id);
        let mut on = false;
        if let Some(old) = old {
            if old.same(&new) {
                result.note = Some(Note::new(w::INSTALLED, Tone::Plain));
                return Ok(());
            }
            if !p.known(old).is_some_and(|c| c.managed) || old.included || !old.problem.is_empty() {
                return Err(w::MANUAL.into());
            }
            if confirmed.is_none() {
                result.pending = Some(Replace { old: old.clone(), new });
                return Ok(());
            }
            on = p.checked(old);
            target = old.target()?.to_owned();
        }
        managed::publish(data, &new.path, &target, old.map(|o| o.revision.as_str()), &new.revision)?;
        let installed = Item { path: real_path(&data.join("mods").join(&target)), ..new };
        p.remember(&installed, on, true);
        let mut message =
            if old.is_some() { words::mod_replaced(&installed.name) } else { words::mod_added(&installed.name) };
        let large = installed.stage_bytes >= 128 << 20;
        if large {
            message.push(' ');
            message.push_str(&words::large_mod(installed.stage_bytes as u64));
        }
        result.note = Some(Note::new(message, if large { Tone::Warn } else { Tone::Ok }));
        Ok(())
    };
    match action {
        Request::Scan => return Ok(result),
        Request::Drop(path) => install(Item::load(&path, tab)?, None)?,
        Request::Replace(pair) => install(pair.new, Some(&pair.old))?,
        Request::Master => {
            if tab == ModTab::Stages {
                p.stages_off = !p.stages_off
            } else {
                p.rules_off = !p.rules_off
            }
        }
        Request::Toggle(item) => {
            let old = inventory.get(tab, &item.id)?.filter(|current| current.same(&item)).ok_or(w::CHANGED)?;
            if old.included {
                p.bridge_off = !p.bridge_off;
            } else {
                let on = !p.checked(old);
                if on && !old.problem.is_empty() {
                    return Err(old.problem.clone());
                }
                let managed = p.known(old).is_some_and(|c| c.managed);
                p.remember(old, on, managed);
            }
        }
        Request::Archive(path, stamp, yes) => {
            if path.parent() != Some(&data.join("mods"))
                || path.symlink_metadata().ok().filter(|m| m.is_file()).map(Stamp::from) != Some(stamp)
            {
                return Err(w::CHANGED.into());
            }
            p.archives.insert(path.clone(), stamp);
            if yes {
                result.install = Some((path, stamp));
            }
        }
    }
    Ok(result)
}

struct Update {
    snapshot: Snapshot,
    inventory: Inventory,
    response: Response,
}

fn work(data: &Path, tab: ModTab, action: Request, previous: Option<Arc<Snapshot>>) -> Result<Option<Update>, String> {
    let watching = matches!(action, Request::Scan);
    let recovery = if previous.is_none() {
        managed::recover(data).err().map(|message| Note::new(message, Tone::Warn))
    } else {
        None
    };
    let mut files = stamps(data);
    if watching && previous.as_ref().is_some_and(|last| last.files == files) {
        return Ok(None);
    }
    let (mut profile, reset) = Profile::recover(data)?;
    let recovered = reset.or(recovery);
    let recheck = match &action {
        Request::Toggle(item) => Some(item.id.as_str()),
        Request::Replace(pair) => Some(pair.old.id.as_str()),
        _ => None,
    }
    .filter(|_| tab == ModTab::Stages);
    let mut inventory = Inventory::scan(data, &profile, &files, previous.as_deref(), recheck);
    let mut response = Response { note: recovered, ..Default::default() };
    if !watching {
        fs::create_dir_all(data).map_err(io)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join(".content.lock"))
            .map_err(io)?;
        file.try_lock().map_err(|e| e.to_string())?;
        if stamps(data) != files {
            return Err(w::CHANGED.into());
        }
        let publish = matches!(action, Request::Drop(_) | Request::Replace(_));
        response = perform(data, &mut profile, &inventory, tab, action)?;
        if response.pending.is_none() {
            profile.save(data)?;
            if publish {
                let snapshot = Snapshot::new(files, &inventory.items);
                files = stamps(data);
                inventory = Inventory::scan(data, &profile, &files, Some(&snapshot), None);
            } else {
                let profile_path = data.join("content.json");
                if let Ok(meta) = profile_path.symlink_metadata() {
                    files.insert(profile_path, meta.into());
                }
            }
        }
    }
    if watching && stamps(data) != files && response.note.is_none() {
        return Ok(None);
    }
    inventory.rows(data, &profile, &files);
    let snapshot = Snapshot::new(files, &inventory.items);
    Ok(Some(Update { snapshot, inventory, response }))
}

type Worker = Receiver<Result<Option<Update>, String>>;

/// Serialize publication with confirmation, including the lifetime of a drag-and-drop ZIP.
#[derive(Default)]
pub(super) struct Content {
    inventory: Inventory,
    snapshot: Option<Arc<Snapshot>>,
    worker: Option<(ModTab, Worker)>,
    writing: bool,
    pending: Option<Replace>,
    last_scan: Option<Instant>,
    queue: std::collections::VecDeque<(ModTab, Request)>,
}

impl Content {
    pub fn changing(&self) -> bool {
        self.pending.is_some() || self.writing || !self.queue.is_empty()
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.worker.is_some() || !self.queue.is_empty()
    }

    pub fn install(&mut self, tab: ModTab, path: PathBuf) {
        self.queue.push_back((tab, Request::Drop(path)));
    }

    pub fn change(&mut self, tab: ModTab, action: LibraryAction) {
        let command = match action {
            LibraryAction::Confirm | LibraryAction::Cancel => {
                if !self.pending.as_ref().is_some_and(|pair| pair.old.tab() == tab) {
                    return;
                }
                let Some(pair) = self.pending.take() else { return };
                self.inventory.view(tab).replace = None;
                if action == LibraryAction::Cancel {
                    return;
                }
                Request::Replace(Box::new(pair))
            }
            _ if self.pending.is_some() => return,
            LibraryAction::Master => Request::Master,
            LibraryAction::Toggle(id) => {
                let Ok(Some(item)) = self.inventory.get(tab, &id) else { return };
                Request::Toggle(item.clone())
            }
        };
        self.queue.push_back((tab, command));
    }

    pub fn archive(&mut self, yes: bool) {
        if let Some((path, stamp)) = self.inventory.offer.take() {
            self.queue.push_back((ModTab::Cosmetics, Request::Archive(path, stamp, yes)));
        }
    }

    pub fn remember_archive(&mut self, path: PathBuf, stamp: Stamp) {
        self.queue.push_back((ModTab::Cosmetics, Request::Archive(path, stamp, false)));
    }

    pub fn refresh(&mut self) {
        self.snapshot = None;
        self.last_scan = None;
    }

    pub fn poll(&mut self, data: &Path, open: bool) -> Option<(PathBuf, Stamp)> {
        let mut install = None;
        if let Some((tab, worker)) = &self.worker {
            let result = match worker.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => Err(w::WORKER.into()),
                Err(TryRecvError::Empty) => return None,
            };
            let tab = *tab;
            self.worker = None;
            self.writing = false;
            self.last_scan = Some(Instant::now());
            match result {
                Ok(Some(mut update)) => {
                    self.snapshot = Some(Arc::new(update.snapshot));
                    let response = update.response;
                    self.pending = response.pending;
                    install = response.install;
                    update.inventory.stages.notes = std::mem::take(&mut self.inventory.stages.notes);
                    update.inventory.rules.notes = std::mem::take(&mut self.inventory.rules.notes);
                    self.inventory = update.inventory;
                    if tab == ModTab::Cosmetics
                        && let Some(note) = &response.note
                    {
                        self.inventory.stages.notes.push(note.clone());
                    }
                    let view = self.inventory.view(tab);
                    if let Some(pair) = &self.pending {
                        view.replace = Some(FighterSwap { old: pair.old.name(), new: pair.new.name() });
                    }
                    if let Some(note) = response.note {
                        view.notes.push(note);
                        if view.notes.len() > 8 {
                            view.notes.remove(0);
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    self.snapshot = None;
                    let note = Note::new(error, Tone::Bad);
                    if tab == ModTab::Cosmetics {
                        self.inventory.stages.notes = vec![note.clone()];
                        self.inventory.rules.notes = vec![note];
                    } else {
                        let notes = &mut self.inventory.view(tab).notes;
                        notes.push(note);
                        if notes.len() > 8 {
                            notes.remove(0);
                        }
                    }
                }
            }
            self.inventory.stages.checking = false;
            self.inventory.rules.checking = false;
        }
        if self.pending.is_none() {
            let next = self.queue.pop_front().or_else(|| {
                (open && self.last_scan.is_none_or(|t| t.elapsed() > Duration::from_secs(2)))
                    .then_some((ModTab::Cosmetics, Request::Scan))
            });
            if let Some((tab, action)) = next {
                if !matches!(action, Request::Scan) || self.snapshot.is_none() {
                    self.inventory.stages.checking = true;
                    self.inventory.rules.checking = true;
                }
                let previous = self.snapshot.clone();
                let (tx, rx) = mpsc::channel();
                let data = data.to_owned();
                self.worker = Some((tab, rx));
                self.writing = !matches!(action, Request::Scan);
                std::thread::spawn(move || {
                    let _ = tx.send(work(&data, tab, action, previous));
                });
            }
        }
        install
    }

    pub fn show(&self, m: &mut mvs_ui::launcher::Model) {
        m.stages.clone_from(&self.inventory.stages);
        m.rules.clone_from(&self.inventory.rules);
        m.archive = if self.busy() || m.adding_mod {
            None
        } else {
            self.inventory.offer.as_ref().map(|(p, _)| super::mods::file_name(p))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ModTab::{Rules, Stages};

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mvs-content-{label}-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("mods")).unwrap();
        dir
    }

    fn change(data: &Path, tab: ModTab, action: Request) -> Update {
        work(data, tab, action, None).unwrap().unwrap()
    }

    #[test]
    fn a_picture_batch_checks_only_its_stages_but_rejects_duplicate_ids() {
        let data = temp("picture-batch");
        let mut profile = Profile::default();
        for id in ["first", "second"] {
            let folder = data.join("mods").join(id);
            package::landing(&folder, id, id).unwrap();
            let item = Item::load(&folder, Stages).unwrap();
            profile.remember(&item, true, false);
        }
        let maps = ["map_stage_first".to_owned()];
        let catalog = stage_catalog(&data, &profile, &maps);
        assert!(catalog.stages.iter().any(|s| s.id == "first"));
        assert!(catalog.disabled.iter().any(|s| s == "map_stage_second"));
        assert!(stage_catalog(&data, &profile, &[]).stages.iter().any(|s| s.id == "second"));
        package::landing(&data.join("mods/other"), "first", "Duplicate").unwrap();
        let catalog = stage_catalog(&data, &profile, &maps);
        assert!(catalog.invalid.contains(&maps[0]));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn an_unrelated_switch_reuses_the_row_but_approval_rechecks_the_bytes() {
        let data = temp("row-cache");
        let folder = data.join("mods/stage");
        package::landing(&folder, "landing", "Landing").unwrap();
        let first = change(&data, Stages, Request::Scan);
        let stage = first.inventory.get(Stages, "landing").unwrap().unwrap().clone();
        // Simulate an edit that the folder watcher cannot see.
        let header = folder.join("stage.toml");
        let text = fs::read_to_string(&header).unwrap();
        assert!(text.contains("Landing"));
        fs::write(&header, text.replace("Landing", "Another")).unwrap();
        let snapshot = Snapshot { files: stamps(&data), ..first.snapshot };
        let next = work(&data, Rules, Request::Master, Some(Arc::new(snapshot))).unwrap().unwrap();
        assert_eq!(next.inventory.get(Stages, "landing").unwrap().unwrap().name, "Landing");
        assert!(work(&data, Stages, Request::Toggle(stage), Some(Arc::new(next.snapshot))).is_err());
        assert!(Profile::read(&data).unwrap().copies.is_empty());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn large_stages_show_size_without_changing_approval() {
        let data = temp("budget");
        let folder = data.join("mods/landing");
        package::landing(&folder, "landing", "Landing").unwrap();
        let mut stage = Item::load(&folder, Stages).unwrap();
        let mut p = Profile::default();
        assert!(!stage.row(&p).on);
        p.remember(&stage, true, true);
        stage.stage_bytes = 768 << 20;
        let row = stage.row(&p);
        assert!(row.on && row.managed && row.problem.is_empty());
        assert!(row.detail.contains(&words::size(stage.stage_bytes as u64)));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn manual_stages_need_approval_after_any_change() {
        let data = temp("manual");
        let folder = data.join("mods/handmade");
        package::landing(&folder, "landing", "Landing").unwrap();
        let scanned = change(&data, Stages, Request::Scan);
        let stage = scanned.inventory.get(Stages, "landing").unwrap().unwrap().clone();
        let rows = scanned.inventory.stages.rows;
        assert!(rows.iter().any(|r| r.included && r.on));
        assert!(rows.iter().any(|r| r.id == stage.id && !r.on));
        let paused = change(&data, Stages, Request::Master).inventory.stages;
        assert!(!paused.on);
        assert_eq!(paused.rows, rows);
        let resumed = change(&data, Stages, Request::Master).inventory.stages;
        assert!(resumed.on);
        assert_eq!(resumed.rows, rows);
        let checked = change(&data, Stages, Request::Toggle(stage.clone()));
        let view = checked.inventory.stages;
        assert!(view.on && view.rows.iter().all(|r| r.on && !r.managed));
        let header = folder.join("stage.toml");
        let mut bytes = fs::read(&header).unwrap();
        bytes.extend_from_slice(b"\n# Edited\n");
        fs::write(&header, &bytes).unwrap();
        assert!(work(&data, Stages, Request::Toggle(stage), None).is_err());
        let rescanned = change(&data, Stages, Request::Scan);
        let entry = rescanned.inventory.stages.rows.iter().find(|r| r.id == "landing").unwrap();
        assert!(!entry.on && !entry.managed && entry.problem.is_empty());
        assert_eq!(fs::read(&header).unwrap(), bytes);
        // Existing editable copies remain ordinary manual stages.
        package::editable_copy(&data.join("mods"), "moonbridge_1").unwrap();
        let copy = change(&data, Stages, Request::Scan);
        let item = copy.inventory.get(Stages, "moonbridge_1").unwrap().unwrap().clone();
        assert!(copy.inventory.stages.rows.iter().any(|r| r.id == item.id && !r.on && !r.managed));
        change(&data, Stages, Request::Toggle(item.clone()));
        let saved = change(&data, Stages, Request::Scan);
        assert!(saved.inventory.stages.rows.iter().any(|r| r.id == item.id && r.on && !r.managed));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn stage_replacement_keeps_the_approved_switch_only_after_confirmation() {
        let data = temp("upgrade");
        let source = data.join("source");
        package::landing(&source, "landing", "First").unwrap();
        let mut state = change(&data, Stages, Request::Drop(source));
        let old = state.inventory.get(Stages, "landing").unwrap().unwrap().clone();
        assert!(!Profile::read(&data).unwrap().checked(&old));
        change(&data, Stages, Request::Toggle(old.clone()));
        let source = data.join("next");
        package::landing(&source, "landing", "Second").unwrap();
        state = change(&data, Stages, Request::Drop(source));
        let pending = state.response.pending.unwrap();
        assert!(Profile::read(&data).unwrap().checked(&old));
        assert_eq!(package::load(&old.path).unwrap().name, "First");
        state = change(&data, Stages, Request::Replace(Box::new(pending)));
        let new = state.inventory.get(Stages, "landing").unwrap().unwrap();
        assert_eq!(new.name, "Second");
        assert!(Profile::read(&data).unwrap().checked(new));
        assert!(work(&data, Stages, Request::Toggle(old), None).is_err());
        assert!(Profile::read(&data).unwrap().known(new).unwrap().managed);
        assert!(new.path.exists());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn play_waits_for_a_write_and_confirmation_but_not_for_a_folder_watch() {
        let data = temp("pending");
        let mut content = Content::default();
        content.poll(&data, true);
        assert!(content.busy() && !content.changing());
        content.change(Stages, LibraryAction::Master);
        assert!(content.changing());
        let start = Instant::now();
        while content.busy() {
            content.poll(&data, false);
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!content.changing());
        assert!(Profile::read(&data).unwrap().stages_off);
        let stage = Item::stage(package::included());
        content.pending = Some(Replace { old: stage.clone(), new: stage });
        assert!(content.changing());
        content.change(Stages, LibraryAction::Cancel);
        assert!(!content.changing());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn damaged_switches_leave_a_backup_and_no_approved_downloads() {
        let data = temp("bad");
        fs::write(data.join("content.json"), b"{").unwrap();
        let recovered = change(&data, Stages, Request::Scan);
        assert!(recovered.response.note.is_some());
        assert_eq!(fs::read(data.join("content.bad-1.json")).unwrap(), b"{");
        assert!(Profile::read(&data).unwrap().copies.is_empty());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn archive_offers_and_rule_switches_are_independent() {
        let data = temp("rules");
        let path = data.join("mods/round.zip");
        fs::write(&path, b"pending").unwrap();
        let folder = data.join("mods/points");
        fs::create_dir(&folder).unwrap();
        fs::write(
            folder.join("mode.toml"),
            "format=1\nid='points'\nversion='1'\nname='Points'\ntarget=3\nzone='switch'\nhold=15\n",
        )
        .unwrap();
        let next = data.join("mods/second.zip");
        fs::write(&next, b"pending").unwrap();
        let first = change(&data, Rules, Request::Scan);
        let (zip, stamp) = first.inventory.offer.clone().unwrap();
        let entry = first.inventory.get(Rules, "points").unwrap().unwrap();
        assert!(entry.problem.is_empty(), "{}", entry.problem);
        assert!(!rules::Catalog::load(&data).entries[0].enabled);
        change(&data, Rules, Request::Toggle(entry.clone()));
        let answer = change(&data, Rules, Request::Archive(zip, stamp, true));
        assert_eq!(answer.response.install, Some((path.clone(), stamp)));
        let (second, stamp) = answer.inventory.offer.unwrap();
        assert_eq!(second, next);
        change(&data, Rules, Request::Archive(second, stamp, false));
        assert!(rules::Catalog::load(&data).entries[0].enabled);
        assert!(change(&data, Stages, Request::Master).inventory.offer.is_none());
        assert!(rules::Catalog::load(&data).entries[0].enabled);
        fs::write(&path, b"a new download").unwrap();
        let paused = change(&data, Rules, Request::Master).inventory;
        assert!(paused.offer.is_some());
        assert!(!paused.rules.on && paused.rules.rows[0].on);
        assert!(!rules::Catalog::load(&data).entries[0].enabled);
        let resumed = change(&data, Rules, Request::Master).inventory;
        assert!(resumed.rules.on && !resumed.stages.on);
        assert_eq!(resumed.rules.rows, paused.rules.rows);
        assert!(rules::Catalog::load(&data).entries[0].enabled);
        fs::remove_dir_all(data).unwrap();
    }
}
