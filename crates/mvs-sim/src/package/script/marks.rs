//! Timed logical effects belong to a script, even when the recipient is
//! a native fighter. Nothing is installed on the recipient's character.
use super::{FighterId, Refusal, State, World, helpers, instance, state};
use mvs_script::{Helper, MarkOrder};

const SLOTS: usize = 8;
type Snapshot = (i32, [[i32; 9]; SLOTS]);

#[derive(Debug, State, Copy, Default)]
pub(super) struct Mark {
    generation: i32,
    effect: Option<Effect>,
}

#[derive(Debug, State, Copy)]
struct Effect {
    source_stock: i32,
    target: FighterId,
    target_stock: i32,
    key: i32,
    stacks: i32,
    ticks: i32,
    helper_slot: i32,
    helper_generation: i32,
}

impl Mark {
    fn retire(&mut self) {
        if self.effect.take().is_some() {
            self.generation = self.generation.wrapping_add(1);
        }
    }
}

fn alive(w: &World, f: FighterId, stock: i32) -> bool {
    let v = w.fighter(f);
    v.stats.kos == stock && v.life.dead == 0.
}

impl Effect {
    // Check between sweeps too. A projectile can change hands in contact.
    fn live(self, w: &World, f: FighterId) -> bool {
        alive(w, f, self.source_stock)
            && w.players.contains(&self.target)
            && alive(w, self.target, self.target_stock)
            && (self.helper_slot == -1 || helpers::live(w, f, self.helper_slot, self.helper_generation))
    }
}

pub(super) fn views(w: &World, _f: FighterId) -> Vec<Snapshot> {
    let mut out = Vec::new();
    for &source in &w.players {
        let Some(s) = instance(w, source).filter(|s| !s.marks.is_empty()) else { continue };
        let mut rows = [[0; 9]; SLOTS];
        for (row, m) in rows.iter_mut().zip(&s.marks) {
            row[0] = m.generation;
            if let Some(e) = m.effect.filter(|e| e.live(w, source)) {
                *row = [
                    m.generation,
                    e.key,
                    w.fighter(e.target).id,
                    e.target_stock,
                    e.stacks,
                    e.ticks,
                    e.helper_slot,
                    e.helper_generation,
                    e.source_stock,
                ];
            }
        }
        out.push((w.fighter(source).id, rows));
    }
    out
}

fn retiring(slots: &[Helper], slot: i32) -> bool {
    usize::try_from(slot).ok().and_then(|i| slots.get(i)).and_then(|v| v.order).is_some_and(|o| o.op == -1)
}

fn target(w: &World, id: i32) -> Option<FighterId> {
    w.players.iter().copied().find(|&f| w.fighter(f).id == id)
}

pub(super) fn validate(w: &World, f: FighterId, cmd: &MarkOrder, slots: &[Helper]) -> Result<(), Refusal> {
    let Ok(i) = usize::try_from(cmd.slot) else { return Err(Refusal::Invalid) };
    if i >= SLOTS {
        return Err(Refusal::Invalid);
    }
    let Some(s) = instance(w, f).filter(|s| !s.disabled && w.fighter(f).life.dead == 0.) else {
        return Err(Refusal::Busy("mark source unavailable"));
    };
    let old = s.marks.get(i).copied().unwrap_or_default();
    if old.generation != cmd.generation {
        return Err(Refusal::Busy("stale mark handle"));
    }
    // A retirement already clears its marks. A second write cannot use
    // the same pre-retirement generation inside this transaction.
    if old.effect.is_some_and(|e| !e.live(w, f) || retiring(slots, e.helper_slot)) {
        return Err(Refusal::Busy("mark source retiring"));
    }
    if cmd.key == 0 {
        return if old.effect.is_some() { Ok(()) } else { Err(Refusal::Busy("empty mark")) };
    }
    if !target(w, cmd.target_id).is_some_and(|t| alive(w, t, cmd.target_stock)) {
        return Err(Refusal::Busy("mark target unavailable"));
    }
    if cmd.helper_slot != -1
        && (retiring(slots, cmd.helper_slot) || !helpers::live(w, f, cmd.helper_slot, cmd.helper_generation))
    {
        return Err(Refusal::Busy("mark helper unavailable"));
    }
    Ok(())
}

pub(super) fn commit(w: &mut World, f: FighterId, cmd: MarkOrder) {
    let i = usize::try_from(cmd.slot).expect("validated mark slot");
    if cmd.key == 0 {
        state(w, f).marks[i].retire();
        return;
    }
    let effect = Effect {
        source_stock: w.fighter(f).stats.kos,
        target: target(w, cmd.target_id).expect("validated mark target"),
        target_stock: cmd.target_stock,
        key: cmd.key,
        stacks: cmd.stacks,
        ticks: cmd.ticks,
        helper_slot: cmd.helper_slot,
        helper_generation: cmd.helper_generation,
    };
    let marks = &mut state(w, f).marks;
    if i >= marks.len() {
        marks.resize(i + 1, Mark::default());
    }
    let m = &mut marks[i];
    // Refreshing duration or stacks preserves the handle. Rebinding it
    // to another key, recipient or helper invalidates all saved handles.
    if m.effect.is_some_and(|old| {
        old.key != effect.key
            || old.target != effect.target
            || old.helper_slot != effect.helper_slot
            || old.helper_generation != effect.helper_generation
    }) {
        m.retire();
    }
    m.effect = Some(effect);
}

pub(super) fn tick(w: &mut World, f: FighterId) {
    let Some(s) = instance(w, f) else { return };
    for i in 0..s.marks.len() {
        let Some(mut e) = instance(w, f).expect("script owner").marks[i].effect else { continue };
        e.ticks -= 1;
        if e.ticks == 0 || !e.live(w, f) {
            state(w, f).marks[i].retire();
        } else {
            state(w, f).marks[i].effect = Some(e);
        }
    }
}

pub(super) fn clear(w: &mut World, f: FighterId) {
    for m in &mut state(w, f).marks {
        m.retire();
    }
}

pub(super) fn release(w: &mut World, f: FighterId, slot: i32, generation: i32) {
    for m in &mut state(w, f).marks {
        if m.effect.is_some_and(|e| e.helper_slot == slot && e.helper_generation == generation) {
            m.retire();
        }
    }
}

pub(in crate::package) fn stock_loss(w: &mut World, f: FighterId) {
    for i in 0..w.players.len() {
        let source = w.players[i];
        if instance(w, source).is_some_and(|s| !s.marks.is_empty()) {
            for m in &mut state(w, source).marks {
                if source == f || m.effect.is_some_and(|e| e.target == f) {
                    m.retire();
                }
            }
        }
    }
}
