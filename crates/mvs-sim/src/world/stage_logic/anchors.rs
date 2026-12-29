//! A moving blast region and its respawn anchors are one change. Reject a region without
//! room above any current support, and leave the native sudden-death shrink in charge once begun.

use super::{Logic, StageLogic, Trigger, World};
use crate::fighter::body;
use crate::math::{max, min, narrow};
use crate::world::spawned_platform::BlockKind;
use crate::world::{BlastBounds, SpawnPoint, blast};
use crate::{Real, real};
use mvs_collision::Ground;

pub(super) fn place(w: &mut World, logic: &Logic, run: &mut StageLogic) {
    if w.stage_logic.respawns.is_empty() || w.flow.blast_shrink_tick >= 0 {
        return;
    }
    let area = logic.objects.iter().zip(&run.objects).enumerate().find_map(|(i, (spec, state))| {
        let [l, b, r, t] = spec.bounds?;
        state.active.then_some((
            i,
            BlastBounds {
                left: real(l + state.x),
                right: real(r + state.x),
                bottom: real(b + state.y),
                top: real(t + state.y),
            },
        ))
    });
    let base = w.stage.ko_box0;
    let original = BlastBounds { left: -base.y[1], right: -base.y[0], bottom: base.z[0], top: base.z[1] };
    let bounds = area.map_or(original, |(_, b)| b);
    let mut supports = w.blocker_shapes_read(BlockKind::Pawn);
    supports.boxes.push(w.stage.ground);
    supports.boxes.extend(supports.polys.iter().map(|p| p.bounds()));
    let mut starts = w.stage_logic.respawns.to_vec();
    for (i, start) in starts.iter_mut().enumerate() {
        let Some(&fighter) = w.players.get(i) else { continue };
        let request = logic.objects.iter().zip(&run.objects).find_map(|(spec, state)| {
            let anchor = spec.respawn?;
            (state.active && usize::from(anchor.slot) == i).then_some(SpawnPoint {
                x: real(anchor.at[0] + state.x),
                y: real(anchor.at[1] + state.y),
                facing: start.facing,
            })
        });
        if request.is_none() && area.is_none() {
            continue;
        }
        let radius = body::cap_radius(w, fighter);
        let half = body::cap_half(w, fighter);
        if let Some(point) = resolve(request.unwrap_or(*start), &supports.boxes, bounds, radius, half) {
            *start = point;
        } else if let Some((index, _)) = area {
            run.event(Trigger::Blocked, index, super::slot(i), 0, 0, 0);
            return;
        }
    }
    w.stage.respawns = starts;
    let k = &mut w.stage.ko_box;
    k.y = [-bounds.right, -bounds.left];
    k.z = [bounds.bottom, bounds.top];
    k.center[1] = (k.y[0] + k.y[1]) * 0.5;
    k.center[2] = (k.z[0] + k.z[1]) * 0.5;
    w.stage.blast = bounds;
    w.stage.blast_outer = blast::outer_of(bounds);
    if w.setup.physics.shrinking_arena || w.setup.physics.blast_zone != 100 {
        blast::apply_room_bounds(w, 0.0);
    }
}

/// Pick the nearest supported x and raise the candidate above any overlapping slabs. The
/// conservative polygon boxes also keep a newly arriving capsule away from a turning support.
fn resolve(start: SpawnPoint, supports: &[Ground], bounds: BlastBounds, r: Real, h: Real) -> Option<SpawnPoint> {
    let mut best = None;
    let mut distance = Real::INFINITY;
    for s in supports {
        let l = max(narrow(s.left), bounds.left + r);
        let right = min(narrow(s.right), bounds.right - r);
        if l > right || narrow(s.top) < bounds.bottom {
            continue;
        }
        let x = min(max(l, start.x), right);
        let dx = (x - start.x).abs();
        if dx >= distance {
            continue;
        }
        let mut y = max(narrow(s.top) + h + 1.0, min(bounds.top - h - 1.0, start.y));
        // A bounded number of stacked platforms can move the anchor. Refuse a crowded column.
        for _ in 0..8 {
            if y + h >= bounds.top {
                break;
            }
            let mut up = y;
            for other in supports {
                if x + r > narrow(other.left)
                    && x - r < narrow(other.right)
                    && y + h > narrow(other.bottom)
                    && y - h < narrow(other.top)
                {
                    up = max(up, narrow(other.top) + h + 1.0);
                }
            }
            if up == y {
                distance = dx;
                best = Some(SpawnPoint { x, y, facing: start.facing });
                break;
            }
            y = up;
        }
        if distance == 0.0 {
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respawn_moves_above_an_occupied_column_or_declines_the_new_bounds() {
        let supports = [Ground { left: -50.0, right: 50.0, bottom: 10.0, top: 50.0 }];
        let start = SpawnPoint { x: 80.0, y: 30.0, facing: -1.0 };
        let mut bounds = BlastBounds { left: -100.0, right: 100.0, bottom: 0.0, top: 150.0 };
        let resolved = resolve(start, &supports, bounds, 12.0, 30.0).unwrap();
        assert_eq!((resolved.x, resolved.y, resolved.facing), (50.0, 81.0, -1.0));
        bounds.top = 100.0;
        assert!(resolve(start, &supports, bounds, 12.0, 30.0).is_none());
    }
}
