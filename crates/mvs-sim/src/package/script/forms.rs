//! A temporary size and movement profile over the size manager's current value.
//! Every legal form encloses the base capsule, so forced exit only shrinks.
use super::{Binding, FighterId, Refusal, World, fighter, instance, state};
use crate::combat::buffs;

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Form {
    pub scale: f32,
    pub speed: f32,
    #[serde(default = "one")]
    pub gravity: f32,
    #[serde(default = "one")]
    pub air_control: f32,
    #[serde(default = "one")]
    pub jump: f32,
    pub hurt: Option<[i16; 4]>,
}

fn one() -> f32 {
    1.
}

impl Form {
    pub(super) fn validate(&self, jumps: [f64; 4]) -> Result<(), &'static str> {
        if self.hurt.is_some_and(|[_, _, radius, half]| radius <= 0 || half < radius) {
            return Err("hurt needs half height >= radius > 0");
        }
        let max = f64::from(u16::MAX);
        if !self.jump.is_finite()
            || self.jump < 0.
            || jumps.into_iter().any(|base| !(0.0..=max).contains(&(base * f64::from(self.jump))))
        {
            return Err("jump produces a velocity or height outside 0..65535");
        }
        if !(0.0..=max).contains(&f64::from(self.gravity * crate::consts::GRAVITY_SCALE)) {
            return Err("gravity produces a scale outside 0..65535");
        }
        if !(0.0..=max).contains(&f64::from(self.air_control * crate::consts::AIR_CONTROL)) {
            return Err("air_control produces a value outside 0..65535");
        }
        Ok(())
    }
}

pub(crate) fn hurt(w: &World, f: FighterId) -> Option<[i16; 4]> {
    current(w, f)?.hurt
}

pub(crate) fn jump(w: &World, f: FighterId, value: f32) -> f32 {
    current(w, f).map_or(value, |form| value * form.jump)
}

// A move can already request up to a million in either direction. Keep
// its effective setting inside the same bounds even after multiplication.
fn adjusted(value: f32, multiplier: f32) -> f32 {
    if multiplier == 1. {
        value
    } else {
        crate::math::max(-1_000_000., crate::math::min(value * multiplier, 1_000_000.))
    }
}

pub(crate) fn gravity(w: &World, f: FighterId, value: f32) -> f32 {
    current(w, f).map_or(value, |form| adjusted(value, form.gravity))
}

pub(crate) fn air_control(w: &World, f: FighterId, value: f32) -> f32 {
    current(w, f).map_or(value, |form| adjusted(value, form.air_control))
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Meter {
    pub word: u32,
    pub max: i32,
}

/// Read only from the displayed world, including a rewind snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub value: i32,
    pub max: i32,
    pub form: u32,
    pub remaining: u16,
    pub duration: u16,
}

pub fn display(w: &World, f: FighterId) -> Option<Display> {
    let s = instance(w, f)?;
    let meter = s.binding.meter?;
    if s.disabled {
        return None;
    }
    Some(Display {
        value: s.words[meter.word as usize].clamp(0, meter.max),
        max: meter.max,
        form: s.form,
        remaining: s.left,
        duration: s.duration,
    })
}

fn current(w: &World, f: FighterId) -> Option<Form> {
    let s = instance(w, f)?;
    s.binding.forms.get(s.form.checked_sub(1)? as usize).copied()
}

pub(crate) fn speed(w: &World, f: FighterId) -> f32 {
    current(w, f).map_or(1., |form| form.speed)
}

pub(crate) fn scale(w: &World, f: FighterId) -> f32 {
    current(w, f).map_or(1., |form| form.scale)
}

fn set(w: &mut World, f: FighterId, form: u32, ticks: u16) {
    let base = buffs::size_manager_scale(w, f);
    let s = state(w, f);
    s.form = form;
    s.left = ticks;
    s.duration = ticks;
    buffs::set_size_scale_to(w, f, base);
}

pub(super) fn transform(w: &mut World, f: FighterId, binding: &Binding, form: u32, ticks: u16) -> Result<(), Refusal> {
    if form as usize > binding.forms.len() {
        return Err(Refusal::Invalid);
    }
    if fighter::mode(w, f) != fighter::tick::FrameMode::Normal
        || fighter::in_hitstun(w, f)
        || fighter::has_attack_inst(w, f)
        || w.fighter(f).capsule.cmc_crouched
        || w.fighter(f).body.actor_scale.is_some()
        || !fighter::moves::attack_enabled(w, f)
    {
        return Err(Refusal::Busy("form unavailable"));
    }
    // Test the same grounded height, platform filters and stage contacts
    // as movement. Never spend the staged draw or emit a scale event on refusal.
    let mut trial = w.clone();
    set(&mut trial, f, form, ticks);
    let position = |w: &World| (w.fighter(f).body.x, w.fighter(f).body.y);
    let proposed = position(&trial);
    fighter::moves::depenetrate(&mut trial, f);
    if position(&trial) != proposed {
        return Err(Refusal::Busy("no clearance for form"));
    }
    *w = trial;
    Ok(())
}

pub(crate) fn revert(w: &mut World, f: FighterId) {
    if current(w, f).is_none() {
        return;
    }
    if fighter::has_attack_inst(w, f) {
        fighter::anim::stop_montage(w, f, Some(0.), None);
    }
    set(w, f, 0, 0);
}

/// Local ticks, including hit pause. Expiry is independent of guest fuel.
pub(crate) fn advance(w: &mut World, f: FighterId) {
    super::signals::drain(w, f);
    if current(w, f).is_some() {
        let s = state(w, f);
        s.left -= 1;
        if s.left == 0 {
            revert(w, f);
        }
    }
}
