//! Giving a fighter a buff: the spawn of an entry from its class and its notify.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the spawn

/// The class's armor pack (`buffArmor`): Buff_ArmorPack's ArmorStruct, Buff_RespawnArmor's 'Armor Pack'.
pub(super) fn buff_armor<'a>(d: Def<'a>) -> Option<&'a Props> {
    match d.get("ArmorStruct") {
        None | Some(Value::Null) => d.obj("Armor Pack"),
        Some(v) => v.as_obj(),
    }
}

/// The armor pack's ArmorType.
pub(super) fn armor_type(w: &World, a: &Props) -> Name {
    a.get("ArmorType").and_then(Value::as_str).and_then(|s| data_name(w, s)).unwrap_or(name!("None"))
}

/// A Stun struct's StunDuration (`d.Stun?.StunDuration ?? 0`).
pub(super) fn stun_duration(d: Def) -> Real {
    pnum(d.obj("Stun"), "StunDuration").unwrap_or(0.0)
}

/// A StateInfo list of names (`si.BlockerGroups` and the like).
pub(super) fn name_list<'a>(si: &'a Props, k: &str) -> &'a [Value] {
    si.get(k).and_then(Value::as_arr).unwrap_or(&[])
}

/// `list.includes(s)`.
pub(super) fn list_has(list: &[Value], s: &str) -> bool {
    list.iter().any(|v| v.as_str() == Some(s))
}

/// The pushed entry's defaults (`newBuffEntry`).
pub(super) fn new_buff_entry(
    w: &mut World,
    f: FighterId,
    cls: Name,
    frames: Real,
    stacks: Real,
    stack_frames: Real,
) -> BuffRef {
    let class = BuffClass::of(&w.names, w.names.str(cls)).unwrap_or(BuffClass::Data(cls));
    let bs = &mut w.fighter_mut(f).buffs;
    let serial = bs.next_serial;
    bs.next_serial += 1;
    bs.buffs.push(FighterBuff {
        serial,
        cls,
        class,
        frames,
        stacks,
        stack_frames,
        heal: None,
        heal_amt: None,
        born: None,
        rescue: None,
        by: None,
        pulled: None,
        notify: None,
        fire: None,
        fire_dmg: None,
        src: None,
        ext: BuffExt::None,
        stun: false,
        stun_by: None,
        mods_off: None,
        own: None,
        gate: None,
        add_age: None,
        ally_hit: false,
        swept: false,
    });
    BuffRef { fighter: f, serial }
}

/// `spawnBuff`: Comp_State_Manager SpawnBuffActor: the duration through
/// GetDecayedBuffDuration, then SweepBuffState over the owner's buff actors (a live one of the class: CanOverride
/// destroys it; else the spawn is blocked, CanStack adds the stacks and CanRefresh restarts its life timer), the
/// StateInfo's blockers and breaks, then BuffParentActor's ReceiveBeginPlay and UpdatePlayerStatus(NewBuff).
/// `caller`: the fighter whose Comp_State_Manager makes the call and broadcasts NewBuffSpawned (@1427) and
/// BuffStacksAdded (SweepBuffState @1671); none: the buff owner's own.
/// Unverified: a call site that names no caller is taken as the owner's own manager.
/// The port's own spare switch: no buff on an opponent of its Instigator (else of its caller); the hit of an item
/// the stage dropped gives its rows through [`spawn_buff_unspared`].
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn spawn_buff(
    w: &mut World,
    f: FighterId,
    cls: Name,
    duration: Real,
    stack_count: Option<i32>,
    instigator: Option<FighterId>,
    break_if_blocked: bool,
    caller: Option<FighterId>,
) -> Option<BuffRef> {
    if instigator.or(caller).is_some_and(|by| crate::combat::phases::spares(w, by, f)) {
        return None;
    }
    spawn_buff_unspared(w, f, cls, duration, stack_count, instigator, break_if_blocked, caller)
}

/// [`spawn_buff`] with no test of the port's own spare switch: the rows of a hit by an item the stage dropped.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
#[allow(clippy::too_many_lines, reason = "SpawnBuffActor and the BeginPlay, in their own order")]
pub(crate) fn spawn_buff_unspared(
    w: &mut World,
    f: FighterId,
    cls: Name,
    duration: Real,
    stack_count: Option<i32>,
    instigator: Option<FighterId>,
    break_if_blocked: bool,
    caller: Option<FighterId>,
) -> Option<BuffRef> {
    if cls.is_none() {
        return None; // a None class spawns no actor
    }
    if w.sandbox.is_some() && crate::sandbox::effects::resists(w, f, cls) {
        return None;
    }
    #[cfg(feature = "custom-fighters")]
    if crate::package::full::capture::blocked(w, f, cls, duration, instigator) {
        return None;
    }
    let own = ActorRef::Fighter(f);
    let d = Def::of(buff_def(w, own, cls)); // warns for a class no fighter of the match has
    if !d.some() {
        return None;
    }
    // SpawnSpawnBuffActor @182-@241: the decay entry first, then GetDecayedBuffDuration's duration for every spawn.
    if d.flag("HasBuffDurationDecay") {
        #[allow(clippy::cast_precision_loss, reason = "a short list")]
        let levels = decay_levels(d).map_or(0.0, |l| l.len() as Real);
        let time = d.num("BuffDurationDecayTime").unwrap_or(0.0);
        add_buff_duration_decay(w, f, cls, levels, time);
    }
    let d = Def::of(buff_def(w, own, cls));
    let duration = decayed_buff_duration(w, f, cls, d, duration);
    // @291-339: DecayStackLevel above 2 -> BuffDecayUI(LocalBuffInstigator), ahead of SweepBuffState.
    if let Some(i) = instigator {
        let lv = w
            .fighter(f)
            .moves
            .buff_decays
            .as_ref()
            .and_then(|l| l.iter().find(|x| x.cls == cls))
            .map_or(0.0, |e| e.stacks);
        if lv > 2.0 {
            let id = w.fighter(i).id;
            w.fighter_mut(f).events.push(Event::PopText {
                fighter: id,
                kind: PopKind::BuffDecay,
                stacks: lv,
                gain: None,
                params: None,
            });
        }
    }
    let d = Def::of(buff_def(w, own, cls));
    let n = stack_count.map_or_else(|| d.num("SpawnedStackCount").unwrap_or(1.0), crate::real);
    let mgr = caller.unwrap_or(f);
    // BuffParentActor SetLifeTimer @4110-4164: any duration <= 0 leaves the actor with no life timer.
    let frames = if duration > 0.0 { timer_ticks(Some(duration)) } else { Real::INFINITY };
    let old = w
        .fighter(f)
        .buffs
        .buffs
        .iter()
        .find(|b| b.cls == cls && b.frames > 0.0)
        .map(|b| BuffRef { fighter: f, serial: b.serial });
    // SweepBuffState @1364-2041 reads CanOverride, CanStack, PreventStacksWhenReapplied, CanRefresh and AlwaysRefresh
    // from the live actor.
    if let Some(old) = old {
        let od = inst_view(w, old);
        let od = if od.some() { od } else { d };
        if !od.flag("CanOverride") {
            let (stack, refresh, always) = (
                od.flag("CanStack") && !od.flag("PreventStacksWhenReapplied"),
                od.flag("CanRefresh"),
                od.flag("AlwaysRefresh"),
            );
            if stack {
                let od = od.merged().map(Cow::into_owned).unwrap_or_default();
                add_stack_gated(w, f, old, &od, n);
                // @1671: BuffStacksAdded(the live buff, StackCount) right after AddStack, whatever it did.
                if !w.fighter(mgr).buffs.buffs.is_empty() {
                    let arg = BuffSignalArg {
                        buff_cls: Some(cls),
                        buff_owner: Some(f),
                        stacks: Some(n),
                        ..BuffSignalArg::default()
                    };
                    buff_signal(w, mgr, BuffSignal::BuffStacksAdded, arg);
                }
            }
            let ob = buff(w, old)?;
            if ob.frames <= 0.0 {
                return None; // its BPI On Max Stacks destroyed it
            }
            // @1709-2041: CanRefresh && ((the LifeTimer active && (new > remaining || new <= 0)) || AlwaysRefresh).
            let of = ob.frames;
            if refresh && ((of != Real::INFINITY && (frames > of || duration <= 0.0)) || always) {
                buff_mut(w, old).expect("checked above").frames = frames + 1.0; // pending in this frame
                let class = buff(w, old).expect("checked above").class;
                buff_status_update(w, f, class, 0.0, false, false); // RefreshBuff: StatusUpdateMulticast(0, refreshed)
            }
            return None;
        }
        // K2_DestroyActor on the old one: its EndPlay runs first.
        let x = buff_mut(w, old).expect("found above");
        x.frames = 0.0;
        x.swept = true;
        let class = x.class;
        let kind = kind_of(w, class);
        let parent = !kind.is_some_and(|k| k.end_skips_parent);
        parent_loop_end(w, f, old, parent);
        if parent {
            buff_status_update(w, f, class, 0.0, false, true);
        }
        rescue_end(w, f, cls);
        if w.fighter(f).holds.hold.as_ref().is_some_and(|h| h.cls == class) {
            hold_end(w, f, true);
        }
        if let Some(end) = kind.and_then(|k| k.hooks.end) {
            end(w, f, old);
        }
        let d = Def::of(buff_def(w, own, cls));
        if let Some(a) = buff_armor(d) {
            let t = armor_type(w, a);
            remove_armor(w, f, t);
        }
        let bs = &mut w.fighter_mut(f).buffs;
        bs.buffs.retain(|b| b.serial != old.serial);
        bs.generation = bs.generation.wrapping_add(1);
    }
    let d = Def::of(buff_def(w, own, cls));
    if let Some(si) = d.obj("StateInfo") {
        // Hold immunity rejects only the new state. The hit still lands.
        #[cfg(feature = "custom-fighters")]
        if si.get("Group").and_then(Value::as_str) == Some(HELD_GROUP)
            && crate::package::full::empower::resists_holds(w, f)
        {
            return None;
        }
        let (bg, kg, bb, kb) = (
            name_list(si, "BlockerGroups"),
            name_list(si, "BreakGroups"),
            name_list(si, "BlockerBuffs"),
            name_list(si, "BreakBuffs"),
        );
        if !(bg.is_empty() && kg.is_empty() && bb.is_empty() && kb.is_empty()) {
            // SweepBuffState @2087-2885 collects the blockers and the buffs to break; @842-909 destroys the latter
            // only with !LocalBlocked || BreakIfBlocked.
            let mut blocked = false;
            let mut doomed = Vec::new();
            for b in &w.fighter(f).buffs.buffs {
                if b.frames <= 0.0 {
                    continue;
                }
                let g = buff_def(w, own, b.cls)
                    .and_then(|x| x.get("StateInfo"))
                    .and_then(Value::as_obj)
                    .and_then(|s| s.get("Group"))
                    .and_then(Value::as_str);
                let c = w.names.str(b.cls);
                if g.is_some_and(|g| list_has(bg, g)) || list_has(bb, c) {
                    blocked = true;
                }
                if g.is_some_and(|g| list_has(kg, g)) || list_has(kb, c) {
                    doomed.push(b.serial);
                }
            }
            if !doomed.is_empty() && (!blocked || break_if_blocked) {
                for b in &mut w.fighter_mut(f).buffs.buffs {
                    if doomed.contains(&b.serial) {
                        b.frames = 0.0;
                    }
                }
                tick_buffs(w, f, true);
            }
            if blocked {
                return None;
            }
        }
    }
    // Buff_HealOverTime ReceiveBeginPlay @628-703: a NotPlayerCharacter owner -> K2_DestroyActor @1484.
    // Deviation: the parent's EndPlay of that actor is not modelled.
    if cls == name!("Buff_HealOverTime_C") && w.fighter(f).life.not_player_character {
        return None;
    }
    // BuffParentActor ReceiveBeginPlay @1312-1431: SetStackLifeTimer(StackDecayBuffer, or StackDecayRate).
    let d = Def::of(buff_def(w, own, cls));
    let stack_frames = stack_life_begin_of(d);
    let min_stack_speed = d.num("MinStackSpeed");
    let has_add = d.get("NewStackApplyBuffer").is_some();
    let nb = new_buff_entry(w, f, cls, frames + 1.0, n, stack_frames);
    // BeginPlay @1454 SetMinStackTimer(MinStackSpeed); Buff_Ice BeginPlay @1169-1198: TimeSinceLastAdd = now.
    if let Some(s) = min_stack_speed
        && s != 0.0
        && !s.is_nan()
    {
        buff_mut(w, nb).expect("pushed").gate = Some(timer_frames(Some(s)));
    }
    if has_add {
        buff_mut(w, nb).expect("pushed").add_age = Some(0.0);
    }
    let class = buff(w, nb).expect("pushed").class;
    let kind = kind_of(w, class);
    // A package grant needs its sender for the first status and loop sounds,
    // before the class's normal BeginPlay callback.
    #[cfg(feature = "custom-fighters")]
    if class == BuffClass::PackageTransfer {
        crate::package::full::status::remember(w, nb, instigator);
    }
    buff_status_update(w, f, class, n, true, false); // BeginPlay: StatusUpdateMulticast(stacks, applied)
    let d = Def::of(buff_def(w, own, cls));
    let fire = d.get("HitDamageOnInterval").is_some() && d.num("DamageTickTime").is_some_and(|t| t > 0.0);
    parent_loop_begin(w, f, nb, fire); // BeginPlay @1593: StartLoopSoundMulticast
    let d = Def::of(buff_def(w, own, cls));
    // Buff_HealOverTime's loop; a registered class with its own healing does it in its begin.
    if d.get("HealingOnInterval").is_some() && kind.is_none() {
        heal_begin(w, f, nb);
    }
    if fire {
        fire_begin(w, f, nb, instigator);
    }
    if cls == name!("Buff_OnExitedArenaTeleportToAlly_C") {
        rescue_begin(w, f, nb, instigator);
    }
    let hold = is_hold(cls);
    #[cfg(feature = "custom-fighters")]
    let hold = hold || crate::package::full::capture::is_hold(w, cls);
    if hold {
        hold_begin(w, f, cls, instigator);
    }
    if let Some(begin) = kind.and_then(|k| k.hooks.begin) {
        begin(w, f, nb, instigator, Some(duration)); // a registered class's own ReceiveBeginPlay
    }
    let d = Def::of(buff_def(w, own, cls));
    let (stun, destroy_on) = (stun_duration(d), d.flag("DestroyOnInstigatorInterrupt"));
    if let Some(i) = instigator {
        if stun > 0.0
            && let Some(x) = buff_mut(w, nb)
        {
            x.stun_by = Some(i);
        }
        // The actor's Instigator, kept for the class that reads it in the parent's graph; a hold has it in `hold.by`.
        if destroy_on
            && !hold
            && let Some(x) = buff_mut(w, nb)
        {
            x.src = Some(i);
        }
    }
    recalc_speed_mod(w, f, Some(nb)); // SpawnBuffActor -> UpdatePlayerStatus(NewBuff)
    apply_stun_buffs(w, f, Some(nb), false); // the same call's ApplyStunBuffs (@345)
    recalc_move_folds(w, f, Some(&nb)); // SetDefaultSpeed, ApplyJumpBuffs (@387), ApplyEvadeBuffs (@411)
    recalc_ability_mods(w, f, Some(nb));
    recalc_misc_movement(w, f, Some(&nb)); // ApplyMiscMovementBuffs (@459)
    recalc_charge_mod(w, f, Some(nb)); // ApplyChargeBuffs (@483)
    recalc_size_mod(w, f, Some(nb));
    recalc_head_size(w, f, Some(nb));
    if is_enlarge(cls) {
        let id = w.fighter(f).id;
        w.fighter_mut(f).events.push(Event::EnlargeFx { fighter: id, begin: true });
    }
    let d = Def::of(buff_def(w, own, cls));
    if let Some(a) = buff_armor(d) {
        let o = Some(a);
        let pack = ArmorPack {
            kind: armor_type(w, a),
            can_override: a.get("CanOverride").and_then(Value::as_bool).unwrap_or(true),
            amount: pnum(o, "ArmorAmount").unwrap_or(40.0),
            max_hits: pnum(o, "MaxHits").unwrap_or(2.0),
            threshold: pnum(o, "KnockBackThreshold").unwrap_or(80000.0),
            kb_res: pnum(o, "KnockBackResistanceMultiplier").unwrap_or(0.0),
            dmg_res: pnum(o, "DamageResistanceMultiplier").unwrap_or(1.0),
            hs_res: pnum(o, "HitStunResistanceMultiplier").unwrap_or(0.0),
        };
        add_armor_pack(w, f, &pack);
    }
    // @1427: broadcast NewBuffSpawned(the new buff, LocalBuffInstigator) on the caller, behind UpdatePlayerStatus.
    if !w.fighter(mgr).buffs.buffs.is_empty() {
        let arg =
            BuffSignalArg { buff_cls: Some(cls), buff_owner: Some(f), stacks: Some(n), ..BuffSignalArg::default() };
        buff_signal(w, mgr, BuffSignal::NewBuffSpawned, arg);
    }
    signal_bound(w, mgr, FighterSignal::NewBuffSpawned, false, n, cls, Some(f)); // a pawn component's binding
    Some(nb)
}
