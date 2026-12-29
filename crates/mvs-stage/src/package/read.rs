//! Stage format 1. Bind references and pin the optional script bytes before checking approval.

use super::{BRIDGE, FORMAT, Files, LAYOUT, MANIFEST, Package, revisions, validate};
use crate::{Layout, audio::Ambience, logic::Logic, scene::Scene};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    format: u32,
    pub id: String,
    pub name: String,
    version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    author: String,
    page: Option<String>,
    layout: String,
    pub(super) scene: Option<String>,
    audio: Option<String>,
    logic: Option<String>,
    script: Option<Script>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Script {
    api: u32,
    module: String,
}

impl Manifest {
    pub(super) fn landing() -> Self {
        Self {
            format: FORMAT,
            id: String::new(),
            name: String::new(),
            version: "1.0.0".into(),
            author: String::new(),
            page: None,
            layout: LAYOUT.into(),
            scene: None,
            audio: None,
            logic: None,
            script: None,
        }
    }
}

/// Bound TOML nesting before parsing. The only table in this format is [script].
pub(super) fn manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "stage.toml: expected UTF-8")?;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let section = line.split('#').next().is_some_and(|s| s.trim() == "[script]");
        let field = line.split_once('=').is_some_and(|(key, value)| {
            key.trim().bytes().all(|c| c.is_ascii_lowercase())
                && value.trim_start().starts_with(['"', '\''])
                && !value.contains("\"\"\"")
                && !value.contains("'''")
        });
        let number = line.split_once('=').is_some_and(|(key, value)| {
            matches!(key.trim(), "api" | "format")
                && value.split('#').next().is_some_and(|s| s.trim().bytes().all(|c| c.is_ascii_digit()))
        });
        if !section && !field && !number {
            return Err(format!("stage.toml:{}: expected a single-line field or [script]", i + 1));
        }
    }
    toml::from_str(text).map_err(|e| format!("stage.toml: {}", e.message()))
}

pub(super) fn id(bytes: &[u8]) -> Result<String, String> {
    let id = manifest(bytes)?.id;
    validate::id(&id)?;
    Ok(id)
}

fn label(field: &str, value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        Err(format!("stage.toml: {field} needs 1 to {max} bytes of plain text"))
    } else {
        Ok(())
    }
}

pub(super) fn package(files: Files, folder: Option<PathBuf>) -> Result<Package, String> {
    parse(files, folder, Default::default(), false)
}

pub(super) fn full(folder: &std::path::Path) -> Result<Package, String> {
    let (files, pending) = super::files::index(folder)?;
    parse(files, Some(folder.to_owned()), pending, false)
}

pub(super) fn menu(folder: &std::path::Path) -> Result<Package, String> {
    let (files, pending) = super::files::index(folder)?;
    parse(files, Some(folder.to_owned()), pending, true)
}

fn parse(
    mut files: Files,
    folder: Option<PathBuf>,
    mut pending: super::files::Pending,
    deferred: bool,
) -> Result<Package, String> {
    let header = manifest(files.get(MANIFEST).ok_or("missing stage.toml")?)?;
    if header.format != FORMAT {
        return Err(format!("stage.toml: unsupported format {}", header.format));
    }
    label("name", &header.name, 96)?;
    label("version", &header.version, 64)?;
    if !header.author.is_empty() {
        label("author", &header.author, 96)?;
    }
    if let Some(page) = &header.page {
        label("page", page, 512)?;
        if !page.starts_with("https://") || page.len() == 8 || page.chars().any(char::is_whitespace) {
            return Err("stage.toml: page must be an HTTPS address".into());
        }
    }
    let key = if folder.is_some() {
        validate::id(&header.id)?;
        format!("stage_{}", header.id)
    } else if header.id == BRIDGE {
        BRIDGE.to_owned()
    } else {
        return Err("invalid included stage".into());
    };
    let mut source = Source { files: &mut files, pending: &mut pending, used: BTreeSet::from([MANIFEST.to_owned()]) };
    let mut layout = source.json(&header.layout)?;
    let object = layout.as_object_mut().ok_or("layout: expected an object")?;
    object.insert("key".into(), key.into());
    validate::numbers(&layout)?;
    let layout = Layout::from_value(layout).map_err(|e| format!("{}: {e}", header.layout))?;
    validate::layout(&layout).map_err(|e| format!("{}: {e}", header.layout))?;
    let logic = if let Some(file) = &header.logic {
        let logic: Logic = serde_json::from_value(source.json(file)?).map_err(|e| format!("{file}: {e}"))?;
        logic.validate(&layout).map_err(|e| format!("{file}: {e}"))?;
        Some(logic)
    } else {
        None
    };
    let mut assets = BTreeSet::new();
    let mut picture = None;
    let scene = if let Some(file) = &header.scene {
        let value = source.json(file)?;
        picture = Some(serde_json::to_vec(&value).map_err(|e| format!("{file}: {e}"))?);
        let mut scene: Scene = serde_json::from_value(value).map_err(|e| format!("{file}: {e}"))?;
        scene.blank = layout.blank;
        scene.check_bindings(logic.as_ref()).map_err(|e| format!("{file}: {e}"))?;
        for path in scene.assets() {
            source.asset(path, deferred)?;
            assets.insert(path.to_owned());
        }
        if !deferred {
            scene.check_and_index(source.files).map_err(|e| format!("{file}: {e}"))?;
        }
        Some(scene)
    } else {
        None
    };
    let audio = if let Some(file) = &header.audio {
        let data = serde_json::to_vec(&source.json(file)?).map_err(|e| format!("{file}: {e}"))?;
        let audio = Ambience::read(&data)?;
        for path in audio.samples() {
            source.asset(path, deferred)?;
            assets.insert(path.to_owned());
        }
        for object in audio.objects() {
            if logic.as_ref().and_then(|l| l.index(object)).is_none() {
                return Err(format!("{file}: no logic object named {object}"));
            }
        }
        if !deferred {
            audio.validate_samples(source.files)?;
        }
        audio
    } else {
        Ambience::default()
    };
    let script = if let Some(s) = &header.script {
        if s.api != 1 || !s.module.ends_with(".wasm") || logic.is_none() {
            return Err("stage.toml: [script] needs api = 1, a .wasm module and a logic document".into());
        }
        Some(source.file(&s.module)?)
    } else {
        None
    };
    let used = source.used;
    files.retain(|name, _| used.contains(name));
    let gameplay = revisions::gameplay(&layout, &logic, script.as_deref())?;
    let source_bytes = files.iter().map(|(name, data)| pending.get(name).map_or(data.len(), |(_, size)| *size)).sum();
    let (presentation, revision) =
        revisions::identities(&layout, picture.as_deref(), &audio, &assets, &files, &pending)?;
    let digest = revisions::combined(&gameplay, &presentation);
    if deferred {
        files.clear();
    }
    Ok(Package {
        id: header.id,
        name: header.name,
        version: header.version,
        author: header.author,
        page: header.page,
        map: crate::map_name(&layout.key),
        folder,
        files,
        layout,
        logic,
        camera: scene.as_ref().and_then(|s| s.camera),
        scene,
        source_bytes,
        resident: deferred.then(Default::default),
        audio,
        script,
        program: None,
        digest,
        gameplay,
        presentation,
        revision,
    })
}

struct Source<'a> {
    files: &'a mut Files,
    pending: &'a mut super::files::Pending,
    used: BTreeSet<String>,
}

impl Source<'_> {
    fn asset(&mut self, name: &str, deferred: bool) -> Result<(), String> {
        if deferred && self.pending.contains_key(name) && !name.ends_with(".json") && !name.ends_with(".wasm") {
            self.used.insert(name.to_owned());
            self.files.insert(name.to_owned(), Arc::from([]));
        } else {
            self.file(name)?;
        }
        Ok(())
    }

    fn file(&mut self, name: &str) -> Result<Arc<[u8]>, String> {
        if let Some((path, size)) = self.pending.remove(name) {
            let bytes = super::files::regular(&path, size).map_err(|why| format!("{name}: {why}"))?;
            self.files.insert(name.to_owned(), bytes);
        }
        let bytes = self.files.get(name).ok_or_else(|| format!("{name}: missing stage file (check the case)"))?;
        self.used.insert(name.to_owned());
        Ok(bytes.clone())
    }

    fn json(&mut self, file: &str) -> Result<Value, String> {
        let mut budget = Budget { bytes: 12 << 20, count: 1025, entries: 262_144, stack: Vec::new() };
        self.document(file, 1, &mut budget)
    }

    fn document(&mut self, file: &str, depth: usize, budget: &mut Budget) -> Result<Value, String> {
        if !file.ends_with(".json") || budget.stack.iter().any(|s| s == file) {
            return Err(format!("{file}: invalid or cyclic JSON reference"));
        }
        if budget.stack.len() > 12 || budget.count == 0 {
            return Err(format!("{file}: more than 12 include levels or 1,024 includes"));
        }
        let data = self.file(file)?;
        budget.count -= 1;
        budget.check(&data, depth).map_err(|why| format!("{file}: {why}"))?;
        let mut value = serde_json::from_slice(&data).map_err(|e| format!("{file}: {e}"))?;
        budget.stack.push(file.to_owned());
        self.expand(&mut value, depth, budget).map_err(|e| format!("{file}: {e}"))?;
        budget.stack.pop();
        Ok(value)
    }

    fn expand(&mut self, value: &mut Value, depth: usize, budget: &mut Budget) -> Result<(), String> {
        match value {
            Value::Object(o) => {
                if let Some(include) = o.get("$include") {
                    if o.len() != 1 {
                        return Err("$include must be the only key".into());
                    }
                    let name = include.as_str().ok_or("$include needs a JSON path")?;
                    *value = self.document(name, depth, budget)?;
                } else {
                    for child in o.values_mut() {
                        self.expand(child, depth + 1, budget)?;
                    }
                }
            }
            Value::Array(a) => {
                for child in a {
                    self.expand(child, depth + 1, budget)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

struct Budget {
    bytes: usize,
    count: usize,
    entries: usize,
    stack: Vec<String>,
}

impl Budget {
    /// Count every reference again. Bound broad arrays of tiny values before allocating a JSON tree.
    fn check(&mut self, data: &[u8], depth: usize) -> Result<(), &'static str> {
        self.bytes = self.bytes.checked_sub(data.len()).ok_or("JSON sources exceed 12 MiB")?;
        let mut string = None;
        let mut token = None;
        let mut levels = Vec::new();
        let mut input = data.iter().enumerate();
        while let Some((i, &c)) = input.next() {
            match c {
                b'"' => {
                    if let Some(start) = string.take() {
                        token = Some(start..=i);
                    } else {
                        string = Some(i);
                    }
                }
                b'\\' if string.is_some() => {
                    input.next();
                }
                _ if string.is_some() => {}
                b'[' | b'{' => {
                    if depth + levels.len() > 48 {
                        return Err("JSON exceeds 48 levels");
                    }
                    levels.push((1, BTreeSet::new()));
                    self.entries = self.entries.checked_sub(1).ok_or("too many JSON entries")?;
                }
                b':' => {
                    // JSON objects normally keep the last duplicate. That could hide a second
                    // reference, including a key spelled with Unicode escapes.
                    let range = token.take().ok_or("missing JSON key")?;
                    let key: String = serde_json::from_slice(&data[range]).map_err(|_| "invalid JSON key")?;
                    let (_, fields) = levels.last_mut().ok_or("unexpected JSON key")?;
                    if !fields.insert(key) {
                        return Err("repeated JSON key");
                    }
                }
                b']' | b'}' => {
                    levels.pop();
                }
                b',' => {
                    if let Some((count, _)) = levels.last_mut() {
                        *count += 1;
                        if *count > 32_768 {
                            return Err("more than 32,768 entries in one array or object");
                        }
                    }
                    self.entries = self.entries.checked_sub(1).ok_or("too many JSON entries")?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
