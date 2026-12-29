//! Custom game rules. Every enabled package has an immutable local definition. An online
//! proposal can select those definitions by exact revision, never supply new code or settings.

mod read;
pub(crate) mod replay;
#[cfg(test)]
mod tests;

use mvs_protocol::agreement::{Check, RuleRef};
use mvs_sim::world::custom_rules::{ActiveRules, Definition};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock};

pub use read::{id, load};

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub revision: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub scripted: bool,
    pub error: Option<String>,
    pub mode: bool,
    pub zone: Option<String>,
    pub default_settings: Vec<i32>,
    definition: Option<Arc<Definition>>,
    files: Option<Arc<read::Files>>,
}

impl Entry {
    pub fn reference(&self) -> RuleRef {
        RuleRef { id: self.id.clone(), revision: self.revision.clone(), settings: self.default_settings.clone() }
    }

    fn invalid(path: PathBuf, mode: bool, error: String) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Self { path, name, mode, error: Some(error), ..Default::default() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub entries: Vec<Entry>,
}

impl Catalog {
    pub fn load(data: &Path) -> Self {
        let mut result = scan(&data.join("mods"));
        crate::launcher::apply_rules(data, &mut result);
        result
    }

    fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn check(&self, rule: &RuleRef) -> Check {
        let Some(entry) = self.find(&rule.id) else { return Check::Missing };
        if entry.error.is_some() || (entry.enabled && entry.definition.is_none()) {
            Check::Invalid
        } else if !entry.enabled {
            Check::Disabled
        } else if entry.revision != rule.revision {
            Check::Different(entry.revision.clone())
        } else if entry.default_settings != rule.settings {
            Check::Unsupported
        } else {
            Check::Available
        }
    }

    /// Check every proposed map before entering stage select. A hazard can be disabled
    /// independently of a mode, so it cannot be the mode's only scoring area.
    pub fn supports(&self, rules: &[RuleRef], map: &str) -> bool {
        if rules.len() > mvs_protocol::agreement::MAX_RULES || !rules.windows(2).all(|p| p[0].id < p[1].id) {
            return false;
        }
        let mut mode = false;
        rules.iter().all(|rule| {
            let Some(entry) = self.find(&rule.id) else { return false };
            if self.check(rule) != Check::Available || (entry.mode && mode) {
                return false;
            }
            mode |= entry.mode;
            entry.zone.as_deref().is_none_or(|zone| {
                mvs_stage::package::find(map).and_then(|stage| stage.logic.as_ref()).is_some_and(|logic| {
                    logic.objects.iter().any(|o| o.name == zone && !o.disabled && !o.hazard && o.zone.is_some())
                })
            })
        })
    }

    pub fn resolve(&self, rules: &[RuleRef]) -> Result<ActiveRules, String> {
        let mut defs = Vec::new();
        for r in rules {
            let state = self.check(r);
            if state != Check::Available {
                return Err(format!("{} is unavailable ({state:?})", r.id));
            }
            let entry = self.find(&r.id).expect("available rule");
            defs.push(entry.definition.clone().expect("checked definition"));
        }
        ActiveRules::new(defs)
    }
}

/// Read only direct children. Check duplicate ID claims independently of validation and
/// directory order, even if a claimant has invalid settings or won't compile.
pub fn scan(mods: &Path) -> Catalog {
    inventory(mods, false, |_| true)
}

/// Game startup checks the profile against these exact bytes before compiling any code.
/// A disabled entry still answers lobby checks by ID.
pub fn scan_for_play(mods: &Path, approve: impl FnMut(&Entry) -> bool) -> Catalog {
    inventory(mods, true, approve)
}

fn inventory(mods: &Path, playing: bool, mut approve: impl FnMut(&Entry) -> bool) -> Catalog {
    let mut entries = Vec::new();
    let mut folders = Vec::new();
    let files = match std::fs::read_dir(mods) {
        Ok(files) => files,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                entries.push(Entry::invalid(mods.into(), false, e.to_string()));
            }
            return Catalog { entries };
        }
    };
    for file in files {
        let item = match file {
            Ok(item) => item,
            Err(e) => return Catalog { entries: vec![Entry::invalid(mods.into(), false, e.to_string())] },
        };
        let Some(name) = item.file_name().to_str().map(str::to_owned) else { continue };
        if name.starts_with('.') || !mvs_pak::mods::plain_name(&name) {
            continue;
        }
        let path = item.path();
        if !item.file_type().is_ok_and(|t| t.is_dir()) {
            if let Some(kind @ ("mode" | "mutator")) = mvs_pak::mods::manifest(&name) {
                entries.push(Entry::invalid(path, kind == "mode", "put this manifest inside its own folder".into()));
            }
            continue;
        }
        match mvs_pak::mods::manifest_kind(&path) {
            Some(kind @ ("mode" | "mutator")) => folders.push((path, kind)),
            Some("ambiguous") if path.join("mode.toml").exists() || path.join("mutator.toml").exists() => {
                let mode = path.join("mode.toml").exists();
                entries.push(Entry::invalid(path, mode, "keep one mod in each folder".into()));
            }
            _ => {}
        }
    }
    folders.sort();
    let mut ids = BTreeMap::<String, usize>::new();
    let mut pending = Vec::new();
    for (i, (folder, kind)) in folders.into_iter().enumerate() {
        let (mut item, source) = read::entry(&folder, kind, i < 128);
        if !item.id.is_empty() {
            if let Some(&j) = ids.get(&item.id) {
                let why = format!("more than one rule uses {}", item.id);
                entries[j].error = Some(why.clone());
                item.error = Some(why);
            } else {
                ids.insert(item.id.clone(), entries.len());
            }
        }
        if let Some(source) = source {
            pending.push((entries.len(), source));
        }
        entries.push(item);
    }
    for (index, source) in pending {
        let entry = &mut entries[index];
        if entry.error.is_none() && approve(entry) {
            source.compile(entry);
            entry.enabled = playing && entry.error.is_none();
        }
    }
    entries.sort_by(|a, b| (&a.name, &a.path).cmp(&(&b.name, &b.path)));
    Catalog { entries }
}

static ACTIVE: OnceLock<Catalog> = OnceLock::new();

pub fn activate(catalog: Catalog) -> Result<(), String> {
    ACTIVE.set(catalog).map_err(|_| "the rules library is already active".to_string())
}

pub fn active() -> &'static Catalog {
    static EMPTY: LazyLock<Catalog> = LazyLock::new(Catalog::default);
    ACTIVE.get().unwrap_or(&EMPTY)
}

pub use active as catalog;
