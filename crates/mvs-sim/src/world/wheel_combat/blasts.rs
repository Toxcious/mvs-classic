//! Overload charges on damage dealt. Combo Breaker watches damage taken in a rolling two-second window.
//! Both fire after the original hits finish so a new launch cannot be overwritten by the hit that triggered it.

use super::{BREAKER, Damage, FighterId, OVERLOAD, Real, Rule, World, cue, hit, pair, state_mut, wheel};
use crate::actors::ActorRef;
use crate::combat::{DataEnum, HitPacket, hits, phases};
use crate::fighter::{control, invulnerable, moves::V2};

pub(super) const CHARGE: Real = 40.0;
pub(super) const BREAK: Real = 18.0;
pub const COOLDOWN: i32 = 300;
const WINDOW: i32 = 120;
const SHIELD: i32 = 45;
const RADIUS: Real = 350.0;
const LIFT: Real = 0.35;

pub(super) fn damage(w: &mut World, dealer: FighterId, victim: FighterId, amount: Real) {
    if amount <= 0.0 || w.wheel.as_ref().is_none_or(|s| s.combat.players.is_empty()) {
        return;
    }
    let Some((a, b)) = pair(w, dealer, victim) else { return };
    if wheel::window_has(w, Rule::Overload.key()) {
        let p = &mut state_mut(w).players[a];
        p.charge += amount;
        if p.charge >= CHARGE {
            p.charge = 0.0;
            p.overload = true;
        }
    }
    if wheel::window_has(w, Rule::ComboBreaker.key()) {
        let tick = w.flow.tick;
        let p = &mut state_mut(w).players[b];
        if p.breaker || tick < p.breaker_ready {
            return;
        }
        // Hits precede the wheel's tick, so drop the oldest tick here too.
        p.recent.retain(|d| tick - d.tick < WINDOW);
        p.recent.push(Damage { tick, amount });
        if p.recent.iter().map(|d| d.amount).sum::<Real>() >= BREAK {
            p.recent.clear();
            p.breaker = true;
        }
    }
}

/// Claim one count without changing a dodge's success flag or blink while another source is active.
fn protect(w: &mut World, slot: usize) {
    let f = w.players[slot];
    let tick = w.flow.tick;
    let p = &mut state_mut(w).players[slot];
    p.shield_until = tick + SHIELD;
    p.breaker_ready = tick + COOLDOWN;
    control::enable_invulnerability_raw(w, f);
    if w.fighter(f).invuln.invuln_count == 1 {
        control::update_evade_blink(w, f, false);
    }
}

fn release(w: &mut World, slot: usize) {
    let p = &mut state_mut(w).players[slot];
    if p.shield_until == 0 {
        return;
    }
    p.shield_until = 0;
    let f = w.players[slot];
    let count = &mut w.fighter_mut(f).invuln.invuln_count;
    *count = (*count - 1).max(0);
    if *count == 0 {
        control::update_evade_blink(w, f, false);
    }
}

pub(super) fn clear(w: &mut World) {
    for slot in 0..state_mut(w).players.len() {
        release(w, slot);
    }
}

pub(super) fn tick(w: &mut World) {
    let tick = w.flow.tick;
    let n = state_mut(w).players.len();
    // Protect every breaker before either blast can hit one, regardless of player order.
    for slot in 0..n {
        if w.fighter(w.players[slot]).life.dead > 0.0 {
            release(w, slot);
            let p = &mut state_mut(w).players[slot];
            p.overload = false;
            p.breaker = false;
            continue;
        }
        let p = &mut state_mut(w).players[slot];
        p.recent.retain(|d| tick - d.tick < WINDOW);
        if p.breaker {
            protect(w, slot);
        } else if p.shield_until != 0 && tick >= p.shield_until {
            release(w, slot);
        }
    }
    for slot in 0..n {
        if std::mem::take(&mut state_mut(w).players[slot].overload) {
            blast(w, slot, Rule::Overload);
        }
        if std::mem::take(&mut state_mut(w).players[slot].breaker) {
            blast(w, slot, Rule::ComboBreaker);
        }
    }
}

pub(super) fn blast(w: &mut World, slot: usize, rule: Rule) {
    let owner = w.players[slot];
    let center = &w.fighter(owner).body;
    let (x, y) = (center.x, center.y);
    let (class, damage, base, scaling, kind) = match rule {
        Rule::TrickShot => (w.lit(Rule::TrickShot.key()), 35.0, 2500.0, 8.0, super::TRICK),
        Rule::Overload => (crate::name!("Chaos_Overload"), 30.0, 2500.0, 8.0, OVERLOAD),
        Rule::ComboBreaker => (crate::name!("Chaos_ComboBreaker"), 25.0, 2200.0, 4.0, BREAKER),
        _ => unreachable!("only the three shockwaves"),
    };
    cue(w, slot, kind, x, y);
    let packet = HitPacket {
        damage: Some(damage),
        base_knock_back: Some(base),
        knock_back_scaling: Some(scaling),
        hit_reaction: Some(DataEnum::Value(2)),
        hit_pause_time: Some(0.1),
        hit_stun_mult: Some(0.5),
        ignore_facing: Some(true),
        attack_id: Some(0),
        play_on_hit_effects: Some(true),
        additive_kb_mode: Some(DataEnum::Value(0)),
        kb_scaling_starting_dmg: Some(0.0),
        armor_pierce: Some(true),
        kbi_multiplier: Some(1.0),
        ..HitPacket::default()
    };
    for i in 0..w.players.len() {
        let f = w.players[i];
        if pair(w, owner, f).is_none() || phases::no_hit_by(w, owner, f) || invulnerable(w, f) {
            continue;
        }
        let b = &w.fighter(f).body;
        let at = V2 { x: b.x, y: b.y };
        let (dx, dy) = (b.x - x, b.y - y);
        let d = (dx * dx + dy * dy).sqrt();
        if d > RADIUS {
            continue;
        }
        let dir = if d > 1.0 { V2 { x: dx / d, y: dy / d + LIFT } } else { V2 { x: 0.0, y: 1.0 } };
        // A level hit records no fighter damage, so the blast cannot charge either rule. Give its owner
        // the ring-out and the damage that made it past grey health without another damage record.
        let before = w.fighter(f).stats.damage;
        if hits::apply_level_hit(w, ActorRef::Fighter(owner), class, f, &packet, at, dir, &[]) {
            hit::set_most_recent_attacker(w, f, owner);
            hit::trace_attacker_off_ledge(w, f);
            let dealt = w.fighter(f).stats.damage - before;
            if dealt > 0.0 {
                w.fighter_mut(owner).stats.damage_dealt += dealt;
            }
        }
    }
}
