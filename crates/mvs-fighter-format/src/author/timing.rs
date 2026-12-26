//! Resolve named window boundaries in frame or microsecond units before the move compiler runs.
//! Never round authored millisecond positions to frames.
use std::collections::BTreeMap;
use toml::{Table, Value};

fn micros(s: &str) -> Result<i64, String> {
    let bad = || format!("expected milliseconds with up to three decimals, got {s}");
    let number = s.strip_suffix("ms").ok_or_else(bad)?;
    let (a, b) = number.split_once('.').unwrap_or((number, ""));
    if !(1..=6).contains(&a.len())
        || (number.contains('.') && b.is_empty())
        || b.len() > 3
        || !a.bytes().chain(b.bytes()).all(|v| v.is_ascii_digit())
    {
        return Err(bad());
    }
    Ok(a.parse::<i64>().map_err(|_| bad())? * 1000 + format!("{b:0<3}").parse::<i64>().map_err(|_| bad())?)
}

fn offset(value: Value, delta: &str, sign: i64) -> Result<Value, String> {
    let bad = || format!("invalid relative offset {delta}, use the boundary's units");
    match value {
        Value::Integer(n) => {
            let by = delta.parse::<u16>().map_err(|_| bad())?;
            let frame = n.checked_add(sign * i64::from(by)).filter(|n| (0..=65535).contains(n)).ok_or_else(bad)?;
            Ok(Value::Integer(frame))
        }
        Value::String(ms) => {
            let at = micros(&ms)? + sign * micros(delta)?;
            if !(0..1_000_000_000).contains(&at) {
                return Err(bad());
            }
            Ok(Value::String(format!("{}.{:03}ms", at / 1000, at % 1000)))
        }
        _ => Err(bad()),
    }
}

struct Windows<'a> {
    source: &'a Table,
    resolved: BTreeMap<(String, usize), Value>,
}

impl Windows<'_> {
    fn mark(&mut self, mark: &Value, depth: usize) -> Result<Value, String> {
        let Some(s) = mark.as_str() else { return Ok(mark.clone()) };
        if !s.contains(".start") && !s.contains(".end") {
            return Ok(mark.clone());
        }
        let (window, selector) = s.split_once('.').ok_or_else(|| format!("invalid boundary {s}"))?;
        let (index, tail) = if let Some(tail) = selector.strip_prefix("start") {
            (0, tail)
        } else if let Some(tail) = selector.strip_prefix("end") {
            (1, tail)
        } else {
            return Err(format!("invalid boundary {s}"));
        };
        let at = self.boundary(window, index, depth + 1)?;
        if tail.is_empty() {
            return Ok(at);
        }
        if let Some(delta) = tail.strip_prefix('+') {
            offset(at, delta, 1)
        } else if let Some(delta) = tail.strip_prefix('-') {
            offset(at, delta, -1)
        } else {
            Err(format!("invalid boundary {s}"))
        }
    }

    fn boundary(&mut self, window: &str, index: usize, depth: usize) -> Result<Value, String> {
        let key = (window.to_owned(), index);
        if let Some(at) = self.resolved.get(&key) {
            return Ok(at.clone());
        }
        if depth > 64 {
            return Err(format!("window cycle or chain too deep at {window}"));
        }
        let edge = self
            .source
            .get(window)
            .ok_or_else(|| format!("unknown window {window}"))?
            .as_array()
            .filter(|v| v.len() == 2)
            .ok_or_else(|| format!("window {window} needs two boundaries"))?;
        let value = self.mark(&edge[index], depth)?;
        if !value.is_integer() && !value.as_str().is_some_and(|s| micros(s).is_ok()) {
            return Err(format!("invalid boundary for {window}"));
        }
        self.resolved.insert(key, value.clone());
        Ok(value)
    }
}

pub(super) fn resolve(row: &mut Table) -> Result<(), String> {
    let Some(value) = row.remove("windows") else { return Ok(()) };
    let Value::Table(windows) = value else { return Err("expected windows table".into()) };
    let mut resolver = Windows { source: &windows, resolved: BTreeMap::new() };
    let mut out = Table::new();
    for name in windows.keys() {
        out.insert(name.clone(), Value::Array(vec![resolver.boundary(name, 0, 0)?, resolver.boundary(name, 1, 0)?]));
    }
    row.insert("windows".into(), Value::Table(out));
    for field in ["frames", "throw", "pickup"] {
        if let Some(v) = row.get_mut(field) {
            *v = resolver.mark(v, 0)?;
        }
    }
    for field in ["sections", "actors"] {
        if let Some(entries) = row.get_mut(field).and_then(Value::as_array_mut) {
            for item in entries {
                if let Some(v) = item.get_mut("at") {
                    *v = resolver.mark(v, 0)?;
                }
            }
        }
    }
    if let Some(at) = row.get_mut("teleport").and_then(|v| v.get_mut("at")) {
        *at = resolver.mark(at, 0)?;
    }
    if let Some(actions) = row.get_mut("actions").and_then(Value::as_table_mut) {
        for (key, value) in std::mem::take(actions) {
            let time = match resolver.mark(&Value::String(key), 0)? {
                Value::Integer(n) => n.to_string(),
                Value::String(s) => s,
                _ => return Err("invalid action time".into()),
            };
            if actions.insert(time.clone(), value).is_some() {
                return Err(format!("duplicate action time {time}"));
            }
        }
    }
    Ok(())
}
