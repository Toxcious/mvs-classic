//! (the port's own) The KO cam's re-run: a dry run, headless, from the kept state at or before the shown part's
//! start to its end, on the recorder's inputs (`Playback::at`), which finds the ring-out at the winning tick, the
//! fighter that hit the victim last and the director's path, and checks the World it reaches there is the match's;
//! then the re-run the match loop shows, from the World at the shown part's start.
//!
//! Its clock (`docs/experimental.md` "KO Cam"): LEAD ticks at 1x, then SLOW from SLOW_BEFORE ticks before the ring-out
//! to SLOW_AFTER after it.
//!
//! The play of the match's re-run is the same dry run (`prepare_play`) over its best moment (`pick`), from the
//! state the keep pinned before it, framed by the director's gentler path (`Director::moment`).

use mvs_sim::World;
use mvs_sim::ai::bt::BtBot;
use mvs_view::director::{DirectorKey, DirectorPath, GameView};

use super::keep::{Keep, Kept};
use crate::replay::file::ReplayFile;
use crate::replay::play::{Playback, Played};

/// The lead-in at 1x, ticks (3.5 s), long enough to show the hits before the last.
pub const LEAD: u32 = 210;
/// The slow part's start before the ring-out, ticks (0.4 s).
pub const SLOW_BEFORE: u32 = 24;
/// The slow part's end after the ring-out, ticks (1.2 s).
pub const SLOW_AFTER: u32 = 72;
/// The slow part's speed.
pub const SLOW: f64 = 0.25;

/// A re-run (the KO cam's, the play of the match's), ready to be shown: the World, the bots and the playback at the
/// shown part's first tick.
#[derive(Debug)]
pub struct Rerun {
    pub playback: Playback,
    pub world: World,
    pub bots: Vec<Option<BtBot>>,
    pub path: DirectorPath,
    /// The ticks stepped at the shown part's start, at the key step's end (the winning ring-out's, the moment's last
    /// hit's), at the shown part's end.
    pub start: u32,
    pub ko: u32,
    pub end: u32,
    /// The fighters it frames: the victim, the hitter (the KO cam's: the fighter of the last ComboCounts on the
    /// victim up to the ring-out, else its most recent attacker the tick before it).
    pub victim: i32,
    pub hitter: Option<i32>,
}

/// The speed of the tick stepped from `next` ticks, the winning step ending at `ko`.
pub fn speed(next: u32, ko: u32) -> f64 {
    if next + 1 > ko.saturating_sub(SLOW_BEFORE) && next < ko + SLOW_AFTER { SLOW } else { 1.0 }
}

/// The play of the match's lead-in before its first hit, ticks (1 s).
// Deviation: the play of the match's clock (PLAY_LEAD, PLAY_TAIL, PLAY_SLOW*) is the port's own design: the beta has
// no replay of a match.
pub const PLAY_LEAD: u32 = 60;
/// Its tail after the moment's end (its last hit, or the ring-out it led to), ticks (0.75 s).
pub const PLAY_TAIL: u32 = 45;
/// Its slow part, around the last hit: from PLAY_SLOW_BEFORE ticks before to PLAY_SLOW_AFTER after, at PLAY_SLOW.
pub const PLAY_SLOW_BEFORE: u32 = 8;
pub const PLAY_SLOW_AFTER: u32 = 30;
pub const PLAY_SLOW: f64 = 0.35;

/// The play of the match's speed of the tick stepped from `next` ticks, its last hit's step ending at `last`: 1x but
/// slowed for the last hit.
pub fn play_speed(next: u32, last: u32) -> f64 {
    if next + 1 > last.saturating_sub(PLAY_SLOW_BEFORE) && next < last + PLAY_SLOW_AFTER { PLAY_SLOW } else { 1.0 }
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
    let part = Part {
        start: want.max(kept.tick),
        key: win.tick,
        end: (win.tick + SLOW_AFTER).min(file.header.ticks),
        victim,
        hitter: None,
        checks: vec![(win.tick, win.hash)],
        musts: vec![(win.tick, Must::Ko)],
    };
    dry_run(file, kept, &part, &|t| keep.view(t), keep.tan_half(), game_dist)
}

/// The play of the match's dry run (`keep.play()`: its best moment, from the state pinned before it) to the
/// moment's end, and its re-run made ready at its start (PLAY_LEAD before the first hit, where the pinned state
/// allows). Its checks: the World's hash at the pin's check (a later save's), else at the win, the dry run going on
/// past the moment's end to reach it; the win's too when the moment runs that far; and the moment's own last hit and
/// ring-out at their ticks. Err: why there is none.
pub fn prepare_play(file: &ReplayFile, keep: &Keep, game_dist: f64) -> Result<Rerun, String> {
    let best = keep.pick().best().ok_or("no moment scored")?;
    let (m, pinned) = keep.play().ok_or("no state kept before the moment")?;
    debug_assert_eq!(m, best);
    let start = m.first.saturating_sub(PLAY_LEAD).max(pinned.kept.tick);
    let end = (m.end() + PLAY_TAIL).min(file.header.ticks);
    let win = keep.win().map(|w| (w.tick, w.hash));
    let mut checks: Vec<(u32, u64)> = pinned.check.or(win).into_iter().collect();
    if let Some(w) = win.filter(|w| w.0 <= end && !checks.contains(w)) {
        checks.push(w);
    }
    let mut musts = vec![(m.last, Must::Hit(m.hitter))];
    if let Some(ko) = m.ko {
        musts.push((ko, Must::Ko));
    }
    let part = Part { start, key: m.last, end, victim: m.victim, hitter: Some(m.hitter), checks, musts };
    dry_run(file, &pinned.kept, &part, &|t| pinned.view(t), keep.tan_half(), game_dist)
}

/// What a re-run's tick must show.
#[derive(Clone, Copy, Debug)]
enum Must {
    /// The victim's ring-out.
    Ko,
    /// A combo hit of this fighter on the victim.
    Hit(i32),
}

/// A part of the match to re-run.
struct Part {
    /// The ticks stepped at its first shown tick, its key tick (the ring-out, the last hit), its end.
    start: u32,
    key: u32,
    end: u32,
    /// The fighters it frames (the hitter found by the dry run where None).
    victim: i32,
    hitter: Option<i32>,
    /// The ticks whose World's hash the re-run must reach (the dry run goes on past the end to them, within the file).
    checks: Vec<(u32, u64)>,
    musts: Vec<(u32, Must)>,
}

fn dry_run(
    file: &ReplayFile,
    kept: &Kept,
    part: &Part,
    views: &dyn Fn(u32) -> Option<GameView>,
    tan_half: [f64; 2],
    game_dist: f64,
) -> Result<Rerun, String> {
    let (start, key, end, victim) = (part.start, part.key, part.end, part.victim);
    let mut world = kept.world.clone();
    world.events.clear();
    let mut bots = kept.bots.clone();
    let mut p = Playback::at(file.clone(), kept.tick, &world, &bots);
    let mut inputs = Vec::new();
    // (from the shown part's start, the frame of each tick stepped: frames[i] is the World after start + i ticks)
    let mut at_start = None;
    let mut frames = Vec::new();
    let mut hitter = part.hitter;
    if kept.tick == start {
        frames.push(seen(&world));
        at_start = Some((world.clone(), bots.clone()));
    }
    let until = part.checks.iter().map(|c| c.0).fold(end, u32::max).min(file.header.ticks);
    while p.ticks() < until {
        if p.tick(&mut world, &mut bots, &mut inputs) != Played::Stepped {
            break;
        }
        let n = p.ticks();
        if part.hitter.is_none() && n <= key {
            for e in &world.events {
                if let mvs_sim::Event::ComboCounts { fighter, juggler, .. } = *e
                    && fighter == victim
                {
                    hitter = Some(juggler);
                }
            }
        }
        for &(t, hash) in &part.checks {
            if n == t && (p.drifted.is_some() || mvs_sim::state::hash_of(&world) != hash) {
                return Err(format!("the re-run is not the match at tick {n}"));
            }
        }
        for &(t, must) in &part.musts {
            if n != t {
                continue;
            }
            let shown = world.events.iter().any(|e| match (e, must) {
                (mvs_sim::Event::Ko { fighter }, Must::Ko) => *fighter == victim,
                (mvs_sim::Event::ComboCounts { fighter, juggler, .. }, Must::Hit(h)) => {
                    *fighter == victim && *juggler == h
                }
                _ => false,
            });
            if !shown {
                return Err(match must {
                    Must::Ko => format!("no ring-out of fighter {victim} at tick {n} in the re-run"),
                    Must::Hit(h) => format!("no hit of fighter {h} on fighter {victim} at tick {n} in the re-run"),
                });
            }
        }
        if n == start {
            let mut w = world.clone();
            w.events.clear();
            at_start = Some((w, bots.clone()));
        }
        if n >= start && n <= end {
            frames.push(seen(&world));
        }
    }
    let reached = p.ticks();
    let (Some((world, bots)), true) = (at_start, part.musts.iter().all(|&(t, _)| t <= reached)) else {
        return Err("the re-run ended before its moment".to_owned());
    };
    let ko = (key - start) as usize;
    // (frames[i] is the World after start + i ticks: the game camera drew that tick's view)
    let views: Vec<_> = (0..frames.len()).map(|i| views(start + i as u32)).collect();
    let hitter = path_hitter(&frames, ko, victim, hitter);
    let mut path =
        path_of(&frames, &views, ko, victim, hitter, game_dist).ok_or("the moment's fighter has no place")?;
    path.tan_half = tan_half;
    let playback = Playback::at(file.clone(), start, &world, &bots);
    Ok(Rerun { playback, world, bots, path, start, ko: key, end, victim, hitter })
}

/// The hitter the path follows: the one given or found, else the victim's most recent attacker the tick before the
/// key tick.
fn path_hitter(frames: &[Seen], ko: usize, victim: i32, hitter: Option<i32>) -> Option<i32> {
    let v = usize::try_from(victim).ok()?;
    let before = frames.get(ko.saturating_sub(1))?;
    hitter.or(before.attackers.get(v).copied().flatten()).filter(|&h| h != victim)
}

/// The director's path from the dry run's frames (`ko` the key tick's: the winning step's, the moment's last hit):
/// the victim's place each tick, the hitter's (`path_hitter`), the blast point (the victim's place at the key tick).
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
