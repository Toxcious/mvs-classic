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
        ModList::read(path).unwrap_or_default()
    }

    /// Only a new profile defaults to all cosmetics on. Keep unreadable settings
    /// separate from damaged JSON so a launcher can safely recover the latter.
    pub fn read(path: &Path) -> std::io::Result<ModList> {
        use std::{fs, io};
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
            Ok(meta) if !meta.is_file() => return Err(io::ErrorKind::InvalidInput.into()),
            Ok(_) => {}
        }
        serde_json::from_slice(&fs::read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// Publish the complete profile in one rename. A failed write must never leave a
    /// truncated list which the next start would interpret as every cosmetic enabled.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let text = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let part = path.with_extension(format!("{}.part", std::process::id()));
        let mut out = std::fs::File::create_new(&part)?;
        let result = out.write_all(&text).and_then(|()| out.sync_all());
        drop(out);
        result.and_then(|()| std::fs::rename(&part, path)).inspect_err(|_| {
            let _ = std::fs::remove_file(part);
        })
    }
}

/// Manifest names reserve the folder even if their contents cannot be read or supported.
pub fn manifest(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    if !ext.eq_ignore_ascii_case("toml") {
        return None;
    }
    ["fighter", "stage", "mutator", "mode"].into_iter().find(|k| stem.eq_ignore_ascii_case(k))
}

/// Classify a single package, never a library root. Do not follow a manifest link or parse the file.
/// A second manifest (including a case variant), or an incomplete directory read, leaves no safe owner.
pub fn manifest_kind(dir: &Path) -> Option<&'static str> {
    match owner(dir) {
        Ok(kind) => kind,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some("ambiguous"),
    }
}

fn owner(dir: &Path) -> std::io::Result<Option<&'static str>> {
    let mut kind = None;
    for item in std::fs::read_dir(dir)? {
        if let Some(owner) = item?.file_name().to_str().and_then(manifest)
            && kind.replace(owner).is_some()
        {
            return Ok(Some("ambiguous"));
        }
    }
    Ok(kind)
}

/// What the launcher and importer can use. Keys stay relative to the original cosmetic root,
/// even if an old installation has to be read in place. Disputed entries have no usable path.
#[derive(Default)]
pub struct Cosmetics {
    pub files: Vec<(String, PathBuf)>,
    pub conflicts: Vec<(String, PathBuf, PathBuf)>,
    pub manifests: Vec<(String, &'static str)>,
    pub loose: Vec<String>,
    pub deep: Vec<String>,
    unreadable: Vec<String>,
}

fn is_pak(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"))
}

fn legacy_key(key: &str) -> Option<&str> {
    let (folder, name) = key.split_once('/')?;
    (folder.eq_ignore_ascii_case("cosmetics") && plain_name(key)).then_some(name)
}

impl Cosmetics {
    /// One level of ordinary folders, plus the 0.5 cosmetic library. A loose manifest must
    /// never claim the library. Links below it and the installer's private folders are skipped.
    pub fn read(root: &Path, list: &ModList) -> Option<Self> {
        let mut found = Self::default();
        let mut legacy = Vec::new();
        for item in std::fs::read_dir(root).ok()? {
            let item = item.ok()?;
            let Ok(name) = item.file_name().into_string() else { continue };
            if name.starts_with('.') || !plain_name(&name) {
                continue;
            }
            if manifest(&name).is_some() {
                found.loose.push(name);
                continue;
            }
            let ty = item.file_type().ok()?;
            let path = item.path();
            if ty.is_file() && is_pak(&path) {
                found.files.push((name, path));
            } else if ty.is_dir() {
                let old = name.eq_ignore_ascii_case("cosmetics");
                match owner(&path) {
                    Ok(Some(kind)) => found.manifests.push((name, kind)),
                    Ok(None) if old => legacy.push(path),
                    Ok(None) => found.folder(&path, &name),
                    Err(_) => found.unreadable.push(if old { String::new() } else { format!("{name}/") }),
                }
            }
        }
        for path in legacy {
            // A 0.4 folder named cosmetics may be a real mod. Its explicit saved key distinguishes
            // it from a 0.5 loose pak. With two copies and only a loose key, neither has priority.
            let Ok(items) = std::fs::read_dir(&path) else {
                found.unreadable.push(String::new());
                continue;
            };
            let mut loose = Vec::new();
            for item in items {
                let item = item.ok()?;
                let Ok(name) = item.file_name().into_string() else { continue };
                if name.starts_with('.') || !plain_name(&name) {
                    continue;
                }
                let ty = item.file_type().ok()?;
                if ty.is_file() && is_pak(&item.path()) {
                    loose.push((name, item.path()));
                } else if ty.is_dir() {
                    match owner(&item.path()) {
                        Ok(None) => found.folder(&item.path(), &name),
                        Ok(Some(_)) => {}
                        Err(_) => found.unreadable.push(format!("{name}/")),
                    }
                }
            }
            for (name, file) in loose {
                let nested = format!("{}/{name}", path.file_name()?.to_str()?);
                let present = |key: &str| found.files.iter().any(|(k, _)| k.eq_ignore_ascii_case(key));
                let saved = |key: &str| list.mods.iter().any(|m| m.file.eq_ignore_ascii_case(key));
                let old_folder = !present(&nested) && saved(&nested) && (present(&name) || !saved(&name));
                found.files.push((if old_folder { nested } else { name }, file));
            }
        }
        found.files.sort_by_cached_key(|(key, path)| (key.to_ascii_lowercase(), path.clone()));
        let mut files = Vec::new();
        for group in found.files.chunk_by(|a, b| a.0.eq_ignore_ascii_case(&b.0)) {
            let (key, path) = &group[0];
            if group.len() == 1 {
                files.push((key.clone(), path.clone()));
            } else {
                for (_, other) in &group[1..] {
                    found.conflicts.push((key.clone(), path.clone(), other.clone()));
                }
            }
        }
        found.files = files;
        Some(found)
    }

    fn folder(&mut self, path: &Path, folder: &str) {
        let Ok(items) = std::fs::read_dir(path) else {
            self.unreadable.push(format!("{folder}/"));
            return;
        };
        for item in items {
            let Ok(item) = item else {
                self.unreadable.push(format!("{folder}/"));
                continue;
            };
            let Ok(name) = item.file_name().into_string() else { continue };
            if name.starts_with('.') || !plain_name(&name) {
                continue;
            }
            let path = item.path();
            let Ok(ty) = item.file_type() else { continue };
            if ty.is_file() && is_pak(&path) {
                self.files.push((format!("{folder}/{name}"), path));
            } else if ty.is_dir()
                && manifest_kind(&path).is_none()
                && std::fs::read_dir(&path).is_ok_and(|mut rd| rd.any(|e| e.is_ok_and(|e| is_pak(&e.path()))))
            {
                self.deep.push(format!("{folder}/{name}"));
            }
        }
    }

    /// The actual on-disk spelling, even if a saved key used different case.
    pub fn path(&self, key: &str) -> Option<&Path> {
        self.files.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, p)| p.as_path())
    }

    /// Keep saved positions and switches, including a disputed entry's slot. If two old keys
    /// map to the one remaining file, either disabled switch keeps that file disabled.
    pub fn reconcile(&self, list: &mut ModList, waits: impl Fn(&str) -> bool) -> bool {
        let mut keys: Vec<&str> = self.files.iter().map(|(key, _)| key.as_str()).collect();
        keys.extend(self.conflicts.iter().map(|(key, _, _)| key.as_str()));
        keys.sort_by_cached_key(|k| k.to_lowercase());
        let present = |key: &str| keys.iter().any(|k| k.eq_ignore_ascii_case(key));
        let mut mods: Vec<ModEntry> = Vec::new();
        for item in &list.mods {
            let mut entry = item.clone();
            if !present(&entry.file) {
                if let Some(name) = legacy_key(&entry.file).filter(|k| present(k)) {
                    entry.file = name.to_owned();
                } else if !waits(&entry.file)
                    && !self
                        .unreadable
                        .iter()
                        .any(|p| entry.file.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p)))
                {
                    continue;
                }
            }
            if let Some(old) = mods.iter_mut().find(|m| m.file.eq_ignore_ascii_case(&entry.file)) {
                old.on &= entry.on;
            } else {
                mods.push(entry);
            }
        }
        for key in keys {
            if !mods.iter().any(|m| m.file.eq_ignore_ascii_case(key)) {
                mods.push(ModEntry { file: key.to_owned(), on: true });
            }
        }
        if list.mods == mods {
            return false;
        }
        list.mods = mods;
        true
    }
}

/// Append new paks on, dropping missing files unless they are waiting or their folder
/// could not be read. Returns true if the saved list changed.
pub fn scan(mods_dir: &Path, list: &mut ModList, waits: impl Fn(&str) -> bool) -> bool {
    Cosmetics::read(mods_dir, list).is_some_and(|found| found.reconcile(list, waits))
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
    // Recheck ownership here: the list may predate a manifest copied into a cosmetic folder.
    let Some(found) = Cosmetics::read(mods_dir, list) else { return Vec::new() };
    list.mods.iter().filter(|m| m.on).filter_map(|m| found.path(&m.file).map(Path::to_owned)).collect()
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
        assert_eq!(ModList::read(&path).unwrap(), ModList::default());
        let list = ModList {
            use_mods: false,
            mods: vec![ModEntry { file: "A_P.pak".into(), on: false }, ModEntry { file: "b.pak".into(), on: true }],
        };
        list.save(&path).unwrap();
        assert_eq!(ModList::load(&path), list);
        let part = path.with_extension(format!("{}.part", std::process::id()));
        std::fs::write(&part, b"busy").unwrap();
        assert!(ModList::default().save(&path).is_err());
        assert_eq!(std::fs::read(&part).unwrap(), b"busy");
        assert_eq!(ModList::load(&path), list);
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(ModList::load(&path), ModList::default());
        assert_eq!(ModList::read(&path).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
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
        // A manifest copied last owns its entire folder, even before the next scan.
        std::fs::write(d.join("shrek/STAGE.toml"), b"broken").unwrap();
        assert_eq!(manifest_kind(&d.join("shrek")), Some("stage"));
        assert_eq!(mod_paks(&d, &list), [d.join("Luffy_P.pak")]);
        std::fs::write(d.join("shrek/fighter.toml"), b"").unwrap();
        std::fs::write(d.join("fighter.toml"), b"").unwrap();
        std::fs::create_dir(d.join(".staging")).unwrap();
        std::fs::write(d.join(".staging/private.pak"), b"x").unwrap();
        assert_eq!(manifest_kind(&d.join("shrek")), Some("ambiguous"));
        assert!(scan(&d, &mut list, |_| false));
        assert_eq!(list.mods.len(), 1);
        assert_eq!(mod_paks(&d, &list), [d.join("Luffy_P.pak")]);
        let before = list.clone();
        assert!(!scan(&d.join("gone"), &mut list, |_| false));
        assert_eq!(list, before);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
