//! One stock-bound clock per script. Its lifetime uses world steps.
//! The selected fighter can spend a local tick only on a running world tick.
use super::{Commands, FighterId, Refusal, State, World, instance, links, state};
use crate::combat::hits;

const ONE: u32 = 1 << 16;

#[derive(Debug, State, Copy)]
pub(super) struct Active {
    source_stock: i32,
    target: FighterId,
    stock: i32,
    ticks: u16,
    rate: u32,
    fraction: u32,
}

fn active(w: &World, f: FighterId) -> Option<Active> {
    instance(w, f)?.clock
}

fn alive(w: &World, f: FighterId, stock: i32) -> bool {
    let v = w.fighter(f);
    v.life.dead == 0. && v.stats.kos == stock
}

fn attached(w: &World, f: FighterId) -> bool {
    let v = w.fighter(f);
    v.buffs.grappled
        || v.buffs.suspended
        || v.shapes.carried.is_some()
        || v.holds.hold.is_some()
        || !v.holds.hold_victims.is_empty()
        || links::kind(w, f) != 0
        || links::claimed(w, f)
}

pub fn view(w: &World, f: FighterId) -> [i32; 4] {
    let Some(c) = active(w, f) else { return [-1, 0, 0, 0] };
    [w.fighter(c.target).id, c.stock, i32::try_from(c.rate).expect("Q16 rate"), i32::from(c.ticks)]
}

pub(super) fn validate(w: &World, f: FighterId, cmd: &Commands) -> Result<(), Refusal> {
    let Some(o) = &cmd.clock else { return Ok(()) };
    let Some(s) = instance(w, f) else { return Err(Refusal::Invalid) };
    if s.disabled || w.fighter(f).life.dead != 0. || !w.players.contains(&f) {
        return Err(Refusal::Busy("clock source unavailable"));
    }
    let Some(target) = w.by_id(o.target).filter(|t| w.players.contains(t)) else {
        return Err(Refusal::Busy("unknown clock target"));
    };
    if !alive(w, target, o.stock) {
        return Err(Refusal::Busy("clock target unavailable"));
    }
    if o.ticks == 0 {
        return if s.clock.is_some_and(|c| c.target == target && c.stock == o.stock) {
            Ok(())
        } else {
            Err(Refusal::Busy("stale clock cancellation"))
        };
    }
    if attached(w, target)
        || (w.fighter(f).team.team != w.fighter(target).team.team && hits::invulnerable(w.fighter(target)))
    {
        return Err(Refusal::Busy("clock target protected"));
    }
    Ok(())
}

pub(super) fn commit(w: &mut World, f: FighterId, cmd: &Commands) {
    let Some(o) = &cmd.clock else { return };
    if o.ticks == 0 {
        disable(w, f);
        return;
    }
    let target = w.by_id(o.target).expect("validated player");
    let fraction = active(w, f).filter(|c| c.target == target && c.stock == o.stock).map_or(0, |c| c.fraction);
    let source_stock = w.fighter(f).stats.kos;
    state(w, f).clock = Some(Active { source_stock, target, stock: o.stock, ticks: o.ticks, rate: o.rate, fraction });
}

pub(crate) fn disable(w: &mut World, f: FighterId) {
    if active(w, f).is_some() {
        state(w, f).clock = None;
    }
}

pub(crate) fn clear(w: &mut World, id: FighterId) {
    for i in 0..w.players.len() {
        let f = w.players[i];
        if active(w, f).is_some_and(|c| f == id || c.target == id) {
            state(w, f).clock = None;
        }
    }
}

pub(crate) fn held(w: &World, f: FighterId) -> bool {
    w.scratch.held_fighters.contains(&f)
}

// Pick one writer per recipient before retiring any last-tick writer.
// The slowest wins, with ties in player order. Suppressed fractions wait.
pub(crate) fn boundary(w: &mut World, local: bool) {
    w.scratch.held_fighters.clear();
    let mut any = false;
    for i in 0..w.players.len() {
        let f = w.players[i];
        let Some(c) = active(w, f) else { continue };
        if !alive(w, f, c.source_stock) || !alive(w, c.target, c.stock) || attached(w, c.target) {
            disable(w, f);
        } else {
            any = true;
        }
    }
    if !any {
        return;
    }
    if local {
        for i in 0..w.players.len() {
            let id = w.players[i];
            let mut rate = ONE;
            let mut writer = None;
            for &f in &w.players {
                if let Some(c) = active(w, f)
                    && c.target == id
                    && c.rate < rate
                {
                    writer = Some(f);
                    rate = c.rate;
                }
            }
            if let Some(f) = writer {
                let c = state(w, f).clock.as_mut().expect("active clock");
                c.fraction += rate;
                if c.fraction < ONE {
                    w.scratch.held_fighters.push(id);
                } else {
                    c.fraction -= ONE;
                }
            }
        }
    }
    for i in 0..w.players.len() {
        let f = w.players[i];
        if let Some(mut c) = active(w, f) {
            c.ticks -= 1;
            state(w, f).clock = (c.ticks > 0).then_some(c);
        }
    }
}
