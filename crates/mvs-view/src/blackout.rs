//! (the port's own) The Chaos rule Blackout as this screen draws it: the picture dark but for a pool of light on each
//! fighter in play (`mvs_sim::world::own_rules::blackout_at` says how far the dark is in). The pools follow the views'
//! places between two ticks; `mvs-render` `blackout.rs` draws them.
//!
//! A pool is a match fighter's (`pawns::match_fighters`: the players, or a mode's pawns), never a minion's or a
//! spawned actor's: Jerry, Bugs' safe and the Meeseeks are seen only inside a fighter's pool. A fighter not shown (rung
//! out, waiting to respawn) has none, and neither has one Ghosts hides from this screen, which the pool would give
//! away. A fighter off the screen's edge keeps its pool where it stands, so its light shows at the edge as it nears.

use mvs_sim::World;

use crate::ghost::Ghost;
use crate::pose::ViewPoser;

/// The most pools drawn (the look's rows hold eight).
pub const POOLS: usize = 8;
/// A pool's radius (cm) on a fighter of `POOL_HALF` standing half height or less, the one number that sizes every
/// pool: a taller fighter's grows from it.
pub const POOL_RADIUS: f32 = 190.0;
/// The standing capsule half height (cm) of a fighter of the common size; a taller one (a Giant, the Iron Giant) has
/// a pool as much larger.
pub const POOL_HALF: f32 = 200.0;

/// One fighter's pool.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pool {
    /// Its middle in the fighters' plane (UE Y and Z, cm).
    pub y: f32,
    pub z: f32,
    /// Its radius (cm).
    pub radius: f32,
}

/// Blackout this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blackout {
    /// How far the dark is in (0..1).
    pub fade: f32,
    /// The fighters' pools, at most `POOLS`, the players first.
    pub pools: Vec<Pool>,
}

/// Blackout as this screen draws it between the last tick (`alpha` 0) and the latest (1), None while it is off.
#[allow(clippy::cast_possible_truncation, reason = "the look's float32 rows")]
pub fn blackout(w: &World, poser: &ViewPoser, alpha: f32) -> Option<Blackout> {
    let fade = mvs_sim::world::own_rules::blackout_at(w, alpha - 1.0)?;
    let mut pools = Vec::with_capacity(POOLS);
    for f in mvs_sim::world::pawns::match_fighters_iter(w) {
        if pools.len() == POOLS {
            break;
        }
        if poser.ghost(w, f) == Ghost::Hidden {
            continue;
        }
        let Some(p) = poser.hud_point(w, f, alpha) else { continue };
        let half = mvs_sim::fighter::cap_half(w, f);
        // (sim x is UE -Y)
        pools.push(Pool { y: -p.x as f32, z: p.y as f32, radius: POOL_RADIUS * (half / POOL_HALF).max(1.0) });
    }
    Some(Blackout { fade, pools })
}
