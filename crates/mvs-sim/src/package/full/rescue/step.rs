//! A perk can replace the rest of a travel window with a teleport
//! across the nearest enemy in front of the fighter.
use super::STEP;
use crate::{
    Real, World,
    combat::buffs::buff_of,
    fighter::{
        FighterId, actor_y, cap_radius, capsule_half,
        moves::{complete_remove_move, teleport_move},
        set_facing, set_grounded,
    },
    math::ue::size2d,
    package::full::travel,
    registry::props::num,
    world::pawns::match_fighters_iter,
};
use mvs_data::{CharData, Value};
use serde::{Deserialize, Serialize};

const KEY: &str = "@step_limits";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    reach: Real,
    height: Real,
    gap: Real,
    max_travel: Real,
}

impl Step {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        if !(0.01..=65535.).contains(&self.reach)
            || !(0.01..=65535.).contains(&self.max_travel)
            || !(0.0..=65535.).contains(&self.height)
            || !(0.0..=65535.).contains(&self.gap)
            || self.gap >= self.max_travel
        {
            return Err("status.rescue.step requires positive reach and max_travel, nonnegative height and gap below max_travel, all at most 65535".into());
        }
        d.fighter.pawn.insert(KEY.into(), Value::Obj(super::properties(&self)?));
        Ok(())
    }

    fn distance(&self, ahead: Real, dy: Real, travel: Real) -> Option<Real> {
        if ahead <= 0. || ahead > self.reach || dy.abs() > self.height || travel.abs() > self.max_travel {
            return None;
        }
        Some(size2d([ahead, dy]))
    }
}

pub(super) fn validate_links(d: &CharData) -> Result<(), String> {
    let active = d.fighter.pawn.contains_key(KEY);
    if active && !travel::has_guard(d) {
        return Err("status.rescue.step requires travel with a blast margin".into());
    }
    if !active && d.fighter.montages.values().any(|m| m.notifies.iter().any(|n| n.cls == STEP)) {
        return Err("@step_behind requires status.rescue.step".into());
    }
    Ok(())
}

fn settings(w: &World, f: FighterId) -> Option<Step> {
    buff_of(w, f, super::class(w, f, STEP)?)?;
    let p = w.char_data(f).fighter.pawn.get(KEY)?.as_obj()?;
    Some(Step {
        reach: num(p, "reach")?,
        height: num(p, "height")?,
        gap: num(p, "gap")?,
        max_travel: num(p, "max_travel")?,
    })
}

pub(super) fn run(w: &mut World, f: FighterId) {
    let Some(limits) = settings(w, f) else { return };
    let me = w.fighter(f);
    let (face, x, y) = (me.body.facing_dir, me.body.x, actor_y(w, f));
    let mut best: Option<(Real, FighterId, Real, Real)> = None;
    for other in match_fighters_iter(w) {
        let target = w.fighter(other);
        if other == f || target.life.dead != 0. || target.team.team == me.team.team || target.moves.pull.is_some() {
            continue;
        }
        let oy = actor_y(w, other);
        let tx = target.body.x + face * (cap_radius(w, other) + cap_radius(w, f) + limits.gap);
        let ty = oy - capsule_half(w, other) + capsule_half(w, f);
        let Some(dist) = limits.distance((target.body.x - x) * face, oy - y, tx - x) else { continue };
        if travel::inside(w, f, tx, ty) && best.is_none_or(|(d, ..)| dist < d) {
            best = Some((dist, other, tx, ty));
        }
    }
    let Some((_, other, tx, ty)) = best else { return };
    let (floor, base) = (w.fighter(other).body.on_floor, w.fighter(other).platforms.base);
    let cmds: Vec<_> = w.fighter(f).moves.move_cmds.iter().map(|cmd| cmd.idx).collect();
    for idx in cmds {
        complete_remove_move(w, f, idx)
    }
    travel::cancel(w, f);
    let body = &mut w.fighter_mut(f).body;
    body.vx = 0.;
    body.vy = 0.;
    teleport_move(w, f, tx, ty);
    set_grounded(w, f, floor);
    w.fighter_mut(f).platforms.base = if floor { base } else { None };
    set_facing(w, f, -face);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn landing_cap_and_enemy_range_are_independent() {
        let limits = Step { reach: 40., height: 5., gap: 4., max_travel: 60. };
        assert!(limits.distance(40., -5., -60.).is_some());
        for (ahead, dy, travel) in [(0., 0., 12.), (-1., 0., 11.), (41., 0., 48.), (30., 6., 52.), (39., 0., 61.)] {
            assert!(limits.distance(ahead, dy, travel).is_none());
        }
    }
}
