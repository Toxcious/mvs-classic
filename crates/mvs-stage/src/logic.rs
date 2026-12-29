//! Player stages' persistent terrain slots, sensors and one-shot rules. All lengths are in
//! centimetres in the match plane (x = -map Y, y = map Z), all times in match ticks.

use crate::Layout;
use mvs_data::stage::SolidKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod example;
pub use example::make_switchyard;

#[cfg(test)]
mod tests;

/// The example is compiled with the game. A player installing the folder needs no compiler.
pub const SWITCHYARD_SCRIPT: &str = include_str!("logic/switchyard.wat");

pub fn switchyard_script() -> &'static [u8] {
    include_bytes!(concat!(env!("OUT_DIR"), "/switchyard.wasm"))
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Logic {
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Object {
    pub name: String,
    /// Index in the layout. Slot numbers never change during play.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<u32>,
    /// A sensor at the object origin, [left, bottom, right, top]. Follows translations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<[i32; 4]>,
    #[serde(default)]
    pub hazard: bool,
    #[serde(default)]
    pub disabled: bool,
    /// Number of strikes to disable the object. Zero keeps it indestructible.
    #[serde(default)]
    pub health: u16,
    /// Offset in a triangle wave, from [0, 0] to the target and back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Path>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
    /// Alternate blast and camera targets translate with this object while active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[i32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub respawn: Option<Respawn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<DropItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile: Option<Projectile>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Respawn {
    /// Zero-based player index in the match.
    pub slot: u8,
    pub at: [i32; 2],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DropItem {
    pub class: String,
    pub at: [i32; 2],
    pub period: u16,
}

/// One reusable ballistic sensor. A stage can launch it again by re-enabling the same slot.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Projectile {
    pub velocity: [i16; 2],
    #[serde(default)]
    pub gravity: u16,
    pub ticks: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Path {
    pub to: [i32; 2],
    pub period: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum Effect {
    Damage { damage: u16, knockback: u16, direction: [i16; 2] },
    Launch { velocity: [i16; 2] },
    Push { velocity: [i16; 2] },
    Portal { to: [i32; 2] },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub when: Trigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<i32>,
    pub actions: Vec<Action>,
}

/// The integer codes are also column 0 of the stage script's event table.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    Start = 0,
    Enter = 1,
    Exit = 2,
    Hit = 3,
    Broken = 4,
    Timer = 5,
    RingOut = 6,
    Contact = 7,
    Item = 8,
    Blocked = 9,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum Action {
    Move { object: String, to: [i32; 2] },
    Rotate { object: String, centidegrees: i32 },
    Enable { object: String, active: bool },
    Timer { object: String, ticks: u16 },
    Signal { value: i32 },
    Phase { value: i32 },
}

fn bounded(n: i32) -> bool {
    (-65535..=65535).contains(&n)
}

impl Logic {
    pub fn index(&self, name: &str) -> Option<usize> {
        self.objects.iter().position(|o| o.name == name)
    }

    pub fn validate(&self, layout: &Layout) -> Result<(), String> {
        let mut names = BTreeSet::new();
        let mut solids = BTreeSet::new();
        let mut platforms = BTreeSet::new();
        if self.objects.len() > 128 || self.rules.len() > 128 {
            return Err("logic supports up to 128 objects and 128 rules".into());
        }
        for (i, o) in self.objects.iter().enumerate() {
            let at = |why: &str| format!("objects[{i}] ({}): {why}", o.name);
            if o.name.trim().is_empty() || o.name.len() > 96 || !names.insert(&o.name) {
                return Err(at("missing, oversized or duplicate name"));
            }
            if let Some(slot) = o.solid {
                let s = layout.solids.get(slot as usize).ok_or_else(|| at("no such solid"))?;
                if !solids.insert(slot)
                    || o.platform.is_some()
                    || s.kind != SolidKind::Box
                    || s.center.len() != 3
                    || s.half_extent.len() != 3
                    || s.enabled == Some(false)
                {
                    return Err(at("use one unclaimed, enabled box solid and no platform"));
                }
                if layout.winter.as_ref().and_then(|winter| winter.ice.as_ref()) == Some(&s.name) {
                    return Err(at("the winter controller owns this solid"));
                }
            }
            if let Some(slot) = o.platform {
                let p = layout.platforms.get(slot as usize).ok_or_else(|| at("no such platform"))?;
                if !platforms.insert(slot) || p.moving.is_some() || p.rise.is_some() || p.drift.is_some() {
                    return Err(at("the platform already has a controller"));
                }
                if o.hazard || o.disabled || o.health != 0 {
                    return Err(at("use a solid for disappearing terrain"));
                }
            }
            if let Some(z) = o.zone
                && (!z.into_iter().all(bounded) || z[0] >= z[2] || z[1] >= z[3])
            {
                return Err(at("zone needs [left,bottom,right,top] within ±65535"));
            }
            if let Some([l, b, r, t]) = o.bounds
                && (![l, b, r, t].into_iter().all(bounded) || r - l < 400 || t - b < 400)
            {
                return Err(at("bounds need [left,bottom,right,top] at least 400 by 400 within ±65535"));
            }
            if let Some([l, b, r, t]) = o.bounds {
                let area = layout.blast.get(crate::BLAST_BOX).ok_or_else(|| at("no main blast region"))?;
                let corners = &layout.blast_box_corners;
                let [Some(&left), Some(&right), Some(&top), Some(&bottom)] = [
                    corners.top_left.first(),
                    corners.bottom_right.first(),
                    corners.top_left.get(1),
                    corners.bottom_right.get(1),
                ] else {
                    return Err(at("incomplete blast corner data"));
                };
                let (Some([y0, y1]), Some([z0, z1])) = (area.y.get(..2), area.z.get(..2)) else {
                    return Err(at("incomplete blast bounds"));
                };
                if f64::from(r - l) <= (y1 - y0) - (left - right) || f64::from(t - b) <= (z1 - z0) - (top - bottom) {
                    return Err(at("resized bounds would collapse the camera insets"));
                }
            }
            if o.camera.is_some_and(|p| !p.into_iter().all(bounded))
                || o.respawn.is_some_and(|p| p.slot >= 8 || !p.at.into_iter().all(bounded))
            {
                return Err(at("anchor out of range (player slots 0 to 7, coordinates within ±65535)"));
            }
            if let Some(d) = &o.item
                && (!o.hazard
                    || d.period < 60
                    || !d.at.into_iter().all(bounded)
                    || !matches!(
                        d.class.as_str(),
                        "Item_Snowball_C"
                            | "Item_SuperSnowball_C"
                            | "Item_CarWheel_C"
                            | "Item_Rock_C"
                            | "Item_Pie_C"
                            | "Item_DrumStick_C"
                            | "Item_Basketball_C"
                            | "Item_BatarangV2_C"
                    ))
            {
                return Err(at(
                    "an item emitter needs a hazard, an ownerless thrown item and a period of at least 60 ticks",
                ));
            }
            if let Some(p) = o.projectile
                && (!o.hazard
                    || !(1..=3600).contains(&p.ticks)
                    || o.solid.is_some()
                    || o.platform.is_some()
                    || o.path.is_some()
                    || o.respawn.is_some()
                    || o.bounds.is_some()
                    || o.zone.is_none()
                    || o.effect.is_none()
                    || o.item.is_some())
            {
                return Err(at("a projectile needs a hazard zone, an effect, 1 to 3600 ticks and its own slot"));
            }
            if o.health != 0 && o.zone.is_none() {
                return Err(at("a breakable object needs a hit zone"));
            }
            if let Some(effect) = o.effect {
                if o.zone.is_none() {
                    return Err(at("an effect needs a zone"));
                }
                match effect {
                    Effect::Damage { damage, knockback, direction }
                        if !o.hazard || damage > 999 || knockback > 10000 || direction == [0, 0] =>
                    {
                        return Err(at(
                            "damage requires a hazard, a direction, damage up to 999 and knockback up to 10000",
                        ));
                    }
                    Effect::Portal { to } if !to.into_iter().all(bounded) => {
                        return Err(at("portal target out of bounds"));
                    }
                    _ => {}
                }
            }
            if let Some(p) = o.path
                && (p.period < 2 || !p.to.into_iter().all(bounded))
            {
                return Err(at("a path needs a period of at least two ticks and a target within ±65535"));
            }
        }
        if self.objects.iter().filter(|o| o.item.is_some() || o.projectile.is_some()).count() > 16 {
            return Err("at most 16 projectiles or item emitters".into());
        }
        let mut actions = 0;
        for (i, rule) in self.rules.iter().enumerate() {
            let at = |why: &str| format!("rules[{i}]: {why}");
            let needs_source = !matches!(rule.when, Trigger::Start | Trigger::RingOut);
            if rule.source.is_some() != needs_source
                || rule.source.as_ref().is_some_and(|n| !names.contains(n))
                || rule.phase.is_some_and(|n| n < 0)
            {
                return Err(at("invalid source or phase"));
            }
            if rule.actions.is_empty() {
                return Err(at("empty actions"));
            }
            if let Some(i) = rule.source.as_deref().and_then(|n| self.index(n)) {
                let source = &self.objects[i];
                let possible = match rule.when {
                    Trigger::Enter | Trigger::Exit | Trigger::Hit => source.zone.is_some(),
                    Trigger::Broken => source.health != 0,
                    Trigger::Contact => source.solid.is_some() || source.projectile.is_some(),
                    Trigger::Item => source.zone.is_some() || source.solid.is_some(),
                    Trigger::Blocked => source.solid.is_some() || source.bounds.is_some() || source.item.is_some(),
                    Trigger::Timer | Trigger::Start | Trigger::RingOut => true,
                };
                if !possible {
                    return Err(at(&format!("{} cannot emit a {:?} event", source.name, rule.when)));
                }
            }
            actions += rule.actions.len();
            for a in &rule.actions {
                let valid = match a {
                    Action::Move { object, to } => names.contains(object) && to.iter().copied().all(bounded),
                    Action::Rotate { object, centidegrees } => {
                        self.index(object).is_some_and(|j| self.objects[j].platform.is_none())
                            && (-36000..=36000).contains(centidegrees)
                    }
                    Action::Enable { object, .. } => {
                        self.index(object).is_some_and(|j| self.objects[j].platform.is_none())
                    }
                    Action::Timer { object, .. } => names.contains(object),
                    Action::Signal { .. } => true,
                    Action::Phase { value } => *value >= 0,
                };
                if !valid {
                    return Err(at("invalid action target or value"));
                }
            }
        }
        if actions > 256 {
            return Err("logic supports at most 256 actions".into());
        }
        Ok(())
    }
}

/// A pair of continuously running lifts, a folding span, a switch and an optional sweeping hazard.
pub fn switchyard() -> Logic {
    let object = |name: &str| Object { name: name.into(), ..Object::default() };
    Logic {
        objects: vec![
            Object { solid: Some(0), zone: Some([-300, 330, 300, 370]), ..object("span") },
            Object { platform: Some(0), ..object("leftLift") },
            Object { platform: Some(1), ..object("rightLift") },
            Object { zone: Some([-560, 5, -440, 205]), ..object("switch") },
            Object {
                zone: Some([-70, 10, 70, 130]),
                hazard: true,
                disabled: true,
                effect: Some(Effect::Damage { damage: 6, knockback: 650, direction: [1, 1] }),
                ..object("sweep")
            },
        ],
        rules: vec![],
    }
}
