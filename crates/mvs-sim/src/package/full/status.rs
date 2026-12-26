//! Checked status declarations. A shared class always resolves against game data.
//! Package perks grant only their own marker or damage trigger.
pub(crate) mod effects;
mod follow;
pub(crate) mod markers;
use super::rescue;
pub(super) fn scope(d: &mut CharData, role: &str) -> String {
    follow::scope(d, role)
}
pub(crate) use follow::{
    accepts_follow, add_follow_stack, grant_follow, has_follow, pull, release_follow, remove_follow, split,
    supports_follow,
};

use crate::{
    Real, World,
    actors::ActorRef,
    combat::{
        BuffClass, BuffExt, BuffRef,
        buffs::{Def, FighterBuff, buff, buff_mut, spawn_buff},
        defense::enable_rage,
    },
    fighter::{FighterId, common::buff_def, match_side::sfx},
    names::Name,
    registry::{
        BuffEntry, Registry, RegistryError,
        entries::{ActorBuffHooks, BuffHooks},
        props::num,
        signals::{BuffSignal, BuffSignalArg},
    },
};
use mvs_data::{CharData, GameData, PerkTable, Props, Value, fighter::Map, tables::PerkEntry};
use serde::{Deserialize, Serialize};

const SIZE: &str = "@size";
const TRANSFER: &str = "@on_hit";
const MARKER: &str = "@fast_charge";
const THRESHOLD: &str = "@threshold";
pub(super) const SELF_SLOW: &str = "Buff_Slow_40_Percent_C";

pub(super) fn local(name: &str) -> bool {
    matches!(name, SIZE | TRANSFER | MARKER | THRESHOLD | follow::GRANT | follow::PULL | follow::SPLIT)
        || super::empower::local(name)
        || rescue::local(name)
}

/// Classes accepted on hits, nearby targets and actors.
pub(super) fn shared(name: &str) -> bool {
    matches!(
        name,
        "Buff_ArmorPack_C"
            | "Buff_CatchUpSpeedBuff_C"
            | "Buff_Cleanse_C"
            | "Buff_Elemental_Fireproof_C"
            | "Buff_Elemental_Iceproof_C"
            | "Buff_Fire_C"
            | "Buff_Damage_Electric_C"
            | "Buff_Ice_C"
            | "Buff_ApplyConfetti_C"
            | "Buff_Enlarge_C"
            | "Buff_HealOverTime_C"
            | "Buff_RespawnArmor_C"
            | "Buff_RespawnSpeed_C"
            | "Buff_SlowDown_C"
            | "Buff_Weakened_C"
    )
}

// The slow requires notify-end cleanup. The speed bonus is a timed ally
// grant only. Neither can occur in an actor's passive or contact packet.
fn store_class(name: &str) -> bool {
    matches!(name, SELF_SLOW | follow::SPEED) || shared(name)
}

pub(super) fn direct(name: &str) -> bool {
    matches!(name, TRANSFER | SELF_SLOW) || shared(name) || markers::valid(name)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    shared: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_hit: Option<Transfer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    follow: Option<follow::Follow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    empower: Option<super::empower::Empower>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rescue: Option<rescue::Rescue>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    markers: Map<markers::Marker>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    effects: Map<effects::Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    counter_icon: Option<effects::CounterIcon>,
    #[serde(default)]
    perks: Map<PerkEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    duration: f64,
    max_stacks: u16,
    prevent_reapply: bool,
    applied: Option<String>,
    start: Option<String>,
    stop: Option<String>,
    end: Option<String>,
}

pub(super) fn base() -> Props {
    // All omitted modifier fields use the parent neutral value in the folds.
    [
        ("DestroyBuffWhenOwnerDefeated".into(), Value::Bool(true)),
        ("StackDecayGate".into(), Value::Bool(true)),
        ("SpawnedStackCount".into(), Value::Num(1.0)),
        ("MaxStacks".into(), Value::Num(1.0)),
        ("StateInfo".into(), Value::Obj([("Group".into(), Value::Str("StateGroups::NewEnumerator0".into()))].into())),
    ]
    .into()
}

impl Transfer {
    fn compile(self) -> Result<Props, String> {
        if !(0.0..=65535.0).contains(&self.duration) || self.max_stacks == 0 {
            return Err("status.on_hit expects a finite duration in 0..65535 and positive max_stacks".into());
        }
        let mut p = base();
        p.insert("BuffDuration".into(), Value::Num(self.duration));
        p.insert("CanStack".into(), Value::Bool(self.max_stacks > 1));
        p.insert("MaxStacks".into(), Value::Num(f64::from(self.max_stacks)));
        p.insert("PreventStacksWhenReapplied".into(), Value::Bool(self.prevent_reapply));
        for (field, event) in [
            ("@applied", self.applied),
            ("SFX_Loop_Start", self.start),
            ("SFX_Loop_Stop", self.stop),
            ("SFX_Loop_End", self.end),
        ] {
            if let Some(id) = event {
                if id.is_empty() || id.len() > 256 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                    return Err(format!("status.on_hit.{field} invalid event id"));
                }
                p.insert(field.into(), Value::Str(id));
            }
        }
        grant_banks(&mut p);
        Ok(p)
    }
}

pub(super) fn grant_banks(p: &mut Props) {
    // The buff lives on the recipient. Prebind names for each possible
    // grantor so a loop still uses the sender's bank at removal, even
    // with two skins of the same fighter. Keep the unqualified names
    // for validation against the fighter's source bank.
    let mut banks = Props::new();
    for (field, value) in p.iter() {
        if let Some(event) = value.as_str().filter(|s| s.starts_with("pkg_")) {
            let names = (0..crate::setup::MAX_PLAYERS).map(|id| Value::Str(format!("pkg_{id}#{event}"))).collect();
            banks.insert(field.clone(), Value::Arr(names));
        }
    }
    if !banks.is_empty() {
        p.insert("@grant_banks".into(), Value::Obj(banks));
    }
}

impl Status {
    #[cfg(test)]
    pub(super) fn shared_only(shared: Vec<String>) -> Self {
        Self {
            shared,
            size: None,
            on_hit: None,
            threshold: None,
            follow: None,
            empower: None,
            rescue: None,
            markers: Map::new(),
            effects: Map::new(),
            counter_icon: None,
            perks: Map::new(),
        }
    }

    #[cfg(feature = "package-parity")]
    pub(super) fn project(d: &CharData) -> Self {
        let rows = d.fighter.buffs.as_ref().unwrap();
        let perks = d.perks.as_ref().unwrap();
        let hit = &rows["Buff_ScoobySnack_C"];
        let event = |k: &str| hit.get(k).and_then(Value::as_str).map(str::to_owned);
        let size = rows["Buff_ShaggyRageSandwichSize_C"]["SizeMods"].as_obj().unwrap()["MultSizeMod"].as_obj().unwrap();
        assert_eq!(size["X"], size["Y"]);
        assert_eq!(size["X"], size["Z"]);
        Self {
            shared: rows
                .keys()
                .filter(|k| !matches!(k.as_str(), "Buff_ScoobySnack_C" | "Buff_ShaggyRageSandwichSize_C"))
                .cloned()
                .collect(),
            size: Some(size["X"].as_f64().unwrap()),
            on_hit: Some(Transfer {
                duration: hit["BuffDuration"].as_f64().unwrap(),
                max_stacks: u16::try_from(crate::math::to_int32(num(hit, "MaxStacks").unwrap())).unwrap(),
                prevent_reapply: hit["PreventStacksWhenReapplied"].as_bool().unwrap(),
                applied: Some("sfx_cha_shaggy_rage_ally_buff".into()),
                start: event("SFX_Loop_Start"),
                stop: event("SFX_Loop_Stop"),
                end: event("SFX_Loop_End"),
            }),
            threshold: Some(perks.buffs["Buff_Shaggy_DyingRage_C"]["DamageRequiredToActivate"].as_f64().unwrap()),
            follow: None,
            empower: None,
            rescue: None,
            markers: Map::new(),
            effects: Map::new(),
            counter_icon: None,
            perks: perks.perks.clone(),
        }
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        let mut rows = Map::new();
        for name in self.shared {
            if !store_class(&name) || rows.insert(name.clone(), Props::new()).is_some() {
                return Err(format!("status.shared invalid or duplicate class {name}"));
            }
        }
        if let Some(scale) = self.size {
            if !(0.001..=65535.0).contains(&scale) {
                return Err("status.size expected 0.001..65535".into());
            }
            let axis = Value::Obj(["X", "Y", "Z"].map(|k| (k.into(), Value::Num(scale))).into());
            let mut size = base();
            size.insert("SizeMods".into(), Value::Obj([("MultSizeMod".into(), axis)].into()));
            rows.insert(SIZE.into(), size);
        }
        if let Some(hit) = self.on_hit {
            if !rows.contains_key("Buff_Weakened_C") {
                return Err("status.on_hit requires Buff_Weakened_C in status.shared".into());
            }
            rows.insert(TRANSFER.into(), hit.compile()?);
        }
        if let Some(grant) = self.follow {
            grant.install(d, &mut rows)?;
        }
        if let Some(cfg) = self.empower {
            cfg.install(d, &mut rows)?;
        }
        markers::install(self.markers, &mut rows)?;
        effects::install(d, self.effects, &mut rows)?;
        if let Some(icon) = self.counter_icon {
            icon.install(d, &rows)?;
        }
        if let Some(cfg) = self.rescue {
            cfg.install(d, &mut rows, &self.perks)?;
        }
        d.fighter.buffs = Some(rows);
        let mut buffs = Map::new();
        if let Some(damage) = self.threshold {
            if !(0.0..=65535.).contains(&damage) {
                return Err("status.threshold expected 0..65535".into());
            }
            let mut threshold = base();
            threshold.insert("DamageRequiredToActivate".into(), Value::Num(damage));
            buffs.insert(THRESHOLD.into(), threshold);
        }
        let mut perks = Map::new();
        if self.perks.len() > 64 {
            return Err("status.perks exceeds 64".into());
        }
        for (id, mut row) in self.perks {
            if !(1..=80).contains(&id.len())
                || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err(format!("status.perks invalid id {id}"));
            }
            if row.spawn_on_allies || row.buffs.len() != 1 {
                return Err(format!("status.perks.{id} expected one owner-only marker or threshold grant"));
            }
            match row.buffs[0].as_str() {
                MARKER => {
                    buffs.entry(MARKER.into()).or_insert_with(base);
                }
                THRESHOLD if !buffs.contains_key(THRESHOLD) => {
                    return Err(format!("status.perks.{id}: @threshold requires status.threshold"));
                }
                THRESHOLD => {}
                role if markers::valid(role) => {
                    let p = d
                        .fighter
                        .buffs
                        .as_ref()
                        .and_then(|b| b.get(role))
                        .ok_or_else(|| format!("status.perks.{id} unknown marker {role}"))?;
                    buffs.insert(role.into(), p.clone());
                }
                role @ (rescue::SAVE | rescue::STEP) => {
                    let scoped = rescue::marker(d, role)
                        .ok_or_else(|| format!("status.perks.{id} needs status.rescue settings for {role}"))?;
                    buffs.entry(scoped.clone()).or_insert_with(base);
                    row.buffs[0] = scoped;
                }
                role @ (follow::PULL | follow::SPLIT) => {
                    let scoped = follow::scope(d, role);
                    buffs.entry(scoped.clone()).or_insert_with(base);
                    row.buffs[0] = scoped;
                }
                _ => return Err(format!("status.perks.{id} unknown grant {}", row.buffs[0])),
            }
            perks.insert(format!("{}#{id}", d.key), row);
        }
        d.perks = (!buffs.is_empty()).then_some(PerkTable { perks, buffs, actors: None });
        Ok(())
    }
}

/// A known shared class also needs a declaration. Walk the checked grant
/// packets on actors and hits, including elemental lists and passive rows.
pub(super) fn check_grants(d: &CharData, path: &str, values: &Props) -> Result<(), String> {
    fn visit(d: &CharData, path: &str, key: &str, value: &Value) -> Result<(), String> {
        match value {
            Value::Obj(p) => check_grants(d, path, p),
            Value::Arr(a) => {
                for (i, v) in a.iter().enumerate() {
                    visit(d, &format!("{path}[{i}]"), key, v)?;
                }
                Ok(())
            }
            Value::Str(class)
                if matches!(key, "Buff" | "AppliedBuffs" | "ElementalBuffs")
                    && (direct(class) || class == SIZE)
                    && !d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(class)) =>
            {
                let field = match class.as_str() {
                    SIZE => "size",
                    TRANSFER => "on_hit",
                    role if markers::valid(role) => "markers",
                    _ => "shared",
                };
                Err(format!("{path}: {class} not declared in status.{field}"))
            }
            _ => Ok(()),
        }
    }
    for (key, v) in values {
        visit(d, &format!("{path}.{key}"), key, v)?;
    }
    Ok(())
}

#[test]
fn nested_grants_require_a_declaration() {
    let v: Props = serde_json::from_str(r#"{"OnHitBuffs":[{"AppliedBuffs":"Buff_SlowDown_C"}]}"#).unwrap();
    let d = crate::package::body("mod.test.declaration", Default::default());
    let e = check_grants(&d, "test", &v).unwrap_err();
    assert!(e.contains("test.OnHitBuffs[0].AppliedBuffs") && e.contains("status.shared"));
}

/// Resolve only checked references. The store's class table is optional on older
/// stores, where the base fighter already brings the shared rows to the match.
pub(crate) fn resolve(d: &mut CharData, data: &GameData) -> Result<(), String> {
    let fighter = &mut d.fighter;
    let rows = fighter.buffs.as_mut().ok_or("status missing")?;
    for (name, p) in rows.iter_mut() {
        if !store_class(name) {
            continue;
        }
        *p = data
            .buff_defaults
            .as_ref()
            .and_then(|m| m.get(name))
            .or_else(|| data.default_char().fighter.buffs.as_ref()?.get(name))
            .ok_or_else(|| format!("status.shared.{name} missing from game data"))?
            .clone();
    }
    effects::resolve(d, data)
}

/// Check component dependencies and finish grant packets once parts and
/// timelines are available. Both runtime grant paths see the same duration.
pub(super) fn validate_links(d: &mut CharData) -> Result<(), String> {
    super::empower::validate_links(d)?;
    rescue::validate_links(d)?;
    let fighter = &mut d.fighter;
    if !fighter.components.pawn.contains_key(crate::combat::defense::RAGE_COMP)
        && let Some((id, _)) =
            d.perks.iter().flat_map(|t| t.perks.iter()).find(|(_, row)| row.buffs.iter().any(|b| b == THRESHOLD))
    {
        let id = id.split_once('#').map_or(id.as_str(), |(_, key)| key);
        return Err(format!("status.perks.{id}: @threshold requires parts.rage"));
    }

    // A grant can live on an ally with a different package. Keep its class
    // scoped to the grantor, including its stack cap, expiry and event ids.
    // '#' never appears in short-form @status keys.
    let rows = fighter.buffs.as_mut().ok_or("status missing")?;
    for role in ["@throw", "@heavy", "@pickup"] {
        if fighter.actors.as_ref().is_some_and(|a| a.contains_key(role)) && !rows.contains_key("Buff_HealOverTime_C") {
            return Err(format!("objects.{role} requires Buff_HealOverTime_C in status.shared"));
        }
    }
    let scoped = format!("@status.{}.#on_hit", d.key);
    let duration = if let Some(transfer) = rows.shift_remove(TRANSFER) {
        let duration = transfer.get("BuffDuration").and_then(Value::as_f64).ok_or("status.on_hit.duration missing")?;
        rows.insert(scoped.clone(), transfer);
        Some(duration)
    } else {
        None
    };
    let montage = fighter
        .montages
        .iter_mut()
        .chain(fighter.actor_montages.iter_mut().flat_map(Map::iter_mut))
        .map(|(key, m)| (key, &mut m.notifies));
    let seq = fighter.seq_notifies.iter_mut().flat_map(Map::iter_mut).chain(d.def.seq_notifies.iter_mut());
    for (key, list) in montage.chain(seq) {
        for (i, n) in list.iter_mut().enumerate() {
            let Some(Value::Str(class)) = n.p.get_mut("Buff") else { continue };
            if class == TRANSFER && n.cls == "AnimNotify_ApplyBuff_C" {
                let duration = duration.ok_or_else(|| format!("{key}.notifies[{i}].Buff requires status.on_hit"))?;
                class.clone_from(&scoped);
                // An explicit notify value, including zero on a self grant, wins.
                n.p.entry("BuffDuration".into()).or_insert(Value::Num(duration));
                if n.p.get("BuffSelf") == Some(&Value::Bool(false))
                    && n.p.get("BuffAllAllies") == Some(&Value::Bool(true))
                    && num(&n.p, "BuffDuration").is_none_or(|t| t <= 0.0)
                {
                    return Err(format!(
                        "{key}.notifies[{i}].BuffDuration: use a positive duration or status.on_hit.duration for allies"
                    ));
                }
            } else if markers::valid(class) {
                if !rows.contains_key(class) || n.p.get("BuffAllAllies") == Some(&Value::Bool(true)) {
                    return Err(format!("{key}.notifies[{i}].Buff requires local self-only marker"));
                }
            } else if local(class) || (store_class(class) && !rows.contains_key(class)) {
                return Err(format!("{key}.notifies[{i}].Buff cannot grant {class}"));
            }
        }
    }
    effects::validate_links(d)
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    super::empower::register(r)?;
    rescue::register(r)?;
    follow::register(r)?;
    let mut resize = BuffEntry::new(BuffClass::PackageSize, BuffHooks::default());
    resize.actor = Some(ActorBuffHooks::default());
    r.buffs.enter(SIZE, resize)?;
    r.buffs.enter(MARKER, BuffEntry::new(BuffClass::PackageMarker, BuffHooks::default()))?;
    let transfer = BuffHooks { on: Some(transfer), status: Some(applied), ..Default::default() };
    r.buffs.enter(TRANSFER, BuffEntry::new(BuffClass::PackageTransfer, transfer))?;
    let trigger = BuffHooks { begin: Some(arm), on: Some(activate), ..Default::default() };
    r.buffs.enter(THRESHOLD, BuffEntry::new(BuffClass::PackageThreshold, trigger))?;
    Ok(())
}

fn applied(w: &mut World, f: FighterId, class: BuffClass, _: Real, applied: bool, _: bool) {
    if applied && let Some(b) = w.fighter(f).buffs.buffs.last().filter(|b| b.class == class) {
        let d = Def::of(buff_def(w, ActorRef::Fighter(f), b.cls));
        let event = grant_event(w, b, d, "@applied");
        sfx(w, f, event);
    }
}

pub(crate) fn grant_event(w: &World, b: &FighterBuff, d: Def<'_>, field: &str) -> Option<Name> {
    // A self grant has no instigator. Its own emitter already has the right bank.
    let sender = if let BuffExt::ScoobySnack { by } = b.ext { by } else { None };
    sender_event(w, sender, d, field)
}

pub(super) fn sender_event(w: &World, sender: Option<FighterId>, d: Def<'_>, field: &str) -> Option<Name> {
    let event = if let Some(sender) = sender
        && let Some(names) = d.get("@grant_banks").and_then(Value::as_obj).and_then(|p| p.get(field))
    {
        let slot = usize::try_from(w.fighter(sender).id).ok()?;
        names.as_arr()?.get(slot)?.as_str()?
    } else {
        d.get(field)?.as_str()?
    };
    w.names.get(event)
}

// Reuse the two rollback payloads. Hooks and class lookup stay package-local.
pub(crate) fn remember(w: &mut World, b: BuffRef, from: Option<FighterId>) {
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::ScoobySnack { by: from };
    }
}

fn transfer(w: &mut World, _: FighterId, b: BuffRef, signal: BuffSignal, arg: &BuffSignalArg) -> bool {
    let (BuffSignal::HitEnemy, Some(target)) = (signal, arg.victim) else { return false };
    let Some(x) = buff(w, b) else { return false };
    let BuffExt::ScoobySnack { by } = x.ext else { return false };
    let n = crate::math::to_int32(x.stacks);
    spawn_buff(w, target, crate::name!("Buff_Weakened_C"), 0., Some(n), by, true, Some(target));
    true
}

fn arm(w: &mut World, _: FighterId, b: BuffRef, _: Option<FighterId>, _: Option<Real>) {
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::DyingRage { bound: true, activated: false };
    }
}

fn activate(w: &mut World, f: FighterId, b: BuffRef, signal: BuffSignal, _: &BuffSignalArg) -> bool {
    if signal != BuffSignal::HitByEnemy {
        return false;
    }
    let Some(x) = buff(w, b) else { return false };
    if matches!(x.ext, BuffExt::DyingRage { bound: true, activated: false })
        && let Some(limit) = buff_def(w, ActorRef::Fighter(f), x.cls).and_then(|p| num(p, "DamageRequiredToActivate"))
        && w.fighter(f).stats.damage > limit
    {
        enable_rage(w, f, false);
        if let Some(x) = buff_mut(w, b) {
            x.ext = BuffExt::DyingRage { bound: false, activated: true };
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Status {
        Status {
            shared: vec!["Buff_Weakened_C".into(), "Buff_HealOverTime_C".into()],
            size: Some(1.0),
            threshold: Some(10.0),
            follow: None,
            empower: None,
            rescue: None,
            markers: Map::new(),
            effects: Map::new(),
            counter_icon: None,
            on_hit: Some(Transfer {
                duration: 1.0,
                max_stacks: 3,
                prevent_reapply: true,
                applied: None,
                start: None,
                stop: None,
                end: None,
            }),
            perks: [("limit".into(), PerkEntry { buffs: vec![THRESHOLD.into()], spawn_on_allies: false })].into(),
        }
    }

    #[test]
    fn shared_only_grants_need_a_declaration_and_install_no_local_classes() {
        let mut d = crate::package::body("mod.test.slow", Default::default());
        let source: Status = serde_json::from_str(r#"{"shared":["Buff_Slow_40_Percent_C"]}"#).unwrap();
        source.install(&mut d).unwrap();
        let props = |class: &str| Props::from_iter([("Buff".into(), Value::Str(class.into()))]);
        assert!(direct(SELF_SLOW) && !shared(SELF_SLOW));
        check_grants(&d, "test", &props(SELF_SLOW)).unwrap();
        validate_links(&mut d).unwrap();
        assert_eq!(d.fighter.buffs.as_ref().unwrap().len(), 1);
        assert!(d.perks.is_none());
        for (class, field) in [(SIZE, "status.size"), (TRANSFER, "status.on_hit")] {
            assert!(check_grants(&d, "test", &props(class)).unwrap_err().contains(field));
        }
        Status::shared_only(vec![]).install(&mut d).unwrap();
        assert!(check_grants(&d, "test", &props(SELF_SLOW)).unwrap_err().contains("status.shared"));
        let duplicate = Status::shared_only(vec![SELF_SLOW.into(), SELF_SLOW.into()]);
        assert!(duplicate.install(&mut d).unwrap_err().contains("duplicate"));
    }

    #[test]
    fn require_shared_rows_only_for_actors_and_classes_that_use_them() {
        let mut d = crate::package::body("mod.test.dependencies", Default::default());
        let mut missing = status();
        missing.threshold = None;
        assert!(missing.install(&mut d).unwrap_err().contains("status.threshold"));
        let mut missing = status();
        missing.shared.clear();
        assert!(missing.install(&mut d).unwrap_err().contains("Buff_Weakened_C"));
        let mut source = status();
        source.shared = vec!["Buff_Weakened_C".into()];
        source.perks.clear();
        source.install(&mut d).unwrap();
        validate_links(&mut d).unwrap();
        for role in ["@throw", "@heavy", "@pickup"] {
            let actor =
                mvs_data::fighter::ActorDef { p: Props::new(), components: Props::new(), supers: None, ifaces: None };
            d.fighter.actors = Some([(role.into(), actor)].into());
            Status::shared_only(vec![]).install(&mut d).unwrap();
            let why = validate_links(&mut d).unwrap_err();
            assert!(why.contains(role) && why.contains("Buff_HealOverTime_C"));
            Status::shared_only(vec!["Buff_HealOverTime_C".into()]).install(&mut d).unwrap();
            validate_links(&mut d).unwrap();
        }
    }

    #[test]
    fn only_a_threshold_grant_needs_the_rage_component() {
        let mut d = crate::package::body("mod.test.marker", Default::default());
        status().install(&mut d).unwrap();
        let why = validate_links(&mut d).unwrap_err();
        assert!(why.contains("status.perks.limit") && why.contains("@threshold requires parts.rage"));

        let mut marker = status();
        marker.perks["limit"].buffs = vec![MARKER.into()];
        marker.install(&mut d).unwrap();
        validate_links(&mut d).unwrap();
    }

    #[test]
    fn transfer_uses_class_duration_unless_the_notify_overrides_it() {
        use mvs_data::fighter::{Notify, NotifyTick};

        let grant = |ally: bool, default, duration: Option<f64>| {
            let mut d = crate::package::body("mod.test.marker", Default::default());
            let mut source = status();
            source.perks.clear();
            source.on_hit.as_mut().unwrap().duration = default;
            source.install(&mut d)?;
            let mut n = Notify {
                cls: "AnimNotify_ApplyBuff_C".into(),
                inst: None,
                t: 0.,
                dur: 0.1,
                state: true,
                tick: NotifyTick::Queued,
                track: 0,
                p: [
                    ("Buff".into(), Value::Str(TRANSFER.into())),
                    ("BuffSelf".into(), Value::Bool(!ally)),
                    ("BuffAllAllies".into(), Value::Bool(ally)),
                ]
                .into(),
                seq: None,
                slot: None,
            };
            if let Some(t) = duration {
                n.p.insert("BuffDuration".into(), Value::Num(t));
            }
            d.def.seq_notifies.insert("Test".into(), vec![n]);
            validate_links(&mut d)?;
            let p = &d.def.seq_notifies["Test"][0].p;
            assert_eq!(p["Buff"].as_str(), Some("@status.mod.test.marker.#on_hit"));
            Ok::<_, String>(p["BuffDuration"].clone())
        };
        for ally in [false, true] {
            assert_eq!(grant(ally, 3., None).unwrap(), Value::Num(3.));
            assert_eq!(grant(ally, 3., Some(2.)).unwrap(), Value::Num(2.));
        }
        assert_eq!(grant(false, 3., Some(0.)).unwrap(), Value::Num(0.));
        assert_eq!(grant(true, 0., Some(2.)).unwrap(), Value::Num(2.));
        for default in [0., 1e-100] {
            let why = grant(true, default, None).unwrap_err();
            assert!(why.contains("Test.notifies[0].BuffDuration") && why.contains("status.on_hit.duration"));
        }
    }

    #[test]
    fn restrict_perk_grants_and_shared_references() {
        let install = |source: Status| {
            let mut d = crate::package::body("mod.test.marker", Default::default());
            source.install(&mut d)?;
            Ok::<_, String>(d)
        };
        let row = install(status()).unwrap();
        assert!(row.perks.unwrap().perks.contains_key("mod.test.marker#limit"));
        let mut bad = status();
        bad.shared.push("Buff_ScoobySnack_C".into());
        assert!(install(bad).unwrap_err().contains("shared"));
        for class in ["Buff_Shaggy_DyingRage_C", "Buff_Weakened_C", SIZE, TRANSFER] {
            let mut bad = status();
            bad.perks["limit"].buffs = vec![class.into()];
            assert!(install(bad).unwrap_err().contains("limit"));
        }
        let mut bad = status();
        bad.perks["limit"].spawn_on_allies = true;
        assert!(install(bad).unwrap_err().contains("limit"));
        let mut bad = status();
        bad.size = Some(f64::NAN);
        assert!(install(bad).unwrap_err().contains("size"));
        let mut bad = status();
        bad.on_hit.as_mut().unwrap().max_stacks = 0;
        assert!(install(bad).unwrap_err().contains("max_stacks"));
        assert_eq!(BuffClass::registered("@status.mod.test.marker.#on_hit"), Some(BuffClass::PackageTransfer));
        assert_eq!(BuffClass::registered("@status.mod.test.marker.on_hit"), None);
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn shared_slow_uses_the_store_row_and_ends_with_the_notify() {
        use crate::{
            MatchSetup,
            combat::buffs::{apply_buff_notify, has_buff, remove_notify_buffs},
            events::NotifyRef,
            package::{Definition, lab_world},
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
        };
        const ID: &str = "mod.test.slow";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let mut data = GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
        let (json, samples) = super::super::reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        source["status"]["shared"].as_array_mut().unwrap().push(SELF_SLOW.into());
        let (key, index) = source["timeline"]["montages"].as_object_mut().unwrap().iter_mut().find_map(|(key, m)| {
            let list = m["notifies"].as_array_mut()?;
            let index = list.iter().position(|n| n["p"]["Buff"] == TRANSFER)?;
            list[index]["p"] = serde_json::json!({"Buff": SELF_SLOW, "BuffSelf":true, "BuffDuration":1.0, "DestroyBuffsOnNotifyEnd":true});
            Some((key.clone(), u32::try_from(index).unwrap()))
        }).unwrap();
        let json = serde_json::to_vec(&source).unwrap();
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
        let setup = MatchSetup {
            players: [ID, "shaggy"].map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() }).into(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        let f = w.players[0];
        let class = w.lit(SELF_SLOW);
        let n = NotifyRef { montage: w.lit(&key), index };
        let before = w.fighter(f).buffs.speed_mod;
        apply_buff_notify(&mut w, f, n);
        assert!(has_buff(&w, f, class));
        assert_eq!(w.fighter(f).buffs.speed_mod.to_bits(), (before * 0.6).to_bits());
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let end = |w: &mut World| {
            remove_notify_buffs(w, f, n);
            assert!(!has_buff(w, f, class));
            assert_eq!(w.fighter(f).buffs.speed_mod.to_bits(), before.to_bits());
            hash_of(w)
        };
        let hash = end(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(hash, end(&mut w));
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn grant_sounds_keep_the_grantors_bank_and_the_ally_emitter() {
        use crate::{
            Event, MatchSetup,
            combat::buffs::end_buff,
            package::{Definition, lab_world},
            setup::{MatchPlayer, TeamStyle},
            snapshot::SnapshotRing,
            state::hash_of,
        };
        const A: &str = "mod.test.sender";
        const B: &str = "mod.test.receiver";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = super::super::reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        for field in ["applied", "start", "stop", "end"] {
            source["status"]["on_hit"][field] = format!("pkg_{field}").into();
        }
        let json = serde_json::to_vec(&source).unwrap();
        let defs =
            [A, B].map(|id| Definition::new(id, Default::default()).unwrap().with_simulation(&json, &samples).unwrap());
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: [(A, 0), (B, 1), (A, 1), ("shaggy", 0)]
                .map(|(key, team)| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
                .into(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &defs).unwrap();
        let class = w.lit("@status.mod.test.sender.#on_hit");
        for (from, to) in [(Some(0), 3), (Some(2), 1), (None, 0)] {
            let ally = w.players[to];
            let sender = from.map(|i| w.players[i]);
            let emitter = w.fighter(ally).id;
            let prefix = sender.map(|f| format!("pkg_{}#", w.fighter(f).id)).unwrap_or_default();
            let expected = ["applied", "start", "stop", "end"].map(|s| w.lit(&format!("{prefix}pkg_{s}")));
            w.fighter_mut(ally).events.clear();
            let b = spawn_buff(&mut w, ally, class, 1., Some(1), sender, true, None).unwrap();
            let key = crate::events::SoundKey { tag: class, n: emitter };
            let events = &w.fighter(ally).events;
            assert!(events.iter().any(|e| matches!(e, Event::Sound { fighter, ev, .. }
                if *fighter == emitter && *ev == expected[0])));
            assert!(events.iter().any(|e| matches!(e, Event::SoundStart { fighter, ev, key: k }
                if *fighter == emitter && *ev == expected[1] && *k == key)));
            w.fighter_mut(ally).events.clear();
            let mut ring = SnapshotRing::new(1, &w);
            ring.save(0, &w);
            let end = |w: &mut World| {
                end_buff(w, ally, b);
                let events = &w.fighter(ally).events;
                assert!(events.iter().any(|e| matches!(e, Event::SoundStop { fighter, ev: Some(ev), key: k, .. }
                    if *fighter == emitter && *ev == expected[2] && *k == key)));
                assert!(events.iter().any(|e| matches!(e, Event::Sound { fighter, ev, x: Some(_), .. }
                    if *fighter == emitter && *ev == expected[3])));
                hash_of(w)
            };
            let hash = end(&mut w);
            assert!(ring.load(0, &mut w));
            assert_eq!(hash, end(&mut w));
        }
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn scoped_grants_and_one_shot_threshold_survive_rewind() {
        use crate::{
            MatchSetup,
            combat::{
                buffs::{buff_of, buff_signal},
                defense::end_rage,
            },
            package::{Definition, lab_world},
            setup::{MatchPlayer, TeamStyle},
            snapshot::SnapshotRing,
            state::hash_of,
        };
        const ID: &str = "mod.test.marker";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = super::super::reference_source(&data.chars["shaggy"]);
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
        let player = |id: &str, team| MatchPlayer {
            character: Some(id.into()),
            team: Some(team),
            perks: vec![format!("{ID}#Perk_Shaggy_DyingRage"), format!("{ID}#Perk_Shaggy_ExtraHungry")],
            ..Default::default()
        };
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: vec![player(ID, 0), player("shaggy", 0), player("shaggy", 1), player("shaggy", 1)],
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        let (owner, ally, target) = (w.players[0], w.players[1], w.players[2]);
        for key in [MARKER, THRESHOLD] {
            let cls = w.lit(key);
            assert!(buff_of(&w, owner, cls).is_some());
            assert!(buff_of(&w, ally, cls).is_none());
        }
        w.fighter_mut(owner).stats.damage = 100.0;
        buff_signal(&mut w, owner, BuffSignal::HitByEnemy, BuffSignalArg::default());
        assert!(!w.fighter(owner).rage.rage_enabled);
        let class = w.lit("@status.mod.test.marker.#on_hit");
        spawn_buff(&mut w, ally, class, 1.0, Some(2), Some(owner), true, None).unwrap();
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let replay = |w: &mut World| {
            w.fighter_mut(owner).stats.damage = 101.0;
            buff_signal(w, owner, BuffSignal::HitByEnemy, BuffSignalArg::default());
            assert!(w.fighter(owner).rage.rage_enabled);
            end_rage(w, owner);
            buff_signal(w, owner, BuffSignal::HitByEnemy, BuffSignalArg::default());
            assert!(!w.fighter(owner).rage.rage_enabled);
            buff_signal(w, ally, BuffSignal::HitEnemy, BuffSignalArg { victim: Some(target), ..Default::default() });
            assert!(buff_of(w, ally, class).is_none());
            let weakened = buff_of(w, target, w.lit("Buff_Weakened_C")).unwrap();
            assert_eq!(buff(w, weakened).unwrap().stacks.to_bits(), 2.0_f32.to_bits());
            hash_of(w)
        };
        let hash = replay(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(hash, replay(&mut w));
    }
}
