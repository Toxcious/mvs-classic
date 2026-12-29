//! A stage's immutable checked files. The launcher lists all valid stages and their errors.
//! The game installs just its selection before preparing the UI, match or replay.

mod files;
mod read;
mod revisions;
#[cfg(test)]
mod tests;
mod validate;

use crate::{Layout, audio::Ambience, camera::Preview, logic::Logic, scene::Scene};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, OnceLock, Weak},
};

pub use files::{MAX_BYTES, MAX_FILE, MAX_FILES, file_limit};

pub const FORMAT: u32 = 1;
pub const MAP_PREFIX: &str = "map_stage_";
const BRIDGE: &str = "moonbridge";
const MANIFEST: &str = "stage.toml";
const LAYOUT: &str = "layout.json";
pub type Files = BTreeMap<String, Arc<[u8]>>;

#[derive(Clone, Debug)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub page: Option<String>,
    pub map: String,
    pub folder: Option<PathBuf>,
    /// Only referenced files. The compiler, renderer, sound engine and packer all see these same bytes.
    pub files: Files,
    pub source_bytes: usize,
    // Catalog entries share an active load without keeping it alive between matches.
    resident: Option<Arc<Mutex<Weak<Package>>>>,
    pub layout: Layout,
    pub logic: Option<Logic>,
    pub scene: Option<Scene>,
    pub camera: Option<Preview>,
    pub audio: Ambience,
    pub script: Option<Arc<[u8]>>,
    pub program: Option<Arc<dyn mvs_script::WorldProgram>>,
    /// Online agreement and replay identity, independent of display text and source formatting.
    pub digest: String,
    pub gameplay: String,
    pub presentation: String,
    /// Launcher approval covers exact file names and bytes, including metadata.
    pub revision: String,
}

impl Package {
    pub fn included(&self) -> bool {
        self.folder.is_none()
    }

    /// Menu entries carry an exact revision. Load the selected files on a worker and
    /// check that revision again before attaching any of them to a preview or match.
    pub fn acquire(&self) -> Result<Option<Arc<Self>>, String> {
        let Some(slot) = &self.resident else { return Ok(None) };
        let mut slot = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(active) = slot.upgrade() {
            return Ok(Some(active));
        }
        let folder = self.folder.as_ref().ok_or("missing stage folder")?;
        let mut stage = read::full(folder)?;
        if stage.revision != self.revision || stage.digest != self.digest || stage.id != self.id {
            return Err(format!("{} changed after approval", self.name));
        }
        stage.program.clone_from(&self.program);
        let stage = Arc::new(stage);
        *slot = Arc::downgrade(&stage);
        Ok(Some(stage))
    }

    /// The replay writer can take a lease before the world is released.
    pub fn resident(&self) -> Option<Arc<Self>> {
        self.resident.as_ref()?.lock().unwrap_or_else(std::sync::PoisonError::into_inner).upgrade()
    }

    pub fn source_current(&self) -> bool {
        self.folder.as_ref().is_none_or(|folder| read::menu(folder).is_ok_and(|now| now.revision == self.revision))
    }

    fn compile(mut self) -> Result<Self, String> {
        if self.program.is_none()
            && let Some(bytes) = &self.script
        {
            let program = mvs_script::compile_world(bytes, mvs_script::Interface::Stage)
                .map_err(|why| format!("stage script: {why}"))?;
            self.program = Some(program);
        }
        Ok(self)
    }
}

#[derive(Default, Debug)]
pub struct Catalog {
    pub stages: Vec<Package>,
    pub errors: Vec<(PathBuf, String)>,
    pub disabled: Vec<String>,
    pub invalid: Vec<String>,
}

/// The read-only inventory is embedded. A disk manifest can never assign this origin.
pub fn included() -> &'static Package {
    static PACKAGE: LazyLock<Package> = LazyLock::new(|| {
        let geometry = zstd::bulk::decompress(include_bytes!("../layouts/moonbridge/geometry.json.zst"), 12 << 20)
            .expect("the editable Moonbridge geometry");
        let files = Files::from([
            (MANIFEST.into(), Arc::from(include_bytes!("../layouts/moonbridge/stage.toml").as_slice())),
            (LAYOUT.into(), Arc::from(crate::SHIPPED_FILES[0].as_bytes())),
            ("scene.json".into(), Arc::from(include_bytes!("../layouts/moonbridge/scene.json").as_slice())),
            ("audio.json".into(), Arc::from(include_bytes!("../layouts/moonbridge/audio.json").as_slice())),
            ("geometry.json".into(), Arc::from(geometry)),
        ]);
        read::package(files, None).expect("the included Moonbridge stage")
    });
    &PACKAGE
}

/// Check one creator folder or an installation candidate. No settings, switches or writes.
pub fn load(folder: &Path) -> Result<Package, String> {
    read::full(folder)?.compile()
}

/// Check the private copy against the exact stage that made the recording. The recorder owns the
/// source path. Neither this step nor loading an unapproved revision compiles replacement code.
pub fn verify_copy(folder: &Path, original: &Package) -> Result<(), String> {
    let copy = read::menu(folder)?;
    if copy.id != original.id || copy.revision != original.revision || copy.digest != original.digest {
        return Err("stage changed while saving the replay".into());
    }
    Ok(())
}

/// Check the two recorded component revisions before considering a local package.
pub fn matches_digest(gameplay: &str, presentation: &str, digest: &str) -> bool {
    [gameplay, presentation]
        .into_iter()
        .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        && revisions::combined(gameplay, presentation) == digest
}

/// Open only a trusted cache location provided by the local profile. No global selection changes,
/// including for a currently active stage with this same ID. The last world or layout releases it.
pub fn replay(folder: &Path, map: &str, digest: &str, base: &str) -> Result<Arc<Layout>, String> {
    let stage = read::full(folder)?;
    if stage.map != map || stage.digest != digest || stage.layout.base != base {
        return Err("the saved stage differs from the recording".into());
    }
    let mut layout = stage.layout.clone();
    layout.replay = Some(Arc::new(stage.compile()?));
    Ok(Arc::new(layout))
}

/// StageData lives below this crate. Its attachment is supplied only by layout composition and
/// survives rollback and seeks with the immutable data. Never consult the current menu on mismatch.
pub fn for_stage(stage: &mvs_data::stage::StageData) -> Option<&Package> {
    let key = stage.name.strip_prefix(crate::CUSTOM_PREFIX)?;
    match &stage.replay_package {
        Some(source) => source.downcast_ref::<Package>().filter(|p| p.layout.key == key),
        None => lookup(&stage.name),
    }
}

pub fn for_layout(layout: &Layout) -> Option<&Package> {
    match layout.replay.as_deref() {
        Some(p) => (p.layout.key == layout.key).then_some(p),
        None => lookup(&layout.key),
    }
}

/// Read just the stage identity to find conflicts before an installation or full scan.
pub fn id(folder: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(folder).map_err(|e| e.to_string())?;
    if !meta.is_dir() || files::linked(&meta) {
        return Err("expected a regular stage folder".into());
    }
    read::id(&files::header(folder)?)
}

pub fn valid_id(id: &str) -> bool {
    validate::id(id).is_ok()
}

/// Only direct children can be mods. A conflict excludes every claimant, independent of directory order.
pub fn scan(mods: &Path) -> Catalog {
    scan_with(mods, |_| true)
}

/// Check every stage for the launcher. A caller that only needs the rows can collect them in
/// the callback and return false so the large files are released immediately.
pub fn scan_with(mods: &Path, keep: impl FnMut(&Package) -> bool) -> Catalog {
    inspect(mods, |_, _| true, keep, load)
}

/// Game startup. First reject disabled or unknown external folders using just their headers.
/// Check approval against the precise source revision before compiling even a single script.
pub fn scan_for_play(
    mods: &Path,
    consider: impl FnMut(&str, &Path) -> bool,
    approved: impl FnMut(&Package) -> bool,
) -> Catalog {
    inspect(mods, consider, approved, read::menu)
}

/// Reuse the validated material list only after matching the full source revision.
/// Older profiles and newly discovered folders get one full check. The game still
/// checks approval before compiling scripts and repeats asset checks on actual use.
pub fn scan_indexed(
    mods: &Path,
    consider: impl FnMut(&str, &Path) -> bool,
    keep: impl FnMut(&Package) -> bool,
    cached: impl Fn(&Package) -> Option<BTreeSet<String>>,
    launcher: bool,
) -> Catalog {
    inspect(mods, consider, keep, |folder| {
        let mut menu = read::menu(folder)?;
        let materials = if let Some(keys) = cached(&menu) {
            keys
        } else {
            let full = menu.acquire()?.ok_or("missing stage index")?;
            if launcher {
                // A new installation also needs a script check before the launcher offers it.
                return Arc::unwrap_or_clone(full).compile();
            }
            full.scene.as_ref().map(|s| s.used_materials.clone()).unwrap_or_default()
        };
        if let Some(scene) = &mut menu.scene {
            scene.used_materials = materials;
            scene.materials.retain(|name, _| scene.used_materials.contains(name));
            scene.nodes = Vec::new();
            scene.pbr.clear();
            scene.shapes = Vec::new();
            scene.lights = Vec::new();
            scene.particles = Vec::new();
            scene.effects = Default::default();
        }
        Ok(menu)
    })
}

fn inspect(
    mods: &Path,
    mut consider: impl FnMut(&str, &Path) -> bool,
    mut keep: impl FnMut(&Package) -> bool,
    open: impl Fn(&Path) -> Result<Package, String>,
) -> Catalog {
    let mut result = Catalog::default();
    if keep(included()) {
        result.stages.push(included().clone());
    } else {
        result.disabled.push(included().map.clone());
    }
    let entries = match fs::read_dir(mods) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                result.errors.push((mods.to_owned(), e.to_string()));
            }
            return result;
        }
    };
    let mut folders = Vec::new();
    for entry in entries {
        let item = match entry {
            Ok(item) => item,
            Err(e) => {
                result.errors.push((mods.to_owned(), e.to_string()));
                continue;
            }
        };
        let Some(name) = item.file_name().to_str().map(str::to_owned) else { continue };
        if name.starts_with('.') || !mvs_pak::mods::plain_name(&name) {
            continue;
        }
        let path = item.path();
        if !item.metadata().is_ok_and(|m| m.is_dir() && !files::linked(&m)) {
            if name.eq_ignore_ascii_case(MANIFEST) {
                result.errors.push((path, "put stage.toml in its own folder".into()));
            }
            continue;
        }
        match mvs_pak::mods::manifest_kind(&path) {
            Some("stage") => folders.push(path),
            Some("ambiguous") if path.join(MANIFEST).exists() => {
                result.errors.push((path, "expected one stage manifest".into()));
            }
            _ => {}
        }
    }
    folders.sort();
    let mut claims = BTreeMap::<String, Vec<PathBuf>>::new();
    for folder in folders {
        match id(&folder) {
            Ok(id) => claims.entry(id).or_default().push(folder),
            Err(why) => result.errors.push((folder, why)),
        }
    }

    for (id, folders) in claims {
        let map = format!("{MAP_PREFIX}{id}");
        let [folder] = folders.as_slice() else {
            for path in folders {
                result.errors.push((path, format!("more than one stage uses {id}")));
            }
            result.invalid.push(map);
            continue;
        };
        if !consider(&id, folder) {
            result.disabled.push(map);
            continue;
        }
        let candidate = open(folder).and_then(|stage| {
            if id != stage.id {
                return Err("stage.toml changed during the scan".into());
            }

            if !keep(&stage) {
                return Ok(None);
            }
            stage.compile().map(Some)
        });
        match candidate {
            Ok(Some(stage)) => result.stages.push(stage),
            Ok(None) => result.disabled.push(map),
            Err(why) => {
                result.invalid.push(map);
                result.errors.push((folder.clone(), why));
            }
        }
    }
    result
}

struct Selection {
    stages: Vec<Package>,
    by_name: BTreeMap<String, usize>,
    disabled: BTreeSet<String>,
    invalid: BTreeSet<String>,
}

impl Selection {
    fn get(&self, name: &str) -> Option<&Package> {
        self.by_name.get(name).map(|&i| &self.stages[i])
    }
}

static ACTIVE: OnceLock<Selection> = OnceLock::new();

/// Pin a single game's selection. Disabled entries are map names for lobby diagnostics only.
pub fn activate(stages: Vec<Package>, disabled: Vec<String>) -> Result<(), String> {
    activate_catalog(Catalog { stages, disabled, ..Catalog::default() })
}

/// Keep diagnostics about missing revisions without retaining their file contents.
pub fn activate_catalog(catalog: Catalog) -> Result<(), String> {
    let Catalog { stages, disabled, invalid, .. } = catalog;
    let disabled: BTreeSet<String> = disabled.into_iter().collect();
    let invalid: BTreeSet<String> = invalid.into_iter().collect();
    let mut by_name = BTreeMap::new();
    for (index, stage) in stages.iter().enumerate() {
        if disabled.contains(&stage.map) || invalid.contains(&stage.map) {
            return Err(format!("conflicting switches for {}", stage.map));
        }
        for key in [stage.map.clone(), stage.layout.key.clone(), stage.layout.stage_name()] {
            if by_name.insert(key, index).is_some() {
                return Err(format!("repeated stage {}", stage.map));
            }
        }
    }
    let selection = Selection { stages, by_name, disabled, invalid };
    ACTIVE.set(selection).map_err(|_| "the stage library is already active".into())
}

/// Tools that do not load a player profile have the original included inventory.
pub fn active() -> &'static [Package] {
    ACTIVE.get().map_or_else(|| std::slice::from_ref(included()), |s| s.stages.as_slice())
}

pub fn disabled(map: &str) -> bool {
    ACTIVE.get().is_some_and(|s| s.disabled.contains(map))
}

/// Only claim an invalid map if the reader could establish its ID.
pub fn invalid(map: &str) -> bool {
    ACTIVE.get().is_some_and(|s| s.invalid.contains(map))
}

/// Only enabled map names are eligible for selection and online agreement.
pub fn find(map: &str) -> Option<&'static Package> {
    if let Some(selection) = ACTIVE.get() {
        return selection.get(map).filter(|p| p.map == map);
    }
    (map == included().map).then(included)
}

/// Resolve an already chosen layout, map or simulation name. Old recordings can still use the
/// included stage with the switch off. Never use this for eligibility.
pub fn lookup(name: &str) -> Option<&'static Package> {
    let key = name.strip_prefix(crate::CUSTOM_PREFIX).unwrap_or(name);
    if key == BRIDGE || name == included().map {
        return Some(included());
    }
    ACTIVE.get()?.get(name)
}

/// Shared starts, blast box and camera defaults for the two flat examples.
fn flat_layout(id: &str) -> Layout {
    let mut layout = included().layout.clone();
    layout.key = format!("stage_{id}");
    layout.base = crate::BLANK_BASE.into();
    layout.pieces.clear();
    layout.lights.clear();
    layout.hide.clear();
    layout
}

/// A playable first stage. The plain Sky Arena draws its deck without any hidden or added pieces.
pub fn landing(folder: &Path, id: &str, name: &str) -> Result<(), String> {
    let mut layout = flat_layout(id);
    // Map_M011_LargeNoPlat's Floor3, a box of extent 32 scaled by (15, 79, 32.5).
    layout.floor.center = Some([0., 0., -1031.]);
    layout.floor.half_extent = Some([480., 2528., 1040.]);
    let data = serde_json::to_vec_pretty(&layout).map_err(|e| e.to_string())?;
    let files = Files::from([(LAYOUT.into(), Arc::from(data))]);
    create(folder, id, name, files, read::Manifest::landing())
}

/// A stage built from the author's own primitives. The surface matches the explicit
/// floor in the layout. Editing the picture never moves a collision box.
pub fn blank(folder: &Path, id: &str, name: &str) -> Result<(), String> {
    const SCENE: &str = "scene.json";
    let mut layout = flat_layout(id);
    layout.blank = true;
    let mut source = serde_json::to_value(layout).map_err(|e| e.to_string())?;
    source.as_object_mut().expect("a layout is an object").remove("base");
    let data = serde_json::to_vec_pretty(&source).map_err(|e| e.to_string())?;
    let files = Files::from([
        (LAYOUT.into(), Arc::from(data)),
        (SCENE.into(), Arc::from(&include_bytes!("../layouts/blank-scene.json")[..])),
    ]);
    let mut header = read::Manifest::landing();
    header.scene = Some(SCENE.into());
    create(folder, id, name, files, header)
}

/// Copy the public inputs, never a cache or the contents of the local store.
pub fn copy_moonbridge(folder: &Path, id: &str, name: &str) -> Result<(), String> {
    let mut files = included().files.clone();
    let header = read::manifest(&files[MANIFEST])?;
    let layout = crate::SHIPPED_FILES[0].replacen(r#""moonbridge""#, &format!(r#""stage_{id}""#), 1);
    files.insert(LAYOUT.into(), Arc::from(layout.into_bytes()));
    create(folder, id, name, files, header)
}

pub fn editable_copy(mods: &Path, id: &str) -> Result<PathBuf, String> {
    validate::id(id)?;
    let path = mods.join(id);
    let suffix = id.strip_prefix("moonbridge_").unwrap_or(id);
    copy_moonbridge(&path, id, &format!("Moonbridge Copy {suffix}"))?;
    Ok(path)
}

fn create(folder: &Path, id: &str, name: &str, mut files: Files, mut header: read::Manifest) -> Result<(), String> {
    validate::id(id)?;
    header.id = id.into();
    header.name = name.into();
    let text = toml::to_string(&header).map_err(|e| e.to_string())?;
    files.insert(MANIFEST.into(), Arc::from(text.into_bytes()));
    let stage = read::package(files, Some(folder.to_owned()))?;
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // Publish the manifest last. Never replace a file in a folder the author already had.
    for (path, data) in
        stage.files.iter().filter(|(k, _)| k.as_str() != MANIFEST).chain(stage.files.get_key_value(MANIFEST))
    {
        use std::io::Write;
        fs::File::create_new(folder.join(path))
            .and_then(|mut f| f.write_all(data))
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}
