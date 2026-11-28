//! (the port's own) The KO cam's keep: every EVERY ticks of a local match the World and its bots copied into a
//! ring of SLOTS, after the tick's step, until the match is won; then the winning tick, its World's hash and the
//! fighter its ring-out took (none on a time up or a win between ticks).
//!
//! The ring is the rollback ring's way (`mvs_sim::snapshot`): slots made once by cloning, each save a
//! `clone_from` into its slot, which reuses the slot's allocations. It is its own here because a save copies from
//! the match's World and bots where they live, not from a value of the slot's type.

use mvs_sim::ai::bt::BtBot;
use mvs_sim::{Event, World};

/// The ticks between two saves (one a second).
pub const EVERY: u32 = 60;
/// The saves kept (the last six seconds).
pub const SLOTS: usize = 6;
/// The most ticks a save slips past its due tick while an Expert bot's job is away (then it waits for the job).
pub const SLIP: u32 = 120;
/// The ticks of the camera's distance kept (past the shown part's lead-in).
const DISTS: usize = 256;

/// A match's state after a tick: the ticks stepped, the World, its bots.
#[derive(Clone, Debug)]
pub struct Kept {
    pub tick: u32,
    pub world: World,
    pub bots: Vec<Option<BtBot>>,
}

/// The step that won the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Win {
    /// The ticks stepped once it was won (the winning step the last of them).
    pub tick: u32,
    /// The World's state hash there (`mvs_sim::state::hash_of`), which a re-run has to reach.
    pub hash: u64,
    /// The fighter (its id) whose ring-out won it; None: the match was not won by a ring-out of that step.
    pub ko: Option<i32>,
}

/// The kept states of a match.
#[derive(Default)]
pub struct Keep {
    /// Made at the first save, in the World's shape then; a save's slot is its second modulo SLOTS.
    slots: Vec<Kept>,
    held: [bool; SLOTS],
    win: Option<Win>,
    /// The ticks stepped at the last `after_step`.
    ticks: u32,
    /// The tick the next save is due from, and the saves' count (a save's slot is its count modulo SLOTS).
    due: u32,
    made: usize,
    /// The game camera's distance from the fight plane as last drawn, by tick modulo DISTS, up to the win.
    dists: Vec<f64>,
    /// The saves made and the time they took, s (the cost's measure).
    pub saves: u32,
    pub save_s: f64,
}

impl std::fmt::Debug for Keep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keep").field("win", &self.win).field("saves", &self.saves).finish_non_exhaustive()
    }
}

impl Keep {
    /// The tick stepped (`ticks` stepped now, `world` and `bots` after it): a save from every EVERY-th; the win noted
    /// on the step that ended the match, and nothing kept after it.
    pub fn after_step(&mut self, ticks: u32, world: &World, bots: &[Option<BtBot>]) {
        if self.win.is_some() {
            return;
        }
        self.ticks = ticks;
        if world.flow.match_over {
            self.win = Some(Win { tick: ticks, hash: mvs_sim::state::hash_of(world), ko: winning_ko(world) });
            return;
        }
        // (an Expert's copy waits for its job on a worker: a save slips to a tick with none away, SLIP ticks at most)
        if self.due == 0 {
            self.due = EVERY;
        }
        if ticks < self.due || (ticks - self.due < SLIP && bots.iter().flatten().any(BtBot::job_away)) {
            return;
        }
        self.due = (ticks / EVERY + 1) * EVERY;
        let t0 = std::time::Instant::now();
        if self.slots.is_empty() {
            let like = Kept { tick: 0, world: world.clone(), bots: bots.to_vec() };
            self.slots = vec![like; SLOTS];
        }
        let i = self.made % SLOTS;
        self.made += 1;
        let slot = &mut self.slots[i];
        slot.tick = ticks;
        slot.world.clone_from(world);
        slot.bots.clone_from_slice(bots);
        self.held[i] = true;
        self.saves += 1;
        self.save_s += t0.elapsed().as_secs_f64();
    }

    /// The win, once the match is won.
    pub fn win(&self) -> Option<Win> {
        self.win
    }

    /// The game camera's distance from the fight plane, cm, as drawn after the last tick stepped.
    pub fn note_dist(&mut self, dist: f64) {
        if self.win.is_some() {
            return;
        }
        if self.dists.is_empty() {
            self.dists = vec![f64::NAN; DISTS];
        }
        self.dists[self.ticks as usize % DISTS] = dist;
    }

    /// The game camera's distance drawn after `tick` ticks, while the keep still holds it.
    pub fn dist(&self, tick: u32) -> Option<f64> {
        let back = self.ticks.checked_sub(tick)?;
        if back as usize >= DISTS {
            return None;
        }
        self.dists.get(tick as usize % DISTS).copied().filter(|d| d.is_finite())
    }

    /// The latest kept state at or before `tick`, else the earliest kept.
    pub fn at_or_before(&self, tick: u32) -> Option<&Kept> {
        let held = || self.slots.iter().zip(self.held).filter(|(_, h)| *h).map(|(k, _)| k);
        held().filter(|k| k.tick <= tick).max_by_key(|k| k.tick).or_else(|| held().min_by_key(|k| k.tick))
    }
}

/// The fighter whose ring-out in the step just taken won the match: the last fighter of a losing team its Ko
/// names; None on a time up (or with no ring-out in the step: a win between ticks).
fn winning_ko(world: &World) -> Option<i32> {
    if world.events.iter().any(|e| matches!(e, Event::TimeUp)) {
        return None;
    }
    let team = world.flow.winning_team;
    world.events.iter().rev().find_map(|e| match *e {
        Event::Ko { fighter } => {
            let f = world.players.get(usize::try_from(fighter).ok()?)?;
            (world.fighter(*f).team.team != team).then_some(fighter)
        }
        _ => None,
    })
}
