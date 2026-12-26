//! One live constraint per owner. The reverse lookup scans the bounded player
//! list, so no reference or allocation is added to a beta fighter.
use super::{FighterId, Refusal, State, World, fighter, instance, state};
use crate::{
    combat::{hits, holds, phases},
    fighter::{PlatformRef, body},
    math::{self, ue::dist2d},
    world::spawn_spot::fighter_teleport_to,
};
use mvs_script::Link;

#[derive(Debug, Copy, State)]
pub(super) struct Active {
    left: u16,
    action: Action,
}

#[derive(Debug, Copy, State)]
enum Action {
    Reel { platform: PlatformRef, local: [f32; 2], speed: f32 },
    Pull { target: FighterId, speed: f32 },
    Hold { target: FighterId, offset: [f32; 2] },
    Ride { target: FighterId, offset: [f32; 2] },
}

fn active(w: &World, f: FighterId) -> Option<Active> {
    instance(w, f)?.link
}

fn target_of(link: Active) -> Option<FighterId> {
    match link.action {
        Action::Pull { target, .. } | Action::Hold { target, .. } | Action::Ride { target, .. } => Some(target),
        Action::Reel { .. } => None,
    }
}

pub(super) fn kind(w: &World, f: FighterId) -> i32 {
    match active(w, f).map(|a| a.action) {
        None => 0,
        Some(Action::Reel { .. }) => 1,
        Some(Action::Pull { .. }) => 2,
        Some(Action::Hold { .. }) => 3,
        Some(Action::Ride { .. }) => 6,
    }
}

pub(crate) fn held(w: &World, f: FighterId) -> bool {
    w.players.iter().any(|&a| matches!(active(w,a).map(|l| l.action), Some(Action::Hold { target, .. }) if target == f))
}

fn hand(w: &World, f: FighterId) -> [f32; 2] {
    let b = &w.fighter(f).body;
    [b.x + b.facing_dir * fighter::cap_radius(w, f), fighter::actor_y(w, f) + fighter::capsule_half(w, f) * 0.25]
}

// Distance from the hand to the outside of the target capsule.
fn gap(w: &World, f: FighterId, t: FighterId) -> f32 {
    let h = hand(w, f);
    let r = fighter::cap_radius(w, t);
    let extent = fighter::capsule_half(w, t) - r;
    let y = fighter::actor_y(w, t);
    dist2d(h, [w.fighter(t).body.x, math::max(y - extent, math::min(y + extent, h[1]))]) - r
}

pub(super) fn partner(w: &World, f: FighterId) -> Option<FighterId> {
    active(w, f).and_then(target_of)
}

pub(super) fn touching(w: &World, f: FighterId) -> bool {
    partner(w, f).is_some_and(|t| gap(w, f, t) <= 0.)
}

pub(super) fn nearest(w: &World, f: FighterId, reach: f32) -> Result<FighterId, Refusal> {
    let mut best = None;
    let mut limit = reach;
    for &t in &w.players {
        let v = w.fighter(t);
        if t == f || v.team.team == w.fighter(f).team.team || v.life.dead > 0. || hits::invulnerable(v) {
            continue;
        }
        let d = gap(w, f, t);
        if d < limit || (best.is_none() && d == limit) {
            best = Some(t);
            limit = d;
        }
    }
    best.ok_or(Refusal::Busy("no enemy in reach"))
}

// A swap reserves both participants for the rest of the controller pass.
pub(super) fn claimed(w: &World, f: FighterId) -> bool {
    w.players.iter().any(|&a| {
        instance(w, a)
            .is_some_and(|s| s.swapped.is_some_and(|t| a == f || t == f) || s.link.and_then(target_of) == Some(f))
    })
}

pub(super) fn available(w: &World, f: FighterId) -> bool {
    let v = w.fighter(f);
    v.life.dead == 0.
        && !super::clocks::held(w, f)
        && !v.buffs.grappled
        && !v.buffs.suspended
        && v.shapes.carried.is_none()
        && v.holds.hold.is_none()
        && v.holds.hold_victims.is_empty()
        && !body::no_collision(w, f)
        && !fighter::in_hitstun(w, f)
}

fn cast(w: &World, f: FighterId, delta: [f32; 2], speed: f32) -> Result<Action, Refusal> {
    let [x, y] = hand(w, f);
    let dx = delta[0] * w.fighter(f).body.facing_dir;
    let dy = delta[1];
    let ps = &w.fighter(f).platforms;
    let mut best = None;
    let mut limit = 2.;
    for platform in ps.stage_platforms.iter().copied().map(PlatformRef::Stage).chain(ps.platforms.iter().copied()) {
        let p = body::plat(w, platform);
        if p.dead || p.poly {
            continue;
        }
        let t = math::narrow(mvs_collision::sweep::sweep_box(&p.ground(), -x, y, -dx, dy, 3.));
        if t >= 0. && t < limit {
            best = Some(Action::Reel { platform, local: [x + t * dx - p.left, y + t * dy - p.top], speed });
            limit = t;
        }
    }
    best.ok_or(Refusal::Busy("no platform on cast"))
}

pub(super) fn position(w: &World, f: FighterId) -> [f32; 2] {
    [w.fighter(f).body.x, fighter::actor_y(w, f)]
}

// The native solver may offer a nearby escape. Exact placements reject it.
pub(super) fn place(w: &mut World, f: FighterId, [x, y]: [f32; 2]) -> bool {
    let old = [w.fighter(f).body.x, w.fighter(f).body.y];
    if !fighter_teleport_to(w, f, x, y) {
        return false;
    }
    if position(w, f) != [x, y] {
        let b = &mut w.fighter_mut(f).body;
        [b.x, b.y] = old;
        return false;
    }
    fighter::set_grounded(w, f, false);
    true
}

fn socket(w: &World, f: FighterId, offset: [f32; 2]) -> [f32; 2] {
    let [x, y] = hand(w, f);
    [x + offset[0] * w.fighter(f).body.facing_dir, y + offset[1]]
}

// Check the whole path as well as the destination. A change of offset or
// facing can otherwise move an attached fighter clear through a thin wall.
fn attach(w: &mut World, f: FighterId, [x, y]: [f32; 2]) -> bool {
    let [ax, ay] = position(w, f);
    let r = fighter::cap_radius(w, f);
    let h = fighter::capsule_half(w, f);
    // A standing capsule can start exactly touching the floor. Sweep back
    // from the destination so leaving that contact is legal.
    if body::floor_boxes(w, f).any(|(g, _)| {
        let start = mvs_collision::capsule::capsule_sweep(x, y, ax, ay, r, h, &g);
        start.is_some_and(|t| t < 1.) && !(ay >= math::narrow(g.top) + h - 0.1 && y >= ay)
    }) {
        return false;
    }
    let mut polys = Vec::new();
    fighter::traces::solids::fighter_polys(w, f, &mut polys);
    if polys.iter().any(|q| q.capsule_sweep(x, y, ax, ay, r, h).is_some_and(|t| t < 1.)) {
        return false;
    }
    place(w, f, [x, y])
}

fn seat(w: &mut World, rider: FighterId, carrier: FighterId, offset: [f32; 2]) -> bool {
    let [x, y] = position(w, carrier);
    let at = [x + w.fighter(carrier).body.facing_dir * offset[0], y + offset[1]];
    if !attach(w, rider, at) {
        return false;
    }
    // Avoid accumulating gravity against the constraint. A drop inherits
    // the carrier's velocity, with jump input still handled by the rider.
    let b = &w.fighter(carrier).body;
    velocity_to(w, rider, [b.vx, b.vy]);
    true
}

fn shift(w: &mut World, f: FighterId, selected: Option<[i32; 2]>, offset: [f32; 2]) -> Result<(), Refusal> {
    let Some(mut link) = active(w, f) else { return Err(Refusal::Busy("no attachment")) };
    let Some(t) = target_of(link) else { return Err(Refusal::Busy("no partner")) };
    let v = w.fighter(t);
    if selected != Some([v.id, v.stats.kos]) {
        return Err(Refusal::Busy("stale attachment"));
    }
    // Keep the original deadline and claim. The old offset stays in force
    // when the proposed placement is blocked.
    let slot = match &mut link.action {
        Action::Hold { offset: slot, .. } if attach(w, t, socket(w, f, offset)) => slot,
        Action::Ride { offset: slot, .. } if seat(w, f, t, offset) => slot,
        _ => return Err(Refusal::Busy("cannot shift attachment")),
    };
    *slot = offset;
    state(w, f).link = Some(link);
    Ok(())
}

pub(super) fn swap(w: &mut World, f: FighterId, t: FighterId) -> Result<(), Refusal> {
    // Exchange foot positions so differently sized fighters can trade
    // places on the same floor. Each keeps its own velocity.
    let mut a = position(w, f);
    let mut b = position(w, t);
    let dh = fighter::capsule_half(w, t) - fighter::capsule_half(w, f);
    a[1] += dh;
    b[1] -= dh;
    let mut trial = w.clone();
    if !place(&mut trial, f, b) || !place(&mut trial, t, a) {
        return Err(Refusal::Busy("swap destination blocked"));
    }
    for id in [f, t] {
        let body = &mut trial.fighter_mut(id).body;
        body.prev_x = body.x;
        body.prev_y = body.y;
    }
    state(&mut trial, f).swapped = Some(t);
    *w = trial;
    Ok(())
}

pub(super) fn apply(w: &mut World, f: FighterId, request: Link, selected: Option<[i32; 2]>) -> Result<(), Refusal> {
    let old = active(w, f);
    if matches!(request, Link::Drop) {
        if old.is_none() {
            return Err(Refusal::Busy("no link"));
        }
        clear(w, f);
        return Ok(());
    }
    if !available(w, f)
        || claimed(w, f)
        || fighter::mode(w, f) != fighter::tick::FrameMode::Normal
        || fighter::has_attack_inst(w, f)
    {
        return Err(Refusal::Busy("link unavailable"));
    }
    if let Link::Shift { offset } = request {
        return shift(w, f, selected, offset);
    }
    if let Link::Throw { velocity } = request {
        let Some(Action::Hold { target, .. }) = old.map(|a| a.action) else { return Err(Refusal::Busy("no hold")) };
        let face = w.fighter(f).body.facing_dir;
        clear(w, f);
        velocity_to(w, target, [face * velocity[0], velocity[1]]);
        return Ok(());
    }
    let pulling = old.and_then(target_of);
    if old.is_some() && !(kind(w, f) == 2 && matches!(request, Link::Grab { .. })) {
        return Err(Refusal::Busy("already linked"));
    }
    let link = match request {
        Link::Reel { speed, delta, ticks } => Active { left: ticks, action: cast(w, f, delta, speed)? },
        Link::Pull { reach, .. } | Link::Grab { reach, .. } | Link::Swap { reach } | Link::Ride { reach, .. } => {
            let riding = matches!(request, Link::Ride { .. });
            let target = if let Some([id, stock]) = selected {
                // Both the Lab and scored matches count a fighter's falls.
                // A stored hit must not follow that fighter into a new stock.
                let Some(t) = w.players.iter().copied().find(|&t| w.fighter(t).id == id) else {
                    return Err(Refusal::Busy("target absent"));
                };
                let v = w.fighter(t);
                if t == f
                    || v.stats.kos != stock
                    || (v.team.team == w.fighter(f).team.team) != riding
                    || pulling.is_some_and(|p| p != t)
                {
                    return Err(Refusal::Busy("stale or ineligible target"));
                }
                if gap(w, f, t) > reach {
                    return Err(Refusal::Busy("outside link reach"));
                }
                t
            } else {
                if riding {
                    return Err(Refusal::Busy("ride requires a teammate"));
                }
                match pulling {
                    Some(t) if gap(w, f, t) <= reach => t,
                    Some(_) => return Err(Refusal::Busy("outside grab reach")),
                    None => nearest(w, f, reach)?,
                }
            };
            if !available(w, target)
                || (!riding && hits::invulnerable(w.fighter(target)))
                || active(w, target).is_some()
                || (pulling.is_none() && claimed(w, target))
            {
                return Err(Refusal::Busy("target unavailable"));
            }
            match request {
                Link::Swap { .. } => return swap(w, f, target),
                Link::Pull { speed, ticks, .. } => Active { left: ticks, action: Action::Pull { target, speed } },
                Link::Ride { offset, ticks, .. } => {
                    if !seat(w, f, target, offset) {
                        return Err(Refusal::Busy("seat blocked"));
                    }
                    Active { left: ticks, action: Action::Ride { target, offset } }
                }
                Link::Grab { offset, ticks, .. } => {
                    let at = socket(w, f, offset);
                    if !place(w, target, at) {
                        return Err(Refusal::Busy("grip blocked"));
                    }
                    if fighter::has_attack_inst(w, target) {
                        fighter::anim::stop_montage(w, target, Some(0.), None);
                    }
                    holds::initiate_grapple(w, target);
                    Active { left: ticks, action: Action::Hold { target, offset } }
                }
                _ => unreachable!(),
            }
        }
        _ => unreachable!(),
    };
    state(w, f).link = Some(link);
    Ok(())
}

fn clear(w: &mut World, f: FighterId) {
    if let Some(Action::Hold { target, .. }) = state(w, f).link.take().map(|l| l.action) {
        let v = w.fighter(target);
        if v.buffs.grappled && v.holds.hold.is_none() {
            if v.hit.kb_mode || v.life.dead > 0. {
                let victim = w.fighter_mut(target);
                victim.buffs.grappled = false;
                victim.moves.move_none = false;
            } else {
                holds::remove_grapple(w, target);
            }
        }
    }
}

pub(crate) fn interrupt(w: &mut World, id: FighterId) {
    for i in 0..w.players.len() {
        let f = w.players[i];
        if active(w, f).is_some_and(|l| f == id || target_of(l) == Some(id)) {
            clear(w, f);
        }
    }
}

pub(crate) fn advance(w: &mut World, f: FighterId) {
    if instance(w, f).is_none() {
        return;
    }
    state(w, f).swapped = None;
    let Some(l) = active(w, f) else { return };
    if l.left <= 1
        || matches!(l.action, Action::Ride { target, .. } if !available(w, target)
            || w.fighter(target).team.team != w.fighter(f).team.team
            || super::control::pressed(w, f, super::Btn::Jump))
        || !available(w, f)
        || fighter::has_attack_inst(w, f)
        || target_of(l).is_some_and(|t| {
            let v = w.fighter(t);
            v.life.dead > 0.
                || fighter::in_hitstun(w, t)
                || v.holds.hold.is_some()
                || v.buffs.grappled != (kind(w, f) == 3)
        })
    {
        clear(w, f);
    } else {
        state(w, f).link.as_mut().expect("active").left -= 1;
    }
}

// Stage platform slots compact on removal. Detach before a slot can be
// reused and track the shifted survivors. Spawned actors carry arena ids.
pub(crate) fn removed(w: &mut World, spec: i32, index: Option<u32>) {
    for j in 0..w.players.len() {
        let f = w.players[j];
        let Some(mut l) = active(w, f) else { continue };
        let Action::Reel { platform, .. } = &mut l.action else { continue };
        match platform {
            PlatformRef::Runtime(k) if *k == spec => clear(w, f),
            PlatformRef::Stage(k) if Some(*k) == index => clear(w, f),
            PlatformRef::Stage(k) if index.is_some_and(|i| *k > i) => {
                *k -= 1;
                state(w, f).link = Some(l);
            }
            _ => {}
        }
    }
}

fn velocity_to(w: &mut World, f: FighterId, [x, y]: [f32; 2]) {
    fighter::set_grounded(w, f, false);
    let b = &mut w.fighter_mut(f).body;
    b.vx = x;
    b.vy = y;
}

pub(crate) fn drive(w: &mut World, f: FighterId) {
    if let Some(t) = instance(w, f).and_then(|s| s.swapped) {
        for id in [f, t] {
            phases::root_moved(w, id);
            crate::world::items::update_item_reach(w, Some(id));
        }
    }
    let Some(l) = active(w, f) else { return };
    let (id, from, to, speed) = match l.action {
        Action::Hold { .. } | Action::Ride { .. } => return,
        Action::Pull { target, speed } => (target, position(w, target), hand(w, f), speed),
        Action::Reel { platform, local, speed } => {
            let ps = &w.fighter(f).platforms;
            let live = match platform {
                PlatformRef::Stage(k) => {
                    ps.stage_platforms.contains(&k) && (k as usize) < w.stage.stage_platforms.len()
                }
                _ => ps.platforms.contains(&platform),
            };
            if !live || body::plat(w, platform).dead {
                clear(w, f);
                return;
            }
            let p = body::plat(w, platform);
            (f, hand(w, f), [p.left + local[0], p.top + local[1]], speed)
        }
    };
    let d = dist2d(from, to);
    if d <= 3. {
        clear(w, f);
        return;
    }
    let k = math::min(speed / d, 60.);
    velocity_to(w, id, [(to[0] - from[0]) * k, (to[1] - from[1]) * k]);
}

pub(crate) fn follow(w: &mut World, f: FighterId) {
    let Some(link) = active(w, f) else { return };
    let moved = match link.action {
        Action::Hold { target, offset } => attach(w, target, socket(w, f, offset)).then_some(target),
        Action::Ride { target, offset } => seat(w, f, target, offset).then_some(f),
        _ => return,
    };
    if let Some(id) = moved {
        phases::root_moved(w, id);
    } else {
        clear(w, f);
    }
}
