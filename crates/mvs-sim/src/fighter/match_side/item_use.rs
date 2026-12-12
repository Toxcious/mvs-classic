//! Items: picking up, holding and throwing.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- items

/// `holdMontage`: Comp_AbilityOverrideManager.IsOverrideValid for the hold pack, which is on
/// while an item is held (a fighter that is not a Shaggy; ConstructHoldOverridePack): HoldingItemOverride's
/// entries, and for an item with CanUseItem false (the sandwich) each Forward entry preceded by a Neutral copy and
/// the Neutral (use) entries left out. An entry answers the Item button or the normal attack with exactly its
/// direction (diagonals match none); the last matching entry of the fighter's ground / air state wins, and the hold
/// pack (Priority 0) is taken ahead of the pickup pack (1), whose own rules all fail with a held item except
/// Item + Neutral, which the Neutral copies shadow.
/// The entries are HoldingItemOverride's as it was at the pick-up (`Anim::hold_pack`: the pack is built once, in
/// EquipOnSpawn), so a pawn that writes HoldingItemOverride while holding an item (Pawn_C016 SetHasBall) changes
/// the pack of its next pick-up only. The pick-up pack is no part of the navigation set.
// Unverified: the two priorities are the class defaults (the template does not serialize them); an item with
// CanUseItem and a character without a Neutral-capable entry are not met here.
pub fn hold_montage(w: &World, f: FighterId, b: Btn, d: Dir) -> Option<Name> {
    let it = w.fighter(f).items.held_item?;
    if b != Btn::Item && b != Btn::Attack {
        return None;
    }
    // BranchManagerGetAttack @192: LocalIsInAir = BPI_GetIsInAir.
    let air = fighter::in_air(w, f);
    let can_use = match items::item_def(w, it).and_then(|p| p.get("CanUseItem")) {
        None | Some(Value::Null) => true,
        Some(_) => items::item_def(w, it).is_some_and(|p| flag(p, "CanUseItem")),
    };
    let (neutral, fwd, d) = (Dir::Neutral as i32, Dir::Fwd as i32, d as i32);
    let mut out = None;
    for e in &w.fighter(f).anim.hold_pack {
        if e.air != air || (!can_use && e.dir == neutral) {
            continue;
        }
        if e.dir == d || (!can_use && e.dir == fwd && d == neutral) {
            out = (!e.montage.is_none()).then_some(e.montage);
        }
    }
    out
}

/// `itemOverride`: CheckForOverride, the override montage for a press. `raw`: the press's
/// unmodified direction (`rawPressDir`, or the stored one of a buffered press resolved at its window's end).
pub fn item_override(w: &mut World, f: FighterId, b: Btn, raw: Dir) -> Option<Name> {
    if w.fighter(f).items.held_item.is_some() {
        return hold_montage(w, f, b, raw);
    }
    pickup_override(w, f, b, raw).then(|| fighter::pickup_montage(w, f))
}

/// `pickupOverride`: IsOverrideValid @980 compares the unmodified direction with Neutral (the
/// folded one never differs there: the fold only turns diagonals into Up / Down).
pub fn pickup_override(w: &World, f: FighterId, b: Btn, raw: Dir) -> bool {
    let fm = w.fighter(f);
    if !fm.items.item_reachable {
        return false;
    }
    b == Btn::Item || (b == Btn::Attack && raw == Dir::Neutral && fm.controls.prefs.attack_picks_up_items)
}

/// `aimerTick`: the older aimer, then the newer one.
pub fn aimer_tick(w: &mut World, f: FighterId) {
    if w.fighter(f).items.aimer_under.is_some() {
        tick_aimer(w, f, true);
    }
    if w.fighter(f).items.aimer.is_some() {
        tick_aimer(w, f, false);
    }
}

/// The aimer's AimInfo, read from its notify.
pub(super) struct AimInfo {
    aim_type: Real,
    max: Real,
    min: Real,
    only_y: bool,
    /// AimInfo.UseRightStickToAim: StickAttackX / Y first (ReceiveTick @722).
    right_stick: bool,
    input_rotation: Real,
    speed: Real,
    power_speed: Real,
    power_min: Real,
    power_max: Real,
}

pub(super) fn aim_info(w: &World, f: FighterId, n: NotifyRef, over: Option<ThrowAimInfo>) -> AimInfo {
    if let Some(t) = over {
        // The throw's AimInfo is built from the notify (Received_NotifyBegin @481-954), whose class defaults the
        // importer merged under each instance.
        let p = notify_props(w, f, n);
        return AimInfo {
            aim_type: 0.0,
            max: t.max,
            min: t.min,
            only_y: flag(p, "Only Use Inpute Y"),
            right_stick: flag(p, "Use Right Stick to Aim"),
            input_rotation: t.input_rotation,
            speed: t.speed,
            power_speed: 0.0,
            power_min: 1.0,
            power_max: 1.0,
        };
    }
    let p = notify_props(w, f, n);
    let i = p.get("AimInfo").and_then(Value::as_obj).unwrap_or(&NO_PROPS);
    AimInfo {
        aim_type: num(i, "AimType").unwrap_or(0.0),
        max: num(i, "AimAngleMax").unwrap_or(0.0),
        min: num(i, "AimAngleMin").unwrap_or(0.0),
        only_y: flag(i, "OnlyUseInputeY"),
        right_stick: flag(i, "UseRightStickToAim"),
        input_rotation: num(i, "InputRotationOffset").unwrap_or(0.0),
        speed: num(i, "AimSpeed").unwrap_or(0.0),
        power_speed: num(i, "LaunchPowerMultSpeed").unwrap_or(0.0),
        power_min: num(i, "LaunchPowerMinMultiplier").unwrap_or(1.0),
        power_max: num(i, "LaunchPowerMaxMultiplier").unwrap_or(1.0),
    }
}

/// DegAtan2 (142f68770): FMath::Atan2, then one multiply.
pub(super) fn deg(y: Real, z: Real) -> Real {
    ue::deg_atan2(y, z)
}

/// RotateAngleAxis of (0, Y, Z) by `d` degrees about the axis (`ax`, 0, 0) (FMath::SinCos, 14136dfb0).
pub(super) fn rot(y: Real, z: Real, d: Real, ax: Real) -> (Real, Real) {
    let r = ue::rotate_angle_axis([0.0, y, z], d, [ax, 0.0, 0.0]);
    (r[1], r[2])
}

/// Normal((0, Y, Z), 0.0001) (142f7adf0).
pub(super) fn unit(y: Real, z: Real) -> (Real, Real) {
    let n = ue::normal([0.0, y, z], 1e-4);
    (n[1], n[2])
}

/// FindNearAngleDirection: the difference wrapped to the nearest turn (ReturnMult, its sign, the rounded output).
pub(super) struct Near {
    pub(super) mult: Real,
    pub(super) pos: bool,
    pub(super) diff: Real,
}

pub(super) fn near(a1: Real, a2: Real) -> Near {
    let d0 = a1 + 180.0 - (a2 + 180.0);
    let s = if d0.abs() < (d0 - 360.0).abs() { d0 } else { d0 - 360.0 };
    let r = if s.abs() < (d0 + 360.0).abs() { s } else { d0 + 360.0 };
    // Round (142f817a0) then Conv_IntToFloat.
    Near { mult: if r < 0.0 { 1.0 } else { -1.0 }, pos: r < 0.0, diff: math::real(ue::round_to_int(r)) }
}

/// The input vector's Z: the stick's sign turned (1, 0, -1), a positive zero at rest (`-stick_sign` would give -0,
/// and DegAtan2(-0, z) differs from DegAtan2(0, z) for z < 0).
pub(super) fn stick_sign_down(v: Real) -> Real {
    if v == 0.0 {
        0.0
    } else if v > 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// The stick's sign (-1, 0, 1).
pub(super) fn stick_sign(v: Real) -> Real {
    if v == 0.0 {
        0.0
    } else if v > 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// `tickAimer`: ProjectileAimer ReceiveTick (ubergraph 604, AimType 0, the right stick first when
/// AimInfo.UseRightStickToAim, else the left): the arrow
/// turns toward the stick's 8-way direction at AimSpeed deg/s, held within AimAngleMin..Max of the start vector. The
/// graph works in angles DegAtan2(Y, Z): limits from the start vector rotated about X by (FacingLeft ? Min : -Max)
/// and (FacingLeft ? Max : -Min); the input vector is (0, sign(MoveX), -sign(MoveY)), i.e. the direction opposite
/// the stick in the world (+MoveX is -Y), and the arrow is turned away from it: FindNearAngleDirection(arrow, input)
/// gives the wrapped difference, ReturnMult +1 when it is negative, and RotateAngleAxis about +X lowers
/// DegAtan2(Y, Z). No turn without input, with |difference| >= 179 (the arrow is on the stick's direction), or
/// within 1 degree of the limit on that side; the step is clamped to the (rounded) distance to that limit. The
/// arrow is normalised every tick. FacingLeft is read every tick unless AimInfo.LockAimDirection (@1442 skips the
/// read @1708-1833: the value SetAimInfoMulticast stored at the spawn, `Aimer::fl`). With AimInfo.OnlyUseInputeY the
/// X input is 0 (SelectFloat(0, MoveX, OnlyUseInputeY) @1328, @861). The launch power multiplier (Power Mult)
/// follows the stick at the tick's end. BPI_SetAimDirection on the AnimBP is the pose's `aim_direction`.
/// AimType (the aimer's own copy of AimInfo.AimType, @15420): the tick's switch @1465-1586 sends 0 and 3 to the stick
/// rule @1873, 1 to the skill shot path @5527 (refused at the spawn: spawnerBegin) and anything else (2) out with
/// nothing done. 3 differs from 0 only in the setup (@14813-15060): ArrowAimVector = StartAimVector either way, then
/// 0 calls TurnOnArrowUI (Arrow.SetVisibility(false) @15065: the arrow component is bVisible false in the class
/// anyway) and 3 sets AimTypeNone, which nothing reads. So 3 is 0 in the sim and the view.
/// Each tick on that path ends in SetArrowRotationServer(rotation, ArrowAimVector) @4483 -> SetArrowRotationMulticast
/// @12996-13023 -> @13463: the owner's Comp_Spawner.ProjectileAimVector = ArrowAimVector (`Items::proj_aim`), turned
/// or not; of two aimers the newer one's write is the later, as for BPI_SetAimDirection.
// Unverified: the aimer is taken to tick every frame from its spawn frame on, after the owner's notifies of that
// frame (its class defaults are not dumped: tick interval / group unknown). With two aimers the newer one's
// BPI_SetAimDirection is taken as the later (the order of two actors' ticks is not decoded;
// C017_ThrowScrap_Montage's two have the same AimInfo and so the same arrow).
pub fn tick_aimer(w: &mut World, f: FighterId, under: bool) {
    let it = &w.fighter(f).items;
    let Some(a) = (if under { it.aimer_under.as_ref() } else { it.aimer.as_ref() }) else { return };
    let (n, a_fl, sy, sz, ay, az, pm, over) = (a.n, a.fl, a.sy, a.sz, a.ay, a.az, a.pm, a.info);
    let info = aim_info(w, f, n, over);
    // The switch's default @1586-1600.
    if info.aim_type == 2.0 {
        return;
    }
    let fm = w.fighter(f);
    let fl = a_fl.unwrap_or(fm.body.facing_dir < 0.0);
    let (max, min) = (info.max, info.min);
    let cur = deg(ay, az);
    let la = rot(sy, sz, if fl { min } else { -max }, 1.0);
    let lb = rot(sy, sz, if fl { max } else { -min }, 1.0);
    let da = near(cur, deg(la.0, la.1));
    let db = near(cur, deg(lb.0, lb.1));
    // The input pair (@722-1415): with UseRightStickForAiming StickAttackX (0 under OnlyUseInputeY) and StickAttackY,
    // unless their float32 sum is exactly 0 (@1100-1180), else the move axes (X 0 under OnlyUseInputeY).
    let inp = &fm.controls.inp;
    let stick = (if info.only_y { 0.0 } else { inp.rsx.unwrap_or(0.0) }, inp.rsy.unwrap_or(0.0));
    let (mx, my) = if info.right_stick && stick.0 + stick.1 != 0.0 {
        stick
    } else {
        (if info.only_y { 0.0 } else { inp.x }, inp.y)
    };
    // The input vector turned by InputRotationOffset about (FacingLeft ? +X : -X) (2793-3543; 0 on the grenade's
    // notifies, 11 on the forward item throws), then Normal(.., 0.0001) @3409.
    let iv = rot(stick_sign(mx), stick_sign_down(my), info.input_rotation, if fl { 1.0 } else { -1.0 });
    let iv = unit(iv.0, iv.1);
    let dt = near(cur, deg(iv.0, iv.1));
    let sel = (if dt.pos { db.diff } else { da.diff }).abs();
    let hold = dt.diff.abs() >= 179.0 || (max != min && sel <= 1.0) || (mx == 0.0 && my == 0.0);
    let (mut y, mut z) = (ay, az);
    if !hold {
        let step = info.speed * C::DELTA_SECONDS;
        (y, z) = rot(y, z, (if max == min { step } else { math::min(math::max(step, 0.0), sel) }) * dt.mult, 1.0);
    }
    // Normal(MakeVector(0, Y, Z), 0.0001) @4276.
    let (ay, az) = unit(y, z);
    // SetArrowRotationMulticast (ubergraph 13065-14705): BPI_SetAimDirection(NormalizeToRange(angle, start + Min,
    // start + Max) x 2 - 1) on the owner's AnimBP, the angles DegAtan2(Z, FacingLeft ? Y : -Y) of the arrow and of
    // StartAimVector.
    let el = |vy: Real, vz: Real| deg(vz, if fl { vy } else { -vy });
    let lo = el(sy, sz) + min;
    let hi = el(sy, sz) + max;
    let ang = el(ay, az);
    let aim_direction =
        (if lo == hi { if ang >= hi { 1.0 } else { 0.0 } } else { (ang - math::min(lo, hi)) / (hi - lo).abs() }) * 2.0
            - 1.0;
    // Power Mult (@4515-5495, behind SetArrowRotationServer, on the same path as the turn): with stick input and
    // |FindNearAngleDirection(DegAtan2 of the arrow just turned, DegAtan2 of (sign(MoveX), -sign(MoveY)))| >= 90 it
    // grows by LaunchPowerMultSpeed x DT, else it shrinks by that, clamped to [LaunchPowerMinMultiplier,
    // LaunchPowerMaxMultiplier]. That input vector is the turn's (without InputRotationOffset), the direction the
    // arrow turns away from, so the power grows while the arrow is within 90 degrees of the stick's direction (it
    // has turned onto it, |difference| >= 179, or is on its way). Only the fishing montages' notifies have a speed
    // (Tom_and_Jerry_Fishing_Ground 1.5, _Air 1.25, max 2); every other aimer's min and max are 1, so it stays 1.
    // @5522 goto 15: SetPowerMultServer -> SetPowerMultMulticast @15100 writes the same value back.
    let pm0 = pm.unwrap_or(1.0);
    let pstep = info.power_speed * C::DELTA_SECONDS;
    let pin = near(deg(ay, az), deg(stick_sign(mx), stick_sign_down(my)));
    let pv = if pin.diff.abs() >= 90.0 && !(mx == 0.0 && my == 0.0) { pstep + pm0 } else { pm0 - pstep };
    // FClamp.
    let pm = if pv < info.power_min {
        info.power_min
    } else if pv < info.power_max {
        pv
    } else {
        info.power_max
    };
    let fm = w.fighter_mut(f);
    fm.pose.aim_direction = aim_direction;
    // @13463.
    fm.items.proj_aim.y = ay;
    fm.items.proj_aim.z = az;
    let a = if under { fm.items.aimer_under.as_mut() } else { fm.items.aimer.as_mut() };
    let a = a.expect("the aimer read above");
    a.ay = ay;
    a.az = az;
    if pm != pm0 {
        a.pm = Some(pm);
    }
}

/// `resetAim`: Comp_Spawner.ResetAim (ubergraph 8965 -> 7920-7996), called from
/// ProjectileAimer's ReceiveEndPlay (@12745-12959) whenever an aimer goes (activated @11051, destroyed by its
/// spawner's end, its AimItemThrow's end or the owner's reset): K2_SetTimerDelegate(OnResetAimTimer, 0.1, looping)
/// into ResetAimTimer. Set in the tick groups it is pending until the frame's timer pass; set again while it runs
/// it starts over.
// Unverified: that a second K2_SetTimerDelegate of the same delegate replaces the running timer
// (K2_FindDynamicTimerHandle, then SetTimer on that handle) is the 4.26 source, not read in the exe (as the evade's
// DoOnce timer takes it).
pub fn reset_aim(w: &mut World, f: FighterId) {
    w.fighter_mut(f).items.proj_aim.reset = 1.0;
}

/// ResetAimTimer's rate.
pub(super) fn reset_aim_rate() -> Real {
    0.1
}

/// `resetAimTimer`: ResetAimTimer in the world's timer pass (FTimerManager::Tick: active at
/// the pass after the set with ExpireTime = InternalTime + Rate, fired with InternalTime > ExpireTime, CallCount
/// calls in a row, re-armed by ExpireTime += CallCount x Rate). OnResetAimTimer (@8970-9107): with
/// ProjectileAimVector equal to zero within 0.0001 (each axis, X being 0) the timer is cleared, else
/// ProjectileAimVector = VLerp(it, 0, 0.1): a tenth of the way to zero, every 6th frame at 60 Hz. The timer's clock is
/// FTimerManager's double (142e45520): CallCount = (int)((Internal - Expire) / (double)Rate) + 1, the re-arm
/// Expire += (double)((float)CallCount x Rate).
pub fn reset_aim_timer(w: &mut World, f: FighterId) {
    let rate = reset_aim_rate();
    let s = &mut w.fighter_mut(f).items.proj_aim;
    if s.reset == 0.0 {
        return;
    }
    if s.reset == 1.0 {
        s.reset = 2.0;
        s.t = 0.0;
        s.at = f64::from(rate);
        return;
    }
    s.t += f64::from(C::DELTA_SECONDS);
    if s.t.partial_cmp(&s.at) != Some(Ordering::Greater) {
        return;
    }
    let calls = ((s.t - s.at) / f64::from(rate)).trunc() + 1.0;
    let mut i = 0.0;
    while i < calls && s.reset == 2.0 {
        if s.y.abs() <= 1e-4 && s.z.abs() <= 1e-4 {
            // K2_ClearAndInvalidateTimerHandle @9031.
            s.reset = 0.0;
        } else {
            s.y += 0.1 * (0.0 - s.y);
            s.z += 0.1 * (0.0 - s.z);
        }
        i += 1.0;
    }
    if s.reset == 2.0 {
        s.at += f64::from(math::real(calls) * rate);
    }
}

/// `throwItem`: Comp_ItemManager.ThrowItem(ThrowDirection, DisconnectWithOffset, Offset) up
/// to the release: HeldItem is cleared and the hold pack removed in the call; the World moves the item
/// (`releaseItems`). The release location: with an offset (fighter.Y - Offset.X, fighter.Z + Offset.Y) (@558-647:
/// SelectFloat(X, -X, false), the facing is not read, so the point is on the -Y side for both facings), else the
/// item's own location: where it hangs, the holder's hold socket (`hold_point`; Bugs's Item_Drop releases at VB
/// PropPickup, his R_PropOffset).
// Unverified: the offset's side for a left-facing thrower is the literal bytecode, not captured; a holstered item
// (the side specials) is dropped from the hold socket too.
pub fn throw_item(w: &mut World, f: FighterId, dx: Real, dy: Real, offset: Option<V2>) {
    let Some(it) = w.fighter(f).items.held_item else { return };
    {
        let fm = w.fighter_mut(f);
        fm.items.held_item = None;
        fm.items.item_holstered = false;
    }
    let (x, y) = match offset {
        Some(o) => (w.fighter(f).body.x + o.x, fighter::actor_y(w, f) + o.y),
        None => hold_point(w, f),
    };
    let fm = w.fighter_mut(f);
    let (vx, vy, attack_id) = (fm.body.vx, fm.body.vy, fm.decay.attack_count);
    fm.items.item_releases.push(ItemRelease { it, dx, dy, x, y, vx, vy, attack_id });
}

/// `holdSlots`' sockets: facing right, facing left, and the socket of the right-facing pose that is the left one's
/// place (`hold_point`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldSlots {
    pub right: String,
    pub left: String,
    pub place: String,
}

/// `holdSlots`: where a held item is attached (Comp_ItemManager.EquipOnSpawn @1262..1482,
/// any ItemActorParent, also one used on its pickup): BlockMirroring ? HoldSlotName : FindMirrorSocket(HoldSlotName,
/// the holder, FacingLeft). FindMirrorSocket (@0..941; Replace and Contains ignore case): cand = FacingLeft ? (the
/// name has "L_" ? "L_" -> "R_" : "R_" -> "L_") : the name; None when neither cand nor the name is a socket, cand when
/// the name has "L_" or "R_" and cand exists, else the name. Shaggy's, Morty's and most pawns' R_Hand (L_Hand
/// facing left); LeBron's L_Hand; Wonder Woman's VB R_HoldPoint; Bugs's VB PropPickup at both facings; Pawn_C017's
/// R_HoldPoint with BlockMirroring.
/// DoesSocketExist: a socket of the skeleton, a bone of the mirror table or a virtual bone (a virtual bone is a bone
/// of the mesh's reference skeleton, stock 4.26 USkeleton::HandleVirtualBoneChanges).
// Deviation: a mesh bone outside the mirror table is not known here (no hold socket of the port's pawns is one).
// The answer is a few string reads, made per call.
pub fn hold_slots(cd: &CharData) -> HoldSlots {
    let comp = |base: bool| {
        let m = if base { &cd.fighter.components.base } else { &cd.fighter.components.pawn };
        m.get("Comp_ItemManager_GEN_VARIABLE").and_then(|c| c.p.as_obj()).unwrap_or(&*NO_PROPS)
    };
    let (p, b) = (comp(false), comp(true));
    let name = p
        .get("HoldSlotName")
        .filter(|v| !v.is_null())
        .or_else(|| b.get("HoldSlotName").filter(|v| !v.is_null()))
        .and_then(Value::as_str)
        .unwrap_or("None");
    let sk = &cd.fighter.skeleton;
    let has = |s: &str| {
        sk.sockets.contains_key(s)
            || sk.mirror.contains_key(s)
            || sk.virtual_bones.as_ref().is_some_and(|v| v.contains_key(s))
    };
    let lower = name.to_lowercase();
    let (has_l, has_r) = (lower.contains("l_"), lower.contains("r_"));
    let block = match p.get("BlockMirroring") {
        None | Some(Value::Null) => flag(b, "BlockMirroring"),
        Some(_) => flag(p, "BlockMirroring"),
    };
    let left = if block {
        name.to_owned()
    } else {
        let cand = if has_l { replace_ignore_case(name, "L_", "R_") } else { replace_ignore_case(name, "R_", "L_") };
        let cand_ok = has(&cand);
        if !cand_ok && !has(name) {
            "None".to_owned()
        } else if (has_l || has_r) && cand_ok {
            cand
        } else {
            name.to_owned()
        }
    };
    let right = if block || has(name) { name.to_owned() } else { "None".to_owned() };
    // The socket of the right-facing pose that is the left one's place: FindMirrorSocket's swapped name (L_ <-> R_)
    // is the mirror twin of the slot name, so the slot name itself.
    let place = if left != name && left != "None" { name.to_owned() } else { left.clone() };
    HoldSlots { right, left, place }
}

/// `holdSocket`.
pub fn hold_socket(w: &World, f: FighterId) -> String {
    let n = hold_slots(common::data_of(w, f));
    if w.fighter(f).body.facing_dir < 0.0 { n.left } else { n.right }
}

/// `holdPoint`: the hold socket's location in the current pose (a held item's place: the
/// release, the carried fighters). The sampled pose is the right-facing one P, reflected with the facing (as the
/// view draws a left facing): facing left the mirror node's pose has a socket where P has its mirror twin, reflected
/// (the view's boneFollow rule), so FindMirrorSocket's L_Hand of a left facing is P's R_Hand reflected. A virtual
/// bone is sampled at its target, or at the bone of the AnimBP's Constraint node that holds it (Bugs's VB PropPickup
/// at fml_un_R_PropOffset: BugsBunny_AnimBP Constraint_1, its right-facing node; the left-facing node's
/// L_PropOffset on the mirrored pose is its reflection; the box import). None: the mesh component's location
/// (K2_AttachToComponent with no socket).
// A name kept at both facings on a side bone (Black Adam's ItemHold on fml_un_R_wrist) is P's socket reflected: his
// item hangs on HeadMesh (Comp_ItemManager OverrideAttachParentTag), which copies the main mesh's pose
// (C021_Skin00_AnimBP: AnimNode_CopyPoseFromMesh, bUseAttachedParent) under its VisMesh scale (1, -1, 1) facing left
// (C021_AnimBP On Facing Changed @466; no mirror node).
pub fn hold_point(w: &World, f: FighterId) -> (Real, Real) {
    let n = hold_slots(common::data_of(w, f));
    let facing = w.fighter(f).body.facing_dir;
    if (if facing < 0.0 { &n.left } else { &n.right }) == "None" {
        return (fighter::mesh_wx(w, f), fighter::mesh_wy(w, f));
    }
    let name = if facing < 0.0 { &n.place } else { &n.right };
    let sampler = &w.fixed.samplers[&w.fighter(f).ch];
    let i = w.names.get(&format!("socket:{name}")).and_then(|k| sampler.by_name.get(&k)).copied();
    let pose = i.and_then(|_| anim::sampled_boxes(w, f));
    let (Some(i), Some(pose)) = (i, pose) else {
        common::warn_text(w, &format!("held item: hold socket {name} not sampled"));
        return (w.fighter(f).body.x, fighter::actor_y(w, f));
    };
    let o = sampler.offsets[i as usize] as usize;
    let (px, py) = (crate::real(pose[o]), crate::real(pose[o + 1]));
    anim::put_pose(w, pose);
    (fighter::mesh_wx(w, f) + px * facing, fighter::mesh_wy(w, f) + py)
}

/// `activateAimer`: ProjectileAimer ActivateObject (ubergraph 9447; the ActivateSpawned
/// notify with ActivateLastObject): nothing while the owner's Comp_Pawn_HitstunHandler.CheckHitstunActive; else
/// Comp_Spawner.CompSpawnActor with the stored notify values, the direction (FacingLeft ? ArrowY : -ArrowY, ArrowZ)
/// in the spawner's facing frame, InitialSpeed x Power Mult (@10234) and MaxSpeed = max(MaxSpeed, that speed); then
/// the aimer destroys itself (its EndPlay: ResetAim). The spawn is for AimType 0 and 3 alone (@9654-9744): any other
/// type returns there and the aimer lives on.
// Unverified: CheckHitstunActive (hitstun or buff-stun sources) is taken as inHitstun.
pub fn activate_aimer(w: &mut World, f: FighterId) {
    if w.fighter(f).items.aimer.is_none() || fighter::in_hitstun(w, f) {
        return;
    }
    let (n, over) = w.fighter(f).items.aimer.as_ref().map(|a| (a.n, a.info)).expect("an aimer");
    let aim_type = aim_info(w, f, n, over).aim_type;
    if aim_type != 0.0 && aim_type != 3.0 {
        return;
    }
    let a = {
        let it = &mut w.fighter_mut(f).items;
        let a = it.aimer.take().expect("an aimer");
        it.aimer = it.aimer_under.take();
        a
    };
    reset_aim(w, f);
    let p = notify_props(w, f, n);
    let speed = num(p, "InitialSpeed").unwrap_or(0.0) * a.pm.unwrap_or(1.0);
    let cls = common::lit(w, p.get("ActorClass").and_then(Value::as_str).unwrap_or(""));
    let aim = AimedSpawn {
        y: if w.fighter(f).body.facing_dir < 0.0 { a.ay } else { -a.ay },
        z: a.az,
        initial_speed: speed,
        // FMax @10311.
        max_speed: math::max(num(p, "MaxSpeed").unwrap_or(0.0), speed),
    };
    let charge = elem::instigator_charge(w, f);
    // CompSpawnActor's HandleActorPostSpawn reads the socket on the disguise's mesh while BPI_CheckIsDisguised
    // (Comp_Spawner @651-720), as a Spawner notify's: a disguised Reindog's spit at the copy's Gem.
    let copy = if disguise::disguise_mesh_read(w, f) {
        let mut p = p.clone();
        p.insert("AimOn".to_owned(), Value::Bool(false));
        let dir = [("X", 0.0), ("Y", aim.y), ("Z", aim.z)].map(|(k, v)| (k.to_owned(), Value::Num(f64::from(v))));
        p.insert("InitialMovementDirection".to_owned(), Value::Obj(dir.into_iter().collect()));
        p.insert("InitialSpeed".to_owned(), Value::Num(f64::from(aim.initial_speed)));
        p.insert("MaxSpeed".to_owned(), Value::Num(f64::from(aim.max_speed)));
        Some(disguise::copy_spawn_point(w, f, &p))
    } else {
        None
    };
    let r = SpawnRequest {
        cls,
        n,
        attack_id: a.attack_id,
        foreign: Foreign::None,
        copy,
        charge,
        aim: Some(aim),
        props: None,
        instigator: None,
        origin: None,
    };
    crate::world::spawning::request_spawn(w, f, r);
}
