//! Shared strike properties and ordered cancel groups. Charge every expansion
//! before copying so a small file cannot allocate unbounded move data.
use super::{LIMIT, Source};
use std::collections::{BTreeMap, BTreeSet};
use toml::{Table, Value};

struct Part<T> {
    data: T,
    bytes: usize,
}

pub(super) struct Shared {
    hits: BTreeMap<String, Part<Table>>,
    groups: BTreeMap<String, Part<Vec<Table>>>,
    remaining: usize,
}

fn table(root: &mut Table, key: &str, file: &Source) -> Result<Table, String> {
    match root.remove(key) {
        None => Ok(Table::new()),
        Some(Value::Table(t)) => Ok(t),
        _ => Err(file.at(&[key], &format!("{key} must be a table"))),
    }
}

fn bytes(value: &Value) -> Result<usize, String> {
    serde_json::to_vec(value).map(|v| v.len()).map_err(|e| e.to_string())
}

impl Shared {
    pub(super) fn take(root: &mut Table, file: &Source) -> Result<Self, String> {
        let mut hits = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for (name, value) in table(root, "hit_properties", file)? {
            let bytes = bytes(&value)?;
            let Value::Table(data) = value else {
                return Err(file.at(&["hit_properties", &name], "expected a hit table"));
            };
            if data.contains_key("properties") {
                return Err(file.at(&["hit_properties", &name], "hit templates cannot reference another template"));
            }
            hits.insert(name, Part { data, bytes });
        }
        for (name, value) in table(root, "cancel_groups", file)? {
            let bytes = bytes(&value)?;
            let bad = || file.at(&["cancel_groups", &name], "expected a list of cancel tables, no nested groups");
            let Value::Array(values) = value else { return Err(bad()) };
            let mut data = Vec::new();
            for entry in values {
                let Value::Table(row) = entry else { return Err(bad()) };
                if row.contains_key("group") {
                    return Err(bad());
                }
                data.push(row);
            }
            groups.insert(name, Part { data, bytes });
        }
        Ok(Self { hits, groups, remaining: LIMIT })
    }

    fn hit(&mut self, hit: &mut Value) -> Result<(), String> {
        let Some(row) = hit.as_table_mut() else { return Ok(()) };
        let Some(value) = row.remove("properties") else { return Ok(()) };
        let name = value.as_str().ok_or("properties must be a hit name")?;
        let hit = self.hits.get(name).ok_or_else(|| format!("unknown hit properties {name}"))?;
        self.remaining = self.remaining.checked_sub(hit.bytes).ok_or("expanded hits exceed 1 MiB")?;
        for (key, value) in &hit.data {
            if !row.contains_key(key) {
                row.insert(key.clone(), value.clone());
            }
        }
        Ok(())
    }

    fn cancels(&mut self, rows: &mut Vec<Value>, names: &BTreeSet<String>) -> Result<(), String> {
        for entry in std::mem::take(rows) {
            if let Some(value) = entry.get("group") {
                let name = value.as_str().ok_or("expected cancel group name")?;
                let group = self.groups.get(name).ok_or_else(|| format!("unknown cancel group {name}"))?;
                let window = entry.get("window");
                if entry.as_table().unwrap().len() > 1 + usize::from(window.is_some()) {
                    return Err("only window can override a cancel group".into());
                }
                let extra = window.map(bytes).transpose()?.unwrap_or(0).saturating_mul(group.data.len());
                let cost = group.bytes.saturating_add(extra);
                self.remaining = self.remaining.checked_sub(cost).ok_or("expanded cancels exceed 1 MiB")?;
                for edge in &group.data {
                    let mut edge = edge.clone();
                    if let Some(window) = window {
                        edge.insert("window".into(), window.clone());
                    }
                    rows.push(Value::Table(edge));
                }
            } else {
                rows.push(entry);
            }
        }
        for row in rows {
            if let Some(target) = row.get("target").and_then(Value::as_str)
                && !matches!(target, "@jump" | "@dodge")
                && !names.contains(target)
            {
                return Err(format!("unknown cancel target {target}"));
            }
        }
        Ok(())
    }

    pub(super) fn expand(&mut self, row: &mut Table, names: &BTreeSet<String>) -> Result<(), (&'static str, String)> {
        if let Some(cancels) = row.get_mut("cancels").and_then(Value::as_array_mut) {
            self.cancels(cancels, names).map_err(|e| ("cancels", e))?;
        }
        if let Some(hits) = row.get_mut("hits").and_then(Value::as_array_mut) {
            for hit in hits {
                self.hit(hit).map_err(|e| ("hits", e))?;
                if let Some(sweet) = hit.get_mut("sweet") {
                    self.hit(sweet).map_err(|e| ("hits", e))?;
                }
            }
        }
        if let Some(actors) = row.get_mut("actors").and_then(Value::as_array_mut) {
            for actor in actors {
                if let Some(hit) = actor.get_mut("hit") {
                    self.hit(hit).map_err(|e| ("actors", e))?;
                }
            }
        }
        if let Some(hit) = row.get_mut("actor").and_then(|a| a.get_mut("hit")) {
            self.hit(hit).map_err(|e| ("actor", e))?;
        }
        for (k, v) in row.iter_mut() {
            decimal(v).map_err(|e| ("name", format!("{k}: {e}")))?;
        }
        Ok(())
    }
}

// Send plain decimals through the existing exact rational -> binary32 path.
// TOML parses to f64. Its shortest round-trip spelling recovers every supported
// three-place decimal (spaced 0.001 apart, even at the largest allowed value).
fn decimal(value: &mut Value) -> Result<(), String> {
    match value {
        Value::Float(x) => {
            let s = x.to_string();
            let digits = s.trim_start_matches('-');
            if !x.is_finite()
                || digits.split('.').next().unwrap().len() > 6
                || digits.split_once('.').is_some_and(|(_, b)| b.len() > 3)
            {
                return Err(format!("expected up to six digits and three decimal places, got {s}"));
            }
            *value = Value::String(s);
        }
        Value::Table(t) => {
            for (_, item) in t.iter_mut() {
                decimal(item)?
            }
        }
        Value::Array(a) => {
            for item in a {
                decimal(item)?
            }
        }
        _ => {}
    }
    Ok(())
}
