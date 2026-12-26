//! Resolve state names once, before the simulation sees the module.
use toml::{Table, Value};

pub(super) fn lower(manifest: &mut Table, source: &str) -> Result<(), String> {
    let Some(Value::Table(script)) = manifest.get_mut("script") else { return Ok(()) };
    let error = |key: &str, why: String| {
        let line = source.lines().position(|line| line.trim_start().starts_with(key)).unwrap_or(0) + 1;
        format!("fighter.toml:{line}: {why}")
    };
    let words = script
        .get("words")
        .and_then(Value::as_array)
        .ok_or_else(|| error("words", "expected named script words".into()))?;
    if words.len() > 1024 {
        return Err(error("words", "script state exceeds 1024 words".into()));
    }
    let mut names = Vec::new();
    for word in words {
        let name = word.as_str().unwrap_or("");
        if name.is_empty()
            || !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || names.contains(&name)
        {
            return Err(error("words", format!("invalid or repeated word {name}")));
        }
        names.push(name);
    }
    let count = names.len() as i64;
    let index = script
        .get("meter")
        .map(|meter| {
            let word = meter.get("word").and_then(Value::as_str).unwrap_or("");
            names.iter().position(|&n| n == word).ok_or_else(|| error("meter", format!("unknown meter word {word}")))
        })
        .transpose()?;
    if let Some(index) = index {
        script.get_mut("meter").unwrap()["word"] = Value::Integer(index as i64);
    }
    script.insert("words".into(), Value::Integer(count));
    Ok(())
}
