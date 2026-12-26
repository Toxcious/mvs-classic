//! Equipment, charge and item conversion. Configuration is immutable after
//! binding. The hold flag and pickup clock use the package's rollback slots.
use super::actions;
use crate::{
    World,
    chars::CharState,
    events::NotifyRef,
    fighter::{self, FighterId},
    names::{Name, Names},
    registry::{CharHooks, Condition, rage::Rules},
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

const RULES: &str = "@simulation";
pub(super) const HOLD: usize = 0;
const LAST: usize = 1;
const SPAWNED: usize = 2;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hooks {
    equipment: Option<String>,
    hidden_tag: Option<String>,
    #[serde(default)]
    equipped_at_start: bool,
    #[serde(default)]
    consume_on_spawn: Vec<String>,
    convert_item: Option<String>,
    #[serde(default)]
    spend_on_full_charge: bool,
    team_pickup_interval: Option<f64>,
    charge_start: Option<String>,
    #[serde(default)]
    charge_stop: Vec<String>,
}

impl Hooks {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        for tag in [&self.equipment, &self.hidden_tag].into_iter().flatten() {
            if !d.def.sub_meshes.contains(tag) || tag.to_lowercase() != *tag {
                return Err(format!("hooks: unknown equipment tag {tag}"));
            }
        }
        if self.equipment.is_none()
            && (self.equipped_at_start
                || self.spend_on_full_charge
                || !self.consume_on_spawn.is_empty()
                || self.convert_item.is_some())
        {
            return Err("hooks.equipment required by equipment action".into());
        }
        let actor = |key: &str| d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(key));
        if self.consume_on_spawn.len() > 16 || self.consume_on_spawn.iter().any(|k| !super::actor(k) || !actor(k)) {
            return Err("hooks.consume_on_spawn requires declared actors".into());
        }
        if let Some(key) = &self.convert_item
            && key != crate::actors::ItemClass::ItemSandwich.name()
        {
            return Err(format!("hooks.convert_item unknown item {key}"));
        }
        if (self.team_pickup_interval.is_some() || self.spend_on_full_charge)
            && !d.fighter.components.pawn.contains_key(crate::combat::defense::RAGE_COMP)
        {
            return Err("hooks.team_pickup_interval and hooks.spend_on_full_charge require parts.rage".into());
        }
        if let Some(t) = self.team_pickup_interval
            && (!(0.1..=3600.).contains(&t) || !actor("@pickup"))
        {
            return Err("hooks.team_pickup_interval requires 0.1..3600 seconds and @pickup".into());
        }
        if self.charge_stop.len() > 8
            || self
                .charge_start
                .iter()
                .chain(&self.charge_stop)
                .any(|s| s.is_empty() || s.len() > 192 || s.chars().any(char::is_control))
        {
            return Err("hooks: invalid charge event".into());
        }
        let fields = serde_json::from_slice(&serde_json::to_vec(&self).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        d.fighter.pawn.insert(RULES.to_owned(), fields);
        Ok(())
    }
}

#[test]
fn team_pickup_needs_a_charge_component() {
    let source: Hooks = serde_json::from_str(r#"{"team_pickup_interval":1}"#).unwrap();
    let mut d = crate::package::body("mod.test.hooks", Default::default());
    let e = source.install(&mut d).unwrap_err();
    assert!(e.contains("team_pickup_interval") && e.contains("parts.rage"), "{e}");
}

fn settings(w: &World, f: FighterId) -> &Props {
    w.char_data(f).fighter.pawn[RULES].as_obj().expect("checked hook settings")
}
fn name(w: &World, f: FighterId, key: &str) -> Option<Name> {
    w.names.get(settings(w, f)[key].as_str()?)
}
pub(crate) fn equipment(w: &World, f: FighterId) -> Option<Name> {
    name(w, f, "equipment")
}
fn equipped(w: &World, f: FighterId) -> bool {
    equipment(w, f).is_some_and(|t| fighter::has_equipped(w, f, t))
}
fn hidden(w: &mut World, f: FighterId) -> bool {
    name(w, f, "hidden_tag").is_some_and(|t| w.fighter(f).pose.sub_hidden.contains(&t))
}
fn accelerated(w: &World, f: FighterId) -> bool {
    w.names.get("@fast_charge").is_some_and(|n| crate::combat::buffs::buff_of(w, f, n).is_some())
}

pub(in crate::package) fn bind(names: &mut Names, d: &CharData) {
    if !super::active(d) {
        return;
    }
    super::predicates::bind(names, d);
    super::capture::bind(names, d);
    super::equipment::bind(names, d);
    super::empower::bind(names, d);
    let owner = names.intern(&d.key);
    for (k, c) in [
        ("@equipped", Condition::Fn(|w, f| equipped(w, f))),
        ("@hidden", Condition::Fn(hidden)),
        ("@accelerated", Condition::Fn(|w, f| accelerated(w, f))),
    ] {
        let id = names.intern(k);
        names.conditions.insert((owner, id), c);
    }
}
fn start(w: &mut World, f: FighterId) {
    if let Some(t) = name(w, f, "equipment") {
        let on = settings(w, f)["equipped_at_start"] == Value::Bool(true) && w.setup.mode.is_none();
        if on {
            if !fighter::has_equipped(w, f, t) {
                fighter::equip_add(w, f, t);
            }
        } else {
            fighter::equip_remove(w, f, t);
        }
    }
    super::parts::start(w, f);
    hold(w, f, false);
    super::equipment::start(w, f);
}
fn hold(w: &mut World, f: FighterId, on: bool) {
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs {
        v[HOLD] = i32::from(on);
    }
}

// Configuration names an exact local declaration. The registry would erase
// its index and could let a copied montage spend a different package's item.
fn consumes(classes: &Value, class: &str, package: &str) -> bool {
    let Some((local, source)) = class.split_once('#') else { return false };
    source == package && classes.as_arr().is_some_and(|a| a.iter().any(|v| v.as_str() == Some(local)))
}

#[test]
fn consumption_requires_the_declared_slot_and_source() {
    let classes = Value::Arr(vec![Value::Str("@shot:2".into()), Value::Str("@throw".into())]);
    let matches = |s| consumes(&classes, s, "mod.test.gear");
    assert!(matches("@shot:2#mod.test.gear"));
    assert!(matches("@throw#mod.test.gear"));
    assert!(!matches("@shot:20#mod.test.gear"));
    assert!(!matches("@body:2#mod.test.gear"));
    assert!(!matches("@shot:2#mod.test.other"));
    assert!(!matches("@shot:2"));
}

fn spawn(w: &mut World, f: FighterId, n: NotifyRef) {
    let Some(tag) = name(w, f, "equipment") else { return };
    let p = &fighter::anim::notify_data(w, &w.data, f, n).p;
    if let Some(class) = p.get("ActorClass").and_then(Value::as_str)
        && consumes(&settings(w, f)["consume_on_spawn"], class, &w.char_data(f).key)
    {
        fighter::equip_remove(w, f, tag);
        hold(w, f, false);
    }
}
pub(crate) fn convert(w: &mut World, f: FighterId, item: &str) -> bool {
    if !super::active(w.char_data(f)) || settings(w, f)["convert_item"].as_str() != Some(item) {
        return false;
    }
    if let Some(t) = name(w, f, "equipment")
        && !fighter::has_equipped(w, f, t)
    {
        fighter::equip_add(w, f, t);
    }
    true
}
fn reset(w: &mut World, f: FighterId) {
    if let Some(t) = name(w, f, "equipment") {
        fighter::unequip_object(w, f, t);
    }
}
fn quick(w: &World, f: FighterId) -> bool {
    settings(w, f)["spend_on_full_charge"] == Value::Bool(true) && accelerated(w, f) && equipped(w, f)
}

/// Read the package's rage meter from the displayed world, including a rewind snapshot.
/// A full charge can spend the equipment that shortened it in the same tick.
pub fn rage_fraction(w: &World, f: FighterId) -> Option<crate::Real> {
    use crate::consts::{EXTRA_HUNGRY_RAGE_THRESHOLD, RAGE_THRESHOLD};
    let d = w.char_data(f);
    if !super::active(d) || !d.fighter.components.pawn.contains_key(crate::combat::defense::RAGE_COMP) {
        return None;
    }
    let r = &w.fighter(f).rage;
    let max = if quick(w, f) { EXTRA_HUNGRY_RAGE_THRESHOLD } else { RAGE_THRESHOLD };
    Some(if r.rage_enabled { 1.0 } else { crate::math::min(1.0, crate::math::max(0.0, r.rage / max)) })
}
fn enabled(w: &mut World, f: FighterId, p: &Props) {
    let Some(interval) = settings(w, f)["team_pickup_interval"].as_f64() else { return };
    if crate::modes::tutorial::running(w) {
        return;
    }
    let team = w.fighter(f).team.team;
    if crate::world::pawns::match_fighters_iter(w)
        .filter(|&x| {
            let o = w.fighter(x);
            !o.life.not_player_character && o.team.team == team
        })
        .nth(1)
        .is_none()
    {
        return;
    }
    let now = w.fighter(f).clock.time;
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return };
    let last = if v[SPAWNED] != 0 {
        f32::from_bits(v[LAST].cast_unsigned())
    } else if let Some(t) = p.get("LastSnackSpawnTime").and_then(Value::as_f64) {
        crate::math::narrow(t)
    } else {
        return;
    };
    if now - last > crate::math::narrow(interval) {
        v[LAST] = now.to_bits().cast_signed();
        v[SPAWNED] = 1;
        actions::request_pickup(w, f);
    }
}
fn sound(w: &mut World, f: FighterId, on: bool) {
    if on {
        let s = name(w, f, "charge_start");
        fighter::match_side::sfx(w, f, s);
    } else {
        let data = w.data.clone();
        let hooks = data.chars[w.names.str(w.fighter(f).ch)].fighter.pawn[RULES].as_obj().expect("hooks");
        for event in hooks["charge_stop"].as_arr().expect("events") {
            let s = event.as_str().and_then(|k| w.names.get(k));
            fighter::match_side::sfx(w, f, s);
        }
    }
}

fn hooks() -> CharHooks {
    CharHooks {
        anim_update: Some(super::motion::anim_update),
        anim_set: Some(super::motion::anim_set),
        state: Some(super::layers::initial),
        init: Some(start),
        match_reset: Some(match_reset),
        reset: Some(|w, f| {
            super::capture::reset(w, f);
            super::rescue::reset(w, f);
            super::empower::reset(w, f);
            reset(w, f);
        }),
        holding_item: Some(hold),
        tick: Some(|w, f| {
            super::decisions::service(w, f);
            super::equipment::tick(w, f);
            super::supply::tick(w, f);
            super::capture::tick(w, f);
            super::travel::tick(w, f);
            super::empower::tick(w, f);
            super::travel::land(w, f);
        }),
        turned: Some(super::equipment::turned),
        updated_sub_mesh: Some(super::equipment::updated_sub_mesh),
        ability_cooldown_updated: Some(super::equipment::ability_cooldown_updated),
        set_facing_override: Some(super::equipment::set_facing_override),
        death: Some(super::equipment::death),
        montage_ended: Some(super::tether::montage_ended),
        spawner: Some(spawn),
        rage: Rules {
            quick: Some(|w, f| quick(w, f)),
            enabled: Some(enabled),
            full: Some(|w, f| {
                if quick(w, f) {
                    reset(w, f)
                }
            }),
            sound: Some(sound),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn match_reset(w: &mut World, f: FighterId) {
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs {
        v.alternate = false;
    }
    super::rescue::reset(w, f);
    super::capture::reset(w, f);
    super::slot_inputs::match_reset(w, f);
    super::overlay::match_reset(w, f);
    super::empower::reset(w, f);
    start(w, f);
}

static FULL: LazyLock<CharHooks> = LazyLock::new(hooks);
static GRAPH: LazyLock<CharHooks> = LazyLock::new(|| CharHooks {
    anim_update: Some(super::overlay::anim_update),
    pose: Some(super::overlay::pose),
    slot_input: Some(super::slot_inputs::slot_input),
    slot_mix: Some(super::slot_inputs::slot_mix),
    slot_mix_mut: Some(super::slot_inputs::slot_mix_mut),

    ..hooks()
});

pub(crate) fn for_data(d: &CharData) -> &'static CharHooks {
    if !super::active(d) {
        &crate::registry::rage::PACKAGE
    } else if d.fighter.pawn.contains_key("@slot_inputs") {
        &GRAPH
    } else {
        &FULL
    }
}

#[cfg(feature = "package-parity")]
impl Hooks {
    pub(super) fn project(d: &CharData) -> Self {
        Self {
            equipment: Some("rockmesh".into()),
            hidden_tag: Some("shirt".into()),
            equipped_at_start: d.def.rock,
            consume_on_spawn: vec!["@throw".into(), "@heavy".into()],
            convert_item: Some(crate::actors::ItemClass::ItemSandwich.name().into()),
            spend_on_full_charge: true,
            team_pickup_interval: Some(1.0),
            charge_start: Some("sfx_cha_shaggy_charge_loop".into()),
            charge_stop: vec!["sfx_cha_shaggy_charge_loop_stop".into(); 3],
        }
    }
}
