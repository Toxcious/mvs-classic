//! The fighters a menu or a match may offer, kept between menus: the folder is read and its pictures decoded again
//! only when the player's setting or a file of theirs changed.
use super::{Catalog, Plan, install::Settings};
use mvs_pak::mods::manifest_kind;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::SystemTime,
};

/// Each file's path, size and time.
type Stamp = Vec<(PathBuf, u64, Option<SystemTime>)>;

struct Shelf {
    root: PathBuf,
    on: Option<BTreeSet<String>>,
    stamp: Stamp,
    catalog: Arc<Catalog>,
}
/// The player's folder, and a creator's own while they use the offline Lab.
static SHELVES: Mutex<Vec<Shelf>> = Mutex::new(Vec::new());

// Each archive entry can create three implicit parent directories in addition to the file.
// Never use a partial stamp to reuse an admission result for an oversized manual install.
const PACKAGE_ENTRIES: u64 = 4 * mvs_release::zip::Package::RECORDS;

/// A symbolic link or a junction. Not a file OneDrive keeps online, which also carries a reparse tag.
fn linked(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

/// Only the library itself may be a link. Bind its contents to that target for
/// this scan or installation, keeping the profile's older folder independent.
pub(super) fn resolved(root: &Path) -> Result<PathBuf, String> {
    let error = |e| format!("{}: {e}", root.display());
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(root.into()),
        Err(e) => Err(error(e)),
        Ok(m) if linked(&m) => root.canonicalize().map_err(error),
        Ok(m) if m.is_dir() => Ok(root.into()),
        Ok(_) => Err(format!("{}: expected a folder", root.display())),
    }
}

/// A library contains direct children, even when a loose fighter.toml is present.
/// A creator can instead point at a single package or a folder of examples.
pub(super) fn manifests(root: &Path, installed: bool) -> Result<Vec<PathBuf>, String> {
    let mut roots = vec![];
    if installed {
        let current = resolved(root)?;
        if current.try_exists().map_err(|e| e.to_string())? {
            roots.push(current.clone());
        }
        // Upgrades can be partial. A real package named fighters owns its entire folder.
        if root.file_name().is_some_and(|s| s == crate::launcher::folders::FIGHTERS)
            && let Some(data) = root.parent()
        {
            for old in [current.join("fighters"), data.join("fighters")] {
                if fs::symlink_metadata(&old).is_ok_and(|m| m.is_dir() && !linked(&m))
                    && (current == root || old.canonicalize().is_ok_and(|p| p != current))
                    && manifest_kind(&old).is_none()
                {
                    roots.push(old);
                }
            }
        }
    } else {
        if root.join("fighter.toml").try_exists().map_err(|e| e.to_string())? {
            return Ok(vec![root.join("fighter.toml")]);
        }
        roots.push(root.into());
    }
    let mut files = Vec::new();
    for folder in roots {
        for item in fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))? {
            let item = item.map_err(|e| e.to_string())?;
            if installed && item.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = item.path();
            // On a case-sensitive disk a differently cased manifest still reserves its
            // folder. Include it so the launcher can report the missing lowercase file.
            if item.file_type().is_ok_and(|t| t.is_dir())
                && (fs::symlink_metadata(path.join("fighter.toml")).is_ok()
                    || (cfg!(unix) && manifest_kind(&path) == Some("fighter")))
            {
                files.push(path.join("fighter.toml"));
            } else if !installed && path.extension().is_some_and(|s| s == "json") {
                files.push(path);
            }
            if files.len() > 512 {
                return Err("at most 512 packages".into());
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The JSON fragments of an enabled package can be anywhere in its four-part paths.
/// Walk the directories once, including assets moved through files.toml, without parsing any JSON.
fn files(dir: &Path, depth: u8, left: &mut u64, out: &mut Stamp) -> Result<(), String> {
    for entry in fs::read_dir(dir).into_iter().flatten() {
        *left = left.checked_sub(1).ok_or_else(|| format!("{}: too many entries to watch", dir.display()))?;
        let Ok(entry) = entry else { continue };
        let Ok(m) = entry.metadata() else { continue };
        let path = entry.path();
        let name = path.file_name().unwrap_or_default();
        if m.is_dir() && !linked(&m) && depth < 3 && !name.as_encoded_bytes().starts_with(b".") {
            files(&path, depth + 1, left, out)?;
        }
        // Even an empty or invalid moves directory changes which manifest is accepted.
        if (depth == 0 && name.eq_ignore_ascii_case("moves"))
            || path.extension().is_some_and(|ext| {
                ["json", "toml", "wasm", "bin", "glb", "fasset", "wav", "png"]
                    .iter()
                    .any(|suffix| ext.eq_ignore_ascii_case(suffix))
            })
        {
            out.push((path, m.len(), m.modified().ok()));
        }
    }
    Ok(())
}

/// The Lab can point directly at one package. In a library, only the manifest of a
/// disabled fighter matters, since changing its ID can enable it.
fn stamp(root: &Path, catalog: &Catalog, installed: bool) -> Result<Stamp, String> {
    let mut enabled: BTreeSet<_> = catalog.rows.iter().filter_map(|h| h.file.parent()).collect();
    let mut out = Stamp::new();
    for manifest in manifests(root, installed)? {
        let Some(dir) = manifest.parent() else { continue };
        if manifest.file_name().is_some_and(|s| s == "fighter.toml") && manifest_kind(dir) != Some("fighter") {
            out.push((dir.to_owned(), 0, None));
        } else if enabled.remove(dir) || (!installed && dir == root && manifest == root.join("fighter.toml")) {
            let mut left = PACKAGE_ENTRIES;
            files(dir, 0, &mut left, &mut out)?;
            continue;
        } else if let Ok(meta) = fs::symlink_metadata(dir.join("moves")) {
            // A stray moves directory can exclude an advanced fighter from rows.
            out.push((dir.join("moves"), meta.len(), meta.modified().ok()));
        }
        if let Ok(meta) = fs::symlink_metadata(&manifest) {
            out.push((manifest, meta.len(), meta.modified().ok()));
        } else {
            out.push((manifest, 0, None));
        }
    }
    if !enabled.is_empty() {
        return Err("The mods folder changed. Please try again.".into());
    }
    out.sort_unstable();
    Ok(out)
}

/// `lab`: the offline Lab, where a creator tests a folder of their own (`MVS_LAB_FIGHTERS`) without installing it.
/// Everywhere else only the fighters the player installed and turned on count.
pub(super) fn catalog(data: &Path, lab: bool) -> Result<Arc<Catalog>, String> {
    let own = lab.then(|| std::env::var_os("MVS_LAB_FIGHTERS")).flatten().filter(|p| !p.is_empty());
    let (root, on) = if let Some(root) = own {
        (PathBuf::from(root), None)
    } else {
        let s = Settings::load(data)?;
        let root = data.join(crate::launcher::folders::FIGHTERS);
        if !s.on || s.enabled.is_empty() {
            return Ok(Arc::default());
        }
        (root, Some(s.enabled))
    };
    kept(root, on)
}

fn kept(root: PathBuf, on: Option<BTreeSet<String>>) -> Result<Arc<Catalog>, String> {
    // Held over the scan: a loader that asks meanwhile takes this one's.
    let mut shelves = SHELVES.lock().unwrap_or_else(PoisonError::into_inner);
    cached(&mut shelves, root, on)
}

fn cached(shelves: &mut Vec<Shelf>, root: PathBuf, on: Option<BTreeSet<String>>) -> Result<Arc<Catalog>, String> {
    if on.is_none() && fs::symlink_metadata(&root).is_ok_and(|m| linked(&m)) {
        return Err(format!("{}: expected a fighter folder without links", root.display()));
    }
    if let Some(s) = shelves.iter().find(|s| s.root == root && s.on == on)
        && stamp(&root, &s.catalog, on.is_some()).is_ok_and(|now| s.stamp == now)
    {
        return Ok(s.catalog.clone());
    }
    let catalog = Arc::new(Catalog::scan(&root, on.as_ref())?);
    for warning in &catalog.warnings {
        eprintln!("Lab fighters: {warning}");
    }
    shelves.retain(|s| s.root != root);
    let stamp = match stamp(&root, &catalog, on.is_some()) {
        Ok(stamp) => stamp,
        // A creator's Lab folder can also hold their source tree. It can run uncached,
        // while installed fighters need a stable snapshot to complete online admission.
        Err(_) if on.is_none() => return Ok(catalog),
        Err(why) => return Err(why),
    };
    shelves.insert(0, Shelf { root, on, stamp, catalog: catalog.clone() });
    shelves.truncate(2);
    Ok(catalog)
}

impl Plan {
    /// The fighters to pick from, none loaded yet; `lab` as [`catalog`]'s.
    pub(crate) fn installed(data: &Path, lab: bool) -> Result<Self, String> {
        super::rig::cache_at(data);
        Ok(Self(Arc::default(), catalog(data, lab)?))
    }
}

/// A fighter the player turned on, as a lobby is told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TurnedOn {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub page: String,
    /// `Entry::play`. A match compares its own once loaded: the files can change in between.
    pub play: [u8; 32],
}

type Roster = Result<Arc<[TurnedOn]>, String>;
type Answer = Arc<OnceLock<Roster>>;
struct Asked {
    data: PathBuf,
    catalog: Arc<Catalog>,
    answer: Answer,
}
static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

/// The complete online set or an error. Never report a partially readable set as
/// a smaller one: that could send a modded player into a vanilla queue.
/// None means the worker is still checking files.
pub(crate) fn turned_on(data: &Path) -> Option<Roster> {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    // The hub polls every frame while a validation is pending. Recheck
    // settings and file metadata before handing out even a recent result:
    // a launcher toggle can come just before the player starts a search.
    if asked.as_ref().is_some_and(|a| a.data == data && a.answer.get().is_none()) {
        return None;
    }
    let catalog = match online_catalog(data) {
        Ok(c) if c.rows.is_empty() => {
            *asked = None;
            return Some(Ok(Arc::default()));
        }
        Ok(c) => c,
        Err(e) => {
            *asked = None;
            return Some(Err(e));
        }
    };
    let answer = match asked.as_ref().filter(|a| a.data == data && Arc::ptr_eq(&a.catalog, &catalog)) {
        Some(a) => a.answer.clone(),
        None => ask(&catalog),
    };
    let now = answer.get().cloned();
    *asked = Some(Asked { data: data.to_owned(), catalog, answer });
    now
}

pub(super) fn online_catalog(data: &Path) -> Result<Arc<Catalog>, String> {
    let settings = Settings::load(data)?;
    if !settings.on || settings.enabled.is_empty() {
        return Ok(Arc::default());
    }
    required(data, settings.enabled, false)
}

pub(super) fn online_subset(data: &Path, ids: BTreeSet<String>) -> Result<Arc<Catalog>, String> {
    let settings = Settings::load(data)?;
    if !settings.on || !ids.is_subset(&settings.enabled) {
        return Err("Enabled fighters changed since joining.".into());
    }
    let subset = ids != settings.enabled;
    required(data, ids, subset)
}

fn required(data: &Path, ids: BTreeSet<String>, subset: bool) -> Result<Arc<Catalog>, String> {
    super::rig::cache_at(data);
    let expected = ids.len();
    let limit = mvs_protocol::fighters::MAX_FIGHTERS;
    if expected > limit {
        return Err(mvs_ui::menu::custom_text::fighter_limit(limit));
    }
    let root = data.join(crate::launcher::folders::FIGHTERS);
    // A match reads the selected fighters' pictures from their pinned entries.
    // Leave the full menu catalog on its shelf for results and the next lobby.
    let catalog = if subset {
        let catalog = Catalog::headers(&root, Some(&ids), true)?;
        stamp(&root, &catalog, true)?;
        Arc::new(catalog)
    } else {
        kept(root, Some(ids.clone()))?
    };
    if catalog.rows.len() != expected {
        let mut problems = Vec::new();
        for id in &ids {
            if catalog.rows.iter().any(|r| &r.id == id) {
                continue;
            }
            problems.push(match catalog.rejected.get(id) {
                Some(&i) => format!("{id}: {}", catalog.warnings[i]),
                None => mvs_ui::menu::custom_text::fighter_missing(id),
            });
        }
        return Err(problems.join("\n"));
    }
    Ok(catalog)
}

fn ask(catalog: &Arc<Catalog>) -> Answer {
    let answer = Answer::default();
    let (rows, out) = (catalog.clone(), answer.clone());
    let worker = std::thread::Builder::new().name("fighter-admission".into()).spawn(move || {
        let read = || -> Roster {
            rows.rows
                .iter()
                .map(|h| {
                    Ok(TurnedOn {
                        id: h.id.clone(),
                        name: h.name.clone(),
                        version: h.version,
                        page: h.page.clone(),
                        play: h.play().map_err(|why| format!("{}: {why}", h.id))?,
                    })
                })
                .collect()
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read))
            .unwrap_or_else(|_| Err("Fighter validation failed".into()));
        let _ = out.set(result);
    });
    if let Err(e) = worker {
        let _ = answer.set(Err(e.to_string()));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn fighter(root: &Path, folder: &str, id: &str, extra: &str) {
        fs::create_dir_all(root.join(folder)).unwrap();
        let text = format!("format=2\nid='{id}'\nversion=1\nname='A'\nspeed=500\n{extra}");
        fs::write(root.join(folder).join("fighter.toml"), text).unwrap();
    }

    fn wait(answer: Answer) -> Roster {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(rows) = answer.get() {
                return rows.clone();
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn admission_never_uses_a_partial_or_truncated_roster() {
        let data = std::env::temp_dir().join(format!("mvs-fighter-admission-{}", std::process::id()));
        let root = data.join(crate::launcher::folders::FIGHTERS);
        let save = |ids: &[&str]| {
            Settings { on: true, enabled: ids.iter().map(|s| (*s).into()).collect() }.save(&data).unwrap();
        };
        assert!(online_catalog(&data).unwrap().rows.is_empty());
        save(&["mod.test.here", "mod.test.missing"]);
        assert!(online_catalog(&data).unwrap_err().contains("mod.test.here"));
        fighter(&root, "here", "mod.test.here", "");
        assert!(online_catalog(&data).unwrap_err().contains("mod.test.missing"));
        fighter(&root, "copy", "mod.test.here", "");
        save(&["mod.test.here"]);
        assert!(online_catalog(&data).unwrap_err().contains("duplicate id mod.test.here"));
        fighter(&root, "copy", "mod.test.more", "moves=true");
        save(&["mod.test.here", "mod.test.more"]);
        let both = online_catalog(&data).unwrap();
        assert_eq!(both.rows.len(), 2);
        assert!(wait(ask(&both)).is_err());
        save(&["mod.test.here"]);
        let one = online_catalog(&data).unwrap();
        let roster = wait(ask(&one)).unwrap();
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].play, one.rows[0].load(false).unwrap().play);
        // Folders installed manually need not have the fighter's id.
        fs::write(root.join("here/fighter.portrait.png"), b"broken optional art").unwrap();
        let refreshed = online_catalog(&data).unwrap();
        assert!(!Arc::ptr_eq(&one, &refreshed));
        assert_eq!(wait(ask(&refreshed)).unwrap(), roster);
        save(&["mod.test.here", "mod.test.more"]);
        assert!(!online_catalog(&data).unwrap().warnings.is_empty());
        let subset = online_subset(&data, BTreeSet::from(["mod.test.here".into()])).unwrap();
        assert_eq!(subset.rows.len(), 1);
        assert!(subset.warnings.is_empty(), "a shared subset need not decode the menu portraits again");
        assert_eq!(wait(ask(&subset)).unwrap(), roster);
        let limit = mvs_protocol::fighters::MAX_FIGHTERS;
        let enabled = (0..=limit).map(|i| format!("mod.test.f{i}")).collect();
        Settings { on: true, enabled }.save(&data).unwrap();
        assert!(online_catalog(&data).unwrap_err().contains(&format!("at most {limit}")));
        fs::write(data.join("fighters.json"), b"broken").unwrap();
        assert!(online_catalog(&data).is_err());
        assert!(online_catalog(&data).unwrap().rows.is_empty());
        assert!(super::super::install::take_recovery(&data));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_missing_fighter_is_not_hidden_by_another_fighters_warnings() {
        let data = std::env::temp_dir().join(format!("mvs-fighter-roster-problems-{}", std::process::id()));
        let root = data.join(crate::launcher::folders::FIGHTERS);
        fighter(&root, "here", "mod.test.here", "");
        fs::write(root.join("here/fighter.portrait.png"), b"broken optional art").unwrap();
        let mut enabled = BTreeSet::from(["mod.test.here".into(), "mod.test.missing".into()]);
        Settings { on: true, enabled: enabled.clone() }.save(&data).unwrap();
        assert_eq!(online_catalog(&data).unwrap_err(), mvs_ui::menu::custom_text::fighter_missing("mod.test.missing"));

        // A second fighter has a header error in a manually named folder. Both problems should be visible.
        fighter(&root, "manual", "mod.test.bad", "nonsense=1\n");
        enabled.insert("mod.test.bad".into());
        Settings { on: true, enabled }.save(&data).unwrap();
        let why = online_catalog(&data).unwrap_err();
        assert!(why.contains("mod.test.bad") && why.contains("fighter.toml"));
        assert!(why.contains("mod.test.missing") && !why.contains("portrait"));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn shared_library_ignores_neighbors_and_keeps_both_old_rosters_until_moved() {
        let data = std::env::temp_dir().join(format!("mvs-fighter-shared-{}", std::process::id()));
        let root = data.join("mods");
        let id = "mod.test.one";
        fighter(&root, "one", id, "");
        fighter(&root, "fighters/two", "mod.test.two", "");
        fighter(&data, "fighters/three", "mod.test.three", "");
        fighter(&root, ".staging", id, "");
        fighter(&root, "", id, "jump=900\n");
        fs::create_dir(root.join("stage")).unwrap();
        let stage = root.join("stage/stage.toml");
        fs::write(&stage, "stage").unwrap();
        let enabled = BTreeSet::from([id.to_string(), "mod.test.two".into(), "mod.test.three".into()]);
        Settings { on: true, enabled: enabled.clone() }.save(&data).unwrap();
        let mut shelves = Vec::new();
        let mut read = || cached(&mut shelves, root.clone(), Some(enabled.clone())).unwrap();
        let all = read();
        assert_eq!(all.rows.len(), 3);
        let roster = wait(ask(&all)).unwrap();
        assert_eq!(wait(ask(&online_catalog(&data).unwrap())).unwrap(), roster);
        fs::write(&stage, "changed").unwrap();
        fs::write(root.join("loose.json"), "unrelated").unwrap();
        fs::write(root.join("art.pak"), "cosmetic").unwrap();
        assert!(Arc::ptr_eq(&all, &read()));
        let conflict = root.join("one/mode.toml");
        fs::write(&conflict, "ambiguous").unwrap();
        assert_eq!(read().rows.len(), 2);
        assert!(online_catalog(&data).unwrap_err().contains(id));
        fs::remove_file(conflict).unwrap();
        fs::rename(root.join("fighters/two"), root.join("two")).unwrap();
        fs::rename(data.join("fighters/three"), root.join("three")).unwrap();
        assert_eq!(wait(ask(&read())).unwrap(), roster);
        fighter(&root, "fighters", id, "");
        assert!(online_catalog(&data).unwrap_err().contains("duplicate id"));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn nested_json_refreshes_the_library_and_single_package_lab() {
        let root = std::env::temp_dir().join(format!("mvs-fighter-nested-{}", std::process::id()));
        let id = "mod.test.active";
        fighter(&root, "active", id, "");
        fighter(&root, "off", "mod.test.off", "");
        let active = root.join("active");
        let nested = Path::new("gameplay/attacks/air");
        fs::create_dir_all(active.join(nested)).unwrap();
        fs::create_dir_all(root.join("off").join(nested)).unwrap();
        let fragment = active.join(nested).join("neutral.json");
        fs::write(&fragment, "{}").unwrap();
        let mut shelves = Vec::new();
        let mut read = || {
            let on = Some(BTreeSet::from([id.to_owned()]));
            [cached(&mut shelves, root.clone(), on).unwrap(), cached(&mut shelves, active.clone(), None).unwrap()]
        };
        let same =
            |a: &[Arc<Catalog>; 2], b: &[Arc<Catalog>; 2]| [Arc::ptr_eq(&a[0], &b[0]), Arc::ptr_eq(&a[1], &b[1])];
        let initial = read();
        fs::write(root.join("off").join(nested).join("other.json"), "{}").unwrap();
        fs::write(fragment.with_extension("txt"), "author notes").unwrap();
        assert_eq!(same(&initial, &read()), [true; 2]);
        fs::write(&fragment, r#"{"frames":20}"#).unwrap();
        let changed = read();
        assert_eq!(same(&initial, &changed), [false; 2]);
        fs::remove_file(&fragment).unwrap();
        let deleted = read();
        assert_eq!(same(&changed, &deleted), [false; 2]);
        fs::create_dir_all(active.join("visuals/fx")).unwrap();
        fs::write(active.join("visuals/fx/smoke.json"), "{}").unwrap();
        assert_eq!(same(&deleted, &read()), [false; 2]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_stray_moves_recovers_a_rejected_fighter() {
        let root = std::env::temp_dir().join(format!("mvs-fighter-stray-{}", std::process::id()));
        let dir = root.join("mod.test.full");
        fs::create_dir_all(dir.join("moves")).unwrap();
        fs::write(dir.join("fighter.toml"), "format=2\nid='mod.test.full'\nversion=1\nname='Test'\nsimulation=1")
            .unwrap();
        let mut shelves = Vec::new();
        let mut read = || cached(&mut shelves, root.clone(), Some(BTreeSet::from(["mod.test.full".into()]))).unwrap();
        assert!(read().rows.is_empty());
        fs::remove_dir(dir.join("moves")).unwrap();
        assert_eq!(read().rows.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn package_watch_is_bounded_and_skips_links() {
        let root = std::env::temp_dir().join(format!("mvs-fighter-entries-{}", std::process::id()));
        let dir = root.join("fighter");
        fs::create_dir_all(dir.join("a/b/c/d")).unwrap();
        fs::write(dir.join("a/b/c/d/deep.json"), "{}").unwrap();
        fs::write(root.join("outside.json"), "{}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, dir.join("link")).unwrap();
        let mut out = Stamp::new();
        let mut left = PACKAGE_ENTRIES;
        files(&dir, 0, &mut left, &mut out).unwrap();
        assert!(out.is_empty());
        let mut left = 2;
        assert!(files(&dir, 0, &mut left, &mut out).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_fighters_turned_on_are_read_and_kept_until_a_file_changes() {
        let data = std::env::temp_dir().join(format!("mvs-fighter-shelf-{}", std::process::id()));
        let root = data.join(crate::launcher::folders::FIGHTERS);
        fighter(&root, "mod.test.on", "mod.test.on", "");
        fighter(&root, "mod.test.off", "mod.test.off", "");
        fighter(&root, "mod.test.broken", "mod.test.broken", "nonsense=1\n");
        // A folder under another name that breaks: its own id line says whether it is turned off.
        fighter(&root, "copy", "mod.test.copied", "[[[");
        fs::write(root.join("mod.test.off/fighter.portrait.png"), b"no picture").unwrap();
        fs::write(root.join("Old.json"), b"{}").unwrap();
        let settings = |on: bool, ids: &[&str]| {
            let s = Settings { on, enabled: ids.iter().map(|s| (*s).to_owned()).collect() };
            s.save(&data).unwrap();
            catalog(&data, false).unwrap()
        };
        assert!(settings(false, &["mod.test.on"]).rows.is_empty());
        let a = settings(true, &["mod.test.on"]);
        assert_eq!(a.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["mod.test.on"]);
        assert!(a.warnings.is_empty(), "{:?}", a.warnings);
        // Other tests open independent installations and can evict both shared shelves.
        // Exercise reuse and invalidation on a shelf owned only by this test.
        let mut shelves = Vec::new();
        let mut read = || cached(&mut shelves, root.clone(), Some(Settings::load(&data).unwrap().enabled)).unwrap();
        let first = read();
        assert!(Arc::ptr_eq(&first, &read()));
        assert_eq!(settings(true, &["mod.test.off"]).warnings.len(), 1);
        assert!(!Arc::ptr_eq(&first, &read()));
        assert_eq!(settings(true, &["mod.test.broken"]).warnings.len(), 1);
        assert_eq!(settings(true, &["mod.test.copied"]).warnings.len(), 1);

        settings(true, &["mod.test.on"]);
        let b = read();
        assert!(Arc::ptr_eq(&b, &read()));
        fighter(&root, "mod.test.on", "mod.test.on", "jump=900\n");
        let c = read();
        assert!(!Arc::ptr_eq(&b, &c));
        let limit = Instant::now() + Duration::from_secs(30);
        let told = loop {
            if let Some(rows) = turned_on(&data) {
                break rows.unwrap();
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(told.len(), 1);
        assert_eq!((told[0].id.as_str(), told[0].version), ("mod.test.on", 1));
        assert_eq!(told[0].play, c.rows[0].load(false).unwrap().play);
        settings(false, &["mod.test.on"]);
        assert!(turned_on(&data).unwrap().unwrap().is_empty());
        fs::remove_dir_all(data).unwrap();
    }
}
