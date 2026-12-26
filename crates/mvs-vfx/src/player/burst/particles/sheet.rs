//! A sprite, mesh or ribbon may replace 2D images on an installed material.
//! Both warm-up and drawing use the revision-qualified instance key.

use super::{Cosmetics, Deserialize, Player, Serialize, Value, json};
use std::borrow::Cow;

fn one() -> u8 {
    1
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sheet {
    texture: String,
    #[serde(default = "one")]
    columns: u8,
    #[serde(default = "one")]
    rows: u8,
    #[serde(default)]
    frames: Vec<f64>,
}

impl Sheet {
    pub(super) fn check(&self) -> Result<(), String> {
        if !self.texture.strip_prefix("$asset/").is_some_and(|s| Cosmetics::valid_alias("texture", s)) {
            return Err("sheet.texture needs a local $asset/ texture".into());
        }
        let count = f64::from(self.columns) * f64::from(self.rows);
        if !(1..=32).contains(&self.columns)
            || !(1..=32).contains(&self.rows)
            || (self.frames.is_empty() && count > 1.)
            || self.frames.len() > 512
            || self.frames.iter().any(|v| !(0.0..count).contains(v))
        {
            return Err("sheet needs 1..32 columns and rows, with up to 512 frame samples in range".into());
        }
        Ok(())
    }

    pub(super) fn apply(&self, modules: &mut Vec<Value>) {
        if self.frames.is_empty() {
            return;
        }
        let req = &mut modules[0];
        req["SubImages_Horizontal"] = self.columns.into();
        req["SubImages_Vertical"] = self.rows.into();
        req["InterpolationMethod"] = "PSUVIM_Linear".into();
        let n = self.frames.len();
        modules.push(json!({"type":"SubUV","SubImageIndex":{"table":{
            "op":1,"n":n,"st":1,"sub":0,"ts":n-1,"tb":0,"v":self.frames
        }}}));
    }
}

pub(super) fn check_slots(slots: &[Option<String>], sheet: bool) -> Result<(), String> {
    if slots.is_empty() {
        return Ok(());
    }
    if sheet || slots.len() > 8 || slots.iter().all(Option::is_none) {
        return Err("textures needs 1..8 slots with an override and no sheet".into());
    }
    for path in slots.iter().flatten() {
        if !path.strip_prefix("$asset/").is_some_and(|s| Cosmetics::valid_alias("texture", s)) {
            return Err("textures expects local $asset/ textures or null".into());
        }
    }
    Ok(())
}

// Keep the draw context suffix after the cache key. Neither delimiter is
// allowed in a local asset name. An empty field preserves the installed slot.
pub(super) fn bind<'a>(
    player: &Player,
    prefix: &str,
    draw: &'a str,
    sheet: Option<&Sheet>,
    slots: &[Option<String>],
) -> Result<Cow<'a, str>, String> {
    if sheet.is_none() && slots.is_empty() {
        return Ok(Cow::Borrowed(draw));
    }
    let path = draw.split('?').next().unwrap_or("");
    let bytes = player.materials.bytes(path).map_err(|why| why.to_string())?;
    let (columns, rows) = sheet.map_or((1, 1), |s| (s.columns, s.rows));
    let mut keys = Vec::new();
    let inputs = sheet.into_iter().map(|s| Some(&s.texture)).chain(slots.iter().map(Option::as_ref));
    check_source(&bytes, inputs.clone().map(|v| v.is_some()))?;
    for input in inputs {
        let Some(input) = input else {
            keys.push(String::new());
            continue;
        };
        keys.push(texture_key(player, prefix, input, columns, rows)?);
    }
    Ok(Cow::Owned(format!("{}|{draw}", keys.join(","))))
}

pub(super) fn texture_key(player: &Player, prefix: &str, input: &str, columns: u8, rows: u8) -> Result<String, String> {
    let local = input.strip_prefix("$asset/").ok_or("expected a local texture")?;
    let texture = format!("{prefix}/{local}");
    let pack = player.store.kind("texture").map_err(|e| e.to_string())?;
    let b = pack.bytes(&texture).map_err(|e| e.to_string())?;
    if b.len() < 30
        || !b.starts_with(b"MVTX\x01\0")
        || b[7] & 2 != 0
        || u16::from_le_bytes([b[12], b[13]]) > 1
        || b[14] == 0
        || u16::from_le_bytes([b[8], b[9]]) < u16::from(columns)
        || u16::from_le_bytes([b[10], b[11]]) < u16::from(rows)
    {
        return Err(format!("invalid 2D particle texture {texture}"));
    }
    Ok(texture)
}

fn check_source(b: &[u8], mut slots: impl Iterator<Item = bool>) -> Result<(), String> {
    let error = "particle texture slots must match the installed material and replace only 2D textures";
    if b.len() < 8 || !b.starts_with(b"MVMT") {
        return Err(error.into());
    }
    let size = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let m: Value = serde_json::from_slice(b[8..].get(..size).ok_or(error)?).map_err(|e| e.to_string())?;
    for t in m["uniforms"]["textures"].as_array().ok_or(error)? {
        if slots.next().ok_or(error)? && (t["type"] != "2d" || t["texture"]["bind"] != "texture") {
            return Err(error.into());
        }
    }
    if slots.next().is_some() {
        return Err(error.into());
    }
    Ok(())
}

/// The imported material and any comma-separated package-local texture slots for the
/// particle renderer. Pass the draw key with its context suffix removed.
pub fn particle_material(path: &str) -> (&str, Option<&str>) {
    if let Some((texture, source)) = path.split_once('|')
        && texture.split(',').any(|s| !s.is_empty())
        && texture.split(',').all(|s| s.is_empty() || Cosmetics::split_path(s).is_some())
    {
        (source, Some(texture))
    } else {
        (path, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_texture_slot_count_and_kind() {
        let header = |textures: Value| {
            let data = serde_json::to_vec(&json!({"uniforms":{"textures":textures}})).unwrap();
            let mut out = b"MVMT".to_vec();
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
            out
        };
        let row = json!({"type":"2d","texture":{"bind":"texture"}});
        let cube = json!({"type":"cube","texture":{"bind":"texture"}});
        let target = json!({"type":"2d","texture":{"bind":"rendertarget"}});
        let single = |b: &[u8]| check_source(b, [true].into_iter());
        assert!(single(&header(json!([row]))).is_ok());
        assert!(single(&header(json!([row, row]))).is_err());
        assert!(single(&header(json!([cube]))).is_err());
        assert!(single(&header(json!([target]))).is_err());
        assert!(single(b"MVMT").is_err());
        let multi = |b: &[u8]| check_source(b, [false, true].into_iter());
        assert!(multi(&header(json!([cube, row]))).is_ok());
        assert!(multi(&header(json!([row, cube]))).is_err());
        assert!(multi(&header(json!([row]))).is_err());
    }

    #[test]
    fn checked_frames_and_isolated_cache_keys() {
        let mut sheet: Sheet =
            serde_json::from_value(json!({"texture":"$asset/puff","columns":2,"frames":[0,1]})).unwrap();
        sheet.check().unwrap();
        let mut mods = vec![json!({"type":"Required"})];
        sheet.apply(&mut mods);
        assert_eq!(mods[0]["SubImages_Horizontal"], 2);
        assert_eq!(mods[1]["SubImageIndex"]["table"]["ts"], 1);
        sheet.frames.push(2.);
        assert!(sheet.check().is_err());
        sheet.frames.clear();
        assert!(sheet.check().is_err());
        sheet.columns = 1;
        sheet.texture = "/UserModel/foreign".into();
        assert!(sheet.check().is_err());
        let texture = format!("/UserModel/mod.example.fire/{}/smoke", "ab".repeat(32));
        assert_eq!(particle_material(&format!("{texture}|/Game/Puff")), ("/Game/Puff", Some(texture.as_str())));
        let slots = format!(",{texture},");
        assert_eq!(particle_material(&format!("{slots}|/Game/Puff")), ("/Game/Puff", Some(slots.as_str())));
        let bad = format!("{texture},bad|/Game/Puff");
        assert_eq!(particle_material(&bad), (bad.as_str(), None));
        assert_eq!(particle_material("/Game/Puff"), ("/Game/Puff", None));
        assert_eq!(particle_material("bad|/Game/Puff"), ("bad|/Game/Puff", None));
    }
}
