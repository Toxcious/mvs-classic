//! Manifest ownership and validation. Only the fixed script filename is accepted.
use super::{Definition, Entry};
use mvs_sim::world::custom_rules::{Effect, Kind};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    script: Option<String>,
    #[serde(default)]
    settings: Vec<i32>,
    // Mutator
    interval: Option<u32>,
    #[serde(default)]
    effects: Vec<Effect>,
    // Mode
    zone: Option<String>,
    hold: Option<u32>,
    target: Option<u32>,
}

fn read(folder: &Path, file: &str, max: u64) -> Result<Vec<u8>, String> {
    let path = folder.join(file);
    let meta = path.symlink_metadata().map_err(|e| format!("{file}: {e}"))?;
    if !meta.is_file() || meta.is_symlink() || meta.len() > max {
        return Err(format!("{file} must be a regular file of at most {max} bytes"));
    }
    let mut bytes = vec![];
    std::fs::File::open(&path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{file}: {e}"))?;
    if bytes.len() as u64 != meta.len() {
        return Err(format!("{file} changed while loading"));
    }
    Ok(bytes)
}

fn valid_label(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && text.trim() == text && mvs_protocol::names::name_showable(text)
}

fn header(folder: &Path, file: &str) -> Result<(String, String), String> {
    let bytes = read(folder, file, 64 << 10)?;
    let source = String::from_utf8(bytes).map_err(|_| format!("{file} needs UTF-8"))?;
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    let identity: Identity = toml::from_str(&source).map_err(|e| e.to_string())?;
    if !(1..=64).contains(&identity.id.len())
        || !identity.id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
    {
        return Err("id needs 1..64 lowercase letters, digits, underscores or hyphens".into());
    }
    Ok((identity.id, source))
}

/// Keep the bytes paired with the compiled program. The user can change or move the folder
/// between approval, starting a match and saving a replay.
pub(super) struct Files {
    pub manifest: String,
    pub script: Option<Vec<u8>>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Files").field("manifest_bytes", &self.manifest.len()).finish_non_exhaustive()
    }
}

pub(super) struct Source {
    kind: Kind,
    files: Files,
}

impl Source {
    pub(super) fn compile(self, item: &mut Entry) {
        match Definition::compile(
            &item.id,
            &item.name,
            &item.revision,
            &item.default_settings,
            self.kind,
            self.files.script.as_deref(),
        ) {
            Ok(def) => {
                item.definition = Some(def);
                item.files = Some(Arc::new(self.files));
            }
            Err(why) => item.error = Some(why),
        }
    }
}

fn inspect(item: &mut Entry, kind: &str, within_limit: bool) -> Result<Source, String> {
    let file = format!("{kind}.toml");
    let (id, source) = header(&item.path, &file)?;
    item.id = id;
    if !within_limit {
        return Err("at most 128 rule folders can be loaded".into());
    }
    let manifest: Manifest = toml::from_str(&source).map_err(|e| e.to_string())?;
    if manifest.id != item.id || manifest.format != 1 {
        return Err(format!("{file} needs format = 1"));
    }
    if !valid_label(&manifest.name, 64)
        || !valid_label(&manifest.version, 32)
        || (!manifest.author.is_empty() && !valid_label(&manifest.author, 64))
    {
        return Err("check the name, version and author".into());
    }
    item.name = manifest.name;
    item.version = manifest.version;
    item.author = manifest.author;
    item.scripted = manifest.script.is_some();
    let script = match manifest.script.as_deref() {
        None => None,
        Some("rule.wasm") => Some(read(&item.path, "rule.wasm", 256 << 10)?),
        _ => return Err("script needs to be rule.wasm beside the manifest".into()),
    };
    let mut digest = Sha256::new();
    digest.update(file.as_bytes());
    digest.update((source.len() as u64).to_le_bytes());
    digest.update(source.as_bytes());
    if let Some(data) = &script {
        digest.update(data);
    }
    item.revision = format!("{:x}", digest.finalize());
    let kind = if item.mode {
        if manifest.interval.is_some() || !manifest.effects.is_empty() {
            return Err("mode.toml cannot schedule hazards".into());
        }
        if manifest.zone.as_deref().is_some_and(|s| !valid_label(s, 96)) {
            return Err("zone needs the name of a stage sensor".into());
        }
        item.zone.clone_from(&manifest.zone);
        Kind::Mode {
            zone: manifest.zone,
            hold: manifest.hold,
            target: manifest.target.ok_or("mode.toml needs target")?,
        }
    } else {
        if manifest.zone.is_some() || manifest.hold.is_some() || manifest.target.is_some() {
            return Err("mutator.toml cannot change scoring".into());
        }
        Kind::Mutator { interval: manifest.interval, effects: manifest.effects }
    };
    item.default_settings = manifest.settings;
    Ok(Source { kind, files: Files { manifest: source, script } })
}

pub(super) fn entry(folder: &Path, kind: &str, within_limit: bool) -> (Entry, Option<Source>) {
    let mut item = Entry {
        path: folder.to_path_buf(),
        name: folder.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        mode: kind == "mode",
        ..Default::default()
    };
    match inspect(&mut item, kind, within_limit) {
        Ok(source) => (item, Some(source)),
        Err(why) => {
            item.error = Some(why);
            (item, None)
        }
    }
}

pub(super) fn owner(folder: &Path) -> Result<&'static str, String> {
    if !folder.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
        return Err("a rule needs an ordinary folder".into());
    }
    let Some(kind @ ("mutator" | "mode")) = mvs_pak::mods::manifest_kind(folder) else {
        return Err("expected one mutator.toml or mode.toml".into());
    };
    Ok(kind)
}

/// Read the identity without opening or compiling a guest.
pub fn id(folder: &Path) -> Result<String, String> {
    let kind = owner(folder)?;
    header(folder, &format!("{kind}.toml")).map(|(id, _)| id)
}

/// Inspect a single package before installing it.
pub fn load(folder: &Path) -> Result<Entry, String> {
    let (mut item, source) = entry(folder, owner(folder)?, true);
    if let Some(source) = source {
        source.compile(&mut item);
    }
    match item.error.take() {
        Some(why) => Err(why),
        None => Ok(item),
    }
}
