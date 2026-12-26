//! A charge belongs to its cast, even when the montage re-enters its hold section.
//! The existing charge component holds the key, time, button and multipliers.
use super::{FighterId, Hold, Link, Mark, Move, Notify, Props, Value, World, button, row, timed};
use crate::{
    events::NotifyRef,
    fighter::{anim, control},
};

pub(super) fn install(m: &Move, h: &Hold, links: &[Link], d: &mvs_data::CharData) -> Result<Notify, String> {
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
    let mut p: Props = [
        ("@hold".into(), Value::Str(h.section.clone())),
        ("@duration".into(), Value::Num(duration)),
        ("PressedButton".into(), row(&button(&m.button)?)),
        ("MontageSectionOveride".into(), Value::Str(h.release.clone())),
        ("MaxDamageMultiplier".into(), Value::Num(h.damage)),
        ("MaxKnockBackMultiplier".into(), Value::Num(h.knockback)),
    ]
    .into();
    // MoveCommand floors this scale at one. Reject a setting that would silently do nothing.
    if !(1.0..=1_000_000.).contains(&h.movement) {
        return Err(format!("hold.movement {} expected 1..1000000", h.movement));
    }
    if h.movement != 1. {
        p.insert("MaxMovementMultiplier".into(), Value::Num(h.movement));
    }
    if let Some([steps, degrees]) = h.steering {
        if h.aim.is_none() || steps == 0 || steps > degrees || degrees > 180 {
            return Err("hold.steering needs aim and 1 <= steps <= degrees <= 180".into());
        }
        p.insert("@steps".into(), Value::Num(f64::from(steps)));
        p.insert("@arc".into(), Value::Num(f64::from(degrees)));
    }
    if let Some(name) = &h.aim {
        let field = crate::package::slots::find(d, name)?;
        if field["kind"].as_str() != Some("counter")
            || crate::package::slots::int(field, "min") > -180
            || crate::package::slots::int(field, "max") < 180
        {
            return Err("hold.aim needs a counter spanning -180 to 180 degrees".into());
        }
        p.insert("@aim_slot".into(), field["slot"].clone());
    }
    if let Some(name) = &h.save {
        let field = crate::package::slots::find(d, name)?;
        if !matches!(field["kind"].as_str(), Some("counter" | "meter"))
            || crate::package::slots::int(field, "min") != 0
            || crate::package::slots::int(field, "max") != 100
        {
            return Err("hold.save requires a counter or meter with bounds 0..100".into());
        }
        p.insert("slot".into(), field["slot"].clone());
    }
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
    if p.contains_key("@steps")
        && let crate::chars::CharState::Package(values) = &mut fi.cs
    {
        values[usize::try_from(crate::package::slots::int(p, "@aim_slot")).expect("aim slot")] = 0;
    }
    let c = &mut fi.charge;
    c.charge_notify = idx;
    c.charge_released = false;
    c.charge_start_time = fi.clock.time;
    c.charge_total_time = Some(
        crate::math::narrow(p["@duration"].as_f64().expect("compiled duration"))
            * c.charge_attack_multiplier.unwrap_or(1.),
    );
    if p.contains_key("slot")
        && let crate::chars::CharState::Package(values) = &fi.cs
    {
        let saved = crate::real(values[crate::package::slots::index(p)]);
        c.charge_start_time -= saved / 100. * c.charge_total_time.expect("hold duration");
    }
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

/// A delayed shot uses the direction held during the cast, even if the player
/// has let go of the stick during the release animation.
pub(crate) fn saved_angle(w: &World, f: FighterId) -> Option<crate::Real> {
    let n = current(w, f)?;
    let p = &control::notify_def(&w.data, w, f, n)?.p;
    let i = usize::try_from(crate::math::dbl::to_int32(p.get("@aim_slot")?.as_f64()?)).ok()?;
    let crate::chars::CharState::Package(values) = &w.fighter(f).cs else { return None };
    Some(crate::real(*values.get(i)?))
}

pub(crate) fn charged(w: &World, f: FighterId) -> bool {
    released_at(w, f, 1.)
}

pub(crate) fn released_at(w: &World, f: FighterId, minimum: crate::Real) -> bool {
    let c = &w.fighter(f).charge;
    c.charge_released && c.charge_pct >= minimum && current(w, f).is_some()
}

/// Hits during the hold see only the amount earned on this fighter tick.
pub(crate) fn update(w: &mut World, f: FighterId) {
    if !w.fighter(f).charge.charge_released
        && let Some(n) = current(w, f)
    {
        // The input advances one notch per montage tick. Release can update
        // damage again on this tick and must not also move the aim.
        if let Some(p) = control::notify_def(&w.data, w, f, n).map(|d| &d.p)
            && p.contains_key("@steps")
        {
            let steps = crate::package::slots::int(p, "@steps");
            let arc = crate::package::slots::int(p, "@arc");
            let slot = usize::try_from(crate::package::slots::int(p, "@aim_slot")).expect("aim slot");
            let me = w.fighter_mut(f);
            let y = me.controls.inp.y;
            if let crate::chars::CharState::Package(values) = &mut me.cs {
                let angle = values[slot].clamp(-arc, arc);
                let index = (angle.abs() * steps + arc / 2) / arc * angle.signum();
                let delta = if y > 0.3 {
                    1
                } else if y < -0.3 {
                    -1
                } else {
                    0
                };
                let next = (index + delta).clamp(-steps, steps);
                values[slot] = next.signum() * ((next.abs() * arc + steps / 2) / steps);
            }
        }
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
