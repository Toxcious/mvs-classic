//! Stock-local motion samples. No damage, other actors, control state or
//! world time is restored. Only guests using the history API allocate a ring.
use super::{FighterId, Refusal, State, World, fighter, instance, links, state};
use crate::{combat::phases, world::items};
use mvs_script::{HISTORY_LIMIT, RewindOrder};

#[derive(Debug, State, Default)]
pub(super) struct History {
    samples: Vec<[f32; 5]>,
    oldest: usize,
    last_move: Option<i32>,
    face: Option<f32>,
}

impl History {
    fn push(&mut self, sample: [f32; 5]) {
        if self.samples.len() < HISTORY_LIMIT {
            self.samples.push(sample);
        } else {
            self.samples[self.oldest] = sample;
            self.oldest = (self.oldest + 1) % HISTORY_LIMIT;
        }
    }

    fn sample(&self, age: usize) -> Option<[f32; 5]> {
        let n = self.samples.len();
        if age == 0 || age > n {
            return None;
        }
        Some(self.samples[(self.oldest + n - age) % n])
    }

    fn consume(&mut self, age: usize) {
        // Only a full ring can wrap. Restore chronological order on
        // the first rewind and discard the abandoned future entirely.
        self.samples.rotate_left(self.oldest);
        self.oldest = 0;
        self.samples.truncate(self.samples.len() - age);
    }
}

pub fn len(w: &World, f: FighterId) -> usize {
    instance(w, f).map_or(0, |s| s.history.samples.len())
}

/// One-based age, newest first. X, actor Y, X and Y velocity, facing.
pub fn view(w: &World, f: FighterId, age: usize) -> Option<[f32; 5]> {
    instance(w, f)?.history.sample(age)
}

pub(super) fn samples(w: &World, f: FighterId) -> Vec<[f32; 5]> {
    let Some(s) = instance(w, f) else { return Vec::new() };
    let h = &s.history;
    let (tail, head) = h.samples.split_at(h.oldest);
    tail.iter().rev().chain(head.iter().rev()).copied().collect()
}

pub(super) fn moved(w: &World, f: FighterId) -> bool {
    instance(w, f).is_some_and(|s| s.history.last_move == Some(w.flow.tick))
}

pub(crate) fn clear(w: &mut World, f: FighterId) {
    if instance(w, f).is_some() {
        state(w, f).history = History::default();
    }
}

pub(super) fn record(w: &mut World, f: FighterId) {
    if instance(w, f).is_none_or(|s| s.disabled) || w.scratch.closed || w.fighter(f).life.dead != 0. {
        return;
    }
    // Leave the next older sample at the head for a continuous rewind.
    // Once the guest stops rewinding, capture resumes on the next local tick.
    if state(w, f).history.last_move.take().is_some() {
        return;
    }
    let [x, y] = links::position(w, f);
    let b = &w.fighter(f).body;
    let sample = [x, y, b.vx, b.vy, b.facing_dir];
    state(w, f).history.push(sample);
}

pub(super) fn rewind(w: &mut World, f: FighterId, order: RewindOrder) -> Result<(), Refusal> {
    let age = usize::from(order.age);
    let Some([x, y, vx, vy, facing]) = view(w, f, age) else {
        return Err(Refusal::Busy("history exhausted"));
    };
    if !links::available(w, f)
        || links::kind(w, f) != 0
        || links::claimed(w, f)
        || fighter::mode(w, f) != fighter::tick::FrameMode::Normal
    {
        return Err(Refusal::Busy("rewind unavailable"));
    }
    // A stage displacement can leave the actor past the outer ring before
    // this frame's blast check. Let that check resolve the stock first.
    let [from_x, from_y] = links::position(w, f);
    let outer = &w.stage.blast_outer;
    if !(outer.left..=outer.right).contains(&from_x) || !(outer.bottom..=outer.top).contains(&from_y) {
        return Err(Refusal::Busy("rewind outside arena"));
    }
    let bounds = &w.stage.blast;
    if !(bounds.left..=bounds.right).contains(&x)
        || !(bounds.bottom..=bounds.top).contains(&y)
        || !links::place(w, f, [x, y])
    {
        return Err(Refusal::Busy("rewind destination blocked"));
    }
    let b = &mut w.fighter_mut(f).body;
    b.prev_x = b.x;
    b.prev_y = b.y;
    if order.flags & 1 != 0 {
        [b.vx, b.vy] = [vx, vy];
    }
    let tick = w.flow.tick;
    let history = &mut state(w, f).history;
    history.consume(age);
    history.last_move = Some(tick);
    history.face = (order.flags & 2 != 0).then_some(facing);
    Ok(())
}

// Turning and moving the root can run hit callbacks. Publish the entire
// accepted guest transaction first, including its words and helper orders.
pub(super) fn finish(w: &mut World, f: FighterId) {
    if let Some(facing) = state(w, f).history.face.take() {
        fighter::set_facing(w, f, facing);
    }
    phases::root_moved(w, f);
    items::update_item_reach(w, Some(f));
}
