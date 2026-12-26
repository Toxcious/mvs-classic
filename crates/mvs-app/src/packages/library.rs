//! The fighters a menu or a match may offer, kept between menus: the folder is read and its pictures decoded again
//! only when the player's setting or a file of theirs changed.
use super::{Catalog, Plan, install::Settings};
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

fn files(dir: &Path, out: &mut Stamp) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Ok(m) = entry.metadata() {
            out.push((entry.path(), m.len(), m.modified().ok()));
        }
    }
}

/// What `root` holds now. Of a fighter turned off only its main file is looked at, which holds its id.
fn stamp(root: &Path, catalog: &Catalog) -> Stamp {
    let enabled: BTreeSet<_> = catalog.rows.iter().filter_map(|h| h.file.parent()).collect();
    let mut out = Stamp::new();
    files(root, &mut out);
    for k in 0..out.len() {
        let dir = out[k].0.clone();
        if enabled.contains(dir.as_path()) || (dir == root.join("moves") && enabled.contains(root)) {
            files(&dir, &mut out);
            files(&dir.join("moves"), &mut out);
        } else if let Ok(m) = fs::metadata(dir.join("fighter.toml")) {
            out.push((dir, m.len(), m.modified().ok()));
        }
    }
    for row in &catalog.rows {
        if let (Ok(map), Some(root)) = (row.paths(), row.file.parent()) {
            for folder in map.folders(root) {
                files(&folder, &mut out);
            }
        }
    }
    out.sort_unstable();
    out
}

/// `lab`: the offline Lab, where a creator tests a folder of their own (`MVS_LAB_FIGHTERS`) without installing it.
/// Everywhere else only the fighters the player installed and turned on count.
pub(super) fn catalog(data: &Path, lab: bool) -> Result<Arc<Catalog>, String> {
    let own = lab.then(|| std::env::var_os("MVS_LAB_FIGHTERS")).flatten().filter(|p| !p.is_empty());
    let (root, on) = if let Some(root) = own {
        (PathBuf::from(root), None)
    } else {
        let s = Settings::load(data).ok_or("Could not read fighters.json")?;
        let root = data.join(crate::launcher::folders::FIGHTERS);
        if !s.on || !root.is_dir() {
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
    if let Some(s) = shelves.iter().find(|s| s.root == root && s.on == on && s.stamp == stamp(&root, &s.catalog)) {
        return Ok(s.catalog.clone());
    }
    let catalog = Arc::new(Catalog::scan(&root, on.as_ref())?);
    for warning in &catalog.warnings {
        eprintln!("Lab fighters: {warning}");
    }
    shelves.retain(|s| s.root != root);
    let stamp = stamp(&root, &catalog);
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
    super::rig::cache_at(data);
    let settings = Settings::load(data).ok_or("Could not read fighters.json")?;
    if !settings.on || settings.enabled.is_empty() {
        return Ok(Arc::default());
    }
    let expected = settings.enabled.len();
    let limit = mvs_protocol::fighters::MAX_FIGHTERS;
    if expected > limit {
        return Err(format!("Turn on at most {limit} fighters to play online."));
    }
    let root = data.join(crate::launcher::folders::FIGHTERS);
    let catalog = kept(root, Some(settings.enabled))?;
    // Catalog::headers omits disabled, duplicate and invalid entries.
    if catalog.rows.len() != expected {
        return Err(catalog.warnings.first().cloned().unwrap_or_else(|| {
            format!("Found {} of {expected} enabled fighters. Check the launcher.", catalog.rows.len())
        }));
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
        assert!(online_catalog(&data).is_err());
        fighter(&root, "here", "mod.test.here", "");
        assert!(online_catalog(&data).is_err());
        fighter(&root, "copy", "mod.test.here", "");
        save(&["mod.test.here"]);
        assert!(online_catalog(&data).is_err());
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
        let limit = mvs_protocol::fighters::MAX_FIGHTERS;
        let enabled = (0..=limit).map(|i| format!("mod.test.f{i}")).collect();
        Settings { on: true, enabled }.save(&data).unwrap();
        assert!(online_catalog(&data).unwrap_err().contains(&format!("at most {limit}")));
        fs::write(data.join("fighters.json"), b"broken").unwrap();
        assert!(online_catalog(&data).is_err());
        fs::remove_dir_all(data).unwrap();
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
