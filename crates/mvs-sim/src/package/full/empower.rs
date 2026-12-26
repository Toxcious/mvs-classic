//! Charge-scaled temporary health. A package can let one attack window
//! spend it, share a separate pack with allies, or use it as armor.
mod config;
#[cfg(test)]
mod tests;

use crate::{
    Real, State, World,
    actors::ActorRef,
    chars::CharState,
    combat::{
        BuffClass, BuffRef,
        buffs::{buff, buff_of, end_buff, spawn_buff},
        defense::{add_temp_health_pack, remove_temp_health_pack},
    },
    events::NotifyRef,
    fighter::{FighterId, actor_y, common::buff_def, control::trigger_ability, match_side::notify_props},
    math::{max, min, to_int32},
    names::{Name, Names},
    registry::{
        BuffEntry, Registry, RegistryError,
        entries::{BuffHooks, Condition, NotifyHandler},
        props::num,
        signals::{BuffSignal, BuffSignalArg},
    },
    world::pawns::match_fighters,
};
pub(super) use config::{Empower, local, notify, validate_links};
use mvs_data::{CharData, Props, Value};

const GUARD: &str = "@guard";
const ATTACK: &str = "@guard_attack";
const ALLY: &str = "@guard_ally";

#[derive(State, Debug)]
struct Attack {
    window: NotifyRef,
    bonus: BuffRef,
    guard: BuffRef,
}

#[derive(State, Debug)]
struct Drain {
    window: NotifyRef,
    rate: Real,
}

#[derive(State, Debug, Default)]
pub(in crate::package) struct Context {
    attack: Option<Attack>,
    drain: Option<Drain>,
}

fn state(w: &mut World, f: FighterId) -> Option<&mut Option<Box<Context>>> {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return None };
    Some(&mut v.empower)
}

pub(super) fn reset(w: &mut World, f: FighterId) {
    if let Some(s) = state(w, f) {
        *s = None;
    }
}

fn guard(w: &World, f: FighterId) -> Option<BuffRef> {
    buff_of(w, f, w.names.get(GUARD)?)
}

fn row<'a>(w: &'a World, f: FighterId, key: &str) -> Option<&'a Props> {
    w.char_data(f).fighter.buffs.as_ref()?.get(key)
}

pub(super) fn bind(names: &mut Names, d: &CharData) {
    let owner = names.intern(&d.key);
    for (key, test) in [
        ("@empowered", Condition::Fn(|w, f| guard(w, f).is_some())),
        ("@unempowered", Condition::Fn(|w, f| guard(w, f).is_none())),
    ] {
        let id = names.intern(key);
        names.conditions.insert((owner, id), test);
    }
}

pub(crate) fn resists_holds(w: &World, f: FighterId) -> bool {
    matches!(w.fighter(f).cs, CharState::Package(_))
        && row(w, f, GUARD).and_then(|p| p.get("@resist_holds")).and_then(Value::as_bool) == Some(true)
        && guard(w, f).is_some()
}

/// Look up the two independent armor options only on this package's own
/// pack. An ordinary pack on the same fighter keeps its normal behavior.
pub(crate) fn armor(w: &World, f: FighterId, kind: Name) -> (bool, bool) {
    if !matches!(w.fighter(f).cs, CharState::Package(_)) || w.names.str(kind) != GUARD || guard(w, f).is_none() {
        return (false, false);
    }
    let Some(p) = row(w, f, GUARD) else { return (false, false) };
    let flag = |k: &str| p.get(k).and_then(Value::as_bool) == Some(true);
    (flag("@resist_pierce"), flag("@suppress_pause"))
}

fn grant(w: &mut World, f: FighterId) {
    if guard(w, f).is_some() {
        return;
    }
    let Some(class) = w.names.get(GUARD) else { return };
    let Some(duration) = row(w, f, GUARD).and_then(|p| num(p, "BuffDuration")) else { return };
    if spawn_buff(w, f, class, duration, None, Some(f), false, None).is_none() {
        return;
    }
    let Some(p) = row(w, f, GUARD) else { return };
    let Some(ally) = p.get("@ally").and_then(Value::as_str) else { return };
    let Some(reach) = num(p, "@radius") else { return };
    let Some(seconds) = row(w, f, ally).and_then(|p| num(p, "BuffDuration")) else { return };
    let Some(class) = w.names.get(ally) else { return };
    for other in match_fighters(w) {
        let (me, o) = (w.fighter(f), w.fighter(other));
        if other == f || o.life.dead != 0. || me.team.team != o.team.team {
            continue;
        }
        let dx = o.body.x - me.body.x;
        let dy = actor_y(w, other) - actor_y(w, f);
        if (dx * dx + dy * dy).sqrt() <= reach {
            spawn_buff(w, other, class, seconds, None, Some(f), false, None);
        }
    }
}

fn attack(w: &mut World, f: FighterId, window: NotifyRef) {
    let Some(guard) = guard(w, f) else { return };
    if state(w, f).is_none_or(|s| s.as_ref().is_some_and(|s| s.attack.is_some())) {
        return;
    }
    let Some(class) = w.names.get(ATTACK) else { return };
    let Some(seconds) = row(w, f, ATTACK).and_then(|p| num(p, "BuffDuration")) else { return };
    if let Some(bonus) = spawn_buff(w, f, class, seconds, None, Some(f), false, None)
        && let Some(s) = state(w, f)
    {
        s.get_or_insert_default().attack = Some(Attack { window, bonus, guard });
    }
}

// Losing the pack mid-attack leaves the bonus active until the same
// window closes. Its End must never consume a newer guard.
fn finish(w: &mut World, f: FighterId, window: NotifyRef) {
    let Some(s) = state(w, f).and_then(Option::as_mut) else { return };
    let Some(a) = s.attack.take_if(|a| a.window == window) else { return };
    end_buff(w, f, a.bonus);
    end_buff(w, f, a.guard);
}

fn drain(w: &mut World, f: FighterId, window: NotifyRef, rate: Real) {
    // At most one self-damage rate per fighter. A later window replaces
    // it and is unaffected by an interrupted earlier window's End.
    if let Some(s) = state(w, f) {
        s.get_or_insert_default().drain = Some(Drain { window, rate });
    }
}

fn stop(w: &mut World, f: FighterId, window: NotifyRef) {
    if let Some(s) = state(w, f).and_then(Option::as_mut) {
        let _ = s.drain.take_if(|d| d.window == window);
    }
}

pub(super) fn tick(w: &mut World, f: FighterId) {
    if w.fighter(f).life.dead == 0.
        && let Some(rate) = state(w, f).and_then(|s| s.as_ref()?.drain.as_ref()).map(|d| d.rate)
    {
        crate::combat::hit::apply_direct_damage(w, f, rate * crate::consts::DT, None);
    }
}

fn begin(w: &mut World, f: FighterId, b: BuffRef, _: Option<FighterId>, dur: Option<Real>) {
    let Some(x) = buff(w, b) else { return };
    let class = x.cls;
    let Some(p) = buff_def(w, ActorRef::Fighter(f), class) else { return };
    let amount = if let Some(amount) = num(p, "@health") {
        amount
    } else {
        let (Some(lo), Some(hi)) = (num(p, "@min_health"), num(p, "@max_health")) else { return };
        let charge = min(max(w.fighter(f).charge.charge_pct, 0.), 1.);
        lo + (hi - lo) * charge
    };
    add_temp_health_pack(w, f, class, amount, true, dur.unwrap_or(0.));
}

fn lost(w: &mut World, _: FighterId, b: BuffRef, signal: BuffSignal, arg: &BuffSignalArg) -> bool {
    matches!(signal, BuffSignal::TempHealthPackRemoved | BuffSignal::ArmorBreak)
        && buff(w, b).is_some_and(|x| arg.pack == Some(x.cls))
}

fn end(w: &mut World, f: FighterId, b: BuffRef) {
    let Some(class) = buff(w, b).map(|x| x.cls) else { return };
    if w.fighter(f).stats.temp_health.iter().any(|pack| pack.kind == class) {
        remove_temp_health_pack(w, f, class);
    }
    if w.names.str(class) == GUARD
        && let Some(slot) = row(w, f, GUARD).and_then(|p| num(p, "@cooldown_slot"))
    {
        trigger_ability(w, f, to_int32(slot));
    }
}

pub(super) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.notifies.enter("@empower", NotifyHandler { begin: Some(|w, f, _, _| grant(w, f)), ..Default::default() })?;
    r.notifies.enter(
        "@empower_attack",
        NotifyHandler {
            begin: Some(|w, f, n, _| attack(w, f, n)),
            end: Some(|w, f, n, _| finish(w, f, n)),
            ..Default::default()
        },
    )?;
    r.notifies.enter(
        "@empower_consume",
        NotifyHandler {
            end: Some(|w, f, _, _| {
                if let Some(b) = guard(w, f) {
                    end_buff(w, f, b);
                }
            }),
            ..Default::default()
        },
    )?;
    r.notifies.enter(
        "@self_damage",
        NotifyHandler {
            begin: Some(|w, f, n, _| {
                if let Some(rate) = num(notify_props(w, f, n), "PerSecond") {
                    drain(w, f, n, rate);
                }
            }),
            end: Some(|w, f, n, _| stop(w, f, n)),
            ..Default::default()
        },
    )?;
    let pack = || BuffHooks { begin: Some(begin), end: Some(end), on: Some(lost), ..Default::default() };
    r.buffs.enter(GUARD, BuffEntry::new(BuffClass::PackageGuard, pack()))?;
    r.buffs.enter(ALLY, BuffEntry::new(BuffClass::PackageGuardAlly, pack()))?;
    r.buffs.enter(ATTACK, BuffEntry::new(BuffClass::PackageGuardAttack, BuffHooks::default()))?;
    Ok(())
}
