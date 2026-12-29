//! Comp_Pawn_ChargeAttack: a charged attack.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the call surface of charge: Comp_Pawn_ChargeAttack

/// `chargePlayRate`: AnimNotify_ChargingAttack Received_NotifyBegin (@1064-1427: LocalAnimation
/// is the active montage either way, Montage_SetPlayRate(it, 1 / LocalChargeMultiplier), LocalChargeMultiplier 1
/// without ModifyMontageWithChargeMultiplier) and Received_NotifyEnd (@152-258: Montage_SetPlayRate(
/// GetCurrentActiveMontage, 1.0)): the active instance plays at the rate from there, a dash montage (GetDashPlayRate)
/// or the ally shield montage ('Montage Play Rate') that is the active one when a late NotifyEnd comes included.
/// Deviation: a NotifyEnd the port runs inside the stop comes ahead of the montage played next; the build's comes at
/// the dispatch after it and sets that montage's rate.
pub fn charge_play_rate(w: &mut World, f: FighterId, rate: Real) {
    if let Some(a) = active_instance(w, f)
        && let Some(s) = slot_state_mut(w.fighter_mut(f), a)
    {
        s.play_rate = f64::from(rate);
    }
}

/// `applyChargeBuffs`: Comp_State_Manager ApplyChargeBuffs(ChargeModifier) (@0-826, with
/// authority): a value other than the owner's Comp_Pawn_ChargeAttack.ChargeMultiplier (exact NotEqual @261) goes to its
/// MulticastSetChargeMultiplier (@406 -> @8627: the field only), then to Comp_HoldCharge's when that differs too
/// (@471-781, setHoldChargeMultiplier); an equal one returns at @321 without looking at Comp_HoldCharge. Every fighter
/// has the first component; both start at the class default 1 on a new pawn (chargeAttackBeginPlay beside
/// holdChargeBeginPlay), so the early return leaves them equal.
pub fn apply_charge_buffs(w: &mut World, f: FighterId, m: Real) {
    let me = w.fighter_mut(f);
    if m == me.charge.charge_attack_multiplier.unwrap_or(1.0) {
        return;
    }
    me.charge.charge_attack_multiplier = Some(m);
    if me.charge.hold_charge.as_ref().is_some_and(|h| m != h.multiplier) {
        set_hold_charge_multiplier(w, f, m);
    }
}

/// `chargeAttackBeginPlay`: a new pawn's Comp_Pawn_ChargeAttack (the World's match reset,
/// beside holdChargeBeginPlay): ChargeMultiplier the class default 1 (no template sets
/// UseInstigatorsChargeMultiplier, ReceiveBeginPlay @8837), no ChargeTimer. ChargeTotalTime goes with the multiplier.
pub fn charge_attack_begin_play(w: &mut World, f: FighterId) {
    let c = &mut w.fighter_mut(f).charge;
    c.charge_attack_multiplier = None;
    c.charge_total_time = None;
    c.charge_timer = None;
}

/// `chargeTotal`: Comp_Pawn_ChargeAttack ChargeTotalTime: TotalDuration x ChargeMultiplier of
/// the last begun charge (StartAttackChargeMultipliersServer @1279), kept on the fighter once the multiplier has been
/// written; until then it is the TotalDuration of `dur`'s notify, the charge the caller knows to be the last begun.
pub fn charge_total(w: &World, f: FighterId, dur: Real) -> Real {
    js::max(w.fighter(f).charge.charge_total_time.unwrap_or(dur), 1e-6)
}

/// `activeGrouped(f)?.m` as the slot it plays in: the grouped entry at index `i`.
pub(super) fn grouped_slot(i: usize) -> MontageSlot {
    MontageSlot::Grouped(u32::try_from(i).expect("a grouped index"))
}

/// `startChargeTotals`: StartAttackChargeMultipliersServer (@1252-1352, then @15-390) for the
/// notify `n` beginning: ChargeTotalTime = ChargeMultiplier x TotalDuration (every charge, flagged or not),
/// TotalChargedTime = it, and the ChargeTimer (K2_SetTimerDelegate(EndChargeAttackServerFromTimer, ChargeTotalTime,
/// false) @333, a running one restarted) when OnCompleteMontageSectionOverride is a name and ChargeMultiplier != 1
/// (@186-300). The component's On Complete Section Override is written by every start (@121): a running timer fires
/// with the newest.
pub fn start_charge_totals(w: &mut World, f: FighterId, n: NotifyRef) {
    let data = w.data.clone();
    let Some(nd) = notify_def(&data, w, f, n) else {
        let msg = format!("startChargeTotals: notify {} of {} is not in the data", n.index, w.names.str(n.montage));
        warn_text(w, &msg);
        return;
    };
    let dur = nd.dur;
    let sec = match nd.p.get("OnCompleteMontageSectionOverride").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() && s != "None" => {
            let sec = w.names.get(s);
            if sec.is_none() {
                // (the names are interned at bind: a section no montage of the data holds)
                let msg = format!("startChargeTotals: section {s} of {} is not a known name", w.names.str(n.montage));
                warn_text(w, &msg);
            }
            sec
        }
        _ => None,
    };
    let c = &mut w.fighter_mut(f).charge;
    let m = c.charge_attack_multiplier;
    if let Some(m) = m {
        c.charge_total_time = Some(m * crate::math::narrow(dur));
    }
    c.total_charged_time = c.charge_total_time.unwrap_or(crate::math::narrow(dur));
    if let Some(t) = &mut c.charge_timer {
        t.sec = sec;
    }
    let Some(m) = m else { return };
    if sec.is_none() || m == 1.0 {
        return;
    }
    let ticks = timer_ticks(c.charge_total_time);
    w.fighter_mut(f).charge.charge_timer = Some(ChargeTimer { left: -1.0, ticks, sec });
}

/// `chargeTimerTick`: the ChargeTimer in the frame's timer pass (World.step, behind
/// holdChargeTimer): pending in the frame it is set, then it fires after `ticks` passes (the timer rule of
/// the hold charge). EndChargeAttackServerFromTimer (@8655-8762): CalcChargeMultipliersServer(On Complete
/// Section Override, now), then UnbindChargeAttackInputClient. UpdateChargePercentMulticast(1.0) (@8807) is a
/// dedicated server's only.
/// Unverified: the order against Comp_HoldCharge's timer in the same pass.
pub fn charge_timer_tick(w: &mut World, f: FighterId) {
    let c = &mut w.fighter_mut(f).charge;
    let Some(t) = &mut c.charge_timer else { return };
    if t.left < 0.0 {
        t.left = t.ticks;
        return;
    }
    t.left -= 1.0;
    if t.left > 0.0 {
        return;
    }
    let sec = t.sec;
    c.charge_timer = None;
    release_charge(w, f, sec);
    // UnbindChargeAttackInputClient @8762
    w.fighter_mut(f).charge.charge_released = true;
}

/// `chargeFiled`: Comp_Pawn_ChargeAttack's AttackMontage (AssignChargeAttackValuesMulticast
/// @944): the montage a ChargingAttack passed at its begin, which is the active one of that moment whatever the
/// notify's own montage is (AnimNotify_ChargingAttack @1064-1158, @1888-1994). Kept only where it is an instance of
/// another slot group: instance 0's reset is `startMontage`'s (the Deviation of [`charge_blend_out`]).
pub fn charge_filed(w: &mut World, f: FighterId) {
    if w.fighter(f).montages.grouped.is_none() {
        return;
    }
    let a = active_instance(w, f);
    let Some((list, _)) = &mut w.fighter_mut(f).montages.grouped else { return };
    for (i, e) in list.iter_mut().enumerate() {
        let me = u32::try_from(i).ok().map(MontageSlot::Grouped);
        e.charge = me.is_some() && me == a && e.fade.is_none();
    }
}

/// `chargeBlendOut`: Comp_Pawn_ChargeAttack OnMontageBlendOut_Event (@5618-5781, then
/// @588-836), bound to the anim instance's OnMontageBlendingOut: only for AttackMontage,
/// ResetChargeAttackMultipliersServer (the multipliers 1, PercentCharged 0), ActiveAnim = null (no release from here
/// on) and the delegate removed. TotalChargedTime stays.
/// Deviation: for a DefaultGroup AttackMontage the port resets at the next `startMontage` instead; a fighter's own
/// read between that blend-out and the next montage start (a weapon attack's Hitframe, the HitFrame and Spawner
/// multipliers) takes the old values where the build's GetChargeValue gives 1, 1, 1, 0. A spawned actor's copy and a
/// move command's multiplier do not: instigatorCharge and chargeMovement make
/// GetChargeValue's AttackMontage test themselves.
pub fn charge_blend_out(w: &mut World, f: FighterId, e: &mut GroupedEntry) {
    if !e.charge {
        return;
    }
    e.charge = false;
    let c = &mut w.fighter_mut(f).charge;
    c.charge_mult = 1.0;
    c.charge_dmg_mult = 1.0;
    c.charge_buff_mult = 1.0;
    c.charge_pct = 0.0;
    c.charge_notify = -1;
}

/// `endChargeLoopSound`: AnimNotify_ChargingAttack Received_NotifyEnd ->
/// CompCharge.EndChargeLoopSound(Ak Stop Duration): ExecuteActionOnPlayingID(Stop, the last posted ID, duration ms,
/// linear), whether the notify has a sound or not. Then, while the ramp timer is valid: clear it,
/// SetRTPCValue(cha_charge_loop, ChargeValue, 0) and Delay(0.1) (a pending Delay is not restarted) ->
/// SetRTPCValue(cha_charge_loop, 0, 500 ms).
/// The key `id + ':charge' + seq` is the key's tag (`chargeSoundKey`, NONE for '') with the sequence
/// number `chargeSoundSeq` as its number.
pub fn end_charge_loop_sound(w: &mut World, f: FighterId, n: NotifyRef) {
    let stop = notify_def(&w.data, w, f, n).and_then(|nd| nd.p.get("Ak Stop Duration")?.as_f64()).unwrap_or(0.0);
    let rtpc = crate::name!("cha_charge_loop");
    let me = w.fighter_mut(f);
    let id = me.id;
    let ms = &mut me.montages;
    if !ms.charge_sound_key.is_none() {
        let key = SoundKey { tag: ms.charge_sound_key, n: ms.charge_sound_seq };
        me.events.push(Event::SoundStop {
            fighter: id,
            key,
            fade: Some(crate::math::narrow(stop / 1000.0)),
            ev: None,
            curve: None,
            cut: false,
        });
        me.montages.charge_sound_key = Name::NONE;
    }
    let ms = &mut me.montages;
    if ms.charge_ramp.is_none() {
        return;
    }
    ms.charge_ramp = None;
    let value = ms.charge_value;
    if ms.charge_ramp_delay <= 0.0 {
        ms.charge_ramp_delay = js::round(0.1 * 60.0);
    }
    me.events.push(Event::Rtpc { fighter: id, name: rtpc, value, interp_ms: 0.0 });
}

/// `tickChargeRamp`: Comp_Pawn_ChargeAttack ScaleSoundOverTimeMulticast's timer (the timer
/// rule of tickWallTimers): every 0.05 s v = NormalizeToRange(game time - SoundChargeStartTime, 0, TotalDuration -
/// 0.1); while v <= 1.1 it is stored in ChargeValue and set on the owner's cha_charge_loop (interpolation 0). Only
/// sfx_shared_combat_attack_charge_large / _medium read that parameter (pitch, make-up gain on LayerContainer
/// 921356648).
pub fn tick_charge_ramp(w: &mut World, f: FighterId) {
    let rtpc = crate::name!("cha_charge_loop");
    let me = w.fighter_mut(f);
    let id = me.id;
    let ms = &mut me.montages;
    if ms.charge_ramp_delay > 0.0 {
        ms.charge_ramp_delay -= 1.0;
        if ms.charge_ramp_delay == 0.0 {
            me.events.push(Event::Rtpc { fighter: id, name: rtpc, value: 0.0, interp_ms: 500.0 });
        }
    }
    let ms = &mut me.montages;
    let Some(r) = &mut ms.charge_ramp else { return };
    if r.pending {
        r.pending = false;
        return;
    }
    r.n += 1;
    if crate::consts::clock(crate::real(r.n)) <= r.at {
        return;
    }
    r.at += 0.05;
    let t = crate::real(r.n) * DELTA_SECONDS;
    // KismetMathLibrary::NormalizeToRange
    let v = if r.span == 0.0 { if t >= 0.0 { 1.0 } else { 0.0 } } else { t / r.span };
    if v > 1.1 {
        return;
    }
    ms.charge_value = v;
    me.events.push(Event::Rtpc { fighter: id, name: rtpc, value: v, interp_ms: 0.0 });
}

/// `chargeReleaseInput`: Comp_Pawn_ChargeAttack InputReleased_Event (@7635-7750), bound to
/// the fighter's button release, which has no gate (ButtonRelease, BaseFighter ubergraph 131535-131632): it also
/// releases under a hitpause (an armoured charge that takes a hit, a charge that runs over its own hitframe), and the
/// charge is measured in world time. StartAttackChargeClient reads the button when the notify begins (@2065-2120), so
/// the level test here is the release event.
pub fn charge_release_input(w: &mut World, f: FighterId) {
    let me = w.fighter(f);
    let c = &me.charge;
    if c.charge_notify >= 0
        && owner_of(w, f, crate::real(c.charge_notify)).is_some()
        && !c.charge_released
        && (matches!(me.branching.charge_btn, Some(ChargeBtn::Attack(b)) if me.controls.inp.released(b))
            || charge_held(w, f) == Some(false))
    {
        release_charge(w, f, None);
    }
}

/// `chargeHeld`: BPI_IsButtonPressed(ActiveButton); `None` without a button the port
/// tracks.
pub fn charge_held(w: &World, f: FighterId) -> Option<bool> {
    if w.sandbox.is_some() && crate::sandbox::settings(w, f).full_charge {
        return Some(false);
    }
    let me = w.fighter(f);
    let inp = &me.controls.inp;
    Some(match me.branching.charge_btn? {
        ChargeBtn::Attack(b) => {
            let (held, mask) = match b {
                AttackBtn::Attack => (inp.attack, 1),
                AttackBtn::Special => (inp.special, 2),
            };
            // InputReleased may run before button_releases. At a later charge notify, a different
            // binding can still hold the physical level even though ButtonRelease @131572 cleared it.
            held && inp.force_release != Some(b) && me.branching.button_states.is_none_or(|s| s & mask != 0)
        }
        ChargeBtn::Jump => inp.jump,
        ChargeBtn::Dodge => inp.dodge,
    })
}

/// `releaseCharge`. `over`: CalcChargeMultipliersServer's NameOverride (the ChargeTimer's
/// On Complete Section Override; a release's None).
/// Unverified: a ChargeTimer that fires with no charge the port resolves does nothing; the build's jumps the montage
/// then active and recomputes the stored multipliers (UpdateChargeValues puts them back at their Max). The timer
/// outlives its window with a multiplier above 1, which no class of the build gives, and also when the charge is cut
/// before it fires (a hit, a cancel: neither the NotifyEnd @5786 nor the blend-out reset @588-906 clears it), which
/// no ported montage with an OnComplete override and a charge buff reaches.
pub fn release_charge(w: &mut World, f: FighterId, over: Option<Name>) {
    // `chargeNotify` is a key: the charge of the instance that began it (the last one begun).
    let key = w.fighter(f).charge.charge_notify;
    if key < 0 {
        return;
    }
    let Some(r) = resolve(w, f, crate::real(key)) else { return };
    let (m, n) = (r.m, r.n);
    {
        let c = &mut w.fighter_mut(f).charge;
        c.charge_released = true;
        // SetChargeAttackForPlayer(idx, 0, 0, Reset, -1)
        c.set_charge_ui((0.0, 0.0));
    }
    // Comp_Pawn_ChargeAttack CalcChargeMultipliersServer: jump to NameOverride when it is a name, else to
    // MontageSectionOveride, or to the end of the current section when that is None too (@4085-4146); then
    // UpdateChargeValues = 1 + (Max - 1) * min(elapsed / total, 1), elapsed in game time since the notify began,
    // total = ChargeTotalTime (chargeTotal); then the ChargeTimer cleared (@5033).
    // The montage of both jumps is GetCurrentActiveMontage (Comp_Pawn_ChargeAttack @4438-4579 / @5424-5485 ->
    // Comp_Pawn_MontageNavigation JumpToSectionLogic @1492-1823 / JumpToEndOfSectionLogic @3795-4131): an instance of
    // another slot group played over the attack takes the jump and the attack charges on.
    // Unverified: a section name that montage has not is taken as no jump (stock Montage_JumpToSection).
    // The charge of an attack instance of another slot group: the active instance over both sets (a DefaultGroup
    // montage played after it takes the jump; none active: no jump).
    let t = if key >= KEY_STRIDE { active_instance(w, f) } else { active_grouped(w, f).map(grouped_slot).or(Some(m)) };
    let own = notify_def(&w.data, w, f, n)
        .and_then(|nd| nd.p.get("MontageSectionOveride")?.as_str().map(str::to_owned))
        .filter(|s| !s.is_empty());
    let over = over.map(|o| w.names.str(o).to_owned());
    let sec = over.or(own);
    let named = sec.as_deref().filter(|&s| s != "None");
    if let Some(t) = t {
        // (Montage_JumpToSection with no active montage: nothing.)
        with_player(w, f, t, |p| match named {
            Some(s) => {
                p.jump_to_section(s);
            }
            None => {
                let idx = p.s.section_index_at(p.m, p.s.pos);
                p.jump_to_section_end(idx);
            }
        });
    }
    // MontageNavigation's AdditionalMeshes: a Disguise's second mesh takes the same jump on its own montage
    if w.fighter(f).shapes.disguise.is_some() {
        let s = named.and_then(|s| w.names.get(s));
        mirror_section_jump(w, f, s);
    }
    update_charge_values(w, f, n);
    w.fighter_mut(f).charge.charge_timer = None;
}

/// `updateChargeValues`: UpdateChargeValues: TotalChargedTime = elapsed game time since
/// ChargeStartTime; each multiplier = 1 + (Max - 1) * min(elapsed / ChargeTotalTime, 1). `n`: the tracked charge (the
/// last begun).
pub fn update_charge_values(w: &mut World, f: FighterId, n: NotifyRef) {
    let data = w.data.clone();
    let nd = notify_def(&data, w, f, n);
    let dur = nd.map_or(0.0, |nd| nd.dur);
    let max = |k: &str| nd.and_then(|nd| nd.p.get(k)?.as_f64()).unwrap_or(1.0);
    let (kb, dmg, buff) = (max("MaxKnockBackMultiplier"), max("MaxDamageMultiplier"), max("MaxBuffStackMultiplier"));
    let full = w.sandbox.is_some() && crate::sandbox::settings(w, f).full_charge;
    let total = charge_total(w, f, crate::math::narrow(dur));
    let me = w.fighter_mut(f);
    let elapsed = if full { total } else { me.clock.time - me.charge.charge_start_time };
    let c = &mut me.charge;
    c.total_charged_time = elapsed;
    let frac = if full { 1.0 } else { js::min(elapsed / total, 1.0) };
    c.charge_pct = frac;
    c.charge_mult = crate::math::narrow(1.0 + (kb - 1.0) * f64::from(frac));
    c.charge_dmg_mult = crate::math::narrow(1.0 + (dmg - 1.0) * f64::from(frac));
    c.charge_buff_mult = crate::math::narrow(1.0 + (buff - 1.0) * f64::from(frac));
    #[cfg(feature = "custom-fighters")]
    if !c.charge_released
        && let Some(slot) = nd
            .filter(|n| !n.p.contains_key("@steps"))
            .and_then(|n| n.p.get("@aim_slot"))
            .and_then(mvs_data::Value::as_f64)
        && let crate::chars::CharState::Package(values) = &mut me.cs
        && let Ok(i) = usize::try_from(crate::math::dbl::to_int32(slot))
    {
        let x = me.controls.inp.x * me.body.facing_dir;
        let y = me.controls.inp.y;
        values[i] =
            if x.abs() < 0.3 && y.abs() < 0.3 { 0 } else { crate::math::to_int32(crate::math::ue::deg_atan2(y, x)) };
    }
    #[cfg(feature = "custom-fighters")]
    if let Some(p) = nd.map(|n| &n.p).filter(|p| p.contains_key("@hold") && p.contains_key("slot"))
        && let crate::chars::CharState::Package(values) = &mut me.cs
    {
        values[crate::package::slots::index(p)] =
            // The release and a dodge can occur on one tick. The author clears the saved
            // percentage on the actual hit or projectile spawn, after the last cancel window.
            crate::math::to_int32(frac * 100. + 0.5).clamp(0, 100);
    }
}

/// The notify `n` of the fighter's data (or of a montage its second meshes play: a Disguise copy's ChargingAttack).
pub fn notify_def<'a>(data: &'a GameData, w: &World, f: FighterId, n: NotifyRef) -> Option<&'a Notify> {
    crate::fighter::anim::montages::any_notify_in(data, w, f, n)
}
