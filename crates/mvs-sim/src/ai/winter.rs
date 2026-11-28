//! (the port's own) A bot on a stage with winter hazards (a custom map's, `StageData.winter`): it keeps off the
//! pond's cracked ice where it can and out from under a shaking or falling icicle. A bot standing idle on cracked ice
//! (its tree's stick let go) walks off it the nearer way, and none fast falls onto it; one chasing or fleeing over it
//! is let be (a bot kept off the middle of the stage stops fighting). Out of the broken pond's water `ai::sea` swims
//! it to the bank or the square. A bot standing under an icicle's tell or fall steps out from under it to the side
//! that has ground, and one walking toward it stops short. Nothing changes on a stage without winter hazards, with
//! the Hazards switch off, or for a bot that attacks or is in hitstun.
//!
//! Deviation: the build's bots know no winter hazards (the beta has none); this steering over the tree's input is the
//! port's own.

use crate::Real;
use crate::fighter::FighterId;
use crate::input::InputState;
use crate::world::World;
use crate::world::winter::{self, IcicleState};

/// How far (cm) past an icicle's half width and a fighter's radius the room under it reaches, each side.
const ICICLE_ROOM: Real = 30.0;
/// How far ahead (cm) of a walking bot an icicle's room stops it.
const ICICLE_AHEAD: Real = 60.0;
/// How far (cm) over or under a bot's feet the ground beside an icicle may be and still count as a place to go.
const SAME_GROUND: Real = 40.0;

/// The input `i` of the bot `me` steered off the cracked ice and out from under an icicle's fall (a stage with winter
/// hazards only; a dead bot, one in hitstun and an attack's tick left as they are: a held dodge is steered too, its
/// roll then goes the steered way). A function of the
/// World alone: no state to roll back.
pub fn steer(w: &World, me: FighterId, i: &mut InputState) {
    if w.data.stage.winter.is_none() || !w.setup.allow_hazards {
        return;
    }
    if w.fighter(me).life.dead > 0.0 || crate::fighter::in_hitstun(w, me) || i.attack || i.special {
        return;
    }
    if icicles(w, me, i) {
        return;
    }
    ice(w, me, i);
}

/// Off the cracked ice: standing on it idle, walk to its nearer end; over it in the air, no fast fall.
fn ice(w: &World, me: FighterId, i: &mut InputState) {
    let Some(ice) = winter::pond_ice_at(w, 0.0).filter(|p| p.cracks >= 1 && p.refreeze.is_none()) else { return };
    let b = &w.fighter(me).body;
    if b.x < ice.left || b.x > ice.right {
        return;
    }
    let feet = b.y - crate::fighter::body::cap_half(w, me);
    if feet < ice.top - 8.0 {
        return;
    }
    if crate::fighter::grounded(w, me) {
        // (on the ice itself, not on a roof's deck over it)
        if feet <= ice.top + 8.0 && i.x == 0.0 {
            i.x = if b.x - ice.left < ice.right - b.x { -1.0 } else { 1.0 };
            i.call_x = true;
        }
    } else if i.y < 0.0 || i.down_btn {
        (i.y, i.down_btn) = (0.0, false);
        i.call_y = true;
    }
}

/// Out from under an icicle shaking or falling over the bot's feet: grounded under it, the stick points to the nearer
/// side that has ground at the bot's height (the other side's when that one has none; let be when neither has);
/// walking toward one, the stick is let go short of it. Whether it steered.
fn icicles(w: &World, me: FighterId, i: &mut InputState) -> bool {
    if !crate::fighter::grounded(w, me) {
        return false;
    }
    let b = &w.fighter(me).body;
    let (x, feet) = (b.x, b.y - crate::fighter::body::cap_half(w, me));
    let room = winter::ICICLE_HALF + crate::fighter::body::cap_radius(w, me) + ICICLE_ROOM;
    let falling = winter::icicles_at(w, 0.0).into_iter().filter(|c| match c.state {
        IcicleState::Shaking { .. } => c.root > feet,
        IcicleState::Falling { tip } => tip > feet,
        _ => false,
    });
    for c in falling {
        let off = x - c.x;
        if off.abs() < room {
            let ground =
                |to: Real| winter::top_under(w, to, feet + SAME_GROUND).is_some_and(|top| top >= feet - SAME_GROUND);
            let near = if off >= 0.0 { 1.0 } else { -1.0 };
            let Some(dir) = [near, -near].into_iter().find(|&d| ground(c.x + d * (room + 10.0))) else { return false };
            i.x = dir;
            i.call_x = true;
            return true;
        }
        if i.x != 0.0 && (i.x > 0.0) == (off < 0.0) && off.abs() < room + ICICLE_AHEAD {
            i.x = 0.0;
            i.call_x = true;
            return true;
        }
    }
    false
}
