//! What a fighter does with and to its ally.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- ally

/// `allyProps`: the pawn's Comp_Pawn_TeleportToAlly.
pub(super) fn ally_props(w: &World, f: FighterId) -> &Props {
    pawn_comp(common::data_of(w, f), "Comp_Pawn_TeleportToAlly_GEN_VARIABLE").unwrap_or(&NO_PROPS)
}

/// The distance of two fighters' actor locations (float).
pub(super) fn ally_distance(w: &World, a: FighterId, b: FighterId) -> Real {
    let (ax, bx) = (w.fighter(a).body.x, w.fighter(b).body.x);
    ue::size2d([bx - ax, fighter::actor_y(w, b) - fighter::actor_y(w, a)])
}

/// GetAllies' entry test: another player of the team, not waiting for its respawn.
pub(super) fn is_ally(w: &World, f: FighterId, o: FighterId) -> bool {
    let (a, b) = (w.fighter(f), w.fighter(o));
    o != f && b.team.team == a.team.team && b.life.dead <= 0.0 && !b.life.is_minion
}

/// `allyNotWithinRange`: AllyNotWithinRangeCondition.Check (@5-1466): AllyNotWithinRange =
/// false, then for every valid entry of the owner's Comp_Actor_Destructible.GetAllies: AllyNotWithinRange =
/// GetDistanceTo(owner) >= 2250 (the last one stays) and Array_Add to the condition's ListOfAllies; the result is
/// ListOfAllies empty OR AllyNotWithinRange.
// Deviation: ListOfAllies is never cleared and the condition object is the montage notify's instance, so in the
// build a check without allies answers false once any earlier check (of any match of the session) had one; taken
// here as empty at every check. With two or more allies the last one of GetAllies (`common::allies`' order) answers.
pub fn ally_not_within_range(w: &World, f: FighterId) -> bool {
    common::last_ally(w, f).is_none_or(|o| ally_distance(w, f, o) >= 2250.0)
}

/// `alliesWithinDashDistance`: AlliesWithinDashDistance.Check: false without the owner's
/// Comp_Actor_Destructible (@5-85) or its Comp_Pawn_TeleportToAlly (@169-249), or with GetAllies empty (@333-471);
/// else true at the first ally with Vector_Distance(ally location, owner location) <= the component's DashDistance
/// (@752-1027, inclusive, a break at the first), false when none is (@1043). No IsValid on an entry.
/// GetAllies returns the component's Allies as they stand (Comp_Actor_Destructible GetAllies @0). The list is kept by
/// the component: every player of the owner's TeamIndex with a valid pawn other than the owner is added at BeginPlay
/// (after a Delay(0), @964 -> @132-558 -> @1821-2269) and at the game mode's player-respawned broadcast
/// (@1420-1796), and removed at its player-knocked-out broadcast (@1019-1395 -> @2338). So a knocked-out ally is not
/// in the list while it waits: left out here as in `ally_not_within_range`.
/// DashDistance's class default is 1500 (Comp_Pawn_TeleportToAlly CDO; every exported instance serializes 2250).
// Unverified: the allies in the sim's order (the build's is GetAllPlayers order, then respawn order: any ally in
// range answers the same); the removal needs the loser's pawn still valid at the knock-out broadcast (@1959), which
// is native order, not read: a stale entry would be measured where the pawn was.
pub fn allies_within_dash_distance(w: &World, f: FighterId) -> bool {
    let Some(comp) = common::data_of(w, f).fighter.components.pawn.get("Comp_Pawn_TeleportToAlly_GEN_VARIABLE") else {
        return false;
    };
    let d = comp.p.as_obj().and_then(|p| num(p, "DashDistance")).unwrap_or(1500.0);
    common::peers(w).iter().any(|&o| is_ally(w, f, o) && ally_distance(w, f, o) <= d)
}

/// The place of a spawned actor in the sim (`a.x`), `None` for a class the sim gives none.
pub(super) fn spawned_x(w: &World, a: ActorRef) -> Option<Real> {
    match a {
        ActorRef::Projectile(id) => w.actors.projectiles.get(id).map(|p| p.x),
        ActorRef::Item(id) => w.actors.items.get(id).map(|p| p.x),
        ActorRef::Actor(id) => crate::actors::world_actor::world_actor_x(w, id),
        ActorRef::Marker(id) => w.actors.markers.get(id).map(|p| p.x),
        ActorRef::Ship(id) => w.actors.ships.get(id).map(|p| p.x),
        ActorRef::Mortar(id) => w.actors.mortars.get(id).map(|p| p.x),
        ActorRef::AimPunch(id) => w.actors.aim_punches.get(id).map(|p| p.x),
        ActorRef::Accelerator(id) => w.actors.accelerators.get(id).map(|p| p.x),
        ActorRef::Fighter(_) | ActorRef::Stage(_) | ActorRef::Buff(_) => None,
    }
}

/// A spawned actor's `dead` and `cls`; `None` for one gone from its arena.
pub(super) fn spawned_state(w: &World, a: ActorRef) -> Option<(bool, Name)> {
    match a {
        ActorRef::Projectile(id) => w.actors.projectiles.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Item(id) => w.actors.items.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Actor(id) => w.actors.actors.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Marker(id) => w.actors.markers.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Ship(id) => w.actors.ships.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Mortar(id) => w.actors.mortars.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::AimPunch(id) => w.actors.aim_punches.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Accelerator(id) => w.actors.accelerators.get(id).map(|p| (p.dead, p.cls)),
        ActorRef::Fighter(_) | ActorRef::Stage(_) | ActorRef::Buff(_) => None,
    }
}

/// `faceTowards`: AnimNotify_FaceTowards (Enum_AimTowards bytes from the asset: 0 None,
/// 1 Ally, 2 Closest Enemy, 3 Farthest Enemy, 4 FirstSpawned, 5 LastSpawned; the data exports Target as the byte).
/// Received_NotifyBegin, a switch on Target (@0-225): 1 GetAlly, 2 and 3 GetEnemy, 4 and 5 GetSpawned, anything else
/// returns; a target that is not IsValid does nothing; else RotateOwner(owner, target).
/// GetAlly (@5-1055): the first BP_FighterCharacter (GetAllActorsOfClass) of the owner's TeamIndex that is not the
/// owner and not a NotPlayerCharacter; with UseMaxDistance none when it is further than MaxDistance
/// (IsWithinDistance: Vector_Distance of the actor locations <= MaxDistance), without trying the next.
/// GetEnemy (@5-1047): the same loop with a TeamIndex that differs (@732). "Closest" and "Farthest" are one graph and
/// compare no distance. With UseMaxDistance IsWithinDistance is called @1004 but the test @1045 is on the literal
/// true: the distance never rejects an enemy.
/// GetSpawned (@5-732): the owner's Comp_Spawner "Get Spawned Actor"(SpawnedActorClass, AllObjects false, LastObject
/// = Target == 5, FirstObject = Target == 4) @118, which gives one entry: the first or the last of SpawnedActors
/// filtered by the class (FilterArray @95: a child class passes), of the whole list without a valid class (@955), an
/// empty item when there is none. Without UseMaxDistance entry 0 (@594); with it the first entry within the distance
/// and, when none is, the entry at the last tested index (@673-732): of a list of one that is the same entry, so the
/// distance never rejects a spawned actor either.
/// RotateOwner @158-430: BPI_SetFacingLogic(target Y - owner Y >= 0) (the argument is "facing left"), i.e. left when
/// the target is not at a greater sim x. @476-934: Mesh.K2_SetWorldRotation(FindLookAtRotation(owner, the target's
/// location on the aimed axes)). Received_NotifyEnd @121: Mesh.K2_SetRelativeRotation((0, 0, 0))
/// (`face_towards_end`).
/// SpawnedActors is `Items::spawned_actors` (the world appends at a spawn, an actor counts until it is marked dead,
/// as World.pickSpawned); an actor without a place warns.
// Deviation: the mesh's world rotation (the pose and the hurt shapes turn with it) is not ported, so the end has
// nothing to put back; the fighters in the sim's order, one waiting for its respawn left out.
pub fn face_towards(w: &mut World, f: FighterId, n: NotifyRef) {
    if let Some(x) = face_towards_x(w, f, notify_props(w, f, n)) {
        fighter::set_facing(w, f, if x <= w.fighter(f).body.x { -1.0 } else { 1.0 });
    }
}

/// The target's x of `face_towards`, `None` for no target.
pub(super) fn face_towards_x(w: &World, f: FighterId, p: &Props) -> Option<Real> {
    let t = match p.get("Target") {
        None | Some(Value::Null) => 0.0,
        Some(v) => match v.as_f64() {
            Some(t) => t,
            None => {
                common::warn_text(w, &format!("FaceTowards: Target is not a byte ({v:?})"));
                return None;
            }
        },
    };
    if t == 1.0 || t == 2.0 || t == 3.0 {
        let team = w.fighter(f).team.team;
        let o = common::peers(w).iter().copied().find(|&v| {
            let vf = w.fighter(v);
            // @458 / @652.
            v != f && (vf.team.team == team) == (t == 1.0) && vf.life.dead <= 0.0 && !vf.life.not_player_character
        })?;
        if t == 1.0
            && flag(p, "UseMaxDistance")
            && !matches!(
                ally_distance(w, f, o).partial_cmp(&num(p, "MaxDistance").unwrap_or(0.0)),
                Some(Ordering::Less | Ordering::Equal)
            )
        {
            return None;
        }
        Some(w.fighter(o).body.x)
    } else if t == 4.0 || t == 5.0 {
        let cls = p.get("SpawnedActorClass").and_then(Value::as_str).filter(|s| !s.is_empty());
        let mut s: Option<(ActorRef, Name)> = None;
        for &a in &w.fighter(f).items.spawned_actors {
            let Some((dead, acls)) = spawned_state(w, a) else { continue };
            if dead {
                continue;
            }
            if let Some(c) = cls {
                let an = w.names.str(acls);
                if an != c && !w.registry.actors.get(an).is_some_and(|e| e.parents.contains(&c)) {
                    continue;
                }
            }
            if t == 5.0 || s.is_none() {
                s = Some((a, acls));
            }
        }
        let (a, acls) = s?;
        let x = spawned_x(w, a);
        if x.is_none() {
            common::warn_text(
                w,
                &format!("FaceTowards: the spawned actor has no place in the sim ({})", w.names.str(acls)),
            );
        }
        x
    } else {
        None
    }
}

/// `faceTowardsEnd`: AnimNotify_FaceTowards Received_NotifyEnd (@0-199): the owner's
/// Mesh.K2_SetRelativeRotation((0, 0, 0)), whether the begin found a target or not (a failed cast @107 falls on the
/// same statement). The facing stays.
// Deviation: the sim holds no mesh rotation (the begin's K2_SetWorldRotation is not ported), so there is nothing to
// clear; the port of the begin's aim brings this with it (sim for the hurt shapes, render for the pose).
pub fn face_towards_end(_w: &World, _f: FighterId) {}

/// `teleportToAlly`: TeleportToAlly (ubergraph 6472): Allies cleared, ReachedAlly = false;
/// Allies = the BP_FighterCharacters overlapping the first BlastBoxPlayerExit actor that have the owner's TeamIndex,
/// are not the owner and not a NotPlayerCharacter (@4754-6194). None (@6199): MulticastMoveSuccess(false), NoAlly =
/// true, Delay(0) -> Shield. Else CurrentClosest = the one of the least squared distance (strict <, from 1e12: the
/// first of a tie, @1366-2279); GetDistanceTo it not < DashDistance (@2284-2541): Delay(0) -> Shield. In range:
/// DashMovement (@6758: DashedVFX = SpawnEmitterAttached(DashVFX, Mesh, Root) with the Team parameter; its
/// PlayMontage(null, AirDash) has no mesh and plays nothing), EndRotation = the actor's rotation,
/// SpawnBuffActor(Buff_MoveToPosition, owner, owner, 0, 0.0, true, false) and on it MulticastBeginMove(the ally's
/// location + (X, FacingLeft ? +Y : -Y, Z) of TeleportOffset, false, false, MoveToTime) (@2996-3591); then
/// K2_SetActorRotation(EndRotation) (no change), BPI_IncrementCoopActions, Delay(0) -> Shield (@26-455), and
/// Delay(MoveToTime) -> ReachedAlly = true (@3657).
/// Buff_MoveToPosition: BeginMove (@969-1685) calls RootMotion_ForceMoveToPoint(None, the destination with X 0,
/// OverTime, LaunchAtEnd ? SetVelocity : ClampVelocity, EndingLaunchVector, 0.0, no path curve, no time curve
/// without an ease, not additive), keeps the id and Delay(OverTime) -> K2_DestroyActor; ReceiveEndPlay (@468)
/// removes the source by id; OnOwnerKnockedBack destroys the actor (receiveHit). Its class defaults: LaunchAtEnd
/// off, EndingLaunchVector 0, CanOverride on, state group Move, breaking Move and Held, no blockers.
/// The Delays: one started by the mesh tick's notify is taken to count that frame (the latent actions of an object
/// run after the mesh tick, in its own tick or the world's pass), one started by a resumed Delay counts from the next
/// frame. So with the notify in frame F: Shield in F, the source active from the CMC tick of F + 1, ReachedAlly and
/// the buff's end in F + 12 (0.21 s = 13 counts), the source removed and the velocity clamped by the CMC tick of
/// F + 13, after 12 of the 12.6 ticks of the way, the launch (0, 0, 1) in the pass of F + 13 and taken by the CMC
/// tick of F + 14.
/// Buff_MoveToPosition's graph (BeginMove, the Delay -> K2_DestroyActor, ReceiveEndPlay, OnOwnerKnockedBack) is
/// `Ally::move_id` / `buff`, not a buff actor.
// Unverified: that frame count (no game read). Deviation: the allies in the sim's order and one waiting for its
// respawn left out; the buff is not in the buff list (no StatusUpdate, and a buff that breaks the Move group does
// not end it; the code reads no def); the coop action count is not kept; a spawn blocked by a state group (none of
// the ported buffs blocks Move) would return before the Delays.
pub fn teleport_to_ally(w: &mut World, f: FighterId) {
    w.fighter_mut(f).team.ally.reached = false;
    let (fx, fy, team) = (w.fighter(f).body.x, fighter::actor_y(w, f), w.fighter(f).team.team);
    let mut best = None;
    let mut bd = 1e12;
    for &o in common::peers(w) {
        let of = w.fighter(o);
        // @5013-5254.
        if o == f
            || of.team.team != team
            || of.life.dead > 0.0
            || (of.life.blast_in & 1) == 0
            || of.life.not_player_character
        {
            continue;
        }
        let (dx, dy) = (of.body.x - fx, fighter::actor_y(w, o) - fy);
        let d2 = dx * dx + dy * dy;
        if d2 < bd {
            bd = d2;
            best = Some(o);
        }
    }
    let pr = ally_props(w, f);
    let dash = num(pr, "DashDistance").unwrap_or(0.0);
    let t = num(pr, "MoveToTime").unwrap_or(1.0);
    let off = pr.get("TeleportOffset").and_then(Value::as_obj).unwrap_or(&NO_PROPS);
    let (oy, oz) = (num(off, "Y").unwrap_or(0.0), num(off, "Z").unwrap_or(0.0));
    if best.is_none() {
        w.fighter_mut(f).team.ally.no_ally = true;
    }
    let best = best.filter(|&b| ally_distance(w, f, b) < dash);
    let Some(best) = best else {
        let a = &mut w.fighter_mut(f).team.ally;
        if a.shield <= 0.0 {
            a.shield = 1.0;
        }
        return;
    };
    let tick = crate::real(w.fighter(f).clock.tick);
    w.fighter_mut(f).team.ally.vfx_born = tick;
    // CanOverride: the old actor goes first.
    end_move_buff(w, f);
    let facing = w.fighter(f).body.facing_dir;
    let (bx, by) = (w.fighter(best).body.x, fighter::actor_y(w, best));
    let id = moves::force_move_to_point(
        w,
        f,
        bx + if facing < 0.0 { -oy } else { oy },
        by + oz,
        t,
        2.0,
        0.0,
        0.0,
        0.0,
        false,
    );
    let best_id = crate::real(w.fighter(best).id);
    let a = &mut w.fighter_mut(f).team.ally;
    a.move_id = math::to_int32(id);
    a.buff = common::latent_frames(t);
    a.cast = best_id;
    if a.shield <= 0.0 {
        a.shield = 1.0;
    }
    if a.reach <= 0.0 {
        a.reach = common::latent_frames(t);
    }
}

/// `endMoveBuff`.
pub fn end_move_buff(w: &mut World, f: FighterId) {
    let id = w.fighter(f).team.ally.move_id;
    if id != 0 {
        moves::remove_force_move(w, f, id);
    }
    let a = &mut w.fighter_mut(f).team.ally;
    a.move_id = 0;
    a.buff = 0.0;
    a.safe = None;
}

/// `allyTransferTick`: the graph's pending Delays, after the frame's mesh tick. Shield
/// (@7697-8558): PlayMontage(Mesh, the montage, 'Montage Play Rate', 0.0); with UseNewMontageForNoAlly and NoAlly the
/// NoAlly montages by the ally's IsMovingOnGround, else GroundShield / AirShield by it (without
/// UseNewMontageForNoAlly a NoAlly picks them by the owner's). Then (@803-1053) Delay(MoveToTime) ->
/// LaunchCharacter((0, 0, 1), XY and Z override) -> Delay(0.5) -> DestroyVFX, on every path, also the ones without a
/// move.
// Deviation: the montage starts as an attack's does here (startMontage: a new AttackID and BeginAttack); the build
// plays it on the mesh without the BranchManager.
pub fn ally_transfer_tick(w: &mut World, f: FighterId) {
    {
        let fm = w.fighter_mut(f);
        let dead = fm.life.dead > 0.0;
        let a = &mut fm.team.ally;
        if a.vfx > 0.0 {
            a.vfx -= 1.0;
            if a.vfx == 0.0 {
                a.vfx_born = -1.0;
            }
        }
        if a.launch > 0.0 {
            a.launch -= 1.0;
            if a.launch == 0.0 {
                if !dead {
                    fm.moves.impulse = Some(moves::Impulse { vx: 0.0, vy: 1.0, xy: true, kind: 0, z: true, d: None });
                    // A direct LaunchCharacter, as CancelJump's.
                    fm.moves.hit_launch = true;
                }
                fm.team.ally.vfx = common::latent_frames(0.5);
            }
        }
        let a = &mut fm.team.ally;
        if a.reach > 0.0 {
            a.reach -= 1.0;
            if a.reach == 0.0 {
                a.reached = true;
            }
        }
    }
    let a = &w.fighter(f).team.ally;
    // Destroyed by its tick when it answers true.
    if !(a.safe.is_some() && a.buff > 0.0 && safe_move_tick(w, f)) {
        let a = &mut w.fighter_mut(f).team.ally;
        if a.buff > 0.0 {
            a.buff -= 1.0;
            if a.buff == 0.0 {
                if a.safe.is_some() {
                    safe_move_expired(w, f);
                } else {
                    end_move_buff(w, f);
                }
            }
        }
    }
    let a = &mut w.fighter_mut(f).team.ally;
    if a.shield.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return;
    }
    a.shield -= 1.0;
    if a.shield != 0.0 {
        return;
    }
    let (launch, no_ally, cast) = (a.launch, a.no_ally, a.cast);
    let pr = ally_props(w, f);
    let t = num(pr, "MoveToTime").unwrap_or(1.0);
    if launch <= 0.0 {
        w.fighter_mut(f).team.ally.launch = common::latent_frames(t);
    }
    if w.fighter(f).life.dead > 0.0 {
        return;
    }
    let o = if cast >= 0.0 { peer_by_id(w, math::to_int32(cast)) } else { None };
    let on_ground = o.is_some_and(|o| fighter::grounded(w, o));
    let pr = ally_props(w, f);
    let pick = |k: &str| pr.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let name = if no_ally {
        if flag(pr, "UseNewMontageForNoAlly") {
            pick(if on_ground { "GroundNoAllyMontage" } else { "AirNoAllyMontage" })
        } else {
            pick(if fighter::grounded(w, f) { "GroundShield" } else { "AirShield" })
        }
    } else {
        pick(if on_ground { "GroundShield" } else { "AirShield" })
    };
    let Some(name) = name else { return };
    let rate = num(pr, "Montage Play Rate").unwrap_or(1.0);
    let name = common::lit(w, name);
    anim::start_montage(w, f, name, &0, None);
    if let Some(m) = w.fighter_mut(f).montages.montage.as_mut() {
        m.play_rate = f64::from(rate);
    }
}
