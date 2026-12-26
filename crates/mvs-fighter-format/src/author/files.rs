//! Optional package-local file names. Logical names stay stable in gameplay and art data.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Default, Debug, PartialEq, Eq, Clone)]
pub struct Files(BTreeMap<String, String>);

fn component(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    part.len() <= 140
        && !part.ends_with(['.', ' '])
        && !stem.is_empty()
        && !matches!(stem.as_str(), "CON" | "AUX" | "NUL" | "PRN")
        && !matches!(stem.as_bytes(), [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9'])
        && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"._- ".contains(&c))
}

/// A symbolic link or a junction. Not a file OneDrive keeps online, which also carries a reparse tag.
fn linked(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

impl Files {
    /// Pass a logical file in the fighter's root, even for nested physical files.
    pub fn read(file: &Path) -> Result<Self, String> {
        let map = file.with_file_name("files.toml");
        match fs::symlink_metadata(&map) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && !linked(&m) => {}
            _ => return Err("files.toml: expected a regular file".into()),
        }
        let bytes = super::regular(&map, "files.toml", 1)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| "files.toml: expected UTF-8")?;
        Self::parse(text)
    }

    fn parse(text: &str) -> Result<Self, String> {
        if super::nesting::too_deep(text).is_some() {
            return Err("files.toml: nested too deeply".into());
        }
        let entries: BTreeMap<String, String> =
            toml::from_str(text).map_err(|e| format!("files.toml: {}", e.message()))?;
        Self::checked(entries)
    }

    fn checked(entries: BTreeMap<String, String>) -> Result<Self, String> {
        if entries.len() > 4096 {
            return Err("files.toml: more than 4096 entries".into());
        }
        let mut names = BTreeSet::new();
        let mut targets = BTreeSet::new();
        for (name, target) in &entries {
            let ext = Path::new(name).extension().and_then(|e| e.to_str());
            if !component(name)
                || !(matches!(name.as_str(), "simulation.json" | "samples.bin" | "presentation.json" | "fighter.wasm")
                    || matches!(ext, Some("png" | "fasset" | "wav" | "glb")))
                || !names.insert(name.to_ascii_lowercase())
                || target.starts_with("moves/")
                || target.split('/').count() > 4
                || !target.split('/').all(component)
                || Path::new(target).extension() != Path::new(name).extension()
                || !targets.insert(target.to_ascii_lowercase())
            {
                return Err(format!("files.toml: invalid or repeated file mapping {name} -> {target}"));
            }
        }
        Ok(Self(entries))
    }

    /// Check every directory at use time, including manually installed packages.
    pub fn resolve(&self, file: &Path) -> Result<PathBuf, String> {
        let Some(target) = file.file_name().and_then(|n| n.to_str()).and_then(|n| self.0.get(n)) else {
            return Ok(file.to_owned());
        };
        let mut path = file.parent().ok_or("missing fighter folder")?.to_owned();
        let mut parts = target.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let meta = fs::symlink_metadata(&path).map_err(|e| format!("files.toml: {target}: {e}"))?;
            if linked(&meta) || if parts.peek().is_some() { !meta.is_dir() } else { !meta.is_file() } {
                return Err(format!("files.toml: expected a regular file without links: {target}"));
            }
        }
        Ok(path)
    }

    /// Keep a small watch list for the launcher's portrait refresh.
    pub fn only(mut self, name: &str) -> Self {
        self.0.retain(|key, _| key == name);
        self
    }

    /// The game watches mapped directories once each, including ones still being copied.
    pub fn folders(&self, root: &Path) -> Vec<PathBuf> {
        let mut dirs = BTreeSet::new();
        for name in self.0.values() {
            if let Some((parent, _)) = name.rsplit_once('/') {
                dirs.insert(parent);
            }
        }
        let mut result = Vec::new();
        for dir in dirs {
            let mut path = root.to_owned();
            if dir.split('/').all(|part| {
                path.push(part);
                fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !linked(&m))
            }) {
                result.push(path);
            }
        }
        result
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A map deep enough to overflow the parser's stack is an error, not a crash.
    #[test]
    fn a_deep_map_is_refused() {
        let deep = format!("a = {}1{}", "{ a.a.a = [".repeat(5000), "] }".repeat(5000));
        assert!(Files::parse(&deep).unwrap_err().contains("nested too deeply"));
        assert!(Files::parse("'fighter.wav' = 'audio/a.wav'").is_ok());
    }

    #[test]
    fn reject_unsafe_names_and_collisions() {
        for target in [
            "../x.wav",
            "a/../x.wav",
            "/x.wav",
            r"c:\x.wav",
            "a//x.wav",
            "aux.wav",
            "dir./x.wav",
            "x.exe",
            "a/b/c/d/x.wav",
            "moves/x.wav",
            "x.wav:stream",
            "CON /x.wav",
        ] {
            assert!(Files::checked(BTreeMap::from([("fighter.wav".into(), target.into())])).is_err(), "{target}");
        }
        let pair = |a: &str, b: &str| {
            Files::checked(BTreeMap::from([(a.into(), "a/X.wav".into()), (b.into(), "A/x.wav".into())]))
        };
        assert!(pair("fighter.1.wav", "fighter.2.wav").is_err());
        assert!(Files::checked(BTreeMap::from([("fighter.toml".into(), "new.toml".into())])).is_err());
    }
}
