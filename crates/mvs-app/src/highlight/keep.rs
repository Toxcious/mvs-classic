//! (the port's own) The keep of the KO cam and the play of the match: every EVERY ticks of a match the World
//! and its bots copied into a ring of SLOTS, after the tick's step, until the match is won; then the winning tick,
//! its World's hash and the fighter its ring-out took (none on a time up or a win between ticks).
//!
//! With `play` on, the play of the match's too: each tick's events scored (`pick`); when a run becomes the best,
//! or could with a ring-out, the ring's state before it is copied into a pinned slot (one for the best, one for that
//! run), so the moment stays playable after the ring has moved on. The pick and the pins work from the events alone,
//! whoever calls `note_events` (offline `after_step`, online the session's confirmed line).
//!
//! The ring is the rollback ring's way (`mvs_sim::snapshot`): slots made once by cloning, each save a
//! `clone_from` into its slot, which reuses the World's allocations (the bots are cloned anew: `BtBot` and an
//! Expert have no `clone_from` of their own). It is its own here because a save copies from
//! the match's World and bots where they live, not from a value of the slot's type.

use mvs_sim::ai::bt::BtBot;
use mvs_sim::{Event, World};
use mvs_view::director::GameView;

use super::pick::{Change, Moment, MomentId, Pick};
use super::show::PLAY_LEAD;

/// The ticks between two saves (one a second).
pub const EVERY: u32 = 60;
/// The saves kept (the last six seconds).
pub const SLOTS: usize = 6;
/// The ticks of the game camera's view kept: the ring's span, a save's lateness online (a hook's tick), the play
/// of the match's lead-in and two seconds to spare, so a pin taken from the ring's oldest state has the views from
/// its tick on (and past the KO cam's lead-in and end).
const VIEWS: usize = SLOTS * EVERY as usize + EVERY as usize + PLAY_LEAD as usize + 2 * EVERY as usize;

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
    /// The tick the next save is due from, and the saves' count (a save's slot is its count modulo SLOTS).
    due: u32,
    made: usize,
    /// The game camera's view as last drawn after a tick, by tick modulo VIEWS, up to the win.
    views: Vec<Option<GameView>>,
    /// The tangents of the game lens's half fields of view (horizontal, vertical) as last drawn.
    tan_half: [f64; 2],
    /// The ticks stepped at the last `note_view` (the views' clock: it runs past the win).
    ticks_drawn: u32,
    /// The saves made and the time they took, s (the cost's measure).
    pub saves: u32,
    pub save_s: f64,
    /// The play of the match's pick, and the kept states pinned for its best moment and for a run that may become
    /// it (a ring-out away from it): each a copy of the ring's state before the moment, made when it is picked, so it
    /// stays after the ring has moved on.
    pick: Pick,
    best: Option<Box<Pinned>>,
    open: Option<Box<Pinned>>,
    changes: Vec<Change>,
    /// The states pinned (the cost's measure: one World copy each).
    pub pins: u32,
    /// The play of the match is on: the pick and the pins run (off: `note_events` does nothing).
    pub play: bool,
}

/// A kept state pinned for a moment of the play of the match.
#[derive(Clone, Debug)]
pub struct Pinned {
    /// The moment's run (`Moment::id`).
    pub id: MomentId,
    pub kept: Kept,
    /// A later state's ticks and its World's hash, which the re-run has to reach: the ring's latest when the state was
    /// pinned, else the next save's. None: no save came after it (the win's hash checks it then).
    pub check: Option<(u32, u64)>,
    /// The game camera's view as drawn from the pinned tick on, by tick from it (PIN_VIEWS at most).
    views: Vec<Option<GameView>>,
}

impl Pinned {
    /// The game camera's view drawn after `tick` ticks, where it was noted.
    pub fn view(&self, tick: u32) -> Option<GameView> {
        let i = tick.checked_sub(self.kept.tick)?;
        self.views.get(i as usize).copied().flatten()
    }
}

/// The ticks of views a pinned state keeps from its tick (30 s: past any moment's end).
// Deviation: a moment longer than 30 s past its pin has no views for its rest (its frame is then not held within the
// game's).
const PIN_VIEWS: usize = 1800;

impl std::fmt::Debug for Keep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keep")
            .field("win", &self.win)
            .field("saves", &self.saves)
            .field("best", &self.pick.best())
            .field("pins", &self.pins)
            .finish_non_exhaustive()
    }
}

/// `dst` made `src` as a re-run steps it: `clone_from` for the state, and the pawns' controllers it leaves out (a
/// minion's is made and dropped mid-match, so a slot's own would stay the one of the ring's first save). The other
/// fields `clone_from` leaves are the match's, the same in every save.
fn copy_world(dst: &mut World, src: &World) {
    dst.clone_from(src);
    dst.pawn_ctl.clone_from(&src.pawn_ctl);
}

impl Keep {
    /// The tick stepped (`ticks` stepped now, `world` and `bots` after it): a save from every EVERY-th; the win noted
    /// on the step that ended the match, and nothing kept after it.
    /// Offline, the one call a step makes; online the session's hooks make the same three calls themselves
    /// (`super::net`): `note_events` for every confirmed tick, `save_due` at the confirmed states it keeps, `won` at
    /// the match's end.
    pub fn after_step(&mut self, ticks: u32, world: &World, bots: &[Option<BtBot>]) {
        if self.win.is_some() {
            return;
        }
        self.note_events(ticks, &world.events);
        if world.flow.match_over {
            self.won(ticks, world);
            return;
        }
        self.save_due(ticks, world, bots);
    }

    /// The step that made `ticks` ticks stepped ended the match (`world` after it, its events still in it): the win
    /// noted, once; nothing is kept after it.
    pub fn won(&mut self, ticks: u32, world: &World) {
        if self.win.is_some() {
            return;
        }
        self.win = Some(Win { tick: ticks, hash: mvs_sim::state::hash_of(world), ko: winning_ko(world) });
    }

    /// The state after `ticks` ticks stepped (`world`, `bots` as they thought for that tick) saved when one is due
    /// (every EVERY ticks); none once the match is won.
    pub fn save_due(&mut self, ticks: u32, world: &World, bots: &[Option<BtBot>]) {
        if self.win.is_some() {
            return;
        }
        // (the match's bots are keepable (`BtBot::set_keepable`): an Expert's copy takes its decision as sent to a
        // worker and does not wait for it)
        if self.due == 0 {
            self.due = EVERY;
        }
        if ticks < self.due {
            return;
        }
        self.due = (ticks / EVERY + 1) * EVERY;
        self.save(ticks, world, bots);
    }

    /// A save into the ring (`ticks` stepped, `world` and `bots` after them), and the check of a pin that has none.
    fn save(&mut self, ticks: u32, world: &World, bots: &[Option<BtBot>]) {
        let t0 = std::time::Instant::now();
        if self.slots.is_empty() {
            let like = Kept { tick: 0, world: world.clone(), bots: bots.to_vec() };
            self.slots = vec![like; SLOTS];
        }
        let i = self.made % SLOTS;
        self.made += 1;
        let slot = &mut self.slots[i];
        slot.tick = ticks;
        copy_world(&mut slot.world, world);
        slot.bots.clone_from_slice(bots);
        self.held[i] = true;
        self.saves += 1;
        self.save_s += t0.elapsed().as_secs_f64();
        let mut hash = None;
        for p in [&mut self.best, &mut self.open].into_iter().flatten() {
            if p.check.is_none() && p.kept.tick < ticks {
                p.check = Some((ticks, *hash.get_or_insert_with(|| mvs_sim::state::hash_of(world))));
            }
        }
    }

    /// The events of the step that made `ticks` ticks stepped, each tick once, in order (the play of the match's
    /// pick scores its moments from them, with `play` on).
    ///
    /// A run that becomes a candidate or the best has the ring's latest state at or before its first hit (less the
    /// show's lead-in) pinned for it: one World copy, none where a pinned slot already holds that run.
    pub fn note_events(&mut self, ticks: u32, events: &[Event]) {
        if !self.play || self.win.is_some() {
            return;
        }
        let mut changes = std::mem::take(&mut self.changes);
        self.pick.note(ticks, events, &mut changes);
        for c in changes.drain(..) {
            let holds = |p: &Option<Box<Pinned>>| p.as_ref().is_some_and(|p| p.id == id_of(c));
            match c {
                _ if holds(&self.best) => {}
                Change::Candidate(_) if holds(&self.open) => {}
                Change::Candidate(id) => {
                    let mut open = self.open.take();
                    self.pin(id, &mut open);
                    self.open = open;
                }
                Change::Best(id) if self.open.as_ref().is_some_and(|p| p.id == id) => {
                    std::mem::swap(&mut self.best, &mut self.open);
                }
                Change::Best(id) => {
                    let mut best = self.best.take();
                    self.pin(id, &mut best);
                    self.best = best;
                }
            }
        }
        self.changes = changes;
    }

    /// The ring's state for the run `id` copied into `into` (its allocations reused); None where the ring holds no
    /// state before the run's first hit.
    fn pin(&mut self, id: MomentId, into: &mut Option<Box<Pinned>>) {
        let first = id.2;
        let Some(kept) = self.at_or_before(first.saturating_sub(PLAY_LEAD)).filter(|k| k.tick < first) else {
            *into = None;
            return;
        };
        let tick = kept.tick;
        let held = || self.slots.iter().zip(self.held).filter(|(_, h)| *h).map(|(k, _)| k);
        let check = held().filter(|k| k.tick > tick).max_by_key(|k| k.tick);
        let check = check.map(|k| (k.tick, mvs_sim::state::hash_of(&k.world)));
        let views = (tick..=self.ticks_drawn.max(tick)).take(PIN_VIEWS).map(|t| self.view(t)).collect();
        match into {
            Some(p) => {
                p.kept.tick = tick;
                copy_world(&mut p.kept.world, &kept.world);
                p.kept.bots.clone_from(&kept.bots);
                p.id = id;
                p.check = check;
                p.views = views;
            }
            None => *into = Some(Box::new(Pinned { id, kept: kept.clone(), check, views })),
        }
        self.pins += 1;
    }

    /// The play of the match: the best moment and the state pinned before it (None: no moment, or none kept).
    pub fn play(&self) -> Option<(Moment, &Pinned)> {
        let m = self.pick.best()?;
        let p = self.best.as_deref().filter(|p| p.id == m.id())?;
        Some((m, p))
    }

    /// A keep with the play of the match on whose pick takes moments of `least` damage at least
    /// (`Pick::with_least`).
    pub fn with_least(least: f64) -> Keep {
        Keep { pick: Pick::with_least(least), play: true, ..Keep::default() }
    }

    /// The moments' pick.
    pub fn pick(&self) -> &Pick {
        &self.pick
    }

    /// The win, once the match is won.
    pub fn win(&self) -> Option<Win> {
        self.win
    }

    /// The game camera's view as drawn after `ticks` ticks stepped, and its lens's half-field tangents. Noted past
    /// the win too (the shown part runs on after it), for half of VIEWS.
    pub fn note_view(&mut self, ticks: u32, view: GameView, tan_half: [f64; 2]) {
        if self.win.is_some_and(|w| ticks >= w.tick + VIEWS as u32 / 2) {
            return;
        }
        if self.views.is_empty() {
            self.views = vec![None; VIEWS];
        }
        // (a frame that stepped several ticks drew only the last: the ticks between take its view, so no slot keeps
        // one from VIEWS ticks before)
        let from = if self.ticks_drawn == 0 {
            ticks
        } else {
            (self.ticks_drawn + 1).max(ticks.saturating_sub(VIEWS as u32 - 1))
        };
        for t in from..=ticks {
            self.views[t as usize % VIEWS] = Some(view);
        }
        for p in [&mut self.best, &mut self.open].into_iter().flatten() {
            for t in from.max(p.kept.tick)..=ticks {
                let i = (t - p.kept.tick) as usize;
                if i >= PIN_VIEWS {
                    break;
                }
                if p.views.len() <= i {
                    p.views.resize(i + 1, None);
                }
                p.views[i] = Some(view);
            }
        }
        self.ticks_drawn = self.ticks_drawn.max(ticks);
        self.tan_half = tan_half;
    }

    /// The game camera's view drawn after `tick` ticks, while the keep still holds it.
    pub fn view(&self, tick: u32) -> Option<GameView> {
        let back = self.ticks_drawn.checked_sub(tick)?;
        if back as usize >= VIEWS {
            return None;
        }
        self.views.get(tick as usize % VIEWS).copied().flatten()
    }

    /// The tangents of the game lens's half fields of view (0 where none was noted).
    pub fn tan_half(&self) -> [f64; 2] {
        self.tan_half
    }

    /// The latest kept state at or before `tick`, else the earliest kept.
    pub fn at_or_before(&self, tick: u32) -> Option<&Kept> {
        let held = || self.slots.iter().zip(self.held).filter(|(_, h)| *h).map(|(k, _)| k);
        held().filter(|k| k.tick <= tick).max_by_key(|k| k.tick).or_else(|| held().min_by_key(|k| k.tick))
    }
}

/// The run a change names.
fn id_of(c: Change) -> MomentId {
    match c {
        Change::Candidate(id) | Change::Best(id) => id,
    }
}

/// The fighter whose ring-out in the step just taken won the match: the last fighter of a losing team its Ko
/// names; None on a time up (or with no ring-out in the step: a win between ticks).
fn winning_ko(world: &World) -> Option<i32> {
    if world.events.iter().any(|e| matches!(e, Event::TimeUp { .. })) {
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
