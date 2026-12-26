//! Melee captures use the regular stun, struggle, grapple and release code.
//! A carry can add grounded follow-ups and a collision window after release.
mod source;
#[cfg(test)]
mod tests;

pub(super) use source::{Capture, install, notify};

use crate::{
    Real, State, World,
    chars::CharState,
    combat::{
        BuffClass,
        holds::{HoldHit, end_hold_buff},
        phases::hit_set_add,
    },
    consts::DT,
    events::NotifyRef,
    fighter::{
        FighterId, active_montage_name, actor_y, anim, cap_radius, capsule_half, control::attack_begin,
        match_side::notify_props,
    },
    math::{max, min, ue::size2d},
    names::{Name, Names},
    registry::{
        Condition, NotifyHandler, Registry, RegistryError,
        props::{flag, num, obj},
    },
    world::pawns::match_fighters_iter,
};
use mvs_data::{CharData, Props, Value};

const CAPTURE: &str = "@capture";
const CARRY: &str = "@carry";
pub(super) const SLOW: &str = "@carry_slow";

pub(super) fn local(name: &str) -> bool {
    matches!(name.strip_prefix("@hold:").map(str::as_bytes), Some([b'0'..=b'7']))
}

fn owner(name: &str) -> Option<&str> {
    let (key, slot) = name.strip_prefix("@status.")?.rsplit_once(".#hold:")?;
    (matches!(slot.as_bytes(), [b'0'..=b'7']) && mvs_data::is_package_key(key)).then_some(key)
}

pub(crate) fn is_hold(w: &World, class: Name) -> bool {
    owner(w.names.str(class)).is_some()
}

fn row(w: &World, f: FighterId, class: Name) -> Option<&Props> {
    let d = w.char_data(f);
    let name = w.names.str(class);
    if owner(name)? != d.key {
        return None;
    }
    d.fighter.buffs.as_ref()?.get(name)
}

fn held(w: &World, f: FighterId, v: FighterId) -> Option<Name> {
    let h = w.fighter(v).holds.hold.as_ref()?;
    let BuffClass::Data(class) = h.cls else { return None };
    (h.by == f && is_hold(w, class)).then_some(class)
}

pub(crate) fn spares(w: &World, f: FighterId, v: FighterId) -> bool {
    held(w, f, v).is_some()
}

/// Limit the grant itself. An additional enemy in the same hit still takes
/// the frame's ordinary damage. All single-target holds share one slot.
pub(crate) fn blocked(w: &World, v: FighterId, class: Name, duration: Real, by: Option<FighterId>) -> bool {
    let local = is_hold(w, class);
    if super::rescue::pulling(w, v) && (local || crate::combat::holds::is_hold(class)) {
        return true;
    }
    if !local {
        return false;
    }
    let Some(f) = by else { return true };
    let Some(p) = row(w, f, class) else { return true };
    if !(0.05..=10.).contains(&duration)
        || w.fighter(v).holds.hold.is_some()
        || f == v
        || w.fighter(f).team.team == w.fighter(v).team.team
        || w.fighter(f).holds.hold.is_some()
    {
        return true;
    }
    !flag(p, "@multiple")
        && w.fighter(f)
            .holds
            .hold_victims
            .iter()
            .any(|&other| held(w, f, other).and_then(|c| row(w, f, c)).is_some_and(|r| !flag(r, "@multiple")))
}

/// Some ground attacks drive their socket through the stage. Use the same
/// bottom limit on the attach point and on the origin of the release sweep.
pub(crate) fn floor(w: &World, class: BuffClass, f: FighterId, v: FighterId, y: Real) -> Real {
    let BuffClass::Data(id) = class else { return y };
    let Some(gap) = row(w, f, id).and_then(|r| num(r, "@floor_gap")) else { return y };
    max(y, actor_y(w, f) - capsule_half(w, f) + capsule_half(w, v) + gap)
}

#[derive(State, Debug, Default)]
pub(crate) struct CarryState {
    full: bool,
    facing: Real,
    paused: u16,
    flight: Option<Thrown>,
}

#[derive(State, Debug)]
struct Thrown {
    victim: FighterId,
    class: Name,
    age: Real,
    total: Real,
    bounced: Real,
    air: bool,
    hit: Vec<FighterId>,
}

fn state(w: &World, f: FighterId) -> Option<&CarryState> {
    let CharState::Package(v) = &w.fighter(f).cs else { return None };
    v.capture.as_deref()
}

fn state_mut(w: &mut World, f: FighterId) -> Option<&mut CarryState> {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return None };
    Some(v.capture.get_or_insert_with(Default::default))
}

pub(super) fn reset(w: &mut World, f: FighterId) {
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs {
        v.capture = None;
    }
}

fn carry(w: &World, f: FighterId) -> Option<Name> {
    let p = w.char_data(f).fighter.pawn.get(CARRY)?.as_obj()?;
    w.names.get(p.get("class")?.as_str()?)
}

fn holding(w: &World, f: FighterId) -> bool {
    let class = carry(w, f);
    w.fighter(f).holds.hold_victims.iter().any(|&v| held(w, f, v).is_some_and(|c| class.is_none_or(|id| id == c)))
}

/// The rescue owns movement from this point. Use the normal hold end so
/// the holder loses its victim and the victim leaves the grapple. Discard
/// any pending release hit from that grip, including one queued by its end.
pub(super) fn rescued(w: &mut World, v: FighterId) {
    crate::package::script::links::interrupt(w, v);
    if let Some(by) = w.fighter(v).holds.hold.as_ref().map(|h| h.by) {
        end_hold_buff(w, v);
        w.fighter_mut(by).holds.hold_hits.retain(|hit| hit.vic != v);
    }
    // A released occupant can still be carrying a flight hitbox. It must
    // not follow the pull, or hide the beneficiary after the pull ends.
    for i in 0..w.players.len() {
        let f = w.players[i];
        let holder = w.fighter_mut(f);
        if let CharState::Package(p) = &mut holder.cs
            && let Some(s) = &mut p.capture
            && s.flight.take_if(|t| t.victim == v).is_some()
        {
            holder.holds.hold_hits.retain(|hit| hit.vic != v);
        }
    }
}

/// Target of a package's carried-part pose, while the target remains in flight.
pub fn thrown(w: &World, f: FighterId) -> Option<FighterId> {
    let t = state(w, f)?.flight.as_ref()?;
    (Some(t.class) == carry(w, f) && w.fighters.get(t.victim).is_some()).then_some(t.victim)
}

/// Whole-view hiding. Check the holder's rules even for roster victims.
pub fn hidden(w: &World, f: FighterId) -> bool {
    super::rescue::hidden(w, f)
        || w.fighter(f)
            .holds
            .hold
            .as_ref()
            .is_some_and(|h| matches!(h.cls, BuffClass::Data(c) if is_hold(w,c) && carry(w,h.by) == Some(c)))
        || match_fighters_iter(w).any(|by| thrown(w, by) == Some(f))
}

pub(super) fn installed(d: &CharData) -> bool {
    d.fighter.pawn.contains_key(CAPTURE)
}

pub(super) fn bind(names: &mut Names, d: &CharData) {
    if !installed(d) {
        return;
    }
    let key = names.intern(&d.key);
    let id = names.intern("@holding");
    names.conditions.insert((key, id), Condition::Fn(|w, f| holding(w, f)));
    // A mirrored grip may use the other side's name at the delayed attach.
    for s in &d.boxes.shapes {
        if let Some(socket) = s.name.strip_prefix("socket:") {
            names.intern(socket);
        }
    }
}

fn victims(w: &World, f: FighterId) -> Vec<(FighterId, Name)> {
    w.fighter(f).holds.hold_victims.iter().filter_map(|&v| Some((v, held(w, f, v)?))).collect()
}

fn release(w: &mut World, f: FighterId, v: FighterId) {
    let id = w.fighter(v).id;
    let active: Vec<_> = w.fighter(f).montages.active_hits.keys().copied().collect();
    for key in active {
        hit_set_add(w, f, key, id);
    }
    end_hold_buff(w, v);
}

fn strike(w: &mut World, f: FighterId, n: NotifyRef) {
    let p = notify_props(w, f, n);
    let Some(hit) = obj(p, "Hit").cloned() else { return };
    let drop = flag(p, "Release");
    for (v, class) in victims(w, f) {
        if drop {
            let launch = row(w, f, class).is_some_and(|r| r.contains_key("@flight"));
            release(w, f, v);
            let bounced = w.fighter(v).hit.prev_bounce_time;
            if launch && let Some(s) = state_mut(w, f) {
                // All occupants take the release hit. The final occupant in
                // attachment order carries the single flight hitbox.
                s.flight = Some(Thrown { victim: v, class, bounced, age: 0., total: 0., air: false, hit: Vec::new() });
            }
        }
        w.fighter_mut(f).holds.hold_hits.push(HoldHit { vic: v, p: hit.clone() });
    }
}

fn drop_all(w: &mut World, f: FighterId, _: NotifyRef) {
    for (v, _) in victims(w, f) {
        release(w, f, v);
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    for (name, instant) in [("@held_hit", strike as fn(&mut World, FighterId, NotifyRef)), ("@release", drop_all)] {
        r.notifies.enter(name, NotifyHandler { instant: Some(instant), ..Default::default() })?;
    }
    Ok(())
}

impl Thrown {
    fn open(&mut self, p: &Props, stun: Real, floor: bool, damage: Real, bounced: Real) -> bool {
        self.age += DT;
        if self.total == 0. && stun > 0. {
            self.total = stun * DT;
            self.age = 0.;
        }
        self.air |= !floor;
        let lo = num(p, "minimum").expect("checked minimum");
        let hi = num(p, "maximum").expect("checked maximum");
        let at = num(p, "damage").expect("checked damage");
        let share = lo + (hi - lo) * min(max(damage / at, 0.), 1.);
        (self.total > 0. && (stun <= 0. || self.total - stun * DT >= self.total * share))
            || (self.air && floor)
            || self.bounced != bounced
            || (self.total == 0. && self.age > 0.5)
    }
}

fn flight(w: &mut World, f: FighterId) {
    if state(w, f).is_none_or(|s| s.flight.is_none()) {
        return;
    }
    let Some(mut t) = state_mut(w, f).and_then(|s| s.flight.take()) else { return };
    let v = t.victim;
    let Some(x) = w.fighters.get(v) else { return };
    let Some(p) = row(w, f, t.class).and_then(|p| obj(p, "@flight")) else { return };
    if x.life.dead != 0. || t.open(p, x.hit.hitstun, x.body.on_floor, x.stats.damage, x.hit.prev_bounce_time) {
        return;
    }
    let radius = num(p, "radius").expect("checked radius");
    let hit = obj(p, "hit").expect("checked hit");
    let mut hits = Vec::new();
    for o in match_fighters_iter(w) {
        let other = w.fighter(o);
        if o == v || o == f || other.life.dead != 0. || other.team.team == w.fighter(f).team.team || t.hit.contains(&o)
        {
            continue;
        }
        let delta = [other.body.x - x.body.x, actor_y(w, o) - actor_y(w, v)];
        if size2d(delta) <= radius + cap_radius(w, o) {
            t.hit.push(o);
            hits.push(HoldHit { vic: o, p: hit.clone() });
        }
    }
    w.fighter_mut(f).holds.hold_hits.extend(hits);
    if let Some(s) = state_mut(w, f) {
        s.flight = Some(t);
    }
}

fn play(w: &mut World, f: FighterId, m: Name) {
    attack_begin(w, f, true);
    anim::start_montage(w, f, m, &mvs_anim::montage::PROXY_BRANCH_ATTACK, None);
}

fn includes(w: &World, names: &Value, active: Option<Name>) -> bool {
    active.is_some_and(|m| names.as_arr().is_some_and(|a| a.iter().any(|s| s.as_str() == Some(w.names.str(m)))))
}

// Pause the grant and reset struggle progress. The fighter's separate
// buff_stun timer still counts down and can release a bound victim.
fn pause(w: &mut World, v: FighterId, c: Name) {
    let x = &mut w.fighter_mut(v).buffs;
    if x.buff_stun_age > 0. {
        x.buff_stun_age -= 1.;
    }
    if let Some(s) = &mut x.struggle {
        s.count = 0.;
    }
    for b in &mut x.buffs {
        if b.cls == c && b.frames > 0. {
            b.frames += 1.;
        }
    }
}

pub(super) fn tick(w: &mut World, f: FighterId) {
    if !installed(w.char_data(f)) {
        return;
    }
    let active = active_montage_name(w, f);
    let data = w.data.clone();
    let carry = data.chars[w.names.str(w.fighter(f).ch)].fighter.pawn.get(CARRY).and_then(Value::as_obj);
    // Pause only a finite number of ticks across an uninterrupted carry,
    // including across exits from and re-entry into a protected swing.
    let paused =
        carry.is_some_and(|p| includes(w, &p["pause_in"], active)) && state(w, f).is_none_or(|s| s.paused < 600);
    let mut full = false;
    for (v, c) in victims(w, f) {
        let Some(p) = row(w, f, c) else { continue };
        if !includes(w, &p["@allowed"], active) {
            end_hold_buff(w, v);
        } else if carry.is_some_and(|p| p["class"].as_str() == Some(w.names.str(c))) {
            full = true;
            if paused {
                pause(w, v, c)
            }
        }
    }
    flight(w, f);
    let Some(p) = carry else { return };
    let face = w.fighter(f).body.facing_dir;
    let Some(s) = state_mut(w, f) else { return };
    let was = s.full;
    s.full = full;
    if !full {
        s.paused = 0;
    } else if paused {
        s.paused += 1;
    }
    let get = |key: &str| p[key].as_str().and_then(|n| w.names.get(n));
    let entry = get("enter");
    let turn = get("turn");
    let started = w
        .fighter(f)
        .montages
        .montage
        .as_ref()
        .is_some_and(|m| Some(m.montage.name) == entry && m.pos >= p["after"].as_f64().expect("checked loop time"));
    if !full && (was || started) && (active == entry || active == turn || includes(w, &p["continue_in"], active)) {
        if w.fighter(f).body.on_floor
            && let Some(exit) = get("exit")
        {
            play(w, f, exit);
        } else {
            anim::stop_anim_montage(w, f);
        }
        return;
    }
    let Some(s) = state_mut(w, f) else { return };
    let turned = s.facing != 0. && s.facing != face;
    s.facing = face;
    if full
        && turned
        && (started || active == turn)
        && w.fighter(f).body.on_floor
        && let Some(turn) = turn
    {
        play(w, f, turn);
    }
}
