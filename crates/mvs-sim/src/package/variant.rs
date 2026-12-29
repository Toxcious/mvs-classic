//! A variant selects a native fighter, with its normal hooks, state and data.
//! Only the player's roster key and the explicitly changed attacks belong to
//! the variant. Never write into a shared CharData, even in a mirror match.
use super::Definition;
use crate::{MatchSetup, World, events::NotifyRef, fighter::FighterId, input::Dir, names::Name};
use mvs_data::{Value, fighter::AttackEntry, value::Props};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub base: String,
    #[serde(default)]
    attacks: Vec<Attack>,
    #[serde(default)]
    hits: Vec<Hit>,
}

fn direct(n: &mvs_data::fighter::Notify) -> bool {
    matches!(n.cls.as_str(), "AnimNotify_Hitframe_C" | "AnimNotify_HitframeWithSpecificScales_C")
}

impl Variant {
    /// Local authoring aid. Count exactly the notifies addressable by a hit index.
    pub fn hit_counts(data: &mvs_data::CharData) -> BTreeMap<&str, usize> {
        data.fighter
            .montages
            .iter()
            .filter_map(|(name, m)| {
                let count = m.notifies.iter().filter(|n| direct(n)).count();
                (count > 0).then_some((name.as_str(), count))
            })
            .collect()
    }

    pub fn changed_montages(&self) -> impl Iterator<Item = &str> {
        self.hits.iter().map(|h| h.montage.as_str())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Button {
    Attack,
    Special,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Neutral,
    Up,
    Down,
    Forward,
    Back,
}

impl Direction {
    fn dir(self) -> Dir {
        match self {
            Self::Neutral => Dir::Neutral,
            Self::Up => Dir::Up,
            Self::Down => Dir::Down,
            Self::Forward => Dir::Fwd,
            Self::Back => Dir::Back,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Attack {
    button: Button,
    #[serde(default)]
    air: bool,
    direction: Direction,
    #[serde(rename = "use")]
    target: Direction,
}

impl Attack {
    fn table(&self) -> &'static str {
        match (self.button, self.air) {
            (Button::Attack, false) => "AttacksNormalGround",
            (Button::Attack, true) => "AttacksNormalAir",
            (Button::Special, false) => "AttacksSpecialGround",
            (Button::Special, true) => "AttacksSpecialAir",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hit {
    montage: String,
    #[serde(default)]
    hit: u16,
    damage: Option<f64>,
    base: Option<f64>,
    scaling: Option<f64>,
}

impl Definition {
    pub fn variant(&self) -> Option<&Variant> {
        self.4.as_deref()
    }

    pub fn with_variant(mut self, v: Variant) -> Result<Self, String> {
        if v.base.is_empty() || v.base.len() > 80 || mvs_data::is_package_key(&v.base) {
            return Err("variant.base must name a native fighter".into());
        }
        if v.attacks.len() > 20 || v.hits.len() > 512 {
            return Err("variant supports at most 20 attacks and 512 hits".into());
        }
        let mut inputs = BTreeSet::new();
        for (i, a) in v.attacks.iter().enumerate() {
            if a.direction.dir() == a.target.dir() || !inputs.insert((a.table(), a.direction.dir() as u8)) {
                return Err(format!("variant.attacks[{i}].direction repeated or unchanged"));
            }
        }
        let mut targets = BTreeSet::new();
        for (i, h) in v.hits.iter().enumerate() {
            if h.montage.is_empty() || h.montage.len() > 256 || h.montage.chars().any(char::is_control) {
                return Err(format!("variant.hits[{i}].montage invalid name"));
            }
            if !targets.insert((&h.montage, h.hit)) {
                return Err(format!("variant.hits[{i}] repeats {} hit {}", h.montage, h.hit));
            }
            if h.damage.is_none() && h.base.is_none() && h.scaling.is_none() {
                return Err(format!("variant.hits[{i}] needs damage, base or scaling"));
            }
            for (field, value) in [("damage", h.damage), ("base", h.base), ("scaling", h.scaling)] {
                if value.is_some_and(|x| !(0.0..=65535.0).contains(&x)) {
                    return Err(format!("variant.hits[{i}].{field} must be in 0..=65535"));
                }
            }
        }
        self.4 = Some(Arc::new(v));
        Ok(self)
    }
}

/// Keep the menu's picks untouched. Resolve before the native bind so that
/// name IDs, hook installation, perks and initial spawns follow the base.
pub(super) fn resolve(
    data: &mvs_data::GameData,
    setup: &MatchSetup,
    defs: &[Definition],
) -> Result<Option<MatchSetup>, String> {
    if !defs.iter().any(|d| d.variant().is_some()) {
        return Ok(None);
    }
    let mut ids = BTreeSet::new();
    for d in defs {
        if !ids.insert(&d.0.key) {
            return Err(format!("duplicate character {}", d.0.key));
        }
    }
    let mut picks = setup.clone();
    for p in &mut picks.players {
        let Some((id, v)) = variant_of(p.character.as_deref(), defs) else { continue };
        if p.bot || setup.mode.is_some() {
            return Err(format!("{id} needs a human slot in a standard match"));
        }
        // The wire accepts only the selected package's qualified signature.
        // Resolve its owner before the native perk and name tables are built.
        if let Some(first) = p.perks.first_mut()
            && let Some((owner, perk)) = first.split_once('#')
        {
            let table = data.chars.get(&v.base).and_then(|d| d.perks.as_ref());
            if owner != id || !table.is_some_and(|t| t.perks.contains_key(perk)) {
                return Err(format!("{id} variant.base {} has no signature {first}", v.base));
            }
            *first = perk.to_owned();
        }
        p.character = Some(v.base.clone());
    }
    Ok(Some(picks))
}

fn variant_of<'a>(key: Option<&str>, defs: &'a [Definition]) -> Option<(&'a str, &'a Variant)> {
    let key = key?;
    let d = defs.iter().find(|d| d.0.key == key)?;
    Some((&d.0.key, d.variant()?))
}

#[derive(Clone, Debug)]
pub(crate) struct Binding {
    id: String,
    base: Name,
    directions: BTreeMap<(&'static str, u8), Dir>,
    hits: BTreeMap<(Name, u32), Arc<Props>>,
}

impl Binding {
    fn compile(w: &World, f: FighterId, id: &str, variant: &Variant) -> Result<Self, String> {
        let data = &w.char_data(f).fighter;
        let mut directions = BTreeMap::new();
        for (i, a) in variant.attacks.iter().enumerate() {
            let table = a.table();
            let rows = data
                .pawn
                .get(table)
                .and_then(|v| mvs_data::value::from_value::<Vec<AttackEntry>>(v.clone()).ok())
                .ok_or_else(|| format!("{id} variant.attacks[{i}] missing {table}"))?;
            let button = i32::from(matches!(a.button, Button::Special));
            for (field, d) in [("direction", a.direction.dir()), ("use", a.target.dir())] {
                if !rows
                    .iter()
                    .any(|r| r.required_button_input == button && r.required_direction_input == i32::from(d as u8))
                {
                    return Err(format!("{id} variant.attacks[{i}].{field}: missing {d:?} in {table}"));
                }
            }
            directions.insert((table, a.direction.dir() as u8), a.target.dir());
        }
        let mut hits = BTreeMap::new();
        for (i, h) in variant.hits.iter().enumerate() {
            let name = &h.montage;
            let unknown = || format!("{id} variant.hits[{i}].montage: unknown {name} for {}", variant.base);
            let montage = data.montages.get(name).ok_or_else(unknown)?;
            let key = w.names.get(name).ok_or_else(unknown)?;
            let (index, notify) = montage
                .notifies
                .iter()
                .enumerate()
                .filter(|(_, n)| direct(n))
                .nth(usize::from(h.hit))
                .ok_or_else(|| format!("{id} variant.hits[{i}].hit: {name} has no direct hit {}", h.hit))?;
            let mut props = notify.p.clone();
            for (field, value) in [("Damage", h.damage), ("BaseKnockBack", h.base), ("KnockBackScaling", h.scaling)] {
                if let Some(value) = value {
                    props.insert(field.into(), Value::Num(value));
                }
            }
            hits.insert((key, u32::try_from(index).map_err(|_| "notify index out of range")?), Arc::new(props));
        }
        Ok(Self { id: id.into(), base: w.fighter(f).ch, directions, hits })
    }
}

pub(super) fn bind(w: &mut World, setup: &MatchSetup, defs: &[Definition]) -> Result<(), String> {
    let mut slots = Vec::with_capacity(setup.players.len());
    for (p, &f) in setup.players.iter().zip(&w.players) {
        let binding =
            variant_of(p.character.as_deref(), defs).map(|(id, v)| Binding::compile(w, f, id, v)).transpose()?;
        slots.push(binding);
    }
    Arc::make_mut(&mut w.fixed).variants = slots;
    Ok(())
}

fn binding(w: &World, f: FighterId) -> Option<&Binding> {
    if w.fixed.variants.is_empty() {
        return None;
    }
    let fighter = w.fighter(f);
    let slot = usize::try_from(fighter.id).ok()?;
    let binding = w.fixed.variants.get(slot)?.as_ref()?;
    (w.players.get(slot) == Some(&f) && fighter.ch == binding.base).then_some(binding)
}

/// The player's selected mod ID for menus and diagnostics. Native hooks and
/// rendering continue to use the imported fighter's key.
pub fn roster_key(w: &World, f: FighterId) -> &str {
    binding(w, f).map_or_else(|| w.names.str(w.fighter(f).ch), |b| &b.id)
}

/// Only used for a pawn's own attack table, after item and ability overrides.
/// A swap is two independent lookups without chaining or recursion.
pub(crate) fn direction(w: &World, f: FighterId, table: &'static str, d: Dir) -> Dir {
    binding(w, f).and_then(|b| b.directions.get(&(table, d as u8))).copied().unwrap_or(d)
}

pub(crate) fn hit(w: &World, f: FighterId, n: NotifyRef) -> Option<Arc<Props>> {
    binding(w, f)?.hits.get(&(n.montage, n.index)).cloned()
}
