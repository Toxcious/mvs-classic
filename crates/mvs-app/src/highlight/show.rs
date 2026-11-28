//! (the port's own) The KO cam's re-run: a dry run, headless, from the kept state at or before the shown part's
//! start to its end, on the recorder's inputs (`Playback::at`), which finds the ring-out at the winning tick, the
//! fighter that hit the victim last and the director's path, and checks the World it reaches there is the match's;
//! then the re-run the match loop shows, from the World at the shown part's start.
//!
//! Its clock (D2 of `docs/ko-cam-plan.md`): LEAD ticks at 1x, then SLOW from SLOW_BEFORE ticks before the ring-out
//! to SLOW_AFTER after it.

use mvs_sim::World;
use mvs_sim::ai::bt::BtBot;
use mvs_view::director::{DirectorKey, DirectorPath, GameView};

use super::keep::Keep;
use crate::replay::file::ReplayFile;
use crate::replay::play::{Playback, Played};

/// The lead-in at 1x, ticks (1.5 s).
pub const LEAD: u32 = 90;
/// The slow part's start before the ring-out, ticks (0.4 s).
pub const SLOW_BEFORE: u32 = 24;
/// The slow part's end after the ring-out, ticks (1.2 s).
pub const SLOW_AFTER: u32 = 72;
/// The slow part's speed.
pub const SLOW: f64 = 0.25;

/// The KO cam's re-run, ready to be shown: the World, the bots and the playback at the shown part's first tick.
#[derive(Debug)]
pub struct Rerun {
    pub playback: Playback,
    pub world: World,
    pub bots: Vec<Option<BtBot>>,
    pub path: DirectorPath,
    /// The ticks stepped at the shown part's start, at the winning step's end, at the shown part's end.
    pub start: u32,
    pub ko: u32,
    pub end: u32,
}

/// The speed of the tick stepped from `next` ticks, the winning step ending at `ko`.
pub fn speed(next: u32, ko: u32) -> f64 {
    if next + 1 > ko.saturating_sub(SLOW_BEFORE) && next < ko + SLOW_AFTER { SLOW } else { 1.0 }
}

/// A fighter's place, UE cm (X the depth, 0 on the fight plane).
fn place(w: &World, id: i32) -> Option<[f64; 3]> {
    let f = w.by_id(id)?;
    let b = &w.fighter(f).body;
    Some([0.0, -f64::from(b.x), f64::from(b.y)])
}

/// The players' places and most recent attackers of one tick.
struct Seen {
    tick: f64,
    places: Vec<Option<[f64; 3]>>,
    attackers: Vec<Option<i32>>,
}

fn seen(w: &World) -> Seen {
    let ids = 0..i32::try_from(w.players.len()).unwrap_or(0);
    Seen {
        tick: f64::from(w.flow.tick),
        places: ids.clone().map(|i| place(w, i)).collect(),
        attackers: w
            .players
            .iter()
            .map(|&f| w.fighter(f).attackers.most_recent_attacker.map(|a| w.fighter(a).id))
            .collect(),
    }
}

/// The dry run of `file` from `keep`'s state before the win to the shown part's end, and the re-run made ready
/// at its start. `game_dist` the game camera's distance from the fight plane at the shown part's start. Err: why
/// there is no KO cam (no ring-out won the match, no state kept, the re-run is not the match).
pub fn prepare(file: &ReplayFile, keep: &Keep, game_dist: f64) -> Result<Rerun, String> {
    let win = keep.win().ok_or("the match was not won")?;
    let victim = win.ko.ok_or("no ring-out won the match")?;
    let want = win.tick.saturating_sub(SLOW_BEFORE + LEAD);
    let kept = keep.at_or_before(want).ok_or("no state kept")?;
    if kept.tick >= win.tick {
        return Err("no state kept before the win".to_owned());
    }
    let start = want.max(kept.tick);
    let end = (win.tick + SLOW_AFTER).min(file.header.ticks);
    let mut world = kept.world.clone();
    world.events.clear();
    let mut bots = kept.bots.clone();
    let mut p = Playback::at(file.clone(), kept.tick, &world, &bots);
    let mut inputs = Vec::new();
    // (from the shown part's start, the frame of each tick stepped: frames[i] is the World after start + i ticks)
    let mut at_start = None;
    let mut frames = Vec::new();
    let mut hitter = None;
    let mut found = false;
    if kept.tick == start {
        frames.push(seen(&world));
        at_start = Some((world.clone(), bots.clone()));
    }
    while p.ticks() < end {
        if p.tick(&mut world, &mut bots, &mut inputs) != Played::Stepped {
            break;
        }
        let n = p.ticks();
        if n <= win.tick {
            for e in &world.events {
                if let mvs_sim::Event::ComboCounts { fighter, juggler, .. } = *e
                    && fighter == victim
                {
                    hitter = Some(juggler);
                }
            }
        }
        if n == win.tick {
            if p.drifted.is_some() || mvs_sim::state::hash_of(&world) != win.hash {
                return Err(format!("the re-run is not the match at tick {n}"));
            }
            found = world.events.iter().any(|e| matches!(*e, mvs_sim::Event::Ko { fighter } if fighter == victim));
            if !found {
                return Err(format!("no ring-out of fighter {victim} at tick {n} in the re-run"));
            }
        }
        if n == start {
            let mut w = world.clone();
            w.events.clear();
            at_start = Some((w, bots.clone()));
        }
        if n >= start {
            frames.push(seen(&world));
        }
    }
    let (Some((world, bots)), true) = (at_start, found) else {
        return Err("the re-run ended before the ring-out".to_owned());
    };
    let ko = (win.tick - start) as usize;
    // (frames[i] is the World after start + i ticks: the game camera drew that tick's view)
    let views: Vec<_> = (0..frames.len()).map(|i| keep.view(start + i as u32)).collect();
    let mut path =
        path_of(&frames, &views, ko, victim, hitter, game_dist).ok_or("the ring-out's fighter has no place")?;
    path.tan_half = keep.tan_half();
    let playback = Playback::at(file.clone(), start, &world, &bots);
    Ok(Rerun { playback, world, bots, path, start, ko: win.tick, end })
}

/// The director's path from the dry run's frames (`ko` the winning step's): the victim's place each tick, the
/// hitter's (the fighter of the last ComboCounts on the victim up to the ring-out, else its most recent attacker the
/// tick before it), the blast point (the victim's place at the ring-out).
fn path_of(
    frames: &[Seen],
    views: &[Option<GameView>],
    ko: usize,
    victim: i32,
    hitter: Option<i32>,
    game_dist: f64,
) -> Option<DirectorPath> {
    let v = usize::try_from(victim).ok()?;
    let at_ko = frames.get(ko)?;
    let before = frames.get(ko.saturating_sub(1))?;
    let hitter = hitter.or(before.attackers.get(v).copied().flatten()).filter(|&h| h != victim);
    let h = hitter.and_then(|h| usize::try_from(h).ok());
    let blast = at_ko.places.get(v).copied().flatten()?;
    let mut keys = Vec::with_capacity(frames.len());
    for (s, &view) in frames.iter().zip(views) {
        let Some(victim) = s.places.get(v).copied().flatten() else { continue };
        let hitter = h.and_then(|h| s.places.get(h).copied().flatten());
        keys.push(DirectorKey { tick: s.tick, hitter, victim, view });
    }
    Some(DirectorPath { keys, ko_tick: at_ko.tick, blast, game_dist, tan_half: [0.0; 2] })
}
