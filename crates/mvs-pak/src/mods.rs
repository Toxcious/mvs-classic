//! The player's mod paks: the list in `mods.json` and the paks it turns on, in the order they lay over the beta's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One mod pak of the mods folder: its file name (`Name.pak`, or `Folder/Name.pak` for one in a folder of the mods
/// folder) and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModEntry {
    pub file: String,
    #[serde(default = "yes")]
    pub on: bool,
}

/// The mods list: the switch for all mods and the paks in the order they win (a later one over an earlier one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModList {
    #[serde(default = "yes")]
    pub use_mods: bool,
    #[serde(default)]
    pub mods: Vec<ModEntry>,
}

fn yes() -> bool {
    true
}

impl Default for ModList {
    fn default() -> ModList {
        ModList { use_mods: true, mods: Vec::new() }
    }
}

impl ModList {
    /// The list in `path`; a missing or unreadable file is the default list, never an error.
    pub fn load(path: &Path) -> ModList {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Writes the list to `path` (its folder made when missing).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}

/// What `paks_in` finds in a folder: its `*.pak` files by name, and its folders by name and path.
type Found = (Vec<String>, Vec<(String, PathBuf)>);

/// The `*.pak` files of `dir` by name (any name; `.sig` and other files are ignored), and the folders in it; None when
/// it does not read.
fn paks_in(dir: &Path) -> Option<Found> {
    let mut paks = Vec::new();
    let mut folders = Vec::new();
    for ent in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(name) = ent.file_name().into_string() else { continue };
        let path = ent.path();
        if path.is_dir() {
            folders.push((name, path));
        } else if Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")) && path.is_file() {
            paks.push(name);
        }
    }
    Some((paks, folders))
}

/// Brings `list` in line with the `*.pak` files of `mods_dir` and of the folders in it (a mod unzipped into a folder
/// of its own, listed as `Folder/Name.pak`; deeper ones are not): a new file is appended, on; an entry whose file is
/// gone is dropped; the rest keep their order. A folder that does not read (missing, locked) leaves the list as it
/// is. An entry `waits` names is kept without its file. True when the list changed.
pub fn scan(mods_dir: &Path, list: &mut ModList, waits: impl Fn(&str) -> bool) -> bool {
    let Some((mut found, folders)) = paks_in(mods_dir) else { return false };
    for (folder, path) in folders {
        // (a folder that does not read keeps its mods listed: its files are not known to be gone)
        match paks_in(&path) {
            Some((paks, _)) => found.extend(paks.into_iter().map(|p| format!("{folder}/{p}"))),
            None => found.extend(
                list.mods
                    .iter()
                    .filter(|m| m.file.split_once('/').is_some_and(|(f, _)| f == folder))
                    .map(|m| m.file.clone()),
            ),
        }
    }
    found.sort_by_key(|n| n.to_lowercase());
    let before = list.mods.len();
    list.mods.retain(|m| found.iter().any(|f| f.eq_ignore_ascii_case(&m.file)) || waits(&m.file));
    let mut changed = list.mods.len() != before;
    for name in found {
        if !list.mods.iter().any(|m| m.file.eq_ignore_ascii_case(&name)) {
            list.mods.push(ModEntry { file: name, on: true });
            changed = true;
        }
    }
    changed
}

/// Whether `file` names a pak the mods folder may hold: a plain file name, or a folder's and a file's joined by one
/// `/` (no `..`, root, drive or backslash).
pub fn plain_name(file: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && !part.contains(['\\', ':'])
            && Path::new(part).file_name().is_some_and(|n| n == part)
    };
    let parts: Vec<&str> = file.split('/').collect();
    parts.len() <= 2 && parts.iter().all(|p| plain(p))
}

/// The paks of the mods that are on, in list order (lowest priority first: a later one wins), for
/// [`crate::PakSet::open`] after the beta's; empty when mods are off. A name that is not `plain_name` is skipped.
pub fn mod_paks(mods_dir: &Path, list: &ModList) -> Vec<PathBuf> {
    if !list.use_mods {
        return Vec::new();
    }
    list.mods
        .iter()
        .filter(|m| m.on && plain_name(&m.file))
        .map(|m| m.file.split('/').fold(mods_dir.to_path_buf(), |p, part| p.join(part)))
        .collect()
}

/// A mod's name as the launcher shows it: the file's name without `.pak`, then without a trailing `_P`
/// (`Luffy_P.pak` is "Luffy", `Sonic_Pv3.5.pak` "Sonic_Pv3.5", `MinecraftSteve.pak` "MinecraftSteve").
pub fn display_name(file: &str) -> String {
    let file = file.rsplit('/').next().unwrap_or(file);
    let stem = match file.len().checked_sub(4) {
        Some(n) if file.is_char_boundary(n) && file[n..].eq_ignore_ascii_case(".pak") => &file[..n],
        _ => file,
    };
    let stem = stem.strip_suffix("_P").or_else(|| stem.strip_suffix("_p")).unwrap_or(stem);
    stem.to_string()
}

/// A file's size and SHA-256 (lower-case hex), read in chunks: what the mod layer's manifest keeps of a mod pak.
pub fn hash_file(path: &Path) -> std::io::Result<(u64, String)> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        let got = f.read(&mut buf)?;
        if got == 0 {
            break;
        }
        h.update(&buf[..got]);
        n += got as u64;
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((n, hex))
}

/// What the last mod import made of the mods, written beside the mod layer (`<store>/mods/report.json`) by the
/// import and read by the launcher's Mods page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModReport {
    /// The mods the layer was built from, in the order they lay over the beta's (lowest first).
    pub mods: Vec<ModInfo>,
}

/// One mod of a [`ModReport`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModInfo {
    /// The file's name in the mods folder.
    pub file: String,
    /// The pak's bytes and their hash (hex) when the layer was built: a changed file makes the layer stale.
    pub bytes: u64,
    pub hash: String,
    /// What it changes, as the player reads it: per fighter or stage it reaches, the parts ("model", "textures",
    /// "materials", "sounds", "portrait", "effects", "stage"). One mod may reach several fighters.
    pub changes: Vec<ModTarget>,
    /// Its files (package bases) by what they are, for the page's file list: `(path, part)`.
    pub files: Vec<(String, String)>,
    /// Paths of gameplay files (Blueprints, the sim's data tables, collision): ignored, said.
    pub gameplay: Vec<String>,
    /// The SkinData and CharacterData files whose look fields the layer took (names, materials, portraits, colours):
    /// `(path, the fields)`. Their other fields (the skin list, ids, unlocks, tags, the sim's data) stay the beta's.
    #[serde(default)]
    pub looks: Vec<(String, Vec<String>)>,
    /// Files whose build failed: the beta's entry stays for them.
    pub failures: Vec<ModFailure>,
    /// What an entry built over the mod left out instead of failing: a material that does not load (drawn with the
    /// default material), a sub-mesh that does not load (not drawn).
    #[serde(default)]
    pub left_out: Vec<ModLeftOut>,
    /// Paths another mod later in the list also replaces: `(path, the winning mod's file)`.
    pub overridden: Vec<(String, String)>,
    /// Refused whole (a mod for the 2024 game, a pak that does not read): why. Nothing of it is in the layer.
    pub refused: Option<String>,
}

/// A fighter or stage a mod reaches and the parts of it the mod changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModTarget {
    /// The store's key (`shaggy`, `m011`).
    pub key: String,
    /// The name the player reads (from the player's text, or the key when the text has none).
    pub name: String,
    pub parts: Vec<String>,
}

/// A mod file whose build failed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModFailure {
    pub path: String,
    pub kind: String,
    pub reason: String,
}

/// A part of a mod that does not load, left out of the entries built over it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModLeftOut {
    /// The object that does not load.
    pub path: String,
    /// What was done instead, and why it does not load.
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mvs-pak-mods-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip_and_bad_files() {
        let d = tmp("rt");
        let path = d.join("data").join("mods.json");
        assert_eq!(ModList::load(&path), ModList::default());
        let list = ModList {
            use_mods: false,
            mods: vec![ModEntry { file: "A_P.pak".into(), on: false }, ModEntry { file: "b.pak".into(), on: true }],
        };
        list.save(&path).unwrap();
        assert_eq!(ModList::load(&path), list);
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(ModList::load(&path), ModList::default());
        std::fs::write(&path, r#"{"mods":[{"file":"x.pak"}]}"#).unwrap();
        let l = ModList::load(&path);
        assert!(l.use_mods && l.mods == vec![ModEntry { file: "x.pak".into(), on: true }]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn hashes_a_file() {
        let d = tmp("hash");
        std::fs::write(d.join("a.pak"), b"abc").unwrap();
        let (n, h) = hash_file(&d.join("a.pak")).unwrap();
        assert_eq!((n, h.as_str()), (3, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn display_names() {
        assert_eq!(display_name("Luffy_P.pak"), "Luffy");
        assert_eq!(display_name("MinecraftSteve.pak"), "MinecraftSteve");
        assert_eq!(display_name("Sonic_Pv3.5.pak"), "Sonic_Pv3.5");
        assert_eq!(display_name("shrek_p.PAK"), "shrek");
        assert_eq!(display_name("shrek/ShrekV2_P.pak"), "ShrekV2");
    }

    #[test]
    fn scan_and_paks() {
        let d = tmp("scan");
        for n in ["Luffy_P.pak", "MinecraftSteve.pak", "MinecraftSteve.sig", "Sonic_Pv3.5.pak", "readme.txt"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        let mut list = ModList::default();
        assert!(scan(&d, &mut list, |_| false));
        let names: Vec<&str> = list.mods.iter().map(|m| m.file.as_str()).collect();
        assert_eq!(names, ["Luffy_P.pak", "MinecraftSteve.pak", "Sonic_Pv3.5.pak"]);
        assert!(list.mods.iter().all(|m| m.on));
        assert!(!scan(&d, &mut list, |_| false));
        // the player's order and switches stay; a gone file drops; a new one lands last
        list.mods.reverse();
        list.mods[0].on = false;
        std::fs::remove_file(d.join("Luffy_P.pak")).unwrap();
        std::fs::write(d.join("new.pak"), b"x").unwrap();
        assert!(scan(&d, &mut list, |_| false));
        let names: Vec<(&str, bool)> = list.mods.iter().map(|m| (m.file.as_str(), m.on)).collect();
        assert_eq!(names, [("Sonic_Pv3.5.pak", false), ("MinecraftSteve.pak", true), ("new.pak", true)]);
        assert_eq!(mod_paks(&d, &list), vec![d.join("MinecraftSteve.pak"), d.join("new.pak")]);
        list.use_mods = false;
        assert!(mod_paks(&d, &list).is_empty());
        list.use_mods = true;
        for evil in [
            "../evil.pak",
            "a/../evil.pak",
            "a/b/c.pak",
            "/evil.pak",
            "C:evil.pak",
            "a\\evil.pak",
            "a//b.pak",
            "./a.pak",
        ] {
            assert!(!plain_name(evil), "{evil}");
            list.mods.push(ModEntry { file: evil.into(), on: true });
        }
        assert_eq!(mod_paks(&d, &list).len(), 2);
        assert!(plain_name("shrek/ShrekV2_P.pak") && plain_name("Luffy_P.pak"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A mod in a folder of its own is listed by the folder and the file; a folder deeper is not; a mods folder that
    /// does not read leaves the list alone.
    #[test]
    fn scan_one_level_of_folders() {
        let d = tmp("folders");
        std::fs::create_dir_all(d.join("shrek/inner")).unwrap();
        std::fs::write(d.join("shrek/ShrekV2_P.pak"), b"x").unwrap();
        std::fs::write(d.join("shrek/README.txt"), b"x").unwrap();
        std::fs::write(d.join("shrek/inner/deep.pak"), b"x").unwrap();
        std::fs::write(d.join("Luffy_P.pak"), b"x").unwrap();
        let mut list = ModList::default();
        assert!(scan(&d, &mut list, |_| false));
        let names: Vec<&str> = list.mods.iter().map(|m| m.file.as_str()).collect();
        assert_eq!(names, ["Luffy_P.pak", "shrek/ShrekV2_P.pak"]);
        assert_eq!(mod_paks(&d, &list)[1], d.join("shrek").join("ShrekV2_P.pak"));
        let before = list.clone();
        assert!(!scan(&d.join("gone"), &mut list, |_| false));
        assert_eq!(list, before);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
