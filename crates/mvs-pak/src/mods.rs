//! The player's mod paks: the list in `mods.json` and the paks it turns on, in the order they lay over the beta's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One mod pak of the mods folder: its file name and whether it is on.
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

/// Brings `list` in line with the `*.pak` files of `mods_dir` (any name; `.sig` and other files are ignored): a new
/// file is appended, on; an entry whose file is gone is dropped; the rest keep their order. True when the list
/// changed.
pub fn scan(mods_dir: &Path, list: &mut ModList) -> bool {
    let mut found: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(mods_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            let is_pak = Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"));
            if is_pak && ent.path().is_file() {
                found.push(name);
            }
        }
    }
    found.sort_by_key(|n| n.to_lowercase());
    let before = list.mods.len();
    list.mods.retain(|m| found.iter().any(|f| f.eq_ignore_ascii_case(&m.file)));
    let mut changed = list.mods.len() != before;
    for name in found {
        if !list.mods.iter().any(|m| m.file.eq_ignore_ascii_case(&name)) {
            list.mods.push(ModEntry { file: name, on: true });
            changed = true;
        }
    }
    changed
}

/// The paks of the mods that are on, in list order (lowest priority first: a later one wins), for
/// [`crate::PakSet::open`] after the beta's; empty when mods are off. A name that is not a plain file name is
/// skipped.
pub fn mod_paks(mods_dir: &Path, list: &ModList) -> Vec<PathBuf> {
    if !list.use_mods {
        return Vec::new();
    }
    list.mods
        .iter()
        .filter(|m| m.on && Path::new(&m.file).file_name().is_some_and(|n| n == m.file.as_str()))
        .map(|m| mods_dir.join(&m.file))
        .collect()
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
    fn scan_and_paks() {
        let d = tmp("scan");
        for n in ["Luffy_P.pak", "MinecraftSteve.pak", "MinecraftSteve.sig", "Sonic_Pv3.5.pak", "readme.txt"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        let mut list = ModList::default();
        assert!(scan(&d, &mut list));
        let names: Vec<&str> = list.mods.iter().map(|m| m.file.as_str()).collect();
        assert_eq!(names, ["Luffy_P.pak", "MinecraftSteve.pak", "Sonic_Pv3.5.pak"]);
        assert!(list.mods.iter().all(|m| m.on));
        assert!(!scan(&d, &mut list));
        // the player's order and switches stay; a gone file drops; a new one lands last
        list.mods.reverse();
        list.mods[0].on = false;
        std::fs::remove_file(d.join("Luffy_P.pak")).unwrap();
        std::fs::write(d.join("new.pak"), b"x").unwrap();
        assert!(scan(&d, &mut list));
        let names: Vec<(&str, bool)> = list.mods.iter().map(|m| (m.file.as_str(), m.on)).collect();
        assert_eq!(names, [("Sonic_Pv3.5.pak", false), ("MinecraftSteve.pak", true), ("new.pak", true)]);
        assert_eq!(mod_paks(&d, &list), vec![d.join("MinecraftSteve.pak"), d.join("new.pak")]);
        list.use_mods = false;
        assert!(mod_paks(&d, &list).is_empty());
        list.use_mods = true;
        list.mods.push(ModEntry { file: "../evil.pak".into(), on: true });
        assert_eq!(mod_paks(&d, &list).len(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
