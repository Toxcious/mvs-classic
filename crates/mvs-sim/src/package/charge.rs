//! A charge belongs to its cast, even when the montage re-enters its hold section.
//! The existing charge component holds the key, time, button and multipliers.
use super::{FighterId, Hold, Link, Mark, Move, Notify, Props, Value, World, button, row, timed};
use crate::{
    events::NotifyRef,
    fighter::{anim, control},
};

pub(super) fn install(m: &Move, h: &Hold, links: &[Link]) -> Result<Notify, String> {
    let Some(i) = m.sections.iter().position(|s| s.name == h.section) else {
        return Err(format!("hold.section unknown {}", h.section));
    };
    let section = &m.sections[i];
    if h.release == h.section || !links.iter().any(|s| s.name == h.release) {
        return Err(format!("hold.release {} expected another section", h.release));
    }
    let end = m.sections.get(i + 1).map_or(Mark::Frame(m.frames), |s| s.at);
    let duration =
        h.ticks.or(section.loop_ticks).map_or(end.position() - section.at.position(), |n| f64::from(n) / 60.);
    if duration <= 0. {
        return Err("hold.ticks 0 expected positive duration".into());
    }
    // Keep subsequent products inside the finite range even with maximal hit values and buffs.
    for (k, v) in [("damage", h.damage), ("knockback", h.knockback)] {
        if !v.is_finite() || v.abs() > 1_000_000. {
            return Err(format!("hold.{k} {v} multiplier exceeds arithmetic range"));
        }
    }
    let p: Props = [
        ("@hold".into(), Value::Str(h.section.clone())),
        ("@duration".into(), Value::Num(duration)),
        ("PressedButton".into(), row(&button(&m.button)?)),
        ("MontageSectionOveride".into(), Value::Str(h.release.clone())),
        ("MaxDamageMultiplier".into(), Value::Num(h.damage)),
        ("MaxKnockBackMultiplier".into(), Value::Num(h.knockback)),
    ]
    .into();
    Ok(timed("AnimNotify_ChargingAttack_C", [section.at.at(m.frames), end.at(m.frames)], p))
}

pub(crate) fn begin(w: &mut World, f: FighterId, n: NotifyRef, idx: i32, p: &Props) {
    let fi = w.fighter(f);
    if fi.charge.charge_notify == idx && !fi.charge.charge_released {
        return;
    }
    let button = if p["PressedButton"].as_f64() == Some(0.) {
        crate::input::AttackBtn::Attack
    } else {
        crate::input::AttackBtn::Special
    };
    let fi = w.fighter_mut(f);
    fi.branching.charge_btn = Some(anim::ChargeBtn::Attack(button));
    let c = &mut fi.charge;
    c.charge_notify = idx;
    c.charge_released = false;
    c.charge_start_time = fi.clock.time;
    c.charge_total_time = Some(
        crate::math::narrow(p["@duration"].as_f64().expect("compiled duration"))
            * c.charge_attack_multiplier.unwrap_or(1.),
    );
    control::update_charge_values(w, f, n);
    if control::charge_held(w, f) == Some(false) {
        control::release_charge(w, f, None);
    }
}

fn current(w: &World, f: FighterId) -> Option<NotifyRef> {
    let fi = w.fighter(f);
    let s = fi.montages.montage.as_ref().filter(|s| !s.ended && !s.terminated)?;
    let index = u32::try_from(fi.charge.charge_notify).ok()?;
    let montage = s.montage.name;
    anim::montage_data(w, f, montage)?.notifies.get(index as usize)?.p.get("@hold")?;
    Some(NotifyRef { montage, index })
}

pub(crate) fn charged(w: &World, f: FighterId) -> bool {
    let c = &w.fighter(f).charge;
    c.charge_released && c.charge_pct >= 1. && current(w, f).is_some()
}

/// Hits during the hold see only the amount earned on this fighter tick.
pub(crate) fn update(w: &mut World, f: FighterId) {
    if !w.fighter(f).charge.charge_released
        && let Some(n) = current(w, f)
    {
        control::update_charge_values(w, f, n);
    }
}

pub(crate) fn finish(w: &mut World, f: FighterId) {
    let Some(n) = current(w, f) else { return };
    let fi = w.fighter(f);
    if fi.charge.charge_released {
        return;
    }
    let s = fi.montages.montage.as_ref().expect("owner");
    let md = anim::montage_data(w, f, n.montage).expect("owner data");
    let held = md.notifies[n.index as usize].p["@hold"].as_str();
    if held != Some(md.sections[s.section_index_at(md, s.pos)].name.as_str()) {
        // Unlike a button release, expiry occurs after advancing through this tick.
        // Account for that last interval before the next section's hit.
        let start = fi.charge.charge_start_time;
        w.fighter_mut(f).charge.charge_start_time = start - crate::consts::DT;
        control::update_charge_values(w, f, n);
        let c = &mut w.fighter_mut(f).charge;
        c.charge_start_time = start;
        c.charge_released = true;
    }
}

pub(crate) fn clear(w: &mut World, f: FighterId) {
    let fi = w.fighter_mut(f);
    fi.branching.charge_btn = None;
    let c = &mut fi.charge;
    c.charge_released = false;
    c.charge_timer = None;
    c.charge_total_time = None;
    c.charge_mult = 1.;
    c.charge_dmg_mult = 1.;
    c.charge_buff_mult = 1.;
    c.charge_pct = 0.;
    c.total_charged_time = 0.;
}
