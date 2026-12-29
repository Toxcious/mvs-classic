//! A player's two controllable copies. The owner alone runs the guest.
//! Materialise its orders before the next fighter pass in player and slot
//! order. No controller stored outside the rollback world supplies input.
use super::{Commands, FighterId, Refusal, State, World, fighter, instance, state};
use crate::{
    InputState,
    combat::holds,
    math,
    world::{blast, pawns},
};

const LIVE: usize = 4;
// Native buffs, items and attacks retain fighter ids after a pawn leaves.
// Never reuse such an id until the whole match resets.
const BIRTHS: usize = 32;
const LAST: i32 = (1 << 24) - 1;

#[derive(Debug, State, Default, Copy)]
struct Pad {
    start: Option<u32>,
    axes: [f32; 2],
    buttons: i32,
}

#[derive(Debug, State, Default, Copy)]
pub(super) struct Slot {
    generation: i32,
    pawn: Option<FighterId>,
    spawn: Option<[f32; 2]>,
    retiring: Option<FighterId>,
    left: u16,
    current: Pad,
    next: Pad,
}

impl Slot {
    fn retire(&mut self) {
        if self.pawn.is_some() || self.spawn.is_some() {
            *self = Self { generation: self.generation + 1, retiring: self.pawn, ..Self::default() };
        }
    }
}

fn live(w: &World, f: FighterId, slot: &Slot) -> Option<FighterId> {
    let m = slot.pawn?;
    let body = w.fighters.get(m)?;
    (body.life.dead == 0. && body.life.minion_creator == Some(f)).then_some(m)
}

pub(super) fn view(w: &World, f: FighterId, i: usize) -> (i32, Option<FighterId>, u16) {
    let s = &instance(w, f).expect("body owner").bodies[i];
    let child = live(w, f, s);
    (s.generation, child, if child.is_some() { s.left } else { 0 })
}

pub(super) fn authored(w: &World, m: FighterId) -> bool {
    let v = w.fighter(m);
    v.life.is_minion && mvs_data::is_package_key(w.names.str(v.ch))
}

pub(crate) fn input(w: &World, m: FighterId) -> Option<InputState> {
    let f = w.fighter(m).life.minion_creator?;
    let p = instance(w, f)?.bodies.iter().find(|s| s.pawn == Some(m))?.current;
    Some(InputState {
        x: p.axes[0],
        y: p.axes[1],
        attack: p.buttons & 1 != 0,
        special: p.buttons & 2 != 0,
        jump: p.buttons & 4 != 0,
        dodge: p.buttons & 8 != 0,
        ..Default::default()
    })
}

// An explicit move is an input attempt, just like pressing a button. It
// never bypasses the body's own air, stun, attack or montage locks.
pub(super) fn start(w: &mut World, m: FighterId) {
    let Some(owner) = w.fighter(m).life.minion_creator else { return };
    let Some(s) = instance(w, owner) else { return };
    let Some(index) = s.bodies.iter().find(|b| b.pawn == Some(m)).and_then(|b| b.current.start) else { return };
    let Some(Some(action)) = s.binding.moves.get(index as usize) else { return };
    if action.air != fighter::in_air(w, m)
        || fighter::mode(w, m) != fighter::tick::FrameMode::Normal
        || fighter::in_hitstun(w, m)
        || fighter::has_attack_inst(w, m)
        || !fighter::moves::attack_enabled(w, m)
    {
        return;
    }
    // ForceAttack can touch the branch buffer even on refusal.
    let mut candidate = w.clone();
    if super::control::force_attack(&mut candidate, m, &action.row)
        && candidate
            .fighter(m)
            .montages
            .montage
            .as_ref()
            .is_some_and(|active| candidate.names.str(active.montage.name) == action.row.attack_montage)
    {
        *w = candidate;
    }
}

// Check both when reserving and when serving. Between the two, the
// summoner can turn, move or be hit and the stage itself can move.
fn place(w: &World, f: FighterId, offset: [f32; 2]) -> Option<[f32; 2]> {
    let owner = w.fighter(f);
    let x = owner.body.x + offset[0] * owner.body.facing_dir;
    let y = fighter::actor_y(w, f) + offset[1];
    let bounds = &w.stage.blast;
    if !(bounds.left..=bounds.right).contains(&x) || !(bounds.bottom..=bounds.top).contains(&y) {
        return None;
    }
    let def = &w.char_data(f).def;
    let r = math::narrow(def.cap_radius);
    let h = math::narrow(def.cap_half);
    // Allow contact with the floor at rest.
    if fighter::body::floor_boxes(w, f).any(|(g, _)| {
        y < math::narrow(g.top) + h && mvs_collision::capsule::capsule_sweep(x, y, x, y, r, h, &g).is_some()
    }) {
        return None;
    }
    let mut polys = Vec::new();
    fighter::traces::solids::fighter_polys(w, f, &mut polys);
    if polys.iter().any(|q| q.capsule_sweep(x, y, x, y, r, h).is_some()) {
        return None;
    }
    Some([x, y])
}

pub(super) fn validate(w: &World, f: FighterId, cmd: &Commands) -> Result<(), Refusal> {
    let Some(s) = instance(w, f) else { return Err(Refusal::Invalid) };
    if w.mode.is_some() || s.disabled || w.fighter(f).life.dead != 0. || !w.players.contains(&f) {
        return Err(Refusal::Busy("body controller unavailable"));
    }
    let mut creating = 0;
    for (slot, order) in s.bodies.iter().zip(cmd.bodies) {
        let Some(o) = order else { continue };
        if o.generation != slot.generation || slot.spawn.is_some() || slot.retiring.is_some() {
            return Err(Refusal::Busy("stale body"));
        }
        if let Some(i) = o.start
            && s.binding.moves.get(i as usize).is_none_or(Option::is_none)
        {
            return Err(Refusal::Invalid);
        }
        match o.op {
            1 if slot.pawn.is_none() && slot.generation < LAST => {
                if place(w, f, o.offset).is_none() {
                    return Err(Refusal::Busy("body spawn blocked"));
                }
                creating += 1;
            }
            0 | -1 if live(w, f, slot).is_some() => {}
            _ => return Err(Refusal::Busy("body unavailable")),
        }
    }
    if creating != 0 {
        let mut active = creating;
        let mut reserved = creating;
        for controller in w.players.iter().filter_map(|&id| instance(w, id)) {
            for b in &controller.bodies {
                active += usize::from(b.pawn.is_some() || b.spawn.is_some() || b.retiring.is_some());
                reserved += usize::from(b.spawn.is_some());
            }
        }
        if active > LIVE {
            return Err(Refusal::Busy("match body limit"));
        }
        let spent = w
            .fighters
            .iter()
            .filter(|(_, body)| body.life.is_minion && mvs_data::is_package_key(w.names.str(body.ch)))
            .count();
        if reserved + spent > BIRTHS {
            return Err(Refusal::Busy("match body spawn limit"));
        }
    }
    Ok(())
}

pub(super) fn commit(w: &mut World, f: FighterId, cmd: &Commands) {
    for (slot, order) in state(w, f).bodies.iter_mut().zip(cmd.bodies) {
        let Some(o) = order else { continue };
        if o.op == -1 {
            slot.retire();
            continue;
        }
        if o.op == 1 {
            slot.spawn = Some(o.offset);
            slot.left = o.ticks;
        }
        slot.next = Pad { start: o.start, axes: o.axes, buttons: o.buttons };
    }
}

// Owner stock loss or a guest fault can occur inside an overlap walk.
// Invalidate handles now, unlink the physical pawns only at the boundary.
pub(crate) fn clear(w: &mut World, f: FighterId) {
    if instance(w, f).is_some() {
        for slot in &mut state(w, f).bodies {
            slot.retire();
        }
    }
}

fn remove(w: &mut World, m: FighterId) {
    if !w.pawns.as_ref().is_some_and(|ps| ps.contains(&m)) {
        return;
    }
    if w.fighter(m).life.dead == 0. {
        blast::defeat_releases(w, m);
    }
    holds::hold_end(w, m, false);
    holds::holder_interrupted(w, m);
    pawns::destroy_minion(w, m);
}

pub(crate) fn advance(w: &mut World) {
    for player in 0..w.players.len() {
        let f = w.players[player];
        if instance(w, f).is_none() {
            continue;
        }
        for i in 0..2 {
            let slot = instance(w, f).expect("controller").bodies[i];
            if slot.pawn.is_some() {
                if slot.left <= 1 || live(w, f, &slot).is_none() {
                    state(w, f).bodies[i].retire();
                } else {
                    state(w, f).bodies[i].left -= 1;
                }
            }
            if let Some(m) = state(w, f).bodies[i].retiring.take() {
                remove(w, m);
            }
            if let Some(offset) = state(w, f).bodies[i].spawn {
                let Some([x, y]) = place(w, f, offset) else {
                    state(w, f).bodies[i].retire();
                    continue;
                };
                if w.sandbox.is_some() && !crate::sandbox::crowd::minion_room(w) {
                    state(w, f).bodies[i].retire();
                    continue;
                }
                let order = pawns::MinionSpawn {
                    owner: f,
                    character: w.fighter(f).ch,
                    x,
                    y,
                    facing: w.fighter(f).body.facing_dir,
                    tree: None,
                    at: pawns::FirstTicks::OwnerTick,
                };
                let m = pawns::spawn_minion(w, order);
                let current = &mut state(w, f).bodies[i];
                if current.spawn.take().is_none() {
                    // Spawn overlap retired the owner.
                    remove(w, m);
                    continue;
                }
                current.pawn = Some(m);
            }
            let s = &mut state(w, f).bodies[i];
            s.current = std::mem::take(&mut s.next);
        }
    }
}
