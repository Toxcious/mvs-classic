//! A replay names its rule definitions. It never carries executable code, folder names,
//! mutable counters or scores. Playing from tick zero recreates those counters and scores.
use super::{ActiveRules, Catalog, Check, Definition, Entry, RuleRef, active, read};
use crate::mod_cache;
use mvs_protocol::agreement::valid_rules;
use mvs_ui::menu::custom_text::REPLAY_RULE_INVALID;
use mvs_ui::menu::replays::ReplayProblem;
use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

/// Keep only the files this match used, from the approved in-memory copy.
pub(crate) fn capture(data: &Path, rules: &ActiveRules) -> Result<Vec<RuleRef>, String> {
    capture_from(rules, active(), |entries| {
        let data = data.to_owned();
        let worker = std::thread::Builder::new().name("replay-rules".into()).spawn(move || archive(&data, &entries));
        match worker {
            Ok(handle) => crate::replay::record::join_on_exit(handle),
            Err(error) => eprintln!("mvs: cannot start replay rule archive: {error}"),
        }
    })
}

#[cfg(test)]
pub(crate) fn capture_into(data: &Path, rules: &ActiveRules, catalog: &Catalog) -> Result<Vec<RuleRef>, String> {
    capture_from(rules, catalog, |entries| archive(data, &entries))
}

fn capture_from(
    rules: &ActiveRules,
    catalog: &Catalog,
    store: impl FnOnce(Vec<Entry>),
) -> Result<Vec<RuleRef>, String> {
    let mut entries = Vec::new();
    for def in rules.definitions() {
        let entry = catalog
            .entries
            .iter()
            .find(|e| {
                e.enabled
                    && e.error.is_none()
                    && e.definition.as_ref().is_some_and(|approved| Arc::ptr_eq(approved, def))
            })
            .ok_or(REPLAY_RULE_INVALID)?;
        entries.push(entry.clone());
    }
    let refs = entries.iter().map(Entry::reference).collect();
    if !entries.is_empty() {
        store(entries);
    }
    Ok(refs)
}

/// A full cache or failed background write still leaves a usable replay with the exact
/// installed rules. Never drop a requirement to make the recording succeed.
fn archive(data: &Path, entries: &[Entry]) {
    for entry in entries {
        let Some(source) = entry.files.as_ref() else { continue };
        let manifest = if entry.mode { "mode.toml" } else { "mutator.toml" };
        let mut files = vec![(manifest, source.manifest.as_bytes())];
        if let Some(script) = source.script.as_deref() {
            files.push(("rule.wasm", script));
        }
        if let Err(error) = mod_cache::remember_bytes(data, "rule", &entry.id, &entry.revision, &files) {
            eprintln!("mvs: cannot archive replay rule {}: {error}", entry.id);
        }
    }
}

/// The replay browser verifies approval, contents and settings without compiling guests.
pub(crate) fn available(data: &Path, refs: &[RuleRef]) -> Result<(), ReplayProblem> {
    definitions(data, refs, false).map(|_| ())
}

/// Bind fresh state for a new playback. Rewind and highlights use the usual world snapshots.
pub(crate) fn resolve(data: &Path, refs: &[RuleRef]) -> Result<ActiveRules, String> {
    ActiveRules::new(definitions(data, refs, true).map_err(|e| e.message())?)
}

fn definitions(data: &Path, refs: &[RuleRef], play: bool) -> Result<Vec<Arc<Definition>>, ReplayProblem> {
    // Check bounds, spelling and unique ID order before using any part of a replay in a path.
    if !valid_rules(refs) {
        return Err(REPLAY_RULE_INVALID.into());
    }
    let mut out = Vec::new();
    let mut mode = false;
    let catalog = active();
    for rule in refs {
        let entry = match catalog.check(rule) {
            Check::Available => Cow::Borrowed(catalog.find(&rule.id).expect("checked installed rule")),
            Check::Unsupported => return Err(REPLAY_RULE_INVALID.into()),
            _ => Cow::Owned(cached(data, rule, play)?),
        };
        if mode && entry.mode {
            return Err(REPLAY_RULE_INVALID.into());
        }
        mode |= entry.mode;
        if play {
            out.push(entry.definition.clone().ok_or(REPLAY_RULE_INVALID)?);
        }
    }
    Ok(out)
}

fn cached(data: &Path, rule: &RuleRef, play: bool) -> Result<Entry, ReplayProblem> {
    let missing = || ReplayProblem::Rule {
        id: rule.id.clone(),
        revision: rule.revision.clone(),
        disabled: active().find(&rule.id).is_some_and(|e| {
            !e.enabled && e.error.is_none() && e.revision == rule.revision && e.default_settings == rule.settings
        }),
    };
    let path = mod_cache::lookup(data, "rule", &rule.id, &rule.revision).ok_or_else(missing)?;
    let owner = read::owner(&path).map_err(|_| missing())?;
    let (mut entry, source) = read::entry(&path, owner, true);
    let source = source.ok_or_else(missing)?;
    // The local approval and the replay must both match the bytes that reach the compiler.
    if entry.id != rule.id || entry.revision != rule.revision {
        return Err(missing());
    }
    if entry.default_settings != rule.settings {
        return Err(REPLAY_RULE_INVALID.into());
    }
    if play {
        source.compile(&mut entry);
        if entry.error.is_some() {
            return Err(missing());
        }
    }
    Ok(entry)
}
