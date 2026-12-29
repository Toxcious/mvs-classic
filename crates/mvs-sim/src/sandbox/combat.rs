//! Offline Sandbox combat overrides. Keep the fighter's native cooldown and montage lifecycles intact.
use super::{Command, Target, fighters, settings};
use crate::Real;
use crate::combat::hit::{KnockResult, timer_count};
use crate::fighter::{FighterId, anim, control};
use crate::input::Btn;
use crate::world::World;
use indexmap::IndexMap;
use mvs_anim::montage::{PROXY_ATTACK, PROXY_BRANCH_ATTACK};

#[derive(Clone, Copy, Debug)]
struct Override {
    scale: Real,
    // Buff changes are relative. A held slot still has the multiplier from the start of its lock.
    locked_at: Option<Real>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    abilities: IndexMap<(FighterId, i32), Override>,
}

pub fn clear(w: &mut World, f: FighterId) {
    let Some(s) = &mut w.sandbox else { return };
    let mut held = Vec::new();
    s.combat.abilities.retain(|&(owner, slot), o| {
        if owner == f
            && let Some(mult) = o.locked_at
        {
            held.push((slot, mult));
        }
        owner != f
    });
    for (slot, mult) in held {
        resume(w, f, slot, mult);
    }
}

fn resume(w: &mut World, f: FighterId, slot: i32, previous: Real) {
    let Some(me) = w.fighters.get(f) else { return };
    let mult = me.abilities.cooldown_multiplier;
    if mult != previous
        && let Some(row) = control::ability_row(w, f, slot)
    {
        control::handle_ability_cooldown_update(
            w,
            f,
            slot,
            mult / previous,
            true,
            row.static_ability_cooldown,
            row.static_ammo_cooldown,
        );
    }
}

/// Save the override policy only. The current countdown belongs to the running scene.
pub fn saved(w: &World, f: FighterId, target: Target) -> Vec<Command> {
    let Some(s) = &w.sandbox else { return Vec::new() };
    if !w.fighters.contains(f) {
        return Vec::new();
    }
    s.combat
        .abilities
        .iter()
        .filter_map(|(&(owner, key), o)| {
            if owner != f || control::ability_row(w, f, key).is_none() {
                return None;
            }
            let slot = usize::try_from(key).ok()?;
            Some(Command::Ability { target, slot, scale: o.scale, seconds: None, lock: o.locked_at.is_some() })
        })
        .collect()
}

fn slot_override(w: &World, f: FighterId, slot: i32) -> Option<Override> {
    w.sandbox.as_ref()?.combat.abilities.get(&(f, slot)).copied()
}

/// Rows use the currently installed ability slots. Some characters replace them at run time.
pub fn abilities(w: &World, f: FighterId) -> Vec<(usize, String, Real, bool)> {
    let Some(me) = w.fighters.get(f) else { return Vec::new() };
    me.abilities
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, state)| {
            let k = i32::try_from(i).ok()?;
            let row = control::ability_row(w, f, k)?;
            let scale = cooldown_scale(w, f, k);
            let mut label = (i + 1).to_string();
            if row.max_count > 0.0 {
                label.push_str(&format!("   {:.0}/{:.0}", state.ammo, row.max_count));
            }
            let (on, frames) =
                if state.cooldown { (true, state.cd_frames) } else { (state.ammo_cooldown, state.ammo_frames) };
            if on && frames <= 0.0 {
                label.push_str("   --");
            } else {
                label.push_str(&format!("   {:.1} s", frames * crate::consts::DT));
            }
            Some((i, label, scale, locked(w, f, k)))
        })
        .collect()
}

fn validate_slot(w: &World, f: FighterId, slot: usize) -> Result<i32, String> {
    let key = i32::try_from(slot).map_err(|_| "Invalid ability slot")?;
    if w.sandbox.is_none()
        || w.fighters.get(f).is_none_or(|me| slot >= me.abilities.abilities.len())
        || control::ability_row(w, f, key).is_none()
    {
        return Err("Ability unavailable".into());
    }
    Ok(key)
}

/// A new scale applies only when a timer starts. A manual time uses literal seconds.
pub fn ability(
    w: &mut World,
    f: FighterId,
    slot: usize,
    scale: Real,
    seconds: Option<Real>,
    lock: bool,
) -> Result<(), String> {
    let key = validate_slot(w, f, slot)?;
    if !(0.0..=10.0).contains(&scale) || seconds.is_some_and(|s| !(0.0..=3600.0).contains(&s)) {
        return Err("Invalid cooldown".into());
    }
    let inherited = settings(w, f).cooldown;
    let previous = slot_override(w, f, key).and_then(|o| o.locked_at);
    let locked_at = lock.then(|| previous.unwrap_or(w.fighter(f).abilities.cooldown_multiplier));
    if let Some(s) = &mut w.sandbox {
        if scale == inherited && !lock {
            s.combat.abilities.shift_remove(&(f, key));
        } else {
            s.combat.abilities.insert((f, key), Override { scale, locked_at });
        }
    }
    if !lock && let Some(mult) = previous {
        resume(w, f, key, mult);
    }
    if let Some(sec) = seconds {
        // Match the row above. After the move is ready only the refill clock is shown.
        let state = &w.fighter(f).abilities.abilities[slot];
        if !state.cooldown && state.ammo_cooldown {
            control::set_ammo_cooldown(w, f, key, sec);
            if sec == 0.0 {
                control::ammo_cooldown_complete(w, f, key);
            } else {
                control::ability_ui(w, f, key, false, false);
            }
        } else {
            control::edit_timer(w, f, key, sec);
        }
    }
    Ok(())
}

pub fn refill(w: &mut World, f: FighterId, slot: Option<usize>, empty: bool) -> Result<(), String> {
    if let Some(i) = slot {
        let key = validate_slot(w, f, i)?;
        control::edit_ability(w, f, key, empty);
    } else {
        let n = w.fighters.get(f).ok_or("Fighter unavailable")?.abilities.abilities.len();
        if n == 0 {
            return Err("No ability slots".into());
        }
        for i in 0..n {
            let key = validate_slot(w, f, i)?;
            control::edit_ability(w, f, key, empty);
        }
    }
    Ok(())
}

pub fn locked(w: &World, f: FighterId, k: i32) -> bool {
    slot_override(w, f, k).is_some_and(|s| s.locked_at.is_some())
}

pub(crate) fn cooldown_scale(w: &World, f: FighterId, k: i32) -> Real {
    slot_override(w, f, k).map_or_else(|| settings(w, f).cooldown, |s| s.scale)
}

/// A negative cooldown is an event gate, for instance the return of a thrown object.
pub(crate) fn duration(w: &World, f: FighterId, k: i32, sec: Real) -> Real {
    if sec <= 0.0 {
        return sec;
    }
    // A scaled package cooldown must remain a finite countdown of whole float32 ticks.
    crate::math::min(sec * cooldown_scale(w, f, k), 250_000.0)
}

pub(crate) fn damage(w: &World, att: Option<FighterId>, vic: FighterId, d: Real) -> Real {
    let dealt = att.map_or(1.0, |f| settings(w, f).damage);
    d * dealt * settings(w, vic).damage_taken
}

/// Scale only the new launch. A second hit in hitpause must not amplify the first one's stored velocity again.
pub(crate) fn launch(w: &World, att: Option<FighterId>, vic: FighterId, k: &mut KnockResult) -> Real {
    let incoming = settings(w, vic);
    if incoming.hitstun != 1.0 {
        k.hitstun *= incoming.hitstun;
        k.hitstun_frames = timer_count(k.hitstun);
        k.kb_stun_sec *= incoming.hitstun;
        k.kb_stun_frames = timer_count(k.kb_stun_sec);
    }
    att.map_or(1.0, |f| settings(w, f).knockback) * incoming.knockback_taken
}

pub(crate) fn air_table(w: &World, f: FighterId, air: bool) -> bool {
    let options = settings(w, f);
    if air { !options.ground_in_air } else { options.air_on_ground }
}

/// Some rows check the floor again after the table was chosen. Resolve only those
/// checks against the requested table. Keep the original conditions on the returned
/// attack so air specials still consume their slot, even when started on the ground.
pub(crate) fn table_conditions(w: &World, f: FighterId, air: bool, conditions: &mut Vec<crate::names::Name>) -> bool {
    let mut available = true;
    conditions.retain(|&c| {
        available &= match w.names.str(c) {
            "PlayerOnGroundCondition_C" | "C023A_OnGroundOrAttachedCondition_C" => !air,
            "PlayerInAirCondition_C" => air,
            "AirSpecialLimitCondition_C" => {
                air && !w.fighter(f).holds.holding_enemy
                    && crate::real(w.fighter(f).air.air_specials) < control::air_special_max(w, f)
            }
            _ => return true,
        };
        false
    });
    available
}

fn main_attack(w: &World, f: FighterId) -> Option<&anim::MontageState> {
    let m = w.fighter(f).montages.montage.as_ref()?;
    matches!(m.proxy, PROXY_ATTACK | PROXY_BRANCH_ATTACK).then_some(m)
}

pub(crate) fn attack_dt(w: &World, f: FighterId, dt: Real, grouped_attack: bool) -> Real {
    if grouped_attack || main_attack(w, f).is_some() { dt * settings(w, f).attack_speed } else { dt }
}

/// Cancel on a fresh attack press, including during the attacker's hit pause. End the old instance before
/// the new row is evaluated so a charge, a held enemy or an automatic branch cannot leak into the next move.
pub(crate) fn can_cancel(w: &World, f: FighterId, button: Btn) -> bool {
    if !matches!(button, Btn::Attack | Btn::Special) || !settings(w, f).cancel {
        return false;
    }
    let me = w.fighter(f);
    if me.life.dead > 0.0 || me.holds.hold.is_some() || me.attackers.stun_source || crate::fighter::in_hitstun(w, f) {
        return false;
    }
    grouped_attack(w, f).is_some() || main_attack(w, f).is_some()
}

pub(crate) fn cancel(w: &mut World, f: FighterId, button: Btn) -> bool {
    if !can_cancel(w, f, button) {
        return false;
    }
    interrupt(w, f);
    if !crate::fighter::in_hitstun(w, f) && w.fighter(f).life.dead <= 0.0 {
        control::free_action(w, f, button);
    }
    true
}

fn grouped_attack(w: &World, f: FighterId) -> Option<usize> {
    let i = anim::active_grouped(w, f)?;
    let entry = w.fighter(f).montages.grouped.as_ref()?.0.get(i)?;
    entry.inst.map(|_| i)
}

fn interrupt(w: &mut World, f: FighterId) {
    anim::clear_queued_attack(w, f);
    let me = w.fighter_mut(f);
    me.charge.charge_timer = None;
    me.charge.set_charge_ui((0.0, 0.0));
    me.controls.spam_delayed = None;
    if let Some(i) = grouped_attack(w, f) {
        anim::grouped::cancel_grouped_attack(w, f, i);
    }
    if !w.fighter(f).holds.hold_victims.is_empty() {
        crate::combat::holds::holder_interrupted(w, f);
    }
    if let Some(uid) = main_attack(w, f).map(|m| m.montage.uid) {
        anim::stop_montage(w, f, Some(0.0), None);
        if let Some(i) = w.fighter(f).montages.fading.iter().position(|fd| fd.m.montage.uid == uid) {
            anim::montages::finish_fade(w, f, i);
        }
    }
}

/// Keep startup, charge and every active frame, even when the attack misses. Wait for the final hit or
/// throw, including delayed spawns. A move without an identifiable action boundary keeps its own ending.
fn in_recovery(w: &World, f: FighterId) -> bool {
    let me = w.fighter(f);
    let m = if let Some(m) = main_attack(w, f) {
        // A second attack can play alongside the main one. Wait for the auxiliary move to finish.
        if anim::active_grouped(w, f).is_some() {
            return false;
        }
        m
    } else if let Some(i) = grouped_attack(w, f) {
        &me.montages.grouped.as_ref().expect("active grouped montage").0[i].m
    } else {
        return false;
    };
    if !me.montages.active_hits.is_empty()
        || me.hit.hitpause > 0.0
        || me.holds.hold.is_some()
        || !me.holds.hold_victims.is_empty()
        || me.charge.charge_timer.is_some()
        || me.rage.rage_charging
        || me.attackers.stun_source
        || crate::fighter::in_hitstun(w, f)
        || me.life.dead > 0.0
        || me.montages.advancing.is_some()
    {
        return false;
    }
    let Some(md) = anim::montage_data(w, f, m.montage.name) else { return false };
    let mut fired = false;
    for n in &md.notifies {
        if n.cls.contains("Hitframe")
            || n.cls.contains("Spawner")
            || n.cls.contains("Throw")
            || n.cls.contains("HoldHit")
            || n.cls == "AnimNotify_ActivateSpawned_C"
            || n.cls.starts_with("AnimNotify_AbilityTrigger")
        {
            if n.t + n.dur > m.pos {
                return false;
            }
            fired = true;
        }
    }
    fired
}

pub(super) fn before(w: &mut World) {
    for f in fighters(w) {
        if settings(w, f).infinite_ammo {
            control::keep_ammo(w, f);
        }
    }
}

pub(super) fn after(w: &mut World) {
    for f in fighters(w) {
        let options = settings(w, f);
        if options.no_recovery && !options.frozen && in_recovery(w, f) {
            interrupt(w, f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Target, ability, after, cancel, in_recovery, main_attack};
    use crate::fighter::{anim, control};
    use crate::input::{Btn, Dir};
    use crate::sandbox::{self, Setting};
    use crate::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn locking_during_ability_frenzy_and_editing_the_reload_keep_the_other_timer_intact() {
        let path = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&path) else {
            eprintln!("skip: no store at {}", path.display());
            return;
        };
        let cast = ["stripe", "batman"];
        let data = mvs_data::GameData::load(&store, &cast, "trainingroomsmall").unwrap();
        let players =
            cast.into_iter().map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).collect();
        let mut w = crate::World::new(data.into(), 7, &MatchSetup { players, ..Default::default() }).unwrap();
        sandbox::enable(&mut w);
        let (stripe, batman) = (w.players[0], w.players[1]);

        // A second lock edit must keep the original multiplier. Restore and Unlock both resume a slot.
        for restore in [false, true] {
            control::set_ability_cooldown_on_authority(&mut w, batman, 0, 10.0, 4.0, false);
            let frames = w.fighter(batman).abilities.abilities[0].cd_frames;
            ability(&mut w, batman, 0, 1.0, None, true).unwrap();
            control::apply_ability_buffs(&mut w, batman, 0.1);
            ability(&mut w, batman, 0, 0.5, None, true).unwrap();
            control::tick_abilities(&mut w, batman);
            assert_eq!(w.fighter(batman).abilities.abilities[0].cd_frames, frames);
            if restore {
                sandbox::apply(&mut w, &Command::Restore(Target::One(1))).unwrap();
            } else {
                ability(&mut w, batman, 0, 1.0, None, false).unwrap();
            }
            assert_eq!(w.fighter(batman).abilities.abilities[0].active_cd, 1.0);
            control::apply_ability_buffs(&mut w, batman, 1.0);
            assert_eq!(w.fighter(batman).abilities.abilities[0].active_cd, 10.0);
        }

        // Stripe has three saws. The move is ready again long before the next saw returns.
        control::use_ability(&mut w, stripe, 0);
        let reload = w.fighter(stripe).abilities.abilities[0].ammo_frames;
        ability(&mut w, stripe, 0, 1.0, Some(0.0), false).unwrap();
        assert_eq!(w.fighter(stripe).abilities.abilities[0].ammo_frames, reload);
        assert!(reload > 0.0);
        ability(&mut w, stripe, 0, 1.0, Some(1.0), true).unwrap();
        control::tick_abilities(&mut w, stripe);
        assert!(control::has_ability_resources(&w, stripe, 0));
        let saws = &w.fighter(stripe).abilities.abilities[0];
        assert_eq!(saws.ammo, 2.0);
        assert_eq!(saws.ammo_frames, control::cooldown_frames(&w, stripe, 1.0));
        ability(&mut w, stripe, 0, 1.0, Some(0.0), true).unwrap();
        let saws = &w.fighter(stripe).abilities.abilities[0];
        assert_eq!(saws.ammo, 3.0);
        assert!(!saws.cooldown && !saws.ammo_cooldown);
    }

    #[test]
    fn cancelled_air_move_on_the_floor_closes_hits_and_keeps_cooldown_edits_local() {
        let path = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&path) else {
            eprintln!("no store at {}: skipped", path.display());
            return;
        };
        let cast = ["shaggy", "batman"];
        let data = mvs_data::GameData::load(&store, &cast, "trainingroomsmall").unwrap();
        let players =
            cast.into_iter().map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).collect();
        let mut w = crate::World::new(data.into(), 7, &MatchSetup { players, ..Default::default() }).unwrap();
        let (f, bot) = (w.players[0], w.players[1]);
        sandbox::enable(&mut w);

        // A bot can use a scaled slot despite the Lab instant cooldown toggle being player-only.
        w.fighter_mut(bot).controls.bot_controlled = true;
        control::set_ability_cooldown_on_authority(&mut w, bot, 0, 4.0, 0.0, false);
        ability(&mut w, bot, 0, 0.25, None, false).unwrap();
        control::use_ability(&mut w, bot, 0);
        let frames = control::cooldown_frames(&w, bot, 1.0);
        assert_eq!(w.fighter(bot).abilities.abilities[0].cd_frames, frames);
        ability(&mut w, bot, 0, 0.0, None, false).unwrap();
        assert_eq!(w.fighter(bot).abilities.abilities[0].cd_frames, frames);
        control::use_ability(&mut w, bot, 0);
        assert!(!w.fighter(bot).abilities.abilities[0].cooldown);

        let row = |w: &mut crate::World| {
            control::pick_attack(w, f, Btn::Attack, Dir::Neutral, Dir::Neutral, None).unwrap().montage
        };
        w.fighter_mut(f).body.on_floor = true;
        let ground = row(&mut w);
        w.fighter_mut(f).body.on_floor = false;
        let air = row(&mut w);
        assert_ne!(air, ground);
        for opt in
            [Setting::AirOnGround(true), Setting::GroundInAir(true), Setting::Cancel(true), Setting::NoRecovery(true)]
        {
            sandbox::apply(&mut w, &Command::Set(Target::Me, opt)).unwrap();
        }
        assert_eq!(row(&mut w), ground);
        assert!(!w.fighter(f).body.on_floor);
        w.fighter_mut(f).body.on_floor = true;
        assert_eq!(row(&mut w), air);
        // The attack queues a launch. Keep the next lookup aerial too, independently
        // of whether the movement tick has consumed the launch before the cancel.
        sandbox::apply(&mut w, &Command::Set(Target::Me, Setting::GroundInAir(false))).unwrap();
        assert!(control::free_action(&mut w, f, Btn::Attack));
        let first = main_attack(&w, f).unwrap().montage.uid;
        assert!(!in_recovery(&w, f));
        for _ in 0..90 {
            anim::advance_montage(&mut w, f, 0, 1.0);
            if !w.fighter(f).montages.active_hits.is_empty() {
                break;
            }
        }
        assert!(!w.fighter(f).montages.active_hits.is_empty());
        assert!(!in_recovery(&w, f));
        assert!(cancel(&mut w, f, Btn::Attack));
        assert!(w.fighter(f).montages.active_hits.is_empty());
        let next = main_attack(&w, f).unwrap();
        assert_ne!(next.montage.uid, first);
        assert_eq!(next.montage.name, air);
        assert!(w.fighter(f).body.on_floor);
        for _ in 0..120 {
            anim::advance_montage(&mut w, f, 0, 1.0);
            if in_recovery(&w, f) {
                break;
            }
        }
        assert!(in_recovery(&w, f));
        after(&mut w);
        assert!(main_attack(&w, f).is_none());
        assert!(w.fighter(f).montages.active_hits.is_empty());
    }
}
