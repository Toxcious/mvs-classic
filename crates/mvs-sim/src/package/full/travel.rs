//! Timed motion on a fighter montage. Each control has one active value.
//! A new window replaces it and either end closes it. Gravity alone
//! keeps its source so neighboring changes of scale stay continuous.
//! Other fighters still use the ordinary movement and pause handlers.
mod controls;
mod source;
#[cfg(test)]
mod tests;

pub(crate) use source::has_guard;
pub(super) use source::{Travel, check, install};

use crate::{
    Real, State, World,
    chars::CharState,
    events::NotifyRef,
    fighter::{self, FighterId, anim::start_montage, control::attack_begin},
    math::{max, min},
    names::Name,
    registry::{
        NotifyHandler, Registry, RegistryError,
        props::{flag, num},
    },
};
use controls::{Clamp, Gravity, Stride};
use mvs_anim::montage::PROXY_BRANCH_ATTACK;
use mvs_data::{Props, Value};

const KEY: &str = "@travel";

#[derive(State, Debug)]
pub(in crate::package) struct Windows {
    air: Real,
    margin: Option<Real>,
    guarded: Vec<Name>,
    hide: bool,
    active: Active,
}

#[derive(State, Debug, Default)]
struct Active {
    stride: Option<Stride>,
    gravity: Option<Gravity>,
    clamp: Option<Clamp>,
    through_hit: bool,
    landing: Option<Name>,
}

pub(super) fn initial(w: &World, f: FighterId) -> Option<Box<Windows>> {
    let p = w.char_data(f).fighter.pawn.get(KEY)?.as_obj()?;
    let guarded = p["guarded"].as_arr()?.iter().map(|s| w.lit(s.as_str().expect("checked guard"))).collect();
    Some(Box::new(Windows {
        air: num(p, "air_speed").unwrap_or(1.),
        margin: num(p, "blast_margin"),
        guarded,
        hide: flag(p, "hide_while_invulnerable"),
        active: Active::default(),
    }))
}

fn state(w: &World, f: FighterId) -> Option<&Windows> {
    let CharState::Package(v) = &w.fighter(f).cs else { return None };
    v.travel.as_deref()
}

fn active(w: &mut World, f: FighterId) -> Option<&mut Active> {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return None };
    Some(&mut v.travel.as_deref_mut()?.active)
}

pub(in crate::package) fn reset(w: &mut World, f: FighterId) {
    if let Some(a) = active(w, f) {
        *a = Active::default();
    }
}

pub(crate) fn air_speed(w: &World, f: FighterId) -> Real {
    state(w, f).map_or(1., |s| s.air)
}

pub(crate) fn through_hit(w: &World, f: FighterId) -> bool {
    state(w, f).is_some_and(|s| s.active.through_hit)
}

fn guarded(w: &World, f: FighterId, s: &Windows) -> bool {
    !s.guarded.is_empty() && fighter::active_montage_name(w, f).is_some_and(|m| s.guarded.contains(&m))
}

pub(crate) fn hidden(w: &World, f: FighterId) -> bool {
    state(w, f).is_some_and(|s| s.hide && guarded(w, f, s) && fighter::invulnerable(w, f))
}

fn limit(x: Real, lo: Real, hi: Real, margin: Real) -> Real {
    if hi - lo < 2. * margin { (lo + hi) * 0.5 } else { min(max(lo + margin, x), hi - margin) }
}

pub(crate) fn inside(w: &World, f: FighterId, x: Real, y: Real) -> bool {
    let Some(m) = state(w, f).and_then(|s| s.margin) else { return false };
    let b = w.stage.blast;
    x >= b.left + m && x <= b.right - m && y >= b.bottom + m && y <= b.top - m
}

fn guard(w: &mut World, f: FighterId, margin: Real) {
    let (x, y) = (w.fighter(f).body.x, fighter::actor_y(w, f));
    if inside(w, f, x, y) {
        return;
    }
    let b = w.stage.blast;
    let tx = limit(x, b.left, b.right, margin);
    let ty = limit(y, b.bottom, b.top, margin);
    let body = &mut w.fighter_mut(f).body;
    body.vx = 0.;
    body.vy = 0.;
    fighter::moves::teleport_move(w, f, tx, ty);
}

pub(crate) fn cancel(w: &mut World, f: FighterId) {
    if let Some(a) = active(w, f) {
        if let Some(v) = &mut a.stride {
            v.cancel();
        }
        controls::clear_push(w, f);
    }
}

pub(super) fn tick(w: &mut World, f: FighterId) {
    let Some(s) = state(w, f) else { return };
    let (stride, gravity, clamp) = (s.active.stride, s.active.gravity, s.active.clamp);
    let margin = s.margin.filter(|_| guarded(w, f, s));
    if let Some(v) = stride {
        v.step(w, f);
    }
    if let Some(g) = gravity {
        g.apply(w, f);
    }
    if let Some(c) = clamp {
        c.apply(w, f);
    }
    if let Some(m) = margin {
        guard(w, f, m);
    }
}

pub(super) fn land(w: &mut World, f: FighterId) {
    landing(w, f, false);
}

// An end closes the window even in the air. Consume it before starting
// the attack. Its callbacks can close this montage or open a new window.
fn landing(w: &mut World, f: FighterId, closing: bool) {
    let ready = w.fighter(f).body.on_floor && w.fighter(f).life.dead == 0.;
    if !closing && !ready {
        return;
    }
    let Some(target) = active(w, f).and_then(|a| a.landing.take()) else { return };
    if ready {
        attack_begin(w, f, true);
        start_montage(w, f, target, &PROXY_BRANCH_ATTACK, None);
    }
}

// A borrowed montage may use an index from another fighter. Never infer
// movement or a follow-up attack from a peer's class data.
fn notify(w: &World, f: FighterId, n: NotifyRef) -> Option<&mvs_data::fighter::Notify> {
    state(w, f)?;
    let m = w.char_data(f).fighter.montages.get(w.names.str(n.montage))?;
    m.notifies.get(n.index as usize)
}

fn begin(w: &mut World, f: FighterId, n: NotifyRef, _idx: i32) {
    let Some(s) = notify(w, f, n) else { return };
    let p = &s.p;
    match s.cls.as_str() {
        KEY => {
            let stride = Stride::new(w, f, p);
            if let Some(a) = active(w, f) {
                a.stride = Some(stride);
            }
        }
        "@gravity" => {
            let g = Gravity::new(n, p);
            if let Some(a) = active(w, f) {
                a.gravity = Some(g);
                g.apply(w, f);
            }
        }
        "@clamp" => {
            let c = Clamp::new(p);
            if let Some(a) = active(w, f) {
                a.clamp = Some(c);
                c.apply(w, f);
            }
        }
        "@on_land" => {
            let target = p.get("Montage").and_then(Value::as_str).and_then(|key| w.names.get(key));
            if let Some(a) = active(w, f) {
                a.landing = target;
            }
        }
        "@through_hit" => {
            if let Some(a) = active(w, f) {
                a.through_hit = true;
            }
        }
        _ => {}
    }
}

fn end(w: &mut World, f: FighterId, n: NotifyRef, _idx: i32) {
    let Some(s) = notify(w, f, n) else { return };
    match s.cls.as_str() {
        KEY => {
            if let Some(v) = active(w, f).and_then(|a| a.stride.take()) {
                v.finish(w, f);
            }
        }
        "@gravity" => controls::release_gravity(w, f, n),
        "@clamp" => {
            if let Some(a) = active(w, f) {
                a.clamp = None;
            }
        }
        "@through_hit" => {
            if let Some(a) = active(w, f) {
                a.through_hit = false;
            }
        }
        "@on_land" => landing(w, f, true),
        _ => {}
    }
}

fn instant(w: &mut World, f: FighterId, n: NotifyRef) {
    if let Some(s) = notify(w, f, n).filter(|s| s.cls == "@clamp") {
        Clamp::new(&s.p).apply(w, f);
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    for class in [KEY, "@gravity", "@clamp", "@through_hit", "@on_land"] {
        let mut h = NotifyHandler { begin: Some(begin), end: Some(end), ..Default::default() };
        if class == "@clamp" {
            h.instant = Some(instant);
        }
        r.notifies.enter(class, h)?;
    }
    Ok(())
}
