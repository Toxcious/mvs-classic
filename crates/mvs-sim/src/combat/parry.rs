//! (the port's own) Parry, an experimental rule of a custom game or the Lab, on all match when the set-up's `parry`
//! is (`MatchSetup::parry`): the 2024 relaunch's parry on the beta's neutral dodge. The beta has no parry; the numbers are the relaunch's (Steam build 17784632):
//! its MvsEvadeComponent's window and its MvsDefaultParryComponent Blueprint (DoSuccessfulParry, OnAttackParried,
//! OnHitpauseEnd).
//!
//! A hit the neutral dodge's invulnerability dodges inside `WINDOW` is parried (`dodged`): the parrier freezes for
//! `FREEZE`, gets `METER_BACK` of its dodge meter back, stays invulnerable `INVULN_AFTER` past the freeze and is
//! free to act `FREE_AFTER` past it (`tick`: its dodge ends). A fighter's own hit box parried also stuns the
//! attacker (`punish`): the same freeze, then a stun as long as the relaunch's and a small pop away from the
//! parrier. A projectile or an item parried stuns no one, as in the relaunch.
//!
//! Deviation: the relaunch's parrier plays a parry montage and spark (PS_EvadeParry01) and its own parry sound; the
//! beta has none of them: the parrier keeps its dodge pose through the freeze, the attacker takes the beta's hit
//! effects and the beta's reflect sound plays.

use crate::actors::ActorRef;
use crate::combat::HitPacket;
use crate::combat::hit::knockback::{hitpause_scale, timer_count};
use crate::consts::{EVADE_METER_COST, HITSTUN_CONV, HITSTUN_EXP};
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
}

/// MvsEvadeComponent ParryFrameWindow (its constructor, exe 0x142959970): the frames of a neutral evade, from its
/// start, a hit is parried in. Its invulnerability (InvulnerabilityFrameWindow) is frames 3 to 18.
// Unverified: the relaunch's frame count is taken as the ticks since the press, inclusive at both ends.
pub const WINDOW: (i32, i32) = (3, 8);
/// Base Parry Hitpause Frames (12), both fighters' freeze, seconds.
pub const FREEZE: Real = 0.2;
/// The parry montage (Shaggy_Evade_Ground_Parry_Montage): its actions branch from frame 6 and Notify_Invulnerable
/// runs frames 0 to 10, from the freeze's end.
pub const FREE_AFTER: i32 = 6;
pub const INVULN_AFTER: i32 = 10;
/// RegenerateEvadeMeter(2) of the relaunch's six: two dodges back.
pub const METER_BACK: Real = 2.0 * EVADE_METER_COST;
/// OnAttackParried: the attacker's stun past the freeze is the freeze's 12 frames plus Lerp(0, 60) of the parried
/// hit's damage over 5 to 25 and Lerp(0, 60) of the attacker's own damage over 40 to 150, the sum held to 21..90.
const ATTACK_DAMAGE: (Real, Real) = (5.0, 25.0);
const OWN_DAMAGE: (Real, Real) = (40.0, 150.0);
const STUN_PART: Real = 60.0;
const STUN_RANGE: (Real, Real) = (21.0, 90.0);
/// OnHitpauseEnd's direct hit: no damage, BaseKnockback 800 along (0.25, 1), away from the parrier.
// Unverified: the relaunch's 800 is in its own units; taken as the beta's (a pop about a light jab's).
const POP_KNOCK_BACK: Real = 800.0;
const POP_DIR: (Real, Real) = (0.25, 1.0);

/// An evade starts (`evadeServer`): a neutral one (Direction 4) may parry from now.
pub fn evade_started(w: &mut World, f: FighterId, neutral: bool) {
    if !w.setup.parry {
        return;
    }
    let me = w.fighter_mut(f);
    me.evade.parry.neutral_tick = neutral.then_some(me.clock.tick);
}

/// `vic` dodged a hit (`attackDodged`, once a hit): a parry when its neutral dodge is in `WINDOW`. True when it
/// parried; the caller stuns a fighter that dealt it (`punish`).
pub fn dodged(w: &mut World, vic: FighterId) -> bool {
    if !w.setup.parry {
        return false;
    }
    let me = w.fighter(vic);
    let Some(start) = me.evade.parry.neutral_tick else { return false };
    let since = me.clock.tick - start;
    if !(WINDOW.0..=WINDOW.1).contains(&since) || !me.evade.evading {
        return false;
    }
    let tick = me.clock.tick;
    let frames = timer_count(FREEZE);
    crate::combat::hit::set_hit_pause(w, vic, crate::real(frames), FREEZE);
    crate::fighter::control::replenish_evade(w, vic, METER_BACK);
    // one count of invulnerability for the parry, kept once (a second parry before it ends moves its end)
    if w.fighter(vic).evade.parry.invuln_tick.is_none() {
        crate::fighter::control::enable_invulnerability(w, vic, true, false);
        w.fighter_mut(vic).evade.dodged_successfully = true; // (the count's write clears it)
    }
    let me = w.fighter_mut(vic);
    let p = &mut me.evade.parry;
    p.neutral_tick = None;
    p.free_tick = Some(tick + frames + FREE_AFTER);
    p.invuln_tick = Some(tick + frames + INVULN_AFTER);
    let (fighter, x, y) = (me.id, me.body.x, me.body.y);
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

/// The attacker `att` whose hit `vic` parried, `damage` the hit's: frozen for `FREEZE`, then stunned and popped
/// away from `vic` by a hit of no damage `vic` deals.
pub fn punish(w: &mut World, att: FighterId, vic: FighterId, damage: Real) {
    let own = w.fighter(att).stats.damage;
    let part = |v: Real, (lo, hi): (Real, Real)| min(max((v - lo) / (hi - lo), 0.0), 1.0) * STUN_PART;
    let extra = min(max(part(damage, ATTACK_DAMAGE) + part(own, OWN_DAMAGE), STUN_RANGE.0), STUN_RANGE.1);
    let stun = (12.0 + extra) / 60.0;
    // The beta's stun is the launch's (ConvertKnockBackToHitstun: KB^FallOffExp x Conv x Mult, no scaling here, so
    // KB = BaseKnockBack x 200 / (Weight + 100)): the hit's HitStunMult makes it the relaunch's.
    let dist = POP_KNOCK_BACK * 200.0 / (crate::fighter::weight(w, att) + 100.0);
    let mult = stun / (ue::powf(dist, HITSTUN_EXP) * HITSTUN_CONV);
    // the pause is scaled by the victim's damage after the hit (`compute_knock`): undone so the freeze is the same
    let pause = FREEZE / hitpause_scale(own);
    let p = HitPacket {
        damage: Some(0.0),
        base_knock_back: Some(POP_KNOCK_BACK),
        knock_back_scaling: Some(0.0),
        hit_reaction: Some(crate::combat::packet::DataEnum::Value(2)),
        hit_pause_time: Some(pause),
        hit_stun_mult: Some(mult),
        ignore_facing: Some(true),
        attack_id: Some(0),
        play_on_hit_effects: Some(true),
        additive_kb_mode: Some(crate::combat::packet::DataEnum::Value(0)),
        kb_scaling_starting_dmg: Some(0.0),
        armor_pierce: Some(true),
        kbi_multiplier: Some(1.0),
        ..HitPacket::default()
    };
    let (a, v) = (&w.fighter(att).body, &w.fighter(vic).body);
    let side = if a.x < v.x { -1.0 } else { 1.0 };
    let n = (POP_DIR.0 * POP_DIR.0 + POP_DIR.1 * POP_DIR.1).sqrt();
    let dir = V2 { x: side * POP_DIR.0 / n, y: POP_DIR.1 / n };
    let at = V2 { x: a.x, y: a.y };
    crate::combat::hits::apply_level_hit(w, ActorRef::Fighter(vic), crate::name!("Parry"), att, &p, at, dir, &[]);
}

/// The rule's tick (the world's latent pass, after the own rules'): a parrier's dodge ends `FREE_AFTER` past its freeze, its parry's
/// invulnerability `INVULN_AFTER` past it.
pub fn tick(w: &mut World) {
    if !w.setup.parry {
        return;
    }
    for f in crate::world::pawns::match_fighters(w) {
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
    }
}
