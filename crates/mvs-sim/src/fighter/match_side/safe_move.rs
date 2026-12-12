//! The safe move: a move that will not leave a ledge.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- safe move

/// `safeMoveBegin`: Buff_SafeMoveToPosition (Buffs/Buff_SafeMoveToPosition), a child of
/// Buff_MoveToPosition: the same force move on the same fields (`Ally::buff` the Delay, `move_id` the source), so a
/// test of Buff_MoveToPosition (CheckHasBuff finds a child; Batman's CancelMoveBuffOnEnd, `ally.buff > 0`) sees it,
/// and `Ally::safe` holds what the child adds: the Destination and MovementSpeed. Its class defaults:
/// BufferDistanceToCheckArrive 100, LaunchAtEnd off (finish ClampVelocity 0), CanOverride, DestroyOnKnockedBack
/// (`end_move_buff` at a hit), StateInfo Group 13, BreakGroups 13 and 12.
/// MulticastBeginMove(Destination, bEaseOut, bEaseIn, OverTime) -> BeginMove @1744-2127 (the parent's): MovementSpeed
/// = OverTime / Vector_Distance(owner, (0, Y, Z)) (Divide_FloatFloat: 0 for a distance of 0), Destination = (0, Y,
/// Z); @969-1685: RootMotion_ForceMoveToPoint(None, Destination, OverTime, LaunchAtEnd ? 1 : 2, EndingLaunchVector,
/// 0, no path curve, EaseInOutFloatCurve with both eases, not additive), RootMotionID kept, Delay(OverTime) ->
/// DurationExpired (virtual: the child's @1817). `frames`: the Delay's count as the caller's start makes it
/// (`latent_frames(over_time)` for one started in the frame's mesh tick or pawn graph, as `teleport_to_ally`'s).
// Deviation: no buff entry, so its StateInfo breaks nothing and blocks nothing (Buff_Caught's BlockerGroups [13]
// would refuse Caught while this move is on in the build), and the buff list has no entry for it.
pub fn safe_move_begin(
    w: &mut World,
    f: FighterId,
    dest_x: Real,
    dest_actor_y: Real,
    over_time: Real,
    ease: bool,
    frames: Option<Real>,
) {
    // CanOverride: an older Buff_MoveToPosition goes first.
    end_move_buff(w, f);
    let frames = frames.unwrap_or_else(|| common::latent_frames(over_time));
    safe_begin_move(w, f, dest_x, dest_actor_y, over_time, ease, frames);
}

pub(super) fn safe_begin_move(
    w: &mut World,
    f: FighterId,
    dest_x: Real,
    dest_actor_y: Real,
    over_time: Real,
    ease: bool,
    frames: Real,
) {
    let d = ue::size2d([dest_x - w.fighter(f).body.x, dest_actor_y - fighter::actor_y(w, f)]);
    let t = over_time;
    w.fighter_mut(f).team.ally.safe =
        Some(AllySafe { x: dest_x, y: dest_actor_y, speed: if d == 0.0 { 0.0 } else { t / d } });
    let id = moves::force_move_to_point(w, f, dest_x, dest_actor_y, t, 2.0, 0.0, 0.0, 0.0, ease);
    let a = &mut w.fighter_mut(f).team.ally;
    a.move_id = math::to_int32(id);
    a.buff = frames;
}

/// The object type WorldStatic of the queries.
pub(super) const OBJ_WORLD_STATIC: Real = 0.0;

/// `safeMoveTick`: ReceiveTick @25-1783 (authority, the owner a BP_FighterCharacter):
/// SphereTraceSingleForObjects from the owner's location to location + Normal(Destination - location) x 100, radius
/// 30, object types [WorldStatic], no actors to ignore but self (the buff). A hit whose HitActor is no
/// BP_FighterCharacter (@761), whose HitComponent's GetCollisionEnabled is 3 QueryAndPhysics (@1008), whose
/// CopyArrayOfMoveIgnoreComponents does not hold the owner's CapsuleComponent (@1270) and that is not in the
/// capsule's own list (@1445-1769) -> K2_DestroyActor @1783 (EndPlay: the source removed by its id). The capsule's
/// list is the stage platforms the fighter ignores (MoveIgnoreComponents, `plat_ignored`). True when it ended the
/// move.
// Unverified: a body's CollisionEnabled is not kept by the trace: every WorldStatic body is taken as QueryAndPhysics,
// and a spawned actor's body as holding no move-ignore list; the tick's place in the frame (here after the mesh tick,
// before the latent Delay, as AActor::Tick runs ReceiveTick before ProcessLatentActions) and whether a buff spawned
// in the frame ticks in it are not read.
pub fn safe_move_tick(w: &mut World, f: FighterId) -> bool {
    let Some(s) = w.fighter(f).team.ally.safe.as_ref() else { return false };
    let (sx, sy) = (s.x, s.y);
    let (fx, fy) = (w.fighter(f).body.x, fighter::actor_y(w, f));
    let (dx, dy) = (sx - fx, sy - fy);
    // Normal(V, 0.0001) (142f7adf0): InvSqrt, zero for a squared size under the tolerance.
    let (nx, ny) = unit(dx, dy);
    let mut hits = std::mem::take(&mut w.fighter_mut(f).bufs.hits);
    traces::sphere_trace_multi_for_objects(
        w,
        fx,
        fy,
        fx + nx * 100.0,
        fy + ny * 100.0,
        30.0,
        &[OBJ_WORLD_STATIC],
        &[],
        None,
        &mut hits,
    );
    // The Single trace: the first blocking hit.
    let first = hits.first().copied();
    hits.clear();
    w.fighter_mut(f).bufs.hits = hits;
    let Some(h) = first else { return false };
    if let Some(ActorRef::Fighter(o)) = h.actor
        && common::peers(w).contains(&o)
    {
        return false;
    }
    if h.platform >= 0 && (w.fighter(f).platforms.plat_ignored.wrapping_shr(h.platform.cast_unsigned()) & 1) == 1 {
        return false;
    }
    end_move_buff(w, f);
    true
}

/// `safeMoveExpired`: DurationExpired @1817-2147 (the child's override):
/// Vector_Distance(owner, Destination) > BufferDistanceToCheckArrive (100): MulticastBeginMove(Destination, true,
/// true, that distance x MovementSpeed), the parent's BeginMove again (a new source and a new Delay, started by the
/// resumed Delay: counted from the next frame); else the parent's DurationExpired @10 -> K2_DestroyActor.
pub fn safe_move_expired(w: &mut World, f: FighterId) {
    let s = w.fighter(f).team.ally.safe.as_ref().expect("a safe move");
    let (sx, sy, speed) = (s.x, s.y, s.speed);
    let d = ue::size2d([sx - w.fighter(f).body.x, sy - fighter::actor_y(w, f)]);
    if d > 100.0 {
        let t = d * speed;
        safe_begin_move(w, f, sx, sy, t, true, common::latent_frames(t));
    } else {
        end_move_buff(w, f);
    }
}
