//! A full package uses the same charge, dodge and cooldown widgets as any pawn.
//! The optional HUD section binds its own pictures and selects a meter and a pop text.

use super::{Bundle, World};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageHud {
    /// Bottom and top widget components' relative Z offsets, in mesh units.
    pub anchors: Option<[f64; 2]>,
    /// Optional portrait material already present in the player's HUD bundle.
    pub(super) portrait_material: Option<String>,
    /// Scoreboard picture for a fighter without a costume override.
    pub(super) portrait: Option<String>,
    /// Costume ID to picture. A mirror match can use two different portraits.
    pub skin_portraits: BTreeMap<String, String>,
    /// Show the shared Enraged text on the recipient of this fighter's on-hit buff.
    pub(super) enraged: bool,
    /// An icon for the local player's rage bar. Absent keeps the bar off.
    pub(super) meter: Option<String>,
    /// The first matching row sets the bar, with zero when none match.
    levels: Vec<Level>,
    /// The first match replaces the default meter picture.
    indicators: Vec<Indicator>,
    /// Ability icon names to pictures in this package's catalog.
    pub(super) icons: BTreeMap<String, String>,
    /// Timer slots that never show a cooldown or sound a ready chime.
    internal_abilities: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Level {
    conditions: Vec<String>,
    fraction: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Indicator {
    conditions: Vec<String>,
    icon: String,
    opacity: f64,
}

impl PackageHud {
    pub(super) fn internal(&self, slot: i32) -> bool {
        u8::try_from(slot).is_ok_and(|n| self.internal_abilities.contains(&n))
    }

    fn conditions(&self) -> impl Iterator<Item = &[String]> {
        self.levels
            .iter()
            .map(|v| v.conditions.as_slice())
            .chain(self.indicators.iter().map(|v| v.conditions.as_slice()))
    }

    /// The level and picture can depend on different parts of the pawn.
    /// No state is carried across observations or a rollback.
    pub(super) fn reading(&self, active: impl Fn(&str) -> bool) -> Option<(f64, &str, f64)> {
        if self.levels.is_empty() {
            return None;
        }
        let matches = |conditions: &[String]| conditions.iter().all(|c| active(c));
        let level = self.levels.iter().find(|r| matches(&r.conditions)).map_or(0.0, |r| r.fraction);
        let selected = self.indicators.iter().find(|r| matches(&r.conditions));
        let (icon, opacity) = selected.map_or((self.meter.as_deref()?, 1.0), |r| (r.icon.as_str(), r.opacity));
        Some((level, icon, opacity))
    }

    /// Names use the same alphabet and bounds as costume and perk pictures.
    pub fn validate(&self) -> Result<(), String> {
        if self.internal_abilities.len() > 6
            || self
                .internal_abilities
                .iter()
                .enumerate()
                .any(|(i, n)| *n >= 6 || self.internal_abilities[..i].contains(n))
        {
            return Err("hud.internal_abilities needs distinct slots in 0..=5".into());
        }
        if self.anchors.is_some_and(|pair| pair.into_iter().any(|z| !(-4096.0..=4096.0).contains(&z))) {
            return Err("hud.anchors needs two offsets within -4096..=4096".into());
        }
        if self
            .portrait_material
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control))
        {
            return Err("hud.portrait_material needs a HUD material name of at most 256 bytes".into());
        }
        if self.portrait_material.is_some() && self.portrait.is_some() {
            return Err("choose either hud.portrait or hud.portrait_material".into());
        }
        if (!self.levels.is_empty() && self.meter.is_none()) || (!self.indicators.is_empty() && self.levels.is_empty())
        {
            return Err("hud.indicators requires levels and hud.levels requires a meter".into());
        }
        if self.levels.len() > 32 || self.indicators.len() > 32 {
            return Err("hud.levels and hud.indicators each support at most 32 entries".into());
        }
        if self.levels.iter().any(|r| !(0.0..=1.0).contains(&r.fraction))
            || self.indicators.iter().any(|r| !(0.0..=1.0).contains(&r.opacity))
        {
            return Err("hud fractions and opacities must be within 0..=1".into());
        }
        for conditions in self.conditions() {
            if !(1..=8).contains(&conditions.len())
                || conditions.iter().any(|s| s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control))
            {
                return Err("hud levels and indicators need 1..=8 conditions, each at most 128 bytes".into());
            }
        }
        if self.icons.len() > 64 {
            return Err("hud.icons exceeds 64 entries".into());
        }
        for name in self.icons.keys() {
            if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                return Err("hud.icons needs a nonempty ability icon name of at most 256 bytes".into());
            }
        }
        for id in self.pictures() {
            if id.is_empty()
                || id.len() > 80
                || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err(format!("hud: invalid picture id {id:?}"));
            }
        }
        Ok(())
    }

    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.meter
            .iter()
            .chain(self.icons.values())
            .chain(self.indicators.iter().map(|r| &r.icon))
            .chain(self.portrait.iter())
            .chain(self.skin_portraits.values())
            .map(String::as_str)
    }
}

impl Bundle {
    /// Bind the catalog's already validated picture names to this match only.
    pub fn set_package_hud(&mut self, key: &str, hud: &PackageHud) {
        if !mvs_data::is_package_key(key) {
            return;
        }
        let mut bound = hud.clone();
        for id in bound
            .meter
            .iter_mut()
            .chain(bound.icons.values_mut())
            .chain(bound.indicators.iter_mut().map(|r| &mut r.icon))
            .chain(bound.portrait.iter_mut())
            .chain(bound.skin_portraits.values_mut())
        {
            *id = if id == "portrait" { key.to_owned() } else { format!("{key}#{id}") };
        }
        self.package_hud.insert(key.to_owned(), bound);
    }
}

/// Check the declared bindings against the loaded fighter and the player's HUD.
pub(super) fn check(b: &Bundle, w: &World) -> crate::Result<()> {
    if b.package_hud.is_empty() {
        return Ok(());
    }
    for &f in &w.players {
        let d = w.char_data(f);
        let Some(hud) = b.package_hud.get(&d.key) else { continue };
        let error = |why: String| crate::Error::Format { what: format!("{}.hud", d.key), why };
        if let Some(name) = &hud.portrait_material
            && (!b.portraits.values().any(|m| m == name) || b.material_path(name).is_none())
        {
            return Err(error(format!("portrait_material {name} is not a HUD portrait")));
        }
        if hud.meter.is_some() {
            for condition in hud.conditions().flatten() {
                if mvs_sim::package::hud_condition(w, f, condition).is_none() {
                    return Err(error(format!("unknown meter condition {condition}")));
                }
            }
            if hud.levels.is_empty() && mvs_sim::package::rage_fraction(w, f).is_none() {
                return Err(error("meter requires parts.rage".into()));
            }
            if !b.widgets.contains_key(super::custom_ui::CLASS) {
                return Err(error("meter requires the HUD's run bar widget".into()));
            }
        }
        for &slot in &hud.internal_abilities {
            if usize::from(slot) >= d.def.abilities.len() {
                return Err(error(format!("internal_abilities: unknown slot {slot}")));
            }
        }
        for name in hud.icons.keys() {
            if !d.def.abilities.iter().any(|a| a.icon.as_ref() == Some(name)) {
                return Err(error(format!("icons.{name} is not an ability icon")));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
