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

/// A mod's name as the launcher shows it: the file's name without `.pak`, then without a trailing `_P`
/// (`Luffy_P.pak` is "Luffy", `Sonic_Pv3.5.pak` "Sonic_Pv3.5", `MinecraftSteve.pak` "MinecraftSteve").
pub fn display_name(file: &str) -> String {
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
    /// Paths of gameplay files (Blueprints, data tables, CharacterData, SkinData, collision): ignored, said.
    pub gameplay: Vec<String>,
    /// Files whose build failed: the beta's entry stays for them.
    pub failures: Vec<ModFailure>,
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
