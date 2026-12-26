//! Validate fighter travel before any of its handlers can run.
use super::{KEY, Props, Value};
use mvs_data::CharData;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::package::full) struct Travel {
    air_speed: Option<f64>,
    blast_margin: Option<f64>,
    guarded: Vec<String>,
    hide_while_invulnerable: bool,
}

pub(in crate::package::full) fn check(class: &str, p: &Props) -> Result<(), String> {
    for (field, value) in p {
        let valid = match (class, field.as_str()) {
            (KEY, "Speed") => {
                value.as_f64().is_some_and(|x| (-65535.0..=65535.).contains(&x) && crate::math::narrow(x) != 0.)
            }
            (KEY, "Stop") | ("@gravity", "Still" | "Falling") => value.as_bool().is_some(),
            ("@gravity", "Scale") => value.as_f64().is_some_and(|x| (0.0..=16.).contains(&x)),
            ("@gravity", "MaxFallSpeed") | ("@clamp", "MaxX" | "MaxY") => {
                value.as_f64().is_some_and(|x| (0.0..=65535.).contains(&x))
            }
            ("@on_land", "Montage") => value.as_str().is_some_and(|s| !s.trim().is_empty()),
            _ => false,
        };
        if !valid {
            return Err(format!("{class}.{field}: unknown or invalid field"));
        }
    }
    match class {
        KEY if !p.contains_key("Speed") => Err("@travel requires Speed".into()),
        "@on_land" if !p.contains_key("Montage") => Err("@on_land requires Montage".into()),
        "@clamp" if p.is_empty() => Err("@clamp requires MaxX or MaxY".into()),
        "@gravity" if !p.contains_key("Scale") => Err("@gravity requires Scale".into()),
        "@gravity" if p.contains_key("MaxFallSpeed") && p.get("Still").and_then(Value::as_bool) == Some(true) => {
            Err("@gravity.Still cannot combine with MaxFallSpeed".into())
        }
        KEY | "@on_land" | "@clamp" | "@gravity" | "@through_hit" => Ok(()),
        _ => Err(format!("unknown travel control {class}")),
    }
}

pub(crate) fn has_guard(d: &CharData) -> bool {
    d.fighter
        .pawn
        .get(KEY)
        .and_then(Value::as_obj)
        .and_then(|p| p.get("blast_margin"))
        .and_then(Value::as_f64)
        .is_some()
}

pub(in crate::package::full) fn install(settings: Option<Travel>, d: &mut CharData) -> Result<(), String> {
    let rows = &d.fighter.montages;
    let mut used = settings.is_some();
    let mut launches = BTreeSet::new();
    for (key, m) in rows {
        for n in &m.notifies {
            match n.cls.as_str() {
                "@on_land" => {
                    used = true;
                    launches.insert(key.as_str());
                }
                KEY | "@gravity" | "@through_hit" | "@clamp" => used = true,
                _ => {}
            }
        }
    }
    if !used {
        return Ok(());
    }
    // Starting the landing montage can synchronously close its predecessor.
    // Forbid further automatic landings inside the target, including cycles.
    for &source in &launches {
        for n in rows[source].notifies.iter().filter(|n| n.cls == "@on_land") {
            let Some(target) = n.p.get("Montage").and_then(Value::as_str) else {
                return Err(format!("{source}.@on_land requires Montage"));
            };
            if !rows.contains_key(target) || launches.contains(target) {
                return Err(format!(
                    "{source}.@on_land: expected a local montage without another landing, got {target}"
                ));
            }
        }
    }
    let settings = settings.unwrap_or_default();
    if settings.air_speed.is_some_and(|s| !(0.01..=8.).contains(&s)) {
        return Err("travel.air_speed expected a multiplier in 0.01..8".into());
    }
    if settings.blast_margin.is_some_and(|m| !(0.0..=65535.).contains(&m))
        || settings.blast_margin.is_some() == settings.guarded.is_empty()
        || settings.hide_while_invulnerable && settings.guarded.is_empty()
    {
        return Err("travel requires guarded montages together with blast_margin in 0..65535 to guard or hide".into());
    }
    let mut seen = BTreeSet::new();
    if settings.guarded.len() > 32 || settings.guarded.iter().any(|k| !rows.contains_key(k) || !seen.insert(k)) {
        return Err("travel.guarded expects up to 32 distinct local montages".into());
    }
    let value = serde_json::to_value(settings).map_err(|why| why.to_string())?;
    let value = serde_json::from_value(value).map_err(|why| format!("travel: {why}"))?;
    d.fighter.pawn.insert(KEY.into(), value);
    Ok(())
}
