//! Combo decay, the vacuum and its sockets, a blocked hit and the on-hit buffs.

#[allow(clippy::wildcard_imports)]
use super::*;

/// `comboDecayPre`: GetHitStunDecay (DamageAndLaunch @2059, before ApplyDamage): the
/// applied damage x DamageDecayMod when the mod is below 1; then Damage = FClamp(Damage, 0, 10000) before ApplyDamage
/// @2591. `from_hitbox` false: a buff actor's handler (no attack decay, no HitDecayUIMulticast); `att` None: a level
/// actor's own hit.
pub fn combo_decay_pre(
    w: &mut World,
    att: Option<FighterId>,
    vic: FighterId,
    h: &DecayHit,
    damage: Real,
    from_hitbox: bool,
) -> ComboDecayPreOut {
    let damage = if w.sandbox.is_some() { crate::sandbox::combat::damage(w, att, vic, damage) } else { damage };
    let penalty = w.flow.same_attack_penalty;
    let m = fh::hit_stun_decay(w, vic, att, h, from_hitbox && penalty);
    // DestroyDodgePopTextMulticast @3208, behind ApplyDamage @2591: sent from here, the one place both
    // DamageAndLaunch ports pass.
    let vid = w.fighter(vic).id;
    w.events.push(Event::PopText { fighter: vid, kind: PopKind::DodgedOff, stacks: 0.0, gain: None, params: None });
    // HitDecayUIMulticast (mod below 1): with AttackDecayEnabled and the same attack penalty and at least 4 stacks,
    // PopText on the source fighter.
    let stacks = w.fighter(vic).attackers.last_decay_stacks;
    if let Some(a) = att
        && from_hitbox
        && m < 1.0
        && penalty
        && stacks >= 4.0
    {
        let aid = w.fighter(a).id;
        w.events.push(Event::PopText { fighter: aid, kind: PopKind::AttackDecay, stacks, gain: None, params: None });
    }
    // Multiply_FloatFloat(Damage, DamageDecayMod) @2309 and the FClamp @2499 are float32.
    let d = if m < 1.0 { damage * C::DAMAGE_DECAY_MOD } else { damage };
    ComboDecayPreOut { dmg: min(max(d, 0.0), 10000.0), modifier: m }
}

/// `comboDecayFrames`'s answer.
#[derive(Clone, Copy, Debug)]
pub(super) struct DecayFrames {
    pub(super) dmg: Real,
    pub(super) hitstun_frames: i32,
    /// The float AddDecayedHitStun compares with a running HitstunTimer's remaining time.
    pub(super) hitstun_sec: Real,
}

pub(super) fn combo_decay_frames(pre: &ComboDecayPreOut, hitstun: Real) -> DecayFrames {
    let sec = hitstun * min(pre.modifier, 1.0);
    DecayFrames { dmg: pre.dmg, hitstun_frames: fh::timer_count(sec), hitstun_sec: sec }
}

/// Showoff and Seventh Heaven scale the new launch before it competes with one held through hitpause.
/// A full vacuum replaces the velocity, so scale its endpoint too.
pub(super) fn boost_launch(vx: &mut Real, vy: &mut Real, vac: &mut Option<VacuumKnockbackOut>, factor: Real) {
    *vx *= factor;
    *vy *= factor;
    if let Some(v) = vac {
        v.vx *= factor;
        v.vy *= factor;
    }
}

/// Calculate Knock Back, both paths: per axis the new launch only replaces a pending KnockbackLaunchVelocity (a hit
/// inside the victim's hitpause) when its magnitude is larger.
pub(super) fn keep_pending_launch(w: &World, vic: FighterId, vx: Real, vy: Real) -> (Real, Real) {
    match pending_launch(w.fighter(vic)) {
        None => (vx, vy),
        Some((px, py)) => (if vx.abs() > px.abs() { vx } else { px }, if vy.abs() > py.abs() { vy } else { py }),
    }
}

/// The room of [`socket_key`]'s buffer.
pub(super) const SOCKET_KEY: usize = 128;

/// The box data's key of a socket name, `socket:` and the name in lower case, written to `buf`; `None` for a name
/// that is not ASCII or does not fit (the caller builds the key then).
pub(super) fn socket_key<'b>(name: &str, buf: &'b mut [u8; SOCKET_KEY]) -> Option<&'b str> {
    const P: &[u8] = b"socket:";
    let n = P.len() + name.len();
    if n > SOCKET_KEY || !name.is_ascii() {
        return None;
    }
    buf[..P.len()].copy_from_slice(P);
    for (d, c) in buf[P.len()..n].iter_mut().zip(name.bytes()) {
        *d = c.to_ascii_lowercase();
    }
    std::str::from_utf8(&buf[..n]).ok()
}

/// `vacuumSocket`: the point a vacuum pulls to: the dealer's Mesh socket when it exists,
/// else its actor location. None: no socket. Root: its `socket:Root` point of the pose where the box data samples
/// it, the mesh origin where it does not. Another name: its `socket:<name>` point of the pose the fighter is in at
/// the hit (`open`: the pose the Hitframe opened in). A name the data does not hold warns and takes the actor
/// location.
/// Unverified: no native read backs the socket half of the `open` rule; it follows the shape test's.
pub fn vacuum_socket(w: &World, att: FighterId, name: Option<Name>, what: &str, open: Option<&OpenPose>) -> V2 {
    let f = w.fighter(att);
    let raw = name.map_or("None", |n| w.names.str(n));
    // an FName: no case
    let mut buf = [0u8; SOCKET_KEY];
    let built;
    let key = match socket_key(raw, &mut buf) {
        Some(k) => k,
        None => {
            built = format!("socket:{}", raw.to_lowercase());
            built.as_str()
        }
    };
    let sock = &key["socket:".len()..];
    if sock == "none" {
        return V2 { x: f.body.x, y: f.body.y };
    }
    let bs = &w.fixed.samplers[&f.ch];
    let cd = char_data(w, f);
    let i = bs.by_lower.get(key).copied();
    if sock == "root" && i.is_none() {
        return V2 { x: mesh_wx(f), y: mesh_wy(f) + crate::math::narrow(cd.boxes.mesh_z) };
    }
    // (a shape marked missing: no socket or bone has the name, DoesSocketExist is false)
    if let Some(i) = i
        && cd.boxes.shapes[i as usize].missing.unwrap_or(false)
    {
        return V2 { x: f.body.x, y: f.body.y };
    }
    let Some(i) = i else {
        let _ = what;
        crate::fighter::common::warn_once(w, crate::name!("socket not modelled"));
        return V2 { x: f.body.x, y: f.body.y };
    };
    let o = bs.offsets[i as usize] as usize;
    let pose = match open {
        // att.poseBoxes(open.anim, open.time, w.obuf), else att.sampleBoxes()
        Some(op) => crate::fighter::anim::posed_boxes(w, att, op.anim, op.time),
        None => crate::fighter::anim::sampled_boxes(w, att),
    };
    let pt = pose.map(|p| {
        let pt = (p[o], p[o + 1]);
        crate::fighter::anim::put_pose(w, p);
        pt
    });
    let Some((px, py)) = pt else {
        crate::fighter::common::warn_once(w, crate::name!("socket not modelled"));
        return V2 { x: f.body.x, y: f.body.y };
    };
    V2 { x: mesh_wx(f) + crate::real(px) * f.body.facing_dir, y: mesh_wy(f) + crate::real(py) }
}

/// `socketExists`: the dealer's active mesh DoesSocketExist(name) (1429b12c0): a socket
/// or a bone of the mesh. None is neither; Root and every name the box data samples exist, but a shape the data
/// marks missing does not.
/// Unverified: a name the box data does not sample is taken as missing (warned): the port holds no full bone list.
pub(super) fn socket_exists(w: &World, att: FighterId, name: Option<Name>) -> bool {
    let raw = name.map_or("None", |n| w.names.str(n));
    let mut buf = [0u8; SOCKET_KEY];
    let built;
    let key = match socket_key(raw, &mut buf) {
        Some(k) => k,
        None => {
            built = format!("socket:{}", raw.to_lowercase());
            built.as_str()
        }
    };
    let sock = &key["socket:".len()..];
    if sock == "none" {
        return false;
    }
    if sock == "root" {
        return true;
    }
    let f = w.fighter(att);
    if let Some(&i) = w.fixed.samplers[&f.ch].by_lower.get(key) {
        return !char_data(w, f).boxes.shapes[i as usize].missing.unwrap_or(false);
    }
    crate::fighter::common::warn_once(w, crate::name!("socket not modelled (taken as missing)"));
    false
}

/// `vacuumKnockback`: DamageManager CalculateVacuumKnockback (melee: the dealer is the
/// fighter). Target = the dealer's mesh socket VacuumTargetSocket + VacuumSocketOffset (X toward the dealer's
/// facing, Y up) [+ dealer velocity x VacuumDuration with AccountForAttackerVelocity]; the vacuum velocity covers
/// victim -> target in VacuumDuration. Divide_VectorFloat by 0 returns a zero vector.
pub fn vacuum_knockback(
    w: &World,
    att: FighterId,
    vic: FighterId,
    v: &VacuumInfo,
    open: Option<&OpenPose>,
) -> VacuumKnockbackOut {
    let at = vacuum_socket(w, att, v.vacuum_target_socket, "vacuum", open);
    let a = w.fighter(att);
    let (ox, oy) = v.vacuum_socket_offset.map_or((0.0, 0.0), |o| (o.x.unwrap_or(0.0), o.y.unwrap_or(0.0)));
    let mut tx = at.x + ox * a.body.facing_dir;
    let mut ty = at.y + oy;
    let dur = v.vacuum_duration.unwrap_or(0.0);
    if v.account_for_attacker_velocity.unwrap_or(false) {
        tx += a.body.vx * dur;
        ty += a.body.vy * dur;
    }
    let vb = &w.fighter(vic).body;
    let (ex, ey) = (tx - vb.x, ty - vb.y);
    VacuumKnockbackOut {
        dist: ue::size2d([ex, ey]),
        vx: if dur != 0.0 { ex / dur } else { 0.0 },
        vy: if dur != 0.0 { ey / dur } else { 0.0 },
    }
}

/// `blocked`: SpawnedActorParent Blocked(BlockingActor): without DestroyOnBlocked
/// nothing; with it Delay(0.0) then DestroySpawnedActor(false). A class with its own Blocked runs that. A
/// projectile's Delay(0.0) ends in its own tick of the frame, or behind the blocker's begin overlap once that tick
/// is past (`world::spawning::destroy_on_blocked`).
pub fn blocked(w: &mut World, pr: ActorRef, by: ActorRef) {
    match pr {
        ActorRef::Projectile(id) => {
            let (cls, owner) =
                w.actors.projectiles.get(id).map(|p| (p.cls, p.owner.or(p.lookup_fighter))).expect("a live projectile");
            let own = w.registry.actors.get(w.names.str(cls)).and_then(|e| match &e.hooks {
                ActorHooks::Projectile(h) => h.blocked,
                _ => None,
            });
            if let Some(h) = own {
                h(w, id, by);
            } else if class_def(w, owner, cls).is_some_and(|d| truthy(&d.p, "DestroyOnBlocked")) {
                crate::world::spawning::destroy_on_blocked(w, id);
            }
        }
        ActorRef::Actor(id) => {
            let cls = w.actors.actors.get(id).expect("a live actor").cls;
            let own = w.registry.actors.get(w.names.str(cls)).and_then(|e| match &e.hooks {
                ActorHooks::World(h) => h.blocked,
                _ => None,
            });
            match own {
                Some(h) => h(w, id, by),
                None => {
                    // the parent's Delay(0.0) and DestroySpawnedActor
                    let x = w.actors.actors.get(id).expect("a live actor");
                    let (cls, owner) = (x.cls, x.owner);
                    if class_def(w, Some(owner), cls).is_some_and(|d| truthy(&d.p, "DestroyOnBlocked")) {
                        let frames = crate::fighter::common::latent_frames(0.0);
                        crate::world::spawning::destroy_spawned_actor(w, pr, frames);
                    }
                }
            }
        }
        ActorRef::Accelerator(id) => {
            let (cls, owner) = w.actors.accelerators.get(id).map(|a| (a.cls, a.owner)).expect("a live portal");
            if class_def(w, Some(owner), cls).is_some_and(|d| truthy(&d.p, "DestroyOnBlocked")) {
                let frames = crate::fighter::common::latent_frames(0.0);
                crate::world::spawning::destroy_spawned_actor(w, pr, frames);
            }
        }
        ActorRef::Item(id) => {
            let (cls, owner) =
                w.actors.items.get(id).map(|i| (i.cls, i.owner.or(i.lookup_fighter))).expect("a live item");
            if class_def(w, owner, cls).is_some_and(|d| truthy(&d.p, "DestroyOnBlocked")) {
                let frames = crate::fighter::common::latent_frames(0.0);
                crate::world::spawning::destroy_spawned_actor(w, pr, frames);
            }
        }
        ActorRef::Marker(_) | ActorRef::Mortar(_) => {
            let (cls, owner) = match pr {
                ActorRef::Marker(id) => w.actors.markers.get(id).map(|x| (x.cls, x.owner)).expect("a live marker"),
                ActorRef::Mortar(id) => w.actors.mortars.get(id).map(|x| (x.cls, x.owner)).expect("a live mortar"),
                _ => unreachable!("a marker or a mortar aim"),
            };
            if class_def(w, Some(owner), cls).is_some_and(|d| truthy(&d.p, "DestroyOnBlocked")) {
                let frames = crate::fighter::common::latent_frames(0.0);
                crate::world::spawning::destroy_spawned_actor(w, pr, frames);
            }
        }
        _ => crate::unported!("hits: blocked: a typed list's actor", w, pr, by),
    }
}

/// `hitBuffsCall`: pfgDoDamage's OnHitBuffs rows at the entry of every call (@842-1265,
/// @7142-7380): a row with ApplyBuffSelf?, unless it has ApplyBuffHit? and RequireHitToApplyBuffToSelf, goes to the
/// Instigator; then (@1465-2821) a row with ApplyBuffAlly? and without ApplyBuffHit? goes to every other fighter of
/// the Instigator's TeamIndex.
/// Deviation: the build runs these two per call, one call per begin-overlap event of a pair of components; the port
/// has one call per Hitframe and actor (its hit set), made ahead of the dealer's hitstun and HitOnlyOneFighter
/// gates, and for an invulnerable enemy once per begin-overlap the dodge record sees.
pub fn hit_buffs_call(w: &mut World, src: FighterId, rows: &[OnHitBuffRow]) {
    for e in rows {
        if e.apply_buff_self && !(e.apply_buff_hit && e.require_hit_to_apply_buff_to_self) {
            buff::spawn_buff(
                w,
                src,
                e.applied_buffs,
                e.buff_duration.unwrap_or(0.0),
                Some(e.stack_count.unwrap_or(1)),
                Some(src),
                false,
                Some(src),
            );
        }
    }
    for e in rows {
        if e.apply_buff_hit || !e.apply_buff_ally {
            continue;
        }
        let team = w.fighter(src).team.team;
        let mut nf = 0;
        while let Some(o) = fighter_at(w, nf) {
            nf += 1;
            if o != src && w.fighter(o).team.team == team {
                buff::spawn_buff(
                    w,
                    o,
                    e.applied_buffs,
                    e.buff_duration.unwrap_or(0.0),
                    Some(e.stack_count.unwrap_or(1)),
                    Some(src),
                    false,
                    Some(src),
                );
            }
        }
    }
}

/// Round(StackCount x the multiplier) as `spawnBuff` is given its stack count (the Round node: RoundToInt).
pub(crate) fn stacks_times(e: &OnHitBuffRow, mult: Real) -> i32 {
    ue::round_to_int(crate::real(e.stack_count.unwrap_or(1)) * mult)
}

/// `hitBuffsAlly`: behind the gates and ahead of DamageAndLaunch (@5931-6835): a row with
/// ApplyBuffHit? and ApplyBuffAlly? goes to a hit actor of the Instigator's team that is not the Instigator, with
/// Round(StackCount x GetChargeBuffStackMultiplier) stacks.
pub fn hit_buffs_ally(w: &mut World, src: FighterId, vic: FighterId, rows: &[OnHitBuffRow], mult: Real) {
    if vic == src || w.fighter(vic).team.team != w.fighter(src).team.team {
        return;
    }
    for e in rows {
        if e.apply_buff_hit && e.apply_buff_ally {
            buff::spawn_buff(
                w,
                vic,
                e.applied_buffs,
                e.buff_duration.unwrap_or(0.0),
                Some(stacks_times(e, mult)),
                Some(src),
                false,
                Some(src),
            );
        }
    }
}

/// `hitBuffsHit`: after DamageAndLaunch returned Hit and the hit pause, the teams
/// differing: every row with ApplyBuffHit? and ApplyBuffEnemy? goes to the hit actor (@18293-19121); then every row
/// with ApplyBuffHit?, ApplyBuffSelf? and RequireHitToApplyBuffToSelf goes to the Instigator (@23297-24169).
/// `stage_item`: the dealer is an item the stage dropped, whose rows the port's own spare switch does not spare.
pub(super) fn hit_buffs_hit(
    w: &mut World,
    src: FighterId,
    vic: FighterId,
    rows: &[OnHitBuffRow],
    mult: Real,
    stage_item: bool,
) {
    if w.fighter(vic).team.team == w.fighter(src).team.team {
        return;
    }
    let spawn = if stage_item { buff::spawn_buff_unspared } else { buff::spawn_buff };
    for e in rows {
        if e.apply_buff_hit && e.apply_buff_enemy {
            spawn(
                w,
                vic,
                e.applied_buffs,
                e.buff_duration.unwrap_or(0.0),
                Some(stacks_times(e, mult)),
                Some(src),
                false,
                Some(src),
            );
        }
    }
    for e in rows {
        if e.apply_buff_hit && e.apply_buff_self && e.require_hit_to_apply_buff_to_self {
            buff::spawn_buff(
                w,
                src,
                e.applied_buffs,
                e.buff_duration.unwrap_or(0.0),
                Some(e.stack_count.unwrap_or(1)),
                Some(src),
                false,
                Some(src),
            );
        }
    }
}

/// The knockback target of a legacy vacuum or a socket step: the socket + the offset (X toward the facing) [+ the
/// fighter's velocity x 0.5 through ClampVectorSize(.., -800, 800) (@12759 / @13840)].
pub(super) fn socket_target(
    w: &World,
    att: FighterId,
    p: &HitPacket,
    account_vel: bool,
    what: &str,
    open: Option<&OpenPose>,
) -> (Real, Real) {
    let at = vacuum_socket(w, att, p.knockback_target_socket, what, open);
    let a = w.fighter(att);
    let (ox, oy) = p.knockback_socket_offset.map_or((0.0, 0.0), |o| (o.x.unwrap_or(0.0), o.y.unwrap_or(0.0)));
    let mut tx = at.x + ox * a.body.facing_dir;
    let mut ty = at.y + oy;
    if account_vel {
        let h = crate::math::ue::clamped_to_size([0.0, a.body.vx * 0.5, a.body.vy * 0.5], -800.0, 800.0);
        tx += h[1];
        ty += h[2];
    }
    (tx, ty)
}

/// `legacyVacuum`: pfgDoDamage's legacy vacuum (@13721-15048), ahead of DamageAndLaunch
/// and after the facing flip and KnockBackMirror: target = the active mesh's socket, + the offset, + the fighter's
/// velocity x 0.5 clamped to 800 when the hit accounts for it (the notify's CDO has it set).
/// KnockBackDirectionVector = (Y, FClamp(Z, 0, 1)) of the unit vector to the target, BaseKnockBack = FMax(the
/// distance x 1.5, 500) and KnockBackScaling = 1. `vic`: the HitActor's location (@14033, any HitActor: a fighter's
/// [`body_at`]).
/// Not ported: an owner that is no fighter (@20717).
pub fn legacy_vacuum(w: &World, att: FighterId, vic: V2, p: &HitPacket, open: Option<&OpenPose>) -> LegacyVacuumOut {
    let acc = p.account_for_velocity_vacuum_notify.unwrap_or(true);
    let (tx, ty) = socket_target(w, att, p, acc, "legacy vacuum", open);
    let (ex, ey) = (tx - vic.x, ty - vic.y);
    // @14628 GetDirectionUnitVector (GetSafeNormal of the difference: zero when the two are at one place), @14859
    // VSize of the difference.
    let [ux, uy, _] = ue::direction_unit_vector([vic.x, vic.y, 0.0], [tx, ty, 0.0]);
    let dist = ue::size2d([ex, ey]);
    LegacyVacuumOut { dx: ux, dy: min(max(uy, 0.0), 1.0), bkb: max(dist * 1.5, 500.0) }
}

/// `directSocketDir`: pfgDoDamage's DirectKnockbackTowardsSocket step (@12130-13685): the
/// (Y, Z) of the unit vector from the victim (`vic`: the HitActor's location, @12952) to the socket + the offset [+ the
/// velocity term], Z not clamped.
pub(super) fn direct_socket_dir(
    w: &World,
    att: FighterId,
    vic: V2,
    p: &HitPacket,
    account_vel: bool,
    open: Option<&OpenPose>,
) -> V2 {
    let (tx, ty) = socket_target(w, att, p, account_vel, "direct socket", open);
    // @13547 GetDirectionUnitVector.
    let [x, y, _] = ue::direction_unit_vector([vic.x, vic.y, 0.0], [tx, ty, 0.0]);
    V2 { x, y }
}

/// A fighter's location as the vacuum and socket steps read it (K2_GetActorLocation of the HitActor).
pub fn body_at(w: &World, f: FighterId) -> V2 {
    let b = &w.fighter(f).body;
    V2 { x: b.x, y: b.y }
}

/// pfgDoDamage's socket step (@12462-13685): with VacuumKnockback off, "Direct Knockback Toward Socket" and
/// DoesSocketExist, the direction to the dealer's socket from the HitActor at `vic`; else `None`.
pub(super) fn socket_step(w: &World, att: FighterId, vic: V2, p: &HitPacket, open: Option<&OpenPose>) -> Option<V2> {
    let direct = p.direct_knockback_toward_socket.or(p.direct_knockback_towards_socket).unwrap_or(false);
    if p.vacuum_knockback.unwrap_or(false) || !direct || !socket_exists(w, att, p.knockback_target_socket) {
        return None;
    }
    let acc = p.account_for_velocity_vacuum_notify.or(p.account_for_velocity_with_vacuum_knockback).unwrap_or(true);
    Some(direct_socket_dir(w, att, vic, p, acc, open))
}

/// `actorHitDir`: pfgDoDamage's direction for a fighter's handler on a HitActor that is no fighter (a projectile, an
/// item, a damage box, a world or stage actor), at `place` (its location): [`fighter_base_dir`], then behind the
/// BPI_BaseFighter owner gate (@12130-12188) the socket step and the legacy vacuum, each overwriting what is before
/// it, as on a fighter. The vacuum's out, when it ran, rewrites the hit too ([`with_vacuum`]).
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn actor_hit_dir(
    w: &World,
    att: FighterId,
    p: &HitPacket,
    d: Option<crate::combat::DataVec>,
    place: V2,
    at: Option<V2>,
    open: Option<&OpenPose>,
) -> (V2, Option<LegacyVacuumOut>) {
    let mut dir = fighter_base_dir(w, att, p, d, place, at);
    if let Some(ds) = socket_step(w, att, place, p, open) {
        dir = ds;
    }
    let lv = if p.vacuum_knockback.unwrap_or(false) { Some(legacy_vacuum(w, att, place, p, open)) } else { None };
    if let Some(l) = &lv {
        dir = V2 { x: l.dx, y: l.dy };
    }
    (dir, lv)
}

/// The hit behind the legacy vacuum (@14980-15016): BaseKnockBack the vacuum's, KnockBackScaling 1; the rest as it
/// was, for DamageAndLaunch and the HitByAlly / HitByEnemy broadcasts.
pub fn with_vacuum<'a>(
    mut p: std::borrow::Cow<'a, HitPacket>,
    lv: Option<&LegacyVacuumOut>,
) -> std::borrow::Cow<'a, HitPacket> {
    let Some(l) = lv else { return p };
    let q = p.to_mut();
    q.base_knock_back = Some(l.bkb);
    q.knock_back_scaling = Some(1.0);
    p
}
