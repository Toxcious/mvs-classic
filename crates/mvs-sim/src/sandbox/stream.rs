//! Timed Lab batches belong to a fighter, even when removing another bot changes its target index.
use super::{Command, Spawn, SpawnKind, Target};
use crate::{World, fighter::FighterId};

#[derive(Clone, Debug)]
pub(super) struct Stream {
    spawn: Spawn,
    owner: FighterId,
    generation: Option<u32>,
    period: u32,
    left: u32,
    quota: Option<usize>,
    stalled: bool,
}

impl Stream {
    fn target(&self, w: &World) -> Option<Target> {
        if self.generation != super::crowd::generation(w, self.owner) {
            return None;
        }
        super::fighters(w).iter().position(|&id| id == self.owner).map(Target::One)
    }
}

/// Arm without spawning. A saved setup already contains its active bots.
pub(super) fn set(w: &mut World, spawn: &Spawn, period: u32, quota: usize) -> Result<(), String> {
    if period == 0 {
        w.sandbox.as_mut().unwrap().stream = None;
        return Ok(());
    }
    let owner = super::targets(w, spawn.owner).first().copied().ok_or("Select a live owner")?;
    match &spawn.kind {
        SpawnKind::Bot(_) => super::crowd::available(w, spawn, owner)?,
        kind if !super::shots::available(w, owner, kind) => return Err("Object unavailable".into()),
        _ => {}
    }
    let stream = Stream {
        spawn: spawn.clone(),
        owner,
        generation: super::crowd::generation(w, owner),
        period,
        left: period,
        quota: (quota > 0).then_some(quota),
        stalled: false,
    };
    w.sandbox.as_mut().unwrap().stream = Some(stream);
    Ok(())
}

pub fn saved_stream(w: &World) -> Option<Command> {
    let s = w.sandbox.as_ref()?.stream.as_ref()?;
    let spawn = Spawn { owner: s.target(w)?, ..s.spawn.clone() };
    Some(Command::Stream(spawn, s.period, s.quota.unwrap_or_default()))
}

fn population(w: &World, kind: &SpawnKind) -> usize {
    match kind {
        SpawnKind::Bot(_) => super::crowd::extras(w).len(),
        SpawnKind::Item(_) => w.actors.items.len(),
        SpawnKind::Projectile(_) => w.actors.projectiles.len(),
    }
}

// Stop a timer permanently at one live batch. Leave headroom for attacks,
// drops and children under the larger world limits, even when time is frozen
// for projectiles. Count pending removals just like shots::reserve.
fn room(w: &World) -> usize {
    super::BATCH_LIMIT.saturating_sub(w.actors.projectiles.len() + w.actors.items.len())
}

const FULL: &str = "Auto-spawn stopped to leave room for attacks.";

pub(super) fn before(w: &mut World) {
    let Some(sandbox) = &mut w.sandbox else { return };
    let Some(s) = &mut sandbox.stream else { return };
    s.left = s.left.saturating_sub(1);
    if s.left != 0 {
        return;
    }
    let mut s = sandbox.stream.take().unwrap();
    let Some(owner) = s.target(w) else {
        super::notice(w, "Stream owner is gone");
        return;
    };
    let count = s.spawn.count.min(s.quota.unwrap_or(usize::MAX));
    let objects = !matches!(s.spawn.kind, SpawnKind::Bot(_));
    let count = if objects { count.min(room(w)) } else { count };
    if count == 0 {
        super::notice(w, FULL);
        return;
    }
    let spawn = Spawn { owner, count, ..s.spawn.clone() };
    let before = population(w, &s.spawn.kind);
    let result = super::apply(w, &Command::Spawn(spawn));
    let created = population(w, &s.spawn.kind).saturating_sub(before).min(count);
    if let Some(quota) = &mut s.quota {
        *quota -= created;
        if *quota == 0 {
            return;
        }
    }
    if objects && (created < count || result.is_err() || room(w) == 0) {
        super::notice(w, FULL);
        return;
    }
    s.left = s.period;
    if let Err(e) = result {
        if !s.stalled {
            super::notice(w, e);
        }
        s.stalled = true;
        // A blocked source never accumulates missed batches.
        s.left = s.left.max(60);
    } else {
        s.stalled = false;
    }
    w.sandbox.as_mut().unwrap().stream = Some(s);
}

pub(super) fn clear(w: &mut World, bots: bool, items: bool, shots: bool) {
    w.sandbox.as_mut().unwrap().stream.take_if(|s| match s.spawn.kind {
        SpawnKind::Bot(_) => bots,
        SpawnKind::Item(_) => items,
        SpawnKind::Projectile(_) => shots,
    });
}
