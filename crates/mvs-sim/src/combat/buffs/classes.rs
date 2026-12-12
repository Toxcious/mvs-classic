//! The shared buff classes and their registration.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- Buff_MoveCompTo and its child Buff_MoveCompTo_WithStun

/// `startBuffMove`: Buff_MoveCompTo StartMove @241 -> @50: MoveComponentTo(ComponentToMove,
/// TargetRelativeLoc, ..., MoveDuration, Move (0)) @70, the latent action on the buff actor; its completion resumes
/// @35: K2_DestroyActor. Buff_MoveCompTo_WithStun's StartMove @590 adds SetCanSurviveBlastboxJumpOutArea(true) @548
/// ([`survives_blast_jump_out`]).
pub fn start_buff_move(w: &mut World, f: FighterId, b: BuffRef, tx: Real, ty: Real, seconds: Real) {
    let (x, y) = (w.fighter(f).body.x, actor_y(w, f));
    let Some(e) = buff_mut(w, b) else { return };
    let BuffExt::MoveCompTo { mv } = &mut e.ext else {
        warn_once(w, name!("StartMove on a buff that is no Buff_MoveCompTo"));
        return;
    };
    *mv = ComponentMove::call(*mv, x, y, tx, ty, false, false, seconds, 0);
}

/// Buff_MoveCompTo_WithStun's SetCanSurviveBlastboxJumpOutArea on its fighter: true from its StartMove (@590 -> @548)
/// to its EndPlay (@10-321: false), so while the buff lives with its move started (the move's end destroys it). Read
/// by the blast box's exit (BlastBoxPlayerExit HandleBlastBoxExit @127-186).
pub fn survives_blast_jump_out(w: &World, f: FighterId) -> bool {
    w.fighter(f).buffs.buffs.iter().any(|b| {
        b.frames > 0.0
            && b.class == BuffClass::BuffMoveCompToWithStun
            && matches!(b.ext, BuffExt::MoveCompTo { mv: Some(_) })
    })
}

/// `buffMoveTick`: the buff actors' latent MoveComponentTo actions of this frame, for one
/// fighter. True: the fighter's root was written (the world runs its overlap update).
pub fn buff_move_tick(w: &mut World, f: FighterId) -> bool {
    let mut moved = false;
    if w.fighter(f).life.dead > 0.0 {
        return false;
    }
    let list = refs(w, f);
    for &r in &list {
        let Some(e) = buff_mut(w, r) else { continue };
        if e.frames <= 0.0 {
            continue;
        }
        let BuffExt::MoveCompTo { mv: Some(m) } = &mut e.ext else { continue };
        let done = m.update(DELTA_SECONDS);
        let (mx, my) = (m.x, m.y);
        recall_move(w, f, mx, my);
        // A place inside a blocker is left there: the next CMC move starts in penetration and resolves it first.
        w.fighter_mut(f).capsule.cap_resized = true;
        moved = true;
        if done {
            if let Some(e) = buff_mut(w, r) {
                e.ext = BuffExt::MoveCompTo { mv: None };
            }
            end_buff(w, f, r); // @35 K2_DestroyActor
        }
    }
    put_refs(w, list);
    moved
}

// ---- the shared classes' pop texts

/// A graph's PopText of a constant text (`GraphPopText`): the text's key, its lifetime, colour, location, space,
/// whether it is queued or local only, its audio.
#[derive(Clone, Copy, Debug)]
pub struct BuffPop {
    pub key: Name,
    pub lifetime: Real,
    pub color: [Real; 4],
    pub location: [Real; 3],
    pub space: i32,
    pub queued: bool,
    pub local_only: bool,
}

/// `CLEANSE_POP`: Buff_Cleanse @209-718: "Cleanse!".
pub const CLEANSE_POP: BuffPop = BuffPop {
    key: name!("B52EE17D46FB1781FC8D468618DFB003"),
    lifetime: 1.0,
    color: [0.0, 1.0, 0.204562, 1.0],
    location: [0.0, 0.0, 250.0],
    space: 3,
    queued: true,
    local_only: false,
};
/// `SHARPEN_POP`: Buff_Sharpened @180-688: "Sharpen".
pub const SHARPEN_POP: BuffPop = BuffPop {
    key: name!("73CDF1DC451978B29AAEAB93FCD3BC2C"),
    lifetime: 1.0,
    color: [0.655304, 0.169569, 0.692708, 1.0],
    location: [0.0, 0.0, 250.0],
    space: 3,
    queued: false,
    local_only: false,
};
/// `SILENCED_POP`: C023A_Buff_Silenced @139-645: "Silenced!" at the owner's location @89 in
/// space 0, the class's Params Audio @547.
pub const SILENCED_POP: BuffPop = BuffPop {
    key: name!("4BF9E9EC4A893C4DE3AC0893643C9B21"),
    lifetime: 1.0,
    color: [1.0, 0.00687, 0.0, 1.0],
    location: [0.0, 0.0, 0.0],
    space: 0,
    queued: false,
    local_only: false,
};
/// `EDUCATED_TEXT`: Buff_Educated's Pop Text default ("+ Cooldown Reduction").
pub const EDUCATED_TEXT: &str = "EBAB0056453D91F25EBB1D8A51D45523";
/// `EDUCATED_POP`: Buff_Educated @3190-3660, LocalOnly (the owner's machine).
pub const EDUCATED_POP: BuffPop = BuffPop {
    key: name!("EBAB0056453D91F25EBB1D8A51D45523"),
    lifetime: 1.0,
    color: [0.183437, 1.0, 0.593957, 1.0],
    location: [0.0, 0.0, 350.0],
    space: 3,
    queued: false,
    local_only: true,
};

/// The pop text of one of the constants above, its text key and location as the caller has them, its audio.
/// Scale 1, centred, no delay, no arguments (the constants' own).
pub(super) fn graph_pop(p: &BuffPop, key: Name, location: [Real; 3], audio: Option<Name>) -> GraphPopText {
    GraphPopText {
        text_key: key,
        source_string: None,
        localized_string: None,
        lifetime: p.lifetime,
        color: p.color,
        location,
        space: u8::try_from(p.space).expect("a space of 0 or 3"),
        scale: 1.0,
        justification: 1,
        delay: 0.0,
        audio,
        queued: p.queued,
        local_only: p.local_only,
        args: Vec::new(),
    }
}

/// `popTextOn` with one of the constants above.
pub(super) fn pop(w: &mut World, f: FighterId, p: &BuffPop) {
    let g = graph_pop(p, p.key, p.location, None);
    pop_text_on(w, f, &g);
}

// ---- the registered classes

/// `Buff_JumpIncrease_C` begin: ReceiveBeginPlay @35 -> PopText @45, Delay(6.0) @59 -> K2_DestroyActor @15, the
/// Delay counted from the spawn frame.
pub(super) fn jump_increase_begin(
    w: &mut World,
    _f: FighterId,
    b: BuffRef,
    _from: Option<FighterId>,
    _dur: Option<Real>,
) {
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::JumpIncrease { life: max(latent_frames(6.0) - 1.0, 1.0) };
    }
}

pub(super) fn jump_increase_tick(w: &mut World, _f: FighterId, b: BuffRef) -> bool {
    let Some(x) = buff_mut(w, b) else { return false };
    let BuffExt::JumpIncrease { life } = &mut x.ext else { return false };
    *life -= 1.0;
    *life <= 0.0
}

pub(super) fn move_comp_to_begin(
    w: &mut World,
    _f: FighterId,
    b: BuffRef,
    _from: Option<FighterId>,
    _dur: Option<Real>,
) {
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::MoveCompTo { mv: None };
    }
}

/// Buff_ProjectileImunity: ReceiveBeginPlay @205 sets the owner's Comp_Pawn_DamageManager.HasProjectileArmor,
/// ReceiveEndPlay @314 clears it (a plain write, not a count).
pub(super) fn projectile_imunity_begin(
    w: &mut World,
    f: FighterId,
    _b: BuffRef,
    _from: Option<FighterId>,
    _dur: Option<Real>,
) {
    w.fighter_mut(f).invuln.projectile_armor = true;
}

pub(super) fn projectile_imunity_end(w: &mut World, f: FighterId, _b: BuffRef) {
    w.fighter_mut(f).invuln.projectile_armor = false;
}

/// Buff_Thorns ReceiveBeginPlay @2208: the owner's HitByEnemy -> ProcBuff (@2478), the reflected hit
/// ReflectedDamagePerStack x CurrentStackAmount @1219 on HitByEnemy's DamageDealer.
/// Unverified: a spawned actor's hit passes the actor (pfgDoDamage on a projectile or other actor, not ported:
/// nothing is reflected then).
pub(super) fn thorns_begin(w: &mut World, _f: FighterId, b: BuffRef, from: Option<FighterId>, _dur: Option<Real>) {
    let per = inst_view(w, b).num("ReflectedDamagePerStack").unwrap_or(0.0);
    if let Some(x) = buff_mut(w, b) {
        x.src = from;
        x.ext = BuffExt::Thorns { per };
    }
}

/// Buff_Thorns BPI After Status Update Multicast @1347: removed or stacks <= 0: RemoveStateForPlayer('Thorns') @1692;
/// else AddStateForPlayer @2149.
pub(super) fn thorns_status(
    w: &mut World,
    f: FighterId,
    class: BuffClass,
    stacks: Real,
    _applied: bool,
    removed: bool,
) {
    let op = if removed || stacks <= 0.0 {
        UiStateOp::Remove(name!("Thorns"))
    } else {
        let maxv = pnum(buff_def(w, ActorRef::Fighter(f), class_name(class)), "MaxStacks").unwrap_or(1.0);
        ui_add(name!("Thorns"), 2, 1, stacks, maxv, name!("MI_State_Thorn"), true, Name::NONE)
    };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

pub(super) fn thorns_on(w: &mut World, f: FighterId, b: BuffRef, sig: BuffSignal, a: &BuffSignalArg) -> bool {
    if sig == BuffSignal::HitByEnemy
        && let Some(d) = a.dealer
        && let Some(x) = buff(w, b)
        && let BuffExt::Thorns { per } = x.ext
    {
        let (src, dmg) = (x.src, (per * x.stacks));
        buff_actor_light_hit(w, f, b, d, src, dmg, false, false);
    }
    false
}

/// The name of a registered class (its `cls`).
pub(super) fn class_name(c: BuffClass) -> Name {
    match c {
        BuffClass::Data(n) => n,
        BuffClass::BuffThorns => name!("Buff_Thorns_C"),
        BuffClass::BuffIce => name!("Buff_Ice_C"),
        BuffClass::BuffFearStack => name!("Buff_FearStack_C"),
        _ => Name::NONE,
    }
}

/// The classes whose graph overrides BPI On Cleanse (BuffParentActor's own and Buff_Tasty's alone).
pub(super) const CLEANSE_OWN: [&str; 1] = ["Buff_Tasty_C"];

/// Buff_Cleanse ReceiveBeginPlay @834: CleanseDebuffs @874 (each child buff asked BPI On Cleanse @600, destroyed when
/// it says so @781), CleanseAttachedActors @15 (an attached SpawnedActorParent with DestroyOnCleanse? of another team
/// destroyed @1324), the pop text when either removed something @76-718, Delay(0.0) @764 and K2_DestroyActor @819.
/// Unverified: the children are taken in the port's buff order; the Delay is taken to end in the buff's first tick.
pub(super) fn cleanse_begin(w: &mut World, f: FighterId, b: BuffRef, _from: Option<FighterId>, _dur: Option<Real>) {
    let mut cleansed = false;
    let list = refs(w, f);
    for &r in &list {
        let Some(x) = buff(w, r) else { continue };
        if r == b || x.frames <= 0.0 {
            continue;
        }
        let own = kind_of(w, x.class).and_then(|e| e.hooks.cleanse);
        if own.is_none() && CLEANSE_OWN.contains(&w.names.str(x.cls)) {
            warn_once(w, name!("a buff's BPI On Cleanse override is not ported (the parent's answer)"));
        }
        if let Some(c) = own {
            cleansed = true;
            if c(w, f, r) {
                end_buff(w, f, r);
            }
        } else if inst_view(w, r).flag("IsDebuff") {
            end_buff(w, f, r);
            cleansed = true;
        }
    }
    put_refs(w, list);
    let team = w.fighter(f).team.team;
    for i in 0..peers(w).len() {
        let o = peers(w)[i];
        if w.fighter(o).team.team == team {
            continue;
        }
        if cleanse_attached_of(w, o, f) {
            cleansed = true;
        }
    }
    if cleansed {
        pop(w, f, &CLEANSE_POP); // @718
    }
}

/// CleanseAttachedActors @0-1361 for the actors `o` spawned: a SpawnedActorParent attached to `f` with
/// DestroyOnCleanse? is destroyed @1324: it ends as a registered actor does (`dead`: its ReceiveDestroyed is the
/// actor kind's `end`; no detonation).
pub(super) fn cleanse_attached_of(w: &mut World, o: FighterId, f: FighterId) -> bool {
    use crate::actors::world_actor::{actor_dead as spawned_dead, attached_to, destroy_on_cleanse, mark_spawned_dead};
    let mut any = false;
    for a in w.fighter(o).items.spawned_actors.clone() {
        if !spawned_dead(w, a) && attached_to(w, a) == Some(f) && destroy_on_cleanse(w, a) {
            mark_spawned_dead(w, a);
            any = true;
        }
    }
    any
}

pub(super) fn cleanse_tick(_w: &mut World, _f: FighterId, _b: BuffRef) -> bool {
    true
}

// ---- Buff_Ice

/// The sound names of Buff_Ice's stacks.
pub(super) const ICE_STACK: Name = name!("sfx_cha_superman_icebreath_stack");
pub(super) const ICE_STACK_REMOVE: Name = name!("sfx_cha_superman_icebreath_stack_remove");
pub(super) const ICE_FREEZE: Name = name!("sfx_cha_superman_icebreath_freeze");
pub(super) const ICE_FREEZE_BREAK: Name = name!("sfx_cha_superman_icebreath_freeze_break");
pub(super) const ICE_DEBUFF: Name = name!("sfx_cha_superman_icebreath_debuff");

/// `iceCheck`: Buff_Ice CheckStackLevel @2312-2471 -> @1394: IceLevel = how many of k x
/// IceIncrement (k = 1..5) CurrentStackAmount has reached; a new level: UpdatePlayerStatus(null) @1570, then at
/// MaxStacks Freeze once (@3781: StackDecayRate 0, SpeedMod 1, Stun = FreezeStun, CanStack false, UpdatePlayerStatus,
/// the four binds, FreezeVisuals), below it StackSoundMulticast @1760 and OldIceLevel = IceLevel @1792.
/// Unverified: the buff actor's location is taken as its owner's; the sounds at a location are posted with the frozen
/// fighter as the event's fighter, and the RTPC and the stack sounds on the owner's game object.
pub(super) fn ice_check(w: &mut World, f: FighterId, b: BuffRef) {
    let d = inst_view(w, b);
    let inc = d.num("IceIncrement").unwrap_or(0.0);
    let maxs = d.num("MaxStacks").unwrap_or(1.0);
    let freeze = d.get("FreezeStun").cloned();
    let Some(x) = buff(w, b) else { return };
    let BuffExt::Ice { old, frozen, .. } = x.ext else { return };
    let stacks = x.stacks;
    let mut level = 0.0;
    while level < 5.0 && stacks >= (inc * (level + 1.0)) {
        level += 1.0;
    }
    if old == level {
        return;
    }
    update_states(w, f);
    if stacks == maxs {
        if frozen {
            return;
        }
        let Some(x) = buff_mut(w, b) else { return };
        if let BuffExt::Ice { frozen, .. } = &mut x.ext {
            *frozen = true;
        }
        x.ally_hit = true;
        let mut v = Props::new();
        v.insert("StackDecayRate".into(), Value::Num(0.0));
        v.insert("SpeedMod".into(), Value::Num(1.0));
        v.insert("Stun".into(), freeze.unwrap_or(Value::Null));
        v.insert("CanStack".into(), Value::Bool(false));
        set_buff_values(w, b, &v);
        update_states(w, f);
        // FreezeVisuals @982
        let (id, fx, fy) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
        w.fighter_mut(f).events.push(sound_at(id, ICE_FREEZE, Some(fx), Some(fy)));
        if let Some(s) = buff(w, b).and_then(|x| x.stun_by) {
            post_vo(w, s, name!("ability_icebreath_freeze"), None, 0.25);
        }
        return;
    }
    // StackSoundMulticast @1760
    let id = w.fighter(f).id;
    let ev = if level < old { ICE_STACK_REMOVE } else { ICE_STACK };
    let x = w.fighter_mut(f);
    x.events.push(Event::Rtpc { fighter: id, name: name!("cha_buff_ice_feedback"), value: level, interp_ms: 0.0 });
    x.events.push(sound_at(id, ev, None, None));
    if let Some(e) = buff_mut(w, b)
        && let BuffExt::Ice { old, .. } = &mut e.ext
    {
        *old = level;
    }
}

pub(super) fn ice_begin(w: &mut World, f: FighterId, b: BuffRef, from: Option<FighterId>, _dur: Option<Real>) {
    let old = inst_view(w, b).num("OldIceLevel").unwrap_or(-1.0);
    let Some(x) = buff_mut(w, b) else { return };
    x.ext = BuffExt::Ice { old, frozen: false, ally_breaks: 0.0 };
    // The stun is the actor's own from Freeze on: its SetMostRecentAttacker reads the Instigator all the same
    // (Comp_State_Manager ApplyStunBuffs @443-680).
    if from.is_some() {
        x.stun_by = from;
    }
    ice_check(w, f, b);
}

pub(super) fn ice_stacks(w: &mut World, f: FighterId, b: BuffRef, _added: bool) -> bool {
    ice_check(w, f, b);
    false
}

/// Buff_Ice's binds from Freeze on: HitStunEnded -> FreezeBreak @4019, BuffStunEnded -> BuffStunEnd @4105, KnockedBack
/// -> HitBreakFreeze @4191, and HitByAlly -> AllyBreakFreeze @4277 -> @5297 (a packet with HitStunMult > 0 and
/// BaseKnockBack > 0 adds 1 to AllyBreakCount; at AllyBreakThreshold the actor is destroyed @5609).
pub(super) fn ice_on(w: &mut World, _f: FighterId, b: BuffRef, sig: BuffSignal, a: &BuffSignalArg) -> bool {
    let threshold = inst_view(w, b).num("AllyBreakThreshold").unwrap_or(1.0);
    let Some(x) = buff_mut(w, b) else { return false };
    let BuffExt::Ice { frozen, ally_breaks, .. } = &mut x.ext else { return false };
    if !*frozen {
        return false;
    }
    if matches!(sig, BuffSignal::HitStunEnded | BuffSignal::BuffStunEnded | BuffSignal::KnockedBack) {
        return true;
    }
    let Some(h) = a.hit.as_deref() else { return false };
    if sig != BuffSignal::HitByAlly {
        return false;
    }
    if !(h.hit_stun_mult.unwrap_or(1.0) > 0.0 && h.base_knock_back.unwrap_or(0.0) > 0.0) {
        return false;
    }
    *ally_breaks += 1.0;
    *ally_breaks >= threshold
}

/// Buff_Ice ReceiveEndPlay @2733 -> EndFreezeVisuals: the freeze break sound when it froze, else the debuff's.
pub(super) fn ice_end(w: &mut World, f: FighterId, b: BuffRef) {
    let frozen = buff(w, b).is_some_and(|x| matches!(x.ext, BuffExt::Ice { frozen: true, .. }));
    let (id, x, y) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
    w.fighter_mut(f).events.push(sound_at(id, if frozen { ICE_FREEZE_BREAK } else { ICE_DEBUFF }, Some(x), Some(y)));
}

/// Buff_Ice BPI After Status Update Multicast @6173: RemoveStateForPlayer('IceStacks') @6510, else AddStateForPlayer
/// @7161 ('Frozen' at MaxStacks).
pub(super) fn ice_status(w: &mut World, f: FighterId, class: BuffClass, stacks: Real, _applied: bool, removed: bool) {
    let op = if removed || stacks <= 0.0 {
        UiStateOp::Remove(name!("IceStacks"))
    } else {
        let maxv = pnum(buff_def(w, ActorRef::Fighter(f), class_name(class)), "MaxStacks").unwrap_or(1.0);
        let pop = if stacks == maxv { name!("Frozen") } else { Name::NONE };
        ui_add(name!("IceStacks"), 1, 0, stacks, maxv, name!("MI_State_ChillRadial"), true, pop)
    };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

// ---- the buffs of Blueprints/Abilities/Shield that C006 (Arya) gives

/// `caughtBegin`: Buff_Caught ReceiveBeginPlay @2608 -> @2411 -> @15: under hitstun,
/// RemoveHitstunFromKnockBack @322, LaunchCharacter(Normal(Velocity, 1e-4) x VelocityClamp) above the clamp @717, the
/// pop text "CAUGHT" @1446; @1508: RefreshesJumps off the ground: BPI_ResetJump @1704 and "Jumps Reset!" @2349. Then
/// K2_DestroyActor @2396.
pub(super) fn caught_begin(w: &mut World, f: FighterId, b: BuffRef, _from: Option<FighterId>, _dur: Option<Real>) {
    let d = inst_view(w, b);
    let (clamp, refresh) = (d.num("VelocityClamp").unwrap_or(300.0), d.flag("RefreshesJumps"));
    let id = w.fighter(f).id;
    if crate::fighter::in_hitstun(w, f) {
        remove_hitstun_from_knock_back(w, f);
        let x = w.fighter_mut(f);
        let (vx, vy) = (x.body.vx, x.body.vy);
        let v = ue::size2d([vx, vy]);
        if v > clamp {
            let n = ue::normal([vx, vy, 0.0], ue::KINDA_SMALL_NUMBER);
            let (ix, iy) = (n[0] * clamp, n[1] * clamp);
            x.moves.impulse = Some(Impulse { vx: ix, vy: iy, xy: true, z: true, kind: 0, d: None });
            x.moves.hit_launch = true; // a direct LaunchCharacter, as CancelJump's
        }
        x.events.push(Event::PopText { fighter: id, kind: PopKind::Caught, stacks: 0.0, gain: None, params: None });
    }
    if refresh && !w.fighter(f).body.on_floor {
        reset_jump_counts(w, f);
        w.fighter_mut(f).events.push(Event::PopText {
            fighter: id,
            kind: PopKind::JumpsReset,
            stacks: 0.0,
            gain: None,
            params: None,
        });
    }
    end_buff(w, f, b);
}

/// Buff_TurnEnemyAwayOnHit ReceiveBeginPlay @833 -> SharpenVisuals @1008: the pop text "Turn Attack".
/// Unverified: behind HasAuthority, so whether a client of an online match sees the text is a live-game question.
pub(super) fn turn_enemy_away_begin(
    w: &mut World,
    f: FighterId,
    _b: BuffRef,
    _from: Option<FighterId>,
    _dur: Option<Real>,
) {
    let id = w.fighter(f).id;
    w.fighter_mut(f).events.push(Event::PopText {
        fighter: id,
        kind: PopKind::TurnAttack,
        stacks: 0.0,
        gain: None,
        params: None,
    });
}

/// ApplyBuff @633 (the owner's HitEnemyPlayer): Buff_Reverse_C on the hit player, the owner its Instigator, stacks 0,
/// 4.5 s @734, then K2_DestroyActor @818.
pub(super) fn turn_enemy_away_on(w: &mut World, f: FighterId, _b: BuffRef, sig: BuffSignal, a: &BuffSignalArg) -> bool {
    let Some(v) = a.victim.filter(|_| sig == BuffSignal::HitEnemy) else { return false };
    spawn_buff(w, v, name!("Buff_Reverse_C"), 4.5, Some(0), Some(f), true, None);
    true
}

/// Buff_Reverse ReceiveBeginPlay @10: under hitstun (CheckHitstunActive @91), BPI_SetFacingLogic(the Instigator's
/// facing; 1 for none) @394 and K2_DestroyActor @440.
pub(super) fn reverse_begin(w: &mut World, f: FighterId, b: BuffRef, from: Option<FighterId>, _dur: Option<Real>) {
    if !crate::fighter::in_hitstun(w, f) {
        return;
    }
    let facing = from.map_or(1.0, |o| w.fighter(o).body.facing_dir);
    set_facing(w, f, facing);
    end_buff(w, f, b);
}

/// Buff_Sharpened ReceiveBeginPlay @15: the pop text @180-688 (SHARPEN_POP).
pub(super) fn sharpened_begin(w: &mut World, f: FighterId, _b: BuffRef, _from: Option<FighterId>, _dur: Option<Real>) {
    pop(w, f, &SHARPEN_POP);
}

pub(super) const FEARED: Name = name!("Feared");

/// The Feared state's UI operation.
pub(super) fn fear_state(current: Real, maxv: Real, active: bool, pop: Name) -> UiStateOp {
    ui_add(FEARED, 1, 0, current, maxv, name!("MI_State_Fear"), active, pop)
}

/// `fearStackUI`: Buff_FearStack UpdateUI(Stack) @1142: below 0 RemoveStateForPlayer('Feared')
/// @1454, else AddStateForPlayer @1973 (MaxValue MaxStacks - 1, Active false).
pub(super) fn fear_stack_ui(w: &mut World, f: FighterId, maxs: Real, stack: Real) {
    let op = if stack < 0.0 { UiStateOp::Remove(FEARED) } else { fear_state(stack, maxs - 1.0, false, Name::NONE) };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

/// Buff_Fear ReceiveBeginPlay @1258: DestroyAndBreak bound to the owner's HitByAlly @1416-1510; SetMovementMode(5
/// Flying) @1213 and StopMovementImmediately @995.
/// The mode write is on every path (no stun test); the fighter stays Flying until a write that leaves it (the True
/// Hitstun Timer's end, a knockback, a move command's hitstun branch, the stun suspension's end, the respawn reset).
pub(super) fn fear_begin(w: &mut World, f: FighterId, b: BuffRef, _from: Option<FighterId>, _dur: Option<Real>) {
    if let Some(x) = buff_mut(w, b) {
        x.ally_hit = true;
    }
    set_flying_mode(w, f, true);
    let x = w.fighter_mut(f);
    x.body.vx = 0.0;
    x.body.vy = 0.0;
}

pub(super) fn fear_on(_w: &mut World, _f: FighterId, _b: BuffRef, sig: BuffSignal, _a: &BuffSignalArg) -> bool {
    sig == BuffSignal::HitByAlly
}

/// Buff_Fear BPI After Status Update Multicast @1561: applied: sfx_cha_arya_special_n_fear at the owner @1706; removed:
/// RemoveStateForPlayer('Feared') @295, else AddStateForPlayer @786 ('Stunned!').
pub(super) fn fear_status(w: &mut World, f: FighterId, _class: BuffClass, _stacks: Real, applied: bool, removed: bool) {
    if applied {
        let (id, x, y) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
        w.fighter_mut(f).events.push(sound_at(id, name!("sfx_cha_arya_special_n_fear"), Some(x), Some(y)));
    }
    let op = if removed { UiStateOp::Remove(FEARED) } else { fear_state(-1.0, -1.0, true, name!("Stunned!")) };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

/// Buff_FearStack ReceiveBeginPlay @767: UpdateUI(0) @811, OnOwnerHit bound to HitByEnemy @1015-1038; the
/// Instigator kept in `ext.by`.
pub(super) fn fear_stack_begin(w: &mut World, f: FighterId, b: BuffRef, from: Option<FighterId>, _dur: Option<Real>) {
    let maxs = inst_view(w, b).num("MaxStacks").unwrap_or(1.0);
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::FearStack { by: from };
    }
    fear_stack_ui(w, f, maxs, 0.0);
}

/// OnOwnerHit @2075: Hit.Damage > 1.0 and Hit.BaseKnockBack x Hit.HitStunMult > 0: AddStack(1 for the Instigator's
/// hit, else 2) @2373.
pub(super) fn fear_stack_on(w: &mut World, f: FighterId, b: BuffRef, sig: BuffSignal, a: &BuffSignalArg) -> bool {
    if sig != BuffSignal::HitByEnemy {
        return false;
    }
    let Some(h) = a.hit.as_deref() else { return false };
    if !(h.damage.unwrap_or(0.0) > 1.0 && (h.base_knock_back.unwrap_or(0.0) * h.hit_stun_mult.unwrap_or(0.0)) > 0.0) {
        return false;
    }
    let by = match buff(w, b).map(|x| &x.ext) {
        Some(BuffExt::FearStack { by }) => *by,
        _ => None,
    };
    let n = if a.dealer.is_some() && a.dealer == by { 1.0 } else { 2.0 };
    stack_buff(w, f, b, n);
    false
}

/// Buff_FearStack AddStack @298: at MaxStacks @351 the owner's SpawnBuffActor(Buff_Fear_C, 3.0 s) @608 (whose
/// BreakBuffs destroys this one); below it UpdateUI(CurrentStackAmount - 1) @739; RemoveStack @1084 the same.
pub(super) fn fear_stack_stacks(w: &mut World, f: FighterId, b: BuffRef, added: bool) -> bool {
    let maxs = inst_view(w, b).num("MaxStacks").unwrap_or(1.0);
    let Some(x) = buff(w, b) else { return false };
    let (stacks, by) = (x.stacks, if let BuffExt::FearStack { by } = x.ext { by } else { None });
    if added && stacks == maxs {
        spawn_buff(w, f, name!("Buff_Fear_C"), 3.0, Some(0), by, true, None);
    } else {
        fear_stack_ui(w, f, maxs, stacks - 1.0);
    }
    false
}

/// Buff_FearStack ReceiveEndPlay @2032: UpdateUI(-1).
pub(super) fn fear_stack_end(w: &mut World, f: FighterId, _b: BuffRef) {
    fear_stack_ui(w, f, 1.0, -1.0);
}

/// Buff_PieHeal ReceiveBeginPlay @619 -> @30: HealVFXMulticast @60 (sfx_cha_arya_pie_heal at the owner @922),
/// ApplyDamage(owner, FMax(-CurrentDamage, -HealAmount)) @469, Delay(2.0) @564 -> @15 K2_DestroyActor.
/// Unverified: the Delay counts from the buff's first tick, as the heal buffs' Delay does.
pub(super) fn pie_heal_begin(w: &mut World, f: FighterId, b: BuffRef, _from: Option<FighterId>, _dur: Option<Real>) {
    let amount = inst_view(w, b).num("HealAmount").unwrap_or(0.0);
    let (id, x, y) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
    w.fighter_mut(f).events.push(sound_at(id, name!("sfx_cha_arya_pie_heal"), Some(x), Some(y))); // @922
    apply_healing(w, f, amount);
    if let Some(x) = buff_mut(w, b) {
        x.ext = BuffExt::PieHeal { left: latent_frames(2.0) };
    }
}

pub(super) fn pie_heal_tick(w: &mut World, _f: FighterId, b: BuffRef) -> bool {
    let Some(x) = buff_mut(w, b) else { return false };
    let BuffExt::PieHeal { left } = &mut x.ext else { return false };
    *left -= 1.0;
    *left <= 0.0
}

// ---- C023A_Buff_Silenced

/// The Silenced state's name.
pub const SILENCED: Name = name!("Silenced");

/// `silencedBegin`: C023A_Buff_Silenced ReceiveBeginPlay @705: the owner's
/// Comp_Pawn_AbilityManager.AdjustBlockCooldowns(true) @786, MulticastUI(true, true, BuffDuration) @44 -> @1300
/// (AddStateForPlayer, Timer = Duration), and the PopText at the owner's location @69-645.
pub fn silenced_begin(w: &mut World, f: FighterId, b: BuffRef, duration: Option<Real>) {
    let d = inst_view(w, b);
    let timer = duration.unwrap_or_else(|| d.num("BuffDuration").unwrap_or(0.0));
    let audio = data_str(w, d, "Params Audio");
    adjust_block_cooldowns(w, f, true);
    w.fighter_mut(f).controls.ui_state_ops.push(UiStateOp::Add(UiStateParams {
        id: SILENCED,
        state_type: 1,
        display_type: 3,
        current_value: -1.0,
        max_value: -1.0,
        timer,
        icon_material: name!("MI_State_Silenced"),
        active: true,
        pop_text: Name::NONE,
        auto_remove_time: -1.0,
        subicon: Some(name!("MI_State_Block")),
    }));
    let (x, y) = (w.fighter(f).body.x, actor_y(w, f));
    let g = silenced_pop(audio, x, y);
    pop_text_on(w, f, &g);
}

/// `silencedPop`: SILENCED_POP at the sim point (x, y) of its owner, with the class's Params
/// Audio.
pub fn silenced_pop(audio: Option<Name>, x: Real, y: Real) -> GraphPopText {
    graph_pop(&SILENCED_POP, SILENCED_POP.key, [0.0, -x, y], audio)
}

/// `silencedEnd`: ReceiveEndPlay @828: MulticastUI(false, ...) @847 (RemoveStateForPlayer
/// 'Silenced' @2062; again @1240, sent once here), AdjustBlockCooldowns(false) @939.
pub fn silenced_end(w: &mut World, f: FighterId) {
    w.fighter_mut(f).controls.ui_state_ops.push(UiStateOp::Remove(SILENCED));
    adjust_block_cooldowns(w, f, false);
}

pub(super) fn silenced_begin_hook(
    w: &mut World,
    f: FighterId,
    b: BuffRef,
    _from: Option<FighterId>,
    dur: Option<Real>,
) {
    silenced_begin(w, f, b, dur);
}

pub(super) fn silenced_end_hook(w: &mut World, f: FighterId, _b: BuffRef) {
    silenced_end(w, f);
}

// ---- Buff_Educated

/// `EDUCATED.begin`: Buff_Educated ReceiveBeginPlay @2387 -> CreateBuffVisuals @2661 -> @15:
/// with ShouldCleanse the owner's SpawnBuffActor(Buff_Cleanse_C, ..., the Instigator, 0, 0.0) @49;
/// CooldownReductionPopText @155; sfx_cha_velma_educated_cast @2766.
/// Unverified: the Cleanse spawned inside the BeginPlay runs its UpdatePlayerStatus with this buff already in the
/// owner's list.
pub fn educated_begin(w: &mut World, f: FighterId, b: BuffRef, from: Option<FighterId>, _dur: Option<Real>) {
    if inst_view(w, b).flag("ShouldCleanse") {
        spawn_buff(w, f, name!("Buff_Cleanse_C"), 0.0, Some(0), from, true, None);
    }
    let pop = inst_view(w, b).obj("Pop Text");
    let part = |k: &str| pop.as_ref().and_then(|t| t.get(k)).and_then(Value::as_str).map(str::to_owned);
    let (text, source, localized) = (part("Key"), part("SourceString"), part("LocalizedString"));
    // The class's key is a Game.locres key the build script collects from the data: an uncollected one is the default.
    match text.map(|k| w.names.get(&k).unwrap_or(EDUCATED_POP.key)) {
        Some(k) => {
            let mut g = graph_pop(&EDUCATED_POP, k, EDUCATED_POP.location, None);
            // The class's Text is its whole data object: its SourceString and LocalizedString ride along.
            g.source_string = source.and_then(|s| w.names.get(&s));
            g.localized_string = localized.and_then(|s| w.names.get(&s));
            pop_text_on(w, f, &g); // @155
        }
        None => warn_once(w, name!("Buff_Educated: no Pop Text in the class data")),
    }
    sfx(w, f, Some(name!("sfx_cha_velma_educated_cast")));
}

/// `EDUCATED.end`: ReceiveEndPlay @2866 -> RemoveBuffVisuals @542: sfx_cha_velma_educated_end
/// at its location @1313. The override never calls the parent's ReceiveEndPlay (endSkipsParent).
pub fn educated_end(w: &mut World, f: FighterId, _b: BuffRef) {
    let (id, x, y) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
    w.fighter_mut(f).events.push(sound_at(id, name!("sfx_cha_velma_educated_end"), Some(x), Some(y)));
}

/// `EDUCATED.actor.end`: on a spawned actor the EndPlay's RemoveBuffVisuals @1200-1313 posts
/// sfx_cha_velma_educated_end at the buff's location (the actor's place).
pub fn educated_actor_end(w: &mut World, a: ActorRef, _b: u32) {
    let s = crate::fighter::common::actor_sound_from(w, a);
    // `at.x ?? 0`, `at.y ?? 0`.
    let (x, y) = crate::actors::world_actor::actor_place(w, a).map_or((0.0, 0.0), |(x, y, _)| (x, y));
    let fighter = s.fighter;
    w.events.push(Event::Sound {
        fighter,
        ev: name!("sfx_cha_velma_educated_end"),
        x: Some(x),
        y: Some(y),
        hit: None,
        pooled: s.pooled,
        key: None,
    });
}

/// Buff_Weakened's UI state (BPI After Status Update Multicast).
pub(super) fn weakened_status(
    w: &mut World,
    f: FighterId,
    _class: BuffClass,
    stacks: Real,
    applied: bool,
    removed: bool,
) {
    let op = if removed || stacks <= 0.0 {
        UiStateOp::Remove(name!("Weakened"))
    } else {
        let maxv = pnum(buff_def(w, ActorRef::Fighter(f), name!("Buff_Weakened_C")), "MaxStacks").unwrap_or(1.0);
        let pop = if applied { name!("Weakened") } else { Name::NONE };
        ui_add(name!("Weakened"), 1, 1, stacks, maxv, name!("MI_State_Weak"), true, pop)
    };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

/// Buff_Weakened's TakenDamageModCondition @0-84 on a fighter: the BuffOwner cast to BP_FighterCharacter holds.
pub(super) fn weakened_taken(
    _w: &mut World,
    _own: FighterId,
    _b: BuffRef,
    _attacker: Option<ActorRef>,
    _boxed: bool,
    _hit: &HitPacket,
    _by: Option<FighterId>,
) -> bool {
    true
}

/// Buff_Weakened on a spawned actor: its TakenDamageModCondition's BuffOwner cast to BP_FighterCharacter fails.
pub(super) fn weakened_actor_taken(_w: &World, _a: ActorRef, _b: u32, _f: FighterId) -> bool {
    false
}

// ---- the registration

/// A registry entry with no flags (`buffs({ cls: { ... } })`).
pub(super) const fn entry(class: BuffClass, hooks: BuffHooks) -> BuffEntry {
    BuffEntry {
        class,
        end_skips_parent: false,
        block_fast_fall: false,
        thru_atk: None,
        active_attack: false,
        damage_hit_by_ally: false,
        hooks,
        actor: None,
    }
}

pub(super) const NO_ACTOR_HOOKS: ActorBuffHooks = ActorBuffHooks {
    begin: None,
    tick: None,
    overlap_timer: None,
    on: None,
    end: None,
    stacks: None,
    max_stacks: None,
    hurt_sphere: None,
    hitbox_sphere: None,
    values: None,
    taken_cond: None,
    dealt_cond: None,
};

pub(super) const NO_HOOKS: BuffHooks = BuffHooks {
    begin: None,
    tick: None,
    on: None,
    take_any_damage: None,
    end: None,
    branch_group_blocked: None,
    branch_group_end_blocked: None,
    actor_collision_off: None,
    timer: None,
    max_stacks: None,
    stacks: None,
    cleanse: None,
    status: None,
    dealt_cond: None,
    taken_cond: None,
    attach_parent: None,
};

/// The `Buff_Educated_C` entry (`EDUCATED`), which Rick's child class takes too.
pub const EDUCATED: BuffEntry = BuffEntry {
    end_skips_parent: true,
    actor: Some(ActorBuffHooks { end: Some(educated_actor_end), ..NO_ACTOR_HOOKS }),
    ..entry(BuffClass::BuffEducated, BuffHooks { begin: Some(educated_begin), end: Some(educated_end), ..NO_HOOKS })
};

/// The shared buff classes (`buffs({...})`).
pub fn register(r: &mut Registry) -> Result<(), RegistryError> {
    use BuffClass as C;
    let list = [
        entry(
            C::BuffJumpIncrease,
            BuffHooks { begin: Some(jump_increase_begin), tick: Some(jump_increase_tick), ..NO_HOOKS },
        ),
        entry(C::BuffMoveCompTo, BuffHooks { begin: Some(move_comp_to_begin), ..NO_HOOKS }),
        entry(C::BuffMoveCompToWithStun, BuffHooks { begin: Some(move_comp_to_begin), ..NO_HOOKS }),
        entry(
            C::BuffProjectileImunity,
            BuffHooks { begin: Some(projectile_imunity_begin), end: Some(projectile_imunity_end), ..NO_HOOKS },
        ),
        entry(
            C::BuffThorns,
            BuffHooks { begin: Some(thorns_begin), status: Some(thorns_status), on: Some(thorns_on), ..NO_HOOKS },
        ),
        entry(C::BuffCleanse, BuffHooks { begin: Some(cleanse_begin), tick: Some(cleanse_tick), ..NO_HOOKS }),
        BuffEntry {
            // On a spawned actor every graph of the class stops at a cast to a fighter: an entry that shows and sounds
            // nothing.
            actor: Some(NO_ACTOR_HOOKS),
            ..entry(
                C::BuffIce,
                BuffHooks {
                    begin: Some(ice_begin),
                    stacks: Some(ice_stacks),
                    on: Some(ice_on),
                    end: Some(ice_end),
                    status: Some(ice_status),
                    ..NO_HOOKS
                },
            )
        },
        entry(
            C::BuffTurnEnemyAwayOnHit,
            BuffHooks { begin: Some(turn_enemy_away_begin), on: Some(turn_enemy_away_on), ..NO_HOOKS },
        ),
        entry(C::BuffReverse, BuffHooks { begin: Some(reverse_begin), ..NO_HOOKS }),
        entry(C::BuffCaught, BuffHooks { begin: Some(caught_begin), ..NO_HOOKS }),
        entry(C::BuffCaughtAndRefresh, BuffHooks { begin: Some(caught_begin), ..NO_HOOKS }),
        entry(C::BuffSharpened, BuffHooks { begin: Some(sharpened_begin), ..NO_HOOKS }),
        entry(
            C::BuffFear,
            BuffHooks { begin: Some(fear_begin), on: Some(fear_on), status: Some(fear_status), ..NO_HOOKS },
        ),
        entry(
            C::BuffFearStack,
            BuffHooks {
                begin: Some(fear_stack_begin),
                on: Some(fear_stack_on),
                stacks: Some(fear_stack_stacks),
                end: Some(fear_stack_end),
                ..NO_HOOKS
            },
        ),
        entry(C::BuffPieHeal, BuffHooks { begin: Some(pie_heal_begin), tick: Some(pie_heal_tick), ..NO_HOOKS }),
        // On a spawned actor: the PopText alone (`chars::gizmo::music::silenced_actor_begin`).
        BuffEntry {
            actor: Some(ActorBuffHooks {
                begin: Some(crate::chars::gizmo::music::silenced_actor_begin),
                ..NO_ACTOR_HOOKS
            }),
            ..entry(
                C::C023ABuffSilenced,
                BuffHooks { begin: Some(silenced_begin_hook), end: Some(silenced_end_hook), ..NO_HOOKS },
            )
        },
        EDUCATED,
        // Buff_Weakened: the UI state and the taken condition on a fighter; on a spawned actor no UI state and no damage mod.
        BuffEntry {
            actor: Some(ActorBuffHooks { taken_cond: Some(weakened_actor_taken), ..NO_ACTOR_HOOKS }),
            ..entry(
                C::BuffWeakened,
                BuffHooks { status: Some(weakened_status), taken_cond: Some(weakened_taken), ..NO_HOOKS },
            )
        },
        // Buff_ArmorPack on a spawned actor: the BeginPlay and EndPlay find no Comp_Armor on the actor and do nothing.
        BuffEntry { actor: Some(NO_ACTOR_HOOKS), ..entry(C::BuffArmorPack, NO_HOOKS) },
    ];
    for e in list {
        let n = e.class.registered_name().expect("a registered class");
        r.buffs.enter(n, e)?;
    }
    Ok(())
}

/// `applyDealtDamageMods` over the typed packet: the dealer's buffs' rewrite of the hit, a
/// copy. A dealer with no buffs keeps the packet.
pub fn apply_dealt_damage_mods_hit(
    w: &mut World,
    own: FighterId,
    victim: ActorRef,
    p: &HitPacket,
    hit_box: bool,
) -> HitPacket {
    apply_dealt_damage_mods(w, own, victim, p, hit_box).into_owned()
}
