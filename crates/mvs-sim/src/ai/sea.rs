//! (the port's own) A bot on a stage with a sea (a custom map's, `StageData.sea`): it keeps out of deep water where
//! it can. A bot walking on an island stops short of an edge with deep water past it, and a bot swimming heads for
//! the nearest island it can stand on and strokes up onto it. A solid that is off (a pond's broken ice) is no
//! island; an edge stops a walking bot only where the water is past it
//! (a pond's sea covers only its span). Nothing changes on a stage without a sea.
//!
//! Deviation: the build's bots know no water (the beta has no stage with a sea); this steering over the tree's input
//! is the port's own.

use crate::Real;
use crate::fighter::FighterId;
use crate::input::InputState;
use crate::math::narrow;
use crate::world::World;
use crate::world::own_rules;

/// How far ahead (cm) of a walking bot deep water stops it.
const EDGE_STOP: Real = 120.0;
/// Water up to this deep (cm) over an island's top is wading: the island can still be stood on.
const WADE: Real = 60.0;
/// The ticks between a swimming bot's strokes.
const STROKE_EVERY: i32 = 12;
/// How far over an island's top (cm) a swimmer's feet must be before it stops stroking.
const STROKE_OVER: Real = 40.0;

/// The tops a fighter can stand on with the sea at `level`: (left, right, top) in sim terms, the main floor's box
/// and every solid that is on (a pond's broken ice is not) whose top is over the water or under it by `WADE` at
/// most.
fn tops(w: &World, level: Real) -> Vec<(Real, Real, Real)> {
    if super::support::external(w) {
        return super::support::tops(w).into_iter().filter(|&(_, _, top)| top > level - WADE).collect();
    }
    let s = &w.data.stage;
    let side = |c: &[f64], h: &[f64]| (narrow(-(c[1] + h[1])), narrow(-(c[1] - h[1])), narrow(c[2] + h[2]));
    let on = |k: usize| w.stage_run.as_ref().and_then(|r| r.solids.get(k)).is_none_or(|x| x.enabled);
    std::iter::once(side(&s.floor.center, &s.floor.half_extent))
        .chain(
            s.solids.iter().flatten().enumerate().filter(|&(k, _)| on(k)).map(|(_, b)| side(&b.center, &b.half_extent)),
        )
        .filter(|&(_, _, top)| top > level - WADE)
        .collect()
}

/// The horizontal distance from `x` to a top's span (0 over it).
fn gap(x: Real, (l, r, _): (Real, Real, Real)) -> Real {
    if x < l {
        l - x
    } else if x > r {
        x - r
    } else {
        0.0
    }
}

/// The input `i` of the bot `me` steered out of deep water (a stage with a sea only; a dead bot and one in hitstun
/// left as they are). A function of the World alone: no state to roll back.
pub fn steer(w: &World, me: FighterId, i: &mut InputState) {
    if w.data.stage.sea.is_none() || w.fighter(me).life.dead > 0.0 || crate::fighter::in_hitstun(w, me) {
        return;
    }
    let Some(wa) = own_rules::water(w) else { return };
    let tops = tops(w, wa.level);
    let x = w.fighter(me).body.x;
    // (in the water over no top it can stand on: swimming, or down on the sea's bed)
    let over = tops.iter().any(|&t| gap(x, t) <= 0.0);
    if own_rules::water_depth(w, me) > 0.0 && !over {
        let near = tops.iter().copied().min_by(|&a, &b| gap(x, a).total_cmp(&gap(x, b)));
        let Some((l, _, top)) = near else { return };
        i.x = if x < l { 1.0 } else { -1.0 };
        i.call_x = true;
        let feet = w.fighter(me).body.y - crate::fighter::body::cap_half(w, me);
        i.jump = feet < top + STROKE_OVER && w.flow.tick.rem_euclid(STROKE_EVERY) == 0;
        return;
    }
    if crate::fighter::grounded(w, me) && i.x != 0.0 {
        let ahead = x + if i.x > 0.0 { EDGE_STOP } else { -EDGE_STOP };
        if wa.covers(ahead) && !tops.iter().any(|&t| gap(ahead, t) <= 0.0) {
            i.x = 0.0;
            i.call_x = true;
        }
    }
}
