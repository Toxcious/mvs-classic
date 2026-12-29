//! The authored TOML package and its bounded lowering to the simulation's input.
//! Discovery reads the main file alone. Loading resolves names before assigning numeric slots.
mod documents;
pub use documents::Document;
mod expand;
mod files;
mod nesting;
pub use files::Files;
#[cfg(test)]
mod tests;
mod timing;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};
use toml::{Table, Value};

const LIMIT: usize = 1 << 20;
const ARRAYS: [&str; 3] = ["moves", "helpers", "timelines"];

struct Source {
    label: String,
    text: String,
}

impl Source {
    fn read(path: &Path, label: String, remaining: &mut usize) -> Result<(Self, Table), String> {
        if !fs::symlink_metadata(path).is_ok_and(|f| f.is_file()) {
            return Err(format!("{label}: expected a regular file"));
        }
        let mut text = String::new();
        fs::File::open(path)
            .and_then(|f| f.take(*remaining as u64 + 1).read_to_string(&mut text))
            .map_err(|e| format!("{label}: {e}"))?;
        *remaining = remaining.checked_sub(text.len()).ok_or_else(|| format!("{label}: fighter text exceeds 1 MiB"))?;
        let source = Self { label, text };
        let table = source.table()?;
        Ok((source, table))
    }

    fn table(&self) -> Result<Table, String> {
        if let Some(at) = nesting::too_deep(&self.text) {
            return Err(self.error(Some(at..at), "nested too deeply"));
        }
        self.text.parse::<Table>().map_err(|e| self.error(e.span(), e.message()))
    }

    fn error(&self, span: Option<std::ops::Range<usize>>, why: &str) -> String {
        let start = span.map_or(0, |s| s.start);
        let line = self.text.as_bytes()[..start].iter().filter(|&&b| b == b'\n').count() + 1;
        format!("{}:{line}: {why}", self.label)
    }

    // Only recover source locations on the error path. This avoids retaining a
    // second syntax tree for every clip and hit sample.
    fn at(&self, keys: &[&str], why: &str) -> String {
        let span = toml_edit::ImDocument::parse(&self.text).ok().and_then(|doc| {
            let mut item = doc.as_item();
            for key in keys {
                let Some(child) = item.get(*key).or_else(|| item.get(key.parse::<usize>().ok()?)) else { break };
                item = child;
            }
            item.span()
        });
        self.error(span, why)
    }
}

struct Row {
    file: usize,
    index: usize,
    value: Table,
}

impl Row {
    fn at(&self, files: &[Source], kind: &str, key: &str, why: &str) -> String {
        if kind == "forms" {
            return files[self.file].at(&["script", kind, &self.index.to_string(), key], why);
        }
        files[self.file].at(&[kind, &self.index.to_string(), key], why)
    }
}

fn collect(table: &mut Table, kind: &str, file: usize, files: &[Source], rows: &mut Vec<Row>) -> Result<(), String> {
    let Some(value) = table.remove(kind) else { return Ok(()) };
    let Value::Array(items) = value else { return Err(files[file].at(&[kind], &format!("expected [[{kind}]]"))) };
    if rows.len() + items.len() > 512 {
        return Err(files[file].at(&[kind], &format!("too many {kind}, expected at most 512")));
    }
    for (index, value) in items.into_iter().enumerate() {
        let Value::Table(value) = value else {
            return Err(files[file].at(&[kind, &index.to_string()], &format!("expected [[{kind}]]")));
        };
        rows.push(Row { file, index, value });
    }
    Ok(())
}

fn order(
    files: &[Source],
    kind: &str,
    rows: Vec<Row>,
    order: Option<Value>,
    scripted: bool,
) -> Result<Vec<Row>, String> {
    let first = &files[0];
    let binding = if kind == "forms" { "form_order" } else { kind };
    if rows.is_empty() && order.is_none() {
        return Ok(rows);
    }
    let mut by_name = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(name) = row.value.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            return Err(row.at(files, kind, "name", &format!("{kind} entry needs a name")));
        };
        if by_name.insert(name, i).is_some() {
            return Err(row.at(files, kind, "name", &format!("duplicate {kind} name {name}")));
        }
    }
    if !scripted && order.is_none() {
        return Ok(rows);
    }
    let Some(Value::Array(names)) = order else {
        return Err(first.at(&["script", binding], &format!("script.{binding} must list the {kind} by name")));
    };
    let mut indices = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let path = ["script", binding, &i.to_string()];
        let name = name.as_str().ok_or_else(|| first.at(&path, "expected a name"))?;
        let index = by_name
            .remove(name)
            .ok_or_else(|| first.at(&path, &format!("script.{binding} unknown or repeated name {name}")))?;
        indices.push(index);
    }
    if let Some((name, index)) = by_name.into_iter().next() {
        return Err(rows[index].at(files, kind, "name", &format!("{name} missing from script.{binding}")));
    }
    let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
    Ok(indices
        .into_iter()
        .map(|i| {
            let mut row = rows[i].take().expect("unique binding");
            if kind != "moves" {
                row.value.remove("name");
            }
            row
        })
        .collect())
}

fn directory(path: &Path) -> Result<Option<PathBuf>, String> {
    let dir = path.with_file_name("moves");
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => Ok(Some(dir)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err("moves: expected a regular directory".into()),
    }
}

fn fragments(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let err = |e| format!("moves: {e}");
    for file in fs::read_dir(dir).map_err(err)? {
        let path = file.map_err(err)?.path();
        if path.extension().is_none_or(|s| s != "toml") {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if !(1..=96).contains(&stem.len())
            || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(format!("invalid move filename {}", path.display()));
        }
        if paths.len() == 512 {
            return Err("moves: at most 512 TOML files".into());
        }
        paths.push(path);
    }
    paths.sort();
    Ok(paths)
}

pub(crate) fn binding_error(path: &Path, key: &str) -> String {
    let mut remaining = LIMIT;
    let why = format!("script.{key} differs from fighter.wasm, rebuild the script");
    match Source::read(path, "fighter.toml".into(), &mut remaining) {
        Ok((source, _)) => source.at(&["script", key], &why),
        Err(e) => e,
    }
}

pub fn header(path: &Path) -> Result<Vec<u8>, String> {
    parse(path, false).map(|(bytes, _)| bytes)
}

pub fn load(path: &Path) -> Result<(Vec<u8>, String), String> {
    parse(path, true)
}

/// Read the companion files of a fighter.toml with simulation = 1. Keep the two
/// buffers intact for both the gameplay digest and the simulation compiler.
pub fn simulation(path: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (document, samples) = simulation_source(path)?;
    Ok((document.bytes, samples))
}

/// As simulation, retaining the file locations for compiler diagnostics.
pub fn simulation_source(path: &Path) -> Result<(Document, Vec<u8>), String> {
    Ok((documents::read(path, "simulation.json", 12)?, sibling(path, "samples.bin", 112)?))
}

/// Read the same module once for name checks, compilation and both digests.
pub fn script(path: &Path) -> Result<Vec<u8>, String> {
    sibling(path, "fighter.wasm", 1)
}

/// Read the optional, versioned presentation document separately from gameplay.
pub fn presentation(path: &Path) -> Result<Vec<u8>, String> {
    presentation_source(path).map(|d| d.bytes)
}

/// As presentation, retaining the file locations for compiler diagnostics.
pub fn presentation_source(path: &Path) -> Result<Document, String> {
    documents::read(path, "presentation.json", 2)
}

fn sibling(path: &Path, name: &str, mib: u64) -> Result<Vec<u8>, String> {
    let file = Files::read(path)?.resolve(&path.with_file_name(name))?;
    regular(&file, name, mib)
}

fn regular(file: &Path, name: &str, mib: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(file).map_err(|why| format!("{name}: expected a regular file ({why})"))?;
    if !meta.is_file() {
        return Err(format!("{name}: expected a regular file"));
    }
    let limit = mib << 20;
    if meta.len() == 0 || meta.len() > limit {
        return Err(format!("{name}: expected a nonempty file up to {mib} MiB"));
    }
    // Reserve room for the exact checked size and the extra byte used
    // to detect a file changing during the read.
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    fs::File::open(file)
        .and_then(|f| f.take(meta.len() + 1).read_to_end(&mut bytes))
        .map_err(|why| format!("{name}: {why}"))?;
    if bytes.len() as u64 != meta.len() {
        return Err(format!("{name}: size changed during load"));
    }
    Ok(bytes)
}

fn parse(path: &Path, full: bool) -> Result<(Vec<u8>, String), String> {
    let mut remaining = LIMIT;
    let (main, manifest) = Source::read(path, "fighter.toml".into(), &mut remaining)?;
    lower(main, manifest, remaining, directory(path)?, full, false)
}

/// Discover a split package embedded in a test. Its moves are provided separately.
pub fn header_text(source: &str) -> Result<Vec<u8>, String> {
    if source.len() > LIMIT {
        return Err("fighter.toml: fighter text exceeds 1 MiB".into());
    }
    let main = Source { label: "fighter.toml".into(), text: source.into() };
    let manifest = main.table()?;
    lower(main, manifest, 0, None, false, true).map(|(bytes, _)| bytes)
}

// serde_json would silently convert a non-finite optional field to null.
fn finite(value: &Value) -> bool {
    match value {
        Value::Float(x) => x.is_finite(),
        Value::Array(a) => a.iter().all(finite),
        Value::Table(t) => t.values().all(finite),
        _ => true,
    }
}

// Unlike the short form, the names here refer to attack montages in a sibling.
// Check the list at discovery and resolve its targets after loading the timeline.
fn simulation_script(main: &Source, value: &Value) -> Result<(), String> {
    let script = value.as_table().ok_or_else(|| main.at(&["script"], "expected a [script] table"))?;
    if script.get("abi").and_then(Value::as_integer) != Some(1) {
        return Err(main.at(&["script", "abi"], "expected script.abi = 1"));
    }
    if !matches!(script.get("reset").and_then(Value::as_str), Some("stock" | "match")) {
        return Err(main.at(&["script", "reset"], "script.reset must be stock or match"));
    }
    for key in ["helpers", "timelines"] {
        if script.contains_key(key) {
            return Err(main.at(&["script", key], &format!("script.{key} cannot be combined with simulation")));
        }
    }
    let Some(moves) = script.get("moves") else { return Ok(()) };
    let Some(names) = moves.as_array().filter(|names| names.len() <= 512) else {
        return Err(main.at(&["script", "moves"], "script.moves must list up to 512 attack montages"));
    };
    let mut seen = BTreeSet::new();
    for (i, value) in names.iter().enumerate() {
        let name = value.as_str().unwrap_or("");
        if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) || !seen.insert(name) {
            return Err(main.at(&["script", "moves", &i.to_string()], "invalid or repeated script.moves name"));
        }
    }
    Ok(())
}

fn lower(
    main: Source,
    mut manifest: Table,
    mut remaining: usize,
    dir: Option<PathBuf>,
    full: bool,
    embedded: bool,
) -> Result<(Vec<u8>, String), String> {
    if manifest.get("format").and_then(Value::as_integer) != Some(2) {
        return Err(main.at(&["format"], "fighter needs an update: unsupported fighter format, expected format = 2"));
    }
    if manifest.contains_key("requires") {
        return Err(main.at(&["requires"], "requires is no longer supported"));
    }
    let variant = manifest.contains_key("variant");
    if variant {
        if dir.is_some() {
            return Err(main.at(&["variant"], "variant cannot be combined with a moves directory"));
        }
        for key in manifest.keys() {
            if !matches!(
                key.as_str(),
                "format" | "id" | "name" | "version" | "variant" | "creator" | "page" | "roster" | "move_list"
            ) {
                return Err(main.at(&[key], &format!("{key} cannot be combined with variant")));
            }
        }
    }
    if let Some(version) = manifest.get("presentation") {
        if version.as_integer() != Some(1) {
            return Err(main.at(&["presentation"], "expected presentation = 1"));
        }
        if !manifest.contains_key("simulation") {
            return Err(main.at(&["presentation"], "presentation requires simulation = 1"));
        }
    }
    if let Some(version) = manifest.get("simulation") {
        if version.as_integer() != Some(1) {
            return Err(main.at(&["simulation"], "expected simulation = 1"));
        }
        // A stray moves directory must never cause a silent fallback to the short form.
        if dir.is_some() {
            return Err(main.at(&["simulation"], "simulation cannot be combined with a moves directory"));
        }
        for key in manifest.keys() {
            if !matches!(
                key.as_str(),
                "format"
                    | "id"
                    | "name"
                    | "version"
                    | "simulation"
                    | "script"
                    | "presentation"
                    | "creator"
                    | "page"
                    | "roster"
                    | "recommended"
                    | "default_skin"
                    | "costumes"
                    | "move_list"
                    | "perks"
            ) {
                return Err(main.at(&[key], &format!("{key} cannot be combined with simulation")));
            }
        }
        if let Some(script) = manifest.get("script") {
            simulation_script(&main, script)?;
        }
    }
    let mut files = vec![main];
    let mut groups: [Vec<Row>; 3] = Default::default();
    let simulation = manifest.contains_key("simulation");
    let has_moves = (embedded && !simulation && !variant) || dir.is_some() || manifest.contains_key("moves");
    let mut move_config = Table::new();
    // Discovery intentionally leaves even malformed inline move declarations
    // alone. A broken attack should only fail that fighter's load.
    for field in ARRAYS.into_iter().chain([
        "effects",
        "air_specials",
        "intro_frames",
        "taunt_frames",
        "hit_properties",
        "cancel_groups",
    ]) {
        if let Some(value) = manifest.remove(field) {
            move_config.insert(field.into(), value);
        }
    }
    manifest.insert("moves".into(), Value::Boolean(has_moves));
    let mut orders = Table::new();
    if manifest.contains_key("bindings") {
        return Err(files[0].at(&["bindings"], "reserved field"));
    }
    let scripted = manifest.contains_key("script");
    if let Some(Value::Table(script)) = manifest.get("script") {
        let mut signature = Table::new();
        for key in ["words", "moves", "helpers", "timelines", "form_order"] {
            if let Some(Value::Array(names)) = script.get(key) {
                let mut row = format!("{key}=");
                for name in names {
                    let name = name.as_str().unwrap_or("");
                    if name.contains([',', '\n']) {
                        return Err(files[0].at(&["script", key], "invalid script name"));
                    }
                    row.push_str(name);
                    row.push(',');
                }
                signature.insert(key.into(), Value::String(row));
            }
        }
        manifest.insert("bindings".into(), Value::Table(signature));
    }
    if let Some(Value::Table(script)) = manifest.get_mut("script") {
        if !simulation {
            for kind in ARRAYS {
                if let Some(names) = script.remove(kind) {
                    orders.insert(kind.into(), names);
                }
            }
        }
        let mut forms = Vec::new();
        collect(script, "forms", 0, &files, &mut forms)?;
        let forms = order(&files, "forms", forms, script.remove("form_order"), true)?;
        if !forms.is_empty() {
            script.insert("forms".into(), Value::Array(forms.into_iter().map(|f| Value::Table(f.value)).collect()));
        }
    }
    super::bindings::lower(&mut manifest, &files[0].text)?;
    for (key, value) in &manifest {
        if !finite(value) {
            return Err(files[0].at(&[key], "expected finite numbers"));
        }
    }
    let bytes = serde_json::to_vec(&manifest).map_err(|e| format!("fighter.toml: {e}"))?;
    if !full {
        return Ok((bytes, String::new()));
    }
    let mut shared = expand::Shared::take(&mut move_config, &files[0])?;
    for (kind, rows) in ARRAYS.into_iter().zip(&mut groups) {
        collect(&mut move_config, kind, 0, &files, rows)?;
    }
    let mut output = move_config;
    if let Some(dir) = dir {
        for fragment in fragments(&dir)? {
            let label = format!("moves/{}", fragment.file_name().unwrap().to_string_lossy());
            let (source, mut fields) = Source::read(&fragment, label, &mut remaining)?;
            let index = files.len();
            files.push(source);
            for (kind, rows) in ARRAYS.into_iter().zip(&mut groups) {
                collect(&mut fields, kind, index, &files, rows)?;
            }
            for field in ["effects", "air_specials", "intro_frames", "taunt_frames"] {
                if let Some(value) = fields.remove(field)
                    && output.insert(field.into(), value).is_some()
                {
                    return Err(files[index].at(&[field], &format!("{field} already declared in the package")));
                }
            }
            if let Some(field) = fields.keys().next() {
                return Err(files[index].at(&[field], &format!("put {field} in fighter.toml")));
            }
        }
    }
    if has_moves && groups[0].is_empty() {
        return Err("moves: expected at least one [[moves]] entry".into());
    }
    let mut names = BTreeSet::new();
    for (kind, rows) in ARRAYS.into_iter().zip(groups) {
        let rows = order(&files, kind, rows, orders.remove(kind), scripted)?;
        if rows.is_empty() {
            continue;
        }
        if kind == "moves" {
            names.extend(rows.iter().map(|row| row.value["name"].as_str().unwrap().to_owned()));
        }
        let mut entries = Vec::new();
        for mut row in rows {
            if kind == "moves" {
                timing::resolve(&mut row.value).map_err(|e| row.at(&files, kind, "windows", &e))?;
            }
            shared.expand(&mut row.value, &names).map_err(|(key, e)| row.at(&files, kind, key, &e))?;
            if kind == "moves" {
                check_windows(&row.value).map_err(|(key, e)| row.at(&files, kind, key, &e))?;
            }
            entries.push(Value::Table(row.value));
        }
        output.insert(kind.into(), Value::Array(entries));
    }
    if !has_moves && !output.is_empty() {
        return Err("fighter.toml: expected [[moves]]".into());
    }
    let text = toml::to_string(&output).map_err(|e| format!("moves: {e}"))?;
    if text.len() > LIMIT {
        return Err("expanded moves exceed 1 MiB".into());
    }
    Ok((bytes, text))
}

// Check after expanding templates. The simulation also checks the span and
// whether a window is legal for the move, but no longer has the source location.
fn check_windows(row: &Table) -> Result<(), (&'static str, String)> {
    let Some(windows) = row.get("windows").and_then(Value::as_table) else { return Ok(()) };
    let check = |field, value: Option<&Value>| {
        if let Some(name) = value.and_then(Value::as_str)
            && !windows.contains_key(name)
        {
            return Err((field, format!("unknown window {name}")));
        }
        Ok(())
    };
    check("charge", row.get("charge"))?;
    for field in ["hits", "movement", "cancels", "jumps", "attack_windows"] {
        if let Some(rows) = row.get(field).and_then(Value::as_array) {
            for item in rows {
                check(field, item.get("window"))?;
            }
        }
    }
    Ok(())
}
