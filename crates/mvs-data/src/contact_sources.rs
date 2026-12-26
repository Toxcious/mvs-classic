//! One source per fighter reach graph, never one per mention in a montage.
//! Read only the class keys. Never load a selected opponent's perk table as authority.
use super::{DataError, Index, KIND, fighter::Map, path, value};
use serde::{Deserialize, de::IgnoredAny};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct ContactSources {
    uses: Map<usize>,
    owned: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Source {
    fighter: Part,
    perks: Option<Part>,
}
#[derive(Deserialize)]
struct Part {
    buffs: Option<Map<IgnoredAny>>,
}

impl ContactSources {
    pub fn read(store: &mvs_store::Store) -> Result<Self, DataError> {
        let mut out = Self::default();
        let base = store.base();
        let pack = base.kind(KIND)?;
        let index: Index = super::entry(&pack, path::INDEX)?;
        let minions: Vec<String> = index.data_only.iter().map(|k| path::char(k)).collect();
        for path in pack.paths().filter(|k| k.starts_with("/GameData/Char/")) {
            let bytes = pack.bytes(path)?;
            let json = value::entry_json(&bytes).map_err(|source| DataError::Decode { path: path.into(), source })?;
            let source: Source = serde_json::from_slice(json).map_err(|e| DataError::Decode {
                path: path.into(),
                source: value::DecodeError::Json { path: "contact sources".into(), msg: e.to_string() },
            })?;
            // a data-only character (Velma's police) belongs to a fighter counted already
            if !minions.iter().any(|m| m == path)
                && let Some(b) = source.fighter.buffs
            {
                for k in b.into_keys() {
                    *out.uses.entry(k).or_default() += 1;
                }
            }
            if let Some(b) = source.perks.and_then(|p| p.buffs) {
                out.owned.extend(b.into_keys());
            }
        }
        Ok(out)
    }
    pub fn uses(&self, k: &str) -> usize {
        self.uses.get(k).copied().unwrap_or_default()
    }
    pub fn signature(&self, k: &str) -> bool {
        self.owned.contains(k)
    }
}
