//! (the port's own) Parry, an experimental rule of a custom game or the Lab, on all match when the set-up's `parry`
//! is (`MatchSetup::parry`): the 2024 relaunch's parry on the beta's neutral dodge. The beta has no parry; the numbers are the relaunch's (Steam build 17784632):
//! its MvsEvadeComponent's window and its MvsDefaultParryComponent Blueprint (DoSuccessfulParry, OnAttackParried,
//! OnHitpauseEnd).
//!
//! A hit the neutral dodge's invulnerability dodges inside `WINDOW` is parried (`dodged`): the parrier freezes for
//! `FREEZE`, gets `METER_BACK` of its dodge meter back, stays invulnerable `INVULN_AFTER` past the freeze and is
//! free to act `FREE_AFTER` past it (`tick`: its dodge ends). A fighter's own hit box parried also stuns the
//! attacker (`punish`, its melee box only: `phases`): the same freeze, then (`tick`, the relaunch's OnHitpauseEnd) a stun as long as the
//! relaunch's and a small pop the way the parrier faces. A hit an enemy lands on the attacker during the freeze
//! calls the stun and the pop off (`hit_received`, the relaunch's OnAttackReceived). A projectile or an item parried
//! stuns no one, as in the relaunch. A minion neither parries nor is parried (`tick` walks the match's fighters).
//!
//! Deviation: the relaunch's parrier plays a parry montage and spark (PS_EvadeParry01) and its own parry sound; the
//! beta has none of them: the parrier keeps its dodge pose through the freeze and shows the port's own PARRIED and the
//! beta's PS_Reflect (`Event::ParryFx`), the attacker takes the beta's hit effects and the stun bar over the stun, and
//! the beta's reflect sound plays.

use crate::actors::ActorRef;
use crate::combat::HitPacket;
use crate::combat::hit::knockback::{hitpause_scale, timer_count};
use crate::consts::{HITSTUN_CONV, HITSTUN_EXP};
use crate::events::PopKind;
use crate::fighter::FighterId;
use crate::fighter::moves::V2;
use crate::math::{max, min, ue};
use crate::world::World;
use crate::{Real, State};

/// A fighter's parry state.
#[derive(State, Debug, Default)]
pub struct Parry {
    /// The tick its neutral dodge started, while one may still parry.
    pub neutral_tick: Option<i32>,
    /// After a parry: the tick its dodge ends (once the freeze is over) and the tick its extra invulnerability ends.
    pub free_tick: Option<i32>,
    pub invuln_tick: Option<i32>,
    /// On a parried attacker, through its freeze: the parrier, and the stun its pop gives, seconds.
    pub pop: Option<FighterId>,
    pub pop_stun: Real,
    /// On a popped attacker: the tick its stun bar hides (the bar does not hide itself once drained).
    pub bar_tick: Option<i32>,
    /// On a parrier: the projectile or item it parried, reflected at its next `tick`.
    pub reflect: Option<ActorRef>,
}

/// MvsEvadeComponent ParryFrameWindow (its constructor, exe 0x142959970): the frames of a neutral evade, from its
/// start, a hit is parried in, both ends in (GetIsParryWindow, exe 0x14295aaa0). Its invulnerability
/// (InvulnerabilityFrameWindow, 3 to 18) holds frames 3 to 17 (the evade notify's tick, 0x1424cc630).
// Unverified: the relaunch's frames are taken as the ticks since the press; whether its notify's first tick is
// frame 0 or 1 is not decoded.
pub const WINDOW: (i32, i32) = (3, 8);
/// Base Parry Hitpause Frames (12), both fighters' freeze, seconds.
pub const FREEZE: Real = 0.2;
/// The parry montage (Shaggy_Evade_Ground_Parry_Montage): its actions branch from frame 6 and Notify_Invulnerable
/// runs frames 0 to 10, from the freeze's end.
pub const FREE_AFTER: i32 = 6;
pub const INVULN_AFTER: i32 = 10;
/// RegenerateEvadeMeter(2) of the relaunch's six: two dodges back (`own_rules::dodge_cost` each).
pub const METER_BACK: Real = 2.0;
/// OnAttackParried: the attacker's stun past the freeze is the freeze's 12 frames plus Lerp(0, 60) of the parried
/// hit's damage over 5 to 25 and Lerp(0, 60) of the attacker's own damage over 40 to 150, the sum held to 21..90.
const ATTACK_DAMAGE: (Real, Real) = (5.0, 25.0);
const OWN_DAMAGE: (Real, Real) = (40.0, 150.0);
const STUN_PART: Real = 60.0;
const STUN_RANGE: (Real, Real) = (21.0, 90.0);
/// OnHitpauseEnd's direct hit: no damage, BaseKnockback 800 along (0.25, 1) the way the parrier faces (IgnoreFacing
/// false), DefenderHitpauseFrames 1.
// Unverified: the relaunch's knockback (exe 0x14295f590) is the beta's with kbGlobalScale 2.15 for 1.45 and fighters
// about 1.49 times the beta's size, so 800 gives about the same pop in body lengths; its travel integrator is not
// decoded.
const POP_KNOCK_BACK: Real = 800.0;
const POP_DIR: (Real, Real) = (0.25, 1.0);
const POP_PAUSE: Real = 1.0 / 60.0;

/// An evade starts (`evadeServer`): a neutral one (Direction 4) may parry from now.
pub fn evade_started(w: &mut World, f: FighterId, neutral: bool) {
    if !w.setup.parry {
        return;
    }
    let me = w.fighter_mut(f);
    me.evade.parry.neutral_tick = neutral.then_some(me.clock.tick);
}

/// `vic` dodged a hit of `host` (`attackDodged`, once a hit): a parry when its neutral dodge is in `WINDOW` and the
/// hit is a fighter's melee box (`phases`, the one caller with a fighter host) or a projectile's (or item's) the
/// beta lets a fighter reflect (BPI_CanBeReflected, as a reflect attack would): that one is sent back (`tick`). Any
/// other dealer (a beam, an explosion, a buff's box, a fighter's hit of another kind) is a plain dodge, and so is
/// any hit on or of a minion. True when it parried; the caller stuns the fighter that dealt it (`punish`).
pub fn dodged(w: &mut World, vic: FighterId, host: ActorRef) -> bool {
    if !w.setup.parry || w.fighter(vic).life.is_minion {
        return false;
    }
    let reflect = match host {
        ActorRef::Fighter(a) if w.fighter(a).life.is_minion => return false,
        ActorRef::Fighter(_) => None,
        ActorRef::Projectile(_) | ActorRef::Item(_)
            if !crate::actors::world_actor::actor_dead(w, host)
                && crate::combat::reflect::can_be_reflected(w, host) =>
        {
            Some(host)
        }
        _ => return false,
    };
    let me = w.fighter(vic);
    let Some(start) = me.evade.parry.neutral_tick else { return false };
    let since = me.clock.tick - start;
    if !(WINDOW.0..=WINDOW.1).contains(&since) || !me.evade.evading {
        return false;
    }
    let tick = me.clock.tick;
    let frames = timer_count(FREEZE);
    crate::combat::hit::set_hit_pause(w, vic, crate::real(frames), FREEZE);
    let back = METER_BACK * crate::world::own_rules::dodge_cost(w);
    crate::fighter::control::replenish_evade(w, vic, back);
    // one count of invulnerability for the parry, kept once (a second parry before it ends moves its end)
    if w.fighter(vic).evade.parry.invuln_tick.is_none() {
        crate::fighter::control::enable_invulnerability(w, vic, true, false);
        w.fighter_mut(vic).evade.dodged_successfully = true; // (the count's write clears it)
    }
    let me = w.fighter_mut(vic);
    let p = &mut me.evade.parry;
    p.neutral_tick = None;
    p.reflect = reflect;
    p.free_tick = Some(tick + frames + FREE_AFTER);
    p.invuln_tick = Some(tick + frames + INVULN_AFTER);
    let (fighter, x, y) = (me.id, me.body.x, me.body.y);
    // PARRIED in the place of the DODGED this dodge raised (a delayed one is not raised: `control::dodge_tick`), and the
    // flash.
    me.events.retain(|e| !matches!(e, crate::Event::PopText { kind: PopKind::Dodged, .. }));
    me.events.push(crate::Event::PopText { fighter, kind: PopKind::Parried, stacks: 0.0, gain: None, params: None });
    me.events.push(crate::Event::ParryFx { fighter });
    // The parry's sound, on the parrier.
    // Unverified: the beta has no parry sound (the relaunch's sfx_shared_combat_parry); the beta's reflect stands in.
    w.events.push(crate::Event::Sound {
        fighter,
        ev: crate::name!("sfx_shared_combat_reflect"),
        x: Some(x),
        y: Some(y),
        hit: None,
        pooled: false,
        key: None,
    });
    true
}

/// The attacker `att` whose hit `vic` parried, `damage` the hit's (OnAttackParried): frozen for `FREEZE`; its
/// stun and pop wait for the freeze's end (`tick`).
pub fn punish(w: &mut World, att: FighterId, vic: FighterId, damage: Real) {
    let own = w.fighter(att).stats.damage;
    let part = |v: Real, (lo, hi): (Real, Real)| min(max((v - lo) / (hi - lo), 0.0), 1.0) * STUN_PART;
    let extra = min(max(part(damage, ATTACK_DAMAGE) + part(own, OWN_DAMAGE), STUN_RANGE.0), STUN_RANGE.1);
    crate::combat::hit::set_hit_pause(w, att, crate::real(timer_count(FREEZE)), FREEZE);
    let p = &mut w.fighter_mut(att).evade.parry;
    p.pop = Some(vic);
    p.pop_stun = (12.0 + extra) / 60.0;
}

/// Fighter `f` took `damage` from `causer` (OnAttackReceived, here at TakeAnyDamage's broadcast): an enemy's hit (or
/// a team mate's under the Friendly Fire rule), or
/// its projectile's or spawn's, calls its pending parry stun and pop off. A hit of no fighter's (the stage's) does not.
// Deviation: the relaunch calls it off for any hit not dodged, parried or ignored; here only for one that deals
// damage (the beta's TakeAnyDamage is not broadcast for 0).
pub fn hit_received(w: &mut World, f: FighterId, damage: Real, causer: Option<ActorRef>) {
    if !w.setup.parry || damage == 0.0 || w.fighter(f).evade.parry.pop.is_none() {
        return;
    }
    let att = causer.and_then(|c| match c {
        ActorRef::Fighter(x) => Some(x),
        c => crate::actors::world_actor::actor_owner(w, c),
    });
    // (a team mate's damaging hit under the Friendly Fire rule calls it off as an enemy's does)
    if att.is_some_and(|a| crate::combat::phases::can_be_hit_by_fighter(w, a, f)) {
        w.fighter_mut(f).evade.parry.pop = None;
    }
}

/// The parried attacker `att`'s freeze is over (OnHitpauseEnd): stunned `stun` seconds and popped the way `by`, the
/// parrier, faces, by a hit of no damage `by` deals.
fn pop(w: &mut World, att: FighterId, by: FighterId, stun: Real) {
    let own = w.fighter(att).stats.damage;
    // The beta's stun is the launch's (ConvertKnockBackToHitstun: KB^FallOffExp x Conv x Mult, no scaling here, so
    // KB = BaseKnockBack x 200 / (Weight + 100)): the hit's HitStunMult makes it the relaunch's.
    let dist = POP_KNOCK_BACK * 200.0 / (crate::fighter::weight(w, att) + 100.0);
    let mult = stun / (ue::powf(dist, HITSTUN_EXP) * HITSTUN_CONV);
    // the pause is scaled by the victim's damage after the hit (`compute_knock`): undone so it is one frame
    let pause = POP_PAUSE / hitpause_scale(own);
    let p = HitPacket {
        damage: Some(0.0),
        base_knock_back: Some(POP_KNOCK_BACK),
        knock_back_scaling: Some(0.0),
        hit_reaction: Some(crate::combat::packet::DataEnum::Value(2)),
        hit_pause_time: Some(pause),
        hit_stun_mult: Some(mult),
        ignore_facing: Some(true), // (the direction below is the parrier's facing already)
        attack_id: Some(0),
        play_on_hit_effects: Some(true),
        additive_kb_mode: Some(crate::combat::packet::DataEnum::Value(0)),
        kb_scaling_starting_dmg: Some(0.0),
        armor_pierce: Some(true),
        kbi_multiplier: Some(1.0),
        ..HitPacket::default()
    };
    let side = if w.fighter(by).body.facing_dir < 0.0 { -1.0 } else { 1.0 };
    let n = (POP_DIR.0 * POP_DIR.0 + POP_DIR.1 * POP_DIR.1).sqrt();
    let dir = V2 { x: side * POP_DIR.0 / n, y: POP_DIR.1 / n };
    let a = &w.fighter(att).body;
    let at = V2 { x: a.x, y: a.y };
    crate::combat::hits::apply_level_hit(w, ActorRef::Fighter(by), crate::name!("Parry"), att, &p, at, dir, &[]);
    // The stun's mark: the HUD's stun bar (UI_IGv3_Struggle, as a buff stun shows it) over the attacker, no input
    // prompt, draining over the stun.
    let x = w.fighter_mut(att);
    let fighter = x.id;
    x.events.push(crate::Event::StruggleUi { fighter, time_left: stun, total: stun, hide_input: true });
    x.evade.parry.bar_tick = Some(x.clock.tick + timer_count(stun) + 1);
}

/// The projectile (or item) `t` parrier `f` parried, sent back toward its thrower's side of `f` now (the way `f`
/// faces when it has no thrower, or one level with it) by the beta's shared reflect (Comp_ReflectProjectile
/// ReflectProjectile, as a reflect attack facing that way: its owner, speed, aim and the class's own Reflected). The
/// thrower is not stunned.
fn reflect(w: &mut World, f: FighterId, t: ActorRef) {
    let me = &w.fighter(f).body;
    let facing = if me.facing_dir < 0.0 { -1.0 } else { 1.0 };
    let dx = crate::actors::world_actor::actor_owner(w, t).map_or(0.0, |o| w.fighter(o).body.x - me.x);
    let side = if dx < 0.0 {
        -1.0
    } else if dx > 0.0 {
        1.0
    } else {
        facing
    };
    // (the reflect takes a hit's knockback direction reversed, as a melee box's)
    crate::combat::reflect::reflect_projectile(w, f, t, V2 { x: -side, y: 0.0 }, None);
}

/// The fighters in a parry now (its freeze, or the ticks to its release), by id.
pub fn parrying(w: &World) -> Vec<crate::events::Fid> {
    crate::world::pawns::match_fighters(w)
        .into_iter()
        .filter(|&f| w.fighter(f).evade.parry.free_tick.is_some())
        .map(|f| w.fighter(f).id)
        .collect()
}

/// The rule's tick (the world's latent pass, after the own rules'): a parrier's dodge ends `FREE_AFTER` past its
/// freeze, its parry's invulnerability `INVULN_AFTER` past it; a parried attacker's freeze over, its pop (`pop`).
pub fn tick(w: &mut World) {
    if !w.setup.parry {
        return;
    }
    let all = crate::world::pawns::match_fighters_list(w);
    for &f in &all {
        if let Some(t) = w.fighter_mut(f).evade.parry.reflect.take() {
            reflect(w, f, t);
        }
        let me = w.fighter(f);
        let (now, p) = (me.clock.tick, &me.evade.parry);
        let free = p.free_tick.is_some_and(|t| now >= t) && me.hit.hitpause <= 0.0;
        let invuln = p.invuln_tick.is_some_and(|t| now >= t);
        if free {
            w.fighter_mut(f).evade.parry.free_tick = None;
            if w.fighter(f).evade.evading {
                crate::fighter::anim::grouped::stop_anim_montage(w, f);
            }
        }
        if invuln {
            w.fighter_mut(f).evade.parry.invuln_tick = None;
            crate::fighter::control::enable_invulnerability(w, f, false, false);
        }
        let me = w.fighter(f);
        if me.evade.parry.bar_tick.is_some_and(|t| now >= t) {
            w.fighter_mut(f).evade.parry.bar_tick = None;
            crate::combat::holds::struggle_ui(w, f, 0.0, false);
        }
        let me = w.fighter(f);
        if let Some(by) = me.evade.parry.pop
            && me.hit.hitpause <= 0.0
        {
            let stun = me.evade.parry.pop_stun;
            w.fighter_mut(f).evade.parry.pop = None; // (before the pop's own hit, which an enemy deals)
            pop(w, f, by, stun);
        }
    }
    crate::world::pawns::put_fighters(w, all);
}
