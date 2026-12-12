//! A buff's stacks.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the stacks

/// `stackLifeBegin`: BeginPlay @1376-1431: StackDecayBuffer, or StackDecayRate when the
/// buffer is 0 (Infinity: no timer).
pub fn stack_life_begin(d: &Props) -> Real {
    stack_life_begin_of(Def::of(Some(d)))
}

pub(super) fn stack_life_begin_of(d: Def) -> Real {
    timer_frames(or_num(d.num("StackDecayBuffer"), d.num("StackDecayRate")))
}

/// `stackLifeAdded`: AddStack @169-288: the same select; a rate of 0 leaves the running
/// timer (`cur`).
pub fn stack_life_added(d: &Props, cur: Real) -> Real {
    stack_life_added_of(Def::of(Some(d)), cur)
}

pub(super) fn stack_life_added_of(d: Def, cur: Real) -> Real {
    match or_num(d.num("StackDecayBuffer"), d.num("StackDecayRate")) {
        Some(r) if r != 0.0 && !r.is_nan() => timer_frames(Some(r)),
        _ => cur,
    }
}

/// `stackLifeRemoved`: RemoveStack @1054-1173: StackDecayRate; 0 leaves the running timer.
pub fn stack_life_removed(d: &Props, cur: Real) -> Real {
    stack_life_removed_of(Def::of(Some(d)), cur)
}

pub(super) fn stack_life_removed_of(d: Def, cur: Real) -> Real {
    match d.num("StackDecayRate") {
        Some(r) if r != 0.0 && !r.is_nan() => timer_frames(Some(r)),
        _ => cur,
    }
}

/// `stackLifeTimed`: the timer's own TimedRemoveStack @5570: the RemoveStack's re-arm made
/// inside the timer tick, active at once.
pub fn stack_life_timed(d: &Props) -> Real {
    timer_ticks(Def::of(Some(d)).num("StackDecayRate"))
}

/// `addStack`: BuffParentActor AddStack(StackCount) (ubergraph @3954). Below MaxStacks:
/// CurrentStackAmount = clamp(current + (n or 1), 0, MaxStacks) @428-620 (none while MinStackPreventedGate is
/// closed), `BPI On Max Stacks` at the cap @77-129, StatusUpdateMulticast @143; either way SetStackLifeTimer @169-288
/// and the owner's UpdateCurrentStates @311-382. A hook that destroys the actor leaves the rest of AddStack running on
/// the pending-kill actor with no Owner (UWorld::DestroyActor 142b3e8d0 calls SetOwner(null) 14280b7c0): the status
/// multicast's class event finds no BP_FighterCharacter owner (Buff_BubbleCount @43-128) and UpdateCurrentStates is
/// called on None, so neither does anything.
/// Deviation: a child's AddStack override behind the parent's (Buff_Fire's InitialVisuals @2844) is not run for a
/// destroyed actor; no class with such an override has a destroying hook.
pub(super) fn add_stack(w: &mut World, f: FighterId, b: BuffRef, d: Def, n: Real) {
    let maxs = d.num("MaxStacks").unwrap_or(1.0);
    let Some(x) = buff_mut(w, b) else { return };
    if x.stacks < maxs {
        if x.gate.is_some() {
            return;
        }
        let k = if n != 0.0 && !n.is_nan() { n } else { 1.0 };
        x.stacks = min(max(x.stacks + k, 0.0), maxs);
        let (s, class) = (x.stacks, x.class);
        if s == maxs
            && let Some(h) = kind_of(w, class).and_then(|e| e.hooks.max_stacks)
            && h(w, f, b)
        {
            // The rest of AddStack, on the ownerless pending-kill actor, does nothing.
            end_buff(w, f, b);
            return;
        }
        let Some(x) = buff(w, b) else { return };
        if x.frames <= 0.0 {
            return;
        }
        let s = x.stacks;
        buff_status_update(w, f, class, s, false, false);
    }
    let Some(x) = buff(w, b) else { return };
    let sf = stack_life_added_of(d, x.stack_frames);
    buff_mut(w, b).expect("found above").stack_frames = sf;
    update_states(w, f);
    if buff(w, b).is_some_and(|x| x.fire.is_some()) {
        fire_visuals(w, f, b);
    }
}

/// `addStackGated`: AddStack as a class with NewStackApplyBuffer overrides it (Buff_Ice
/// @2476-2704): nothing unless the time since the last add >= NewStackApplyBuffer; then the parent's AddStack and the
/// class's own (BuffKind.stacks) on an actor that call left alive. The two game times are TimeSeconds (the world's
/// float sum of DeltaSeconds): now, and the tick of the last add, `add_age` ticks back.
pub(super) fn add_stack_gated(w: &mut World, f: FighterId, b: BuffRef, d: &Props, n: Real) -> bool {
    let d = Def::of(Some(d));
    if let Some(gap) = d.num("NewStackApplyBuffer").or(d.get("NewStackApplyBuffer").map(|_| Real::NAN)) {
        let (now, tick) = (w.time_seconds, w.flow.tick);
        let Some(x) = buff_mut(w, b) else { return false };
        let then = time_seconds_at(tick.wrapping_sub(crate::math::to_int32(x.add_age.unwrap_or(0.0))));
        if !((now - then) >= gap) {
            return false;
        }
        x.add_age = Some(0.0);
    }
    add_stack(w, f, b, d, n);
    if let Some(x) = buff(w, b)
        && x.frames > 0.0
        && let Some(h) = kind_of(w, x.class).and_then(|e| e.hooks.stacks)
        && h(w, f, b, true)
    {
        end_buff(w, f, b);
    }
    true
}

/// UWorld TimeSeconds at world tick `tick` (what [`World::time_seconds`] held then): the float32 running sum of
/// DeltaSeconds, one per tick from the World's start (0 at or before it), in steps of a binade at a time. From 1 on,
/// DeltaSeconds rounded to the ulp of a sum in [2^k, 2^(k+1)) is never a tie, so every add whose result stays in the
/// binade adds the same step to the sum's bits; an add that crosses into the next binade, and every add under 1
/// (where a tie can round by the sum's parity), is made as the add itself. The test holds it to the running sum.
pub(crate) fn time_seconds_at(tick: i32) -> Real {
    let mut n = u32::try_from(tick).unwrap_or(0);
    let mut t: Real = 0.0;
    while n > 0 {
        let next = t + DELTA_SECONDS;
        let (bits, next_bits) = (t.to_bits(), next.to_bits());
        if t < 1.0 || next_bits >> 23 != bits >> 23 {
            t = next;
            n -= 1;
            continue;
        }
        let step = next_bits - bits;
        if step == 0 {
            break; // an add of DeltaSeconds no longer moves the sum
        }
        // The adds left in the binade: the sum's mantissa (with its leading bit) stays under 2^24.
        let room = (1u32 << 24) - ((bits & 0x7f_ffff) | 0x80_0000);
        let k = ((room - 1) / step).min(n);
        t = Real::from_bits(bits + k * step);
        n -= k;
    }
    t
}

/// `removeStack`: BuffParentActor RemoveStack(StackAmount) (ubergraph @652-1196):
/// CurrentStackAmount -= (amount, or 1 for 0) with no clamp, StatusUpdateMulticast @849, K2_DestroyActor at 0 or less
/// @923; else UpdateCurrentStates @1009 and SetStackLifeTimer(StackDecayRate) @1054-1173, then the class's own.
pub fn remove_stack(w: &mut World, f: FighterId, b: BuffRef, n: i32) {
    let Some(x) = buff_mut(w, b) else { return };
    if x.frames <= 0.0 {
        return;
    }
    x.stacks -= if n != 0 { crate::real(n) } else { 1.0 };
    let (s, class) = (x.stacks, x.class);
    buff_status_update(w, f, class, s, false, false);
    if s <= 0.0 {
        end_buff(w, f, b);
        return;
    }
    update_states(w, f);
    let Some(x) = buff(w, b) else { return };
    let sf = stack_life_removed_of(inst_view(w, b), x.stack_frames);
    buff_mut(w, b).expect("found above").stack_frames = sf;
    if let Some(h) = kind_of(w, class).and_then(|e| e.hooks.stacks)
        && h(w, f, b, false)
    {
        end_buff(w, f, b);
    }
}

/// `removeBuffStack`: Comp_State_Manager.RemoveBuffStack(class, n): RemoveStack(n) on every
/// child buff actor of the class or of a child class ([`is_buff_of_class`] @742).
pub fn remove_buff_stack(w: &mut World, f: FighterId, cls: Name, n: i32) {
    let list = refs(w, f);
    for &r in &list {
        let of = |b: &FighterBuff| b.cls == cls || is_buff_of_class(w, w.names.str(b.cls), w.names.str(cls));
        if buff(w, r).is_some_and(|b| of(b) && b.frames > 0.0) {
            remove_stack(w, f, r, n);
        }
    }
    put_refs(w, list);
}

/// `stackBuff`: BPI_AddStack on a live buff of this fighter from another graph:
/// AddStack(n) with the class's values (no CanStack test); nothing on a buff that has ended.
pub fn stack_buff(w: &mut World, f: FighterId, b: BuffRef, n: Real) {
    if !buff(w, b).is_some_and(|x| x.frames > 0.0) {
        return;
    }
    let Some(d) = inst_def_of(w, b).map(Cow::into_owned) else { return };
    add_stack_gated(w, f, b, &d, n);
}

/// `updateStates`: Comp_State_Manager.UpdateCurrentStates from a buff actor's AddStack /
/// RemoveStack (BuffParentActor @382, @1009) -> UpdatePlayerStatus(null) (@968).
pub fn update_states(w: &mut World, f: FighterId) {
    recalc_speed_mod(w, f, None);
    apply_stun_buffs(w, f, None, false);
    recalc_move_folds(w, f, None);
    recalc_ability_mods(w, f, None);
    recalc_misc_movement(w, f, None);
    recalc_charge_mod(w, f, None);
    recalc_size_mod(w, f, None);
    recalc_head_size(w, f, None);
}
