//! Comp_Pawn_AbilityManager: the abilities' cooldowns and ammo.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the call surface of abilities: Comp_Pawn_AbilityManager's cooldowns and ammo

/// An ability row as the manager reads it (`AbilityDef`): the template's (`ch.abilities[slot]`) or the one a graph
/// wrote in place and passed to OverrideAbility ([`AbilityOver`]). `AlternateCooldowns` is read by
/// [`alternate_cooldown`].
#[derive(State, Copy, PartialEq, Debug, Default)]
pub struct AbilityRow {
    pub cooldown: Real,
    pub icon: Option<Name>,
    pub max_count: Real,
    pub start_count: Real,
    pub count_cooldown: Real,
    pub count_spent_per_trigger: Real,
    pub count_refreshed_per_cooldown: Real,
    pub cooldown_always_visible: bool,
    pub ally_cooldown_visible: bool,
    pub foe_cooldown_visible: bool,
    pub static_ability_cooldown: bool,
    pub static_ammo_cooldown: bool,
    pub refresh_cooldown_on_respawn: bool,
}

impl AbilityRow {
    /// The row of a data definition; its icon is a name of the data, interned at bind.
    pub fn of(names: &crate::names::Names, a: &AbilityDef) -> AbilityRow {
        AbilityRow {
            cooldown: crate::math::narrow(a.cooldown),
            icon: a.icon.as_deref().map(|s| data_name_in(names, s)),
            max_count: crate::math::narrow(a.max_count),
            start_count: crate::math::narrow(a.start_count),
            count_cooldown: crate::math::narrow(a.count_cooldown),
            count_spent_per_trigger: crate::math::narrow(a.count_spent_per_trigger),
            count_refreshed_per_cooldown: crate::math::narrow(a.count_refreshed_per_cooldown),
            cooldown_always_visible: a.cooldown_always_visible,
            ally_cooldown_visible: a.ally_cooldown_visible,
            foe_cooldown_visible: a.foe_cooldown_visible,
            static_ability_cooldown: a.static_ability_cooldown,
            static_ammo_cooldown: a.static_ammo_cooldown,
            refresh_cooldown_on_respawn: a.refresh_cooldown_on_respawn,
        }
    }
}

/// `abilityOver[slot]`: the row a graph wrote over the template's and passed to OverrideAbility.
#[derive(State, Debug, Default)]
pub struct AbilityOver {
    pub row: AbilityRow,
    pub alternate_cooldowns: Option<Vec<Real>>,
}

/// `abilityRow`: the row of an ability slot: Comp_Pawn_AbilityManager.Abilities[slot],
/// which is also its container's Ability (CreateAbilities hands each row to its AbilityCooldownContainer). The pawn's
/// template row until a graph writes the array's row in place and calls OverrideAbility with it
/// ([`override_ability`]): from then on both read the written row (`abilityOver`), and nothing writes the template's
/// back.
pub fn ability_row(w: &World, f: FighterId, slot: i32) -> Option<AbilityRow> {
    if let Some(o) = w.fighter(f).abilities.ability_over.as_ref().and_then(|o| o.get(&slot)) {
        return Some(o.row);
    }
    let a = char_data(w, f).def.abilities.get(usize::try_from(slot).ok()?)?;
    let mut row = AbilityRow::of(&w.names, a);
    // The port's own Gauntlet: Deep Pockets' more ammo on the run's player's ammo rows.
    if w.gauntlet.is_some() && crate::modes::gauntlet::kinds::ammo_row(a) {
        row.max_count += crate::modes::gauntlet::apply::more_ammo(w, f);
    }
    Some(row)
}

/// The row's AlternateCooldowns[alt].
pub fn alternate_cooldown(w: &World, f: FighterId, slot: i32, alt: i32) -> Option<Real> {
    let alt = usize::try_from(alt).ok()?;
    if let Some(o) = w.fighter(f).abilities.ability_over.as_ref().and_then(|o| o.get(&slot)) {
        return o.alternate_cooldowns.as_ref()?.get(alt).copied();
    }
    let a = char_data(w, f).def.abilities.get(usize::try_from(slot).ok()?)?;
    a.alternate_cooldowns.as_ref()?.get(alt).copied().map(crate::math::narrow)
}

/// The slot's container.
pub(super) fn slot_of(w: &World, f: FighterId, slot: i32) -> Option<&AbilityState> {
    w.fighter(f).abilities.abilities.get(usize::try_from(slot).ok()?)
}

/// [`slot_of`], to write.
pub(super) fn slot_mut(w: &mut World, f: FighterId, slot: i32) -> Option<&mut AbilityState> {
    w.fighter_mut(f).abilities.abilities.get_mut(usize::try_from(slot).ok()?)
}

/// The slots' count, as a slot number.
pub(super) fn slot_count(w: &World, f: FighterId) -> i32 {
    i32::try_from(w.fighter(f).abilities.abilities.len()).expect("fewer than i32::MAX ability slots")
}

/// `overrideAbility`: Comp_Pawn_AbilityManager OverrideAbility(Ability, slot)
/// (ubergraph @10363-10467): the slot's container SetAbility(Ability) (AbilityCooldownContainer SetAbility @0: the row
/// alone, no cooldown value is read again), then ResetAbility(slot). A slot without a container: nothing. `row` is the
/// manager's own row after the caller's in-place writes (Buff_Disguise U@7978-8809 writes Abilities[0] and passes it).
pub fn override_ability(w: &mut World, f: FighterId, slot: i32, row: AbilityOver) {
    if slot_of(w, f, slot).is_none() {
        return;
    }
    w.fighter_mut(f).abilities.ability_over.get_or_insert_with(IndexMap::new).insert(slot, row);
    reset_ability(w, f, slot);
}

/// `resetAbility`: Comp_Pawn_AbilityManager ResetAbility(slot) (ubergraph @10730): with the
/// ability or the ammo cooldown running the widget's SetCooldownExitForPlayer (@11151); the container's ResetAbility
/// (its ubergraph @235, as [`reset_abilities`]: only with the row's RefreshCooldownOnRespawn the start state from the
/// row, both timers cleared); then CreateAbilityUI(player, slot, the container's Ability) (@11533).
pub fn reset_ability(w: &mut World, f: FighterId, slot: i32) {
    let Some(a) = ability_row(w, f, slot) else { return };
    let Some(s) = slot_of(w, f, slot) else { return };
    if s.cooldown || s.ammo_cooldown {
        emit(w, f, |fighter| Event::UiAbility { fighter, n: slot, op: UiAbilityOp::Exit });
    }
    if a.refresh_cooldown_on_respawn
        && let Some(s) = slot_mut(w, f, slot)
    {
        refresh(s, &a);
    }
    let max_count = js::to_int32(a.max_count);
    emit(w, f, |fighter| Event::AbilityUiCreate { fighter, slot, icon: a.icon.unwrap_or(Name::NONE), max_count });
}

/// The container's ResetAbility with RefreshCooldownOnRespawn: the start state from the row, both timers cleared.
pub(super) fn refresh(s: &mut AbilityState, a: &AbilityRow) {
    s.cooldown = false;
    s.ammo_cooldown = false;
    s.cd_frames = 0.0;
    s.ammo_frames = 0.0;
    s.ammo = a.start_count;
    s.default_cd = a.cooldown;
    s.active_cd = a.cooldown;
    s.ammo_max = a.count_cooldown;
}

/// `hasAbilityResources`: Comp_Pawn_AbilityManager.HasAbilityResources: no cooldown
/// running, and MaxCount 0 or enough ammo for a trigger. A slot past the array reads Array_Get's default entry
/// (MaxCount 0, no container: taken as ready).
pub fn has_ability_resources(w: &World, f: FighterId, slot: i32) -> bool {
    let (Some(a), Some(s)) = (ability_row(w, f, slot), slot_of(w, f, slot)) else { return true };
    !s.cooldown && (s.ammo >= a.count_spent_per_trigger || a.max_count == 0.0)
}

/// `gameModeCooldownDisabled`: IsGameModeCooldownDisabled (Comp_Pawn_AbilityManager
/// @0..754): false unless the owner's controller is a player controller; then the Panda game mode's
/// IsInstantCooldownsEnabled (a client without the game mode reads PlayerArray[0]'s
/// TrainingModeConfig.bInstantCooldowns, the same value offline). A bot keeps its cooldowns with the Lab toggle on.
pub fn game_mode_cooldown_disabled(w: &World, f: FighterId) -> bool {
    let me = w.fighter(f);
    // Sandbox copied this toggle to an editable per-fighter scale on entry.
    w.sandbox.is_none() && !me.controls.bot_controlled && me.abilities.instant_cooldowns
}

/// `cooldownsBlocked`: Comp_Pawn_AbilityManager.BlockCooldownCount < 1 (`blockCooldowns`:
/// absent at 0). TriggerAbilityCheck, TriggerAbilityActual and TriggerAbilityServer each read it.
pub fn cooldowns_blocked(w: &World, f: FighterId) -> bool {
    w.fighter(f).abilities.block_cooldowns.unwrap_or(0.0) >= 1.0
}

/// `adjustBlockCooldowns`: AdjustBlockCooldowns(Block) (@0..329): BlockCooldownCount + 1,
/// or Max(BlockCooldownCount - 1, 0); a PrintString of the count either way (a development print). Callers:
/// C023A_Buff_Silenced's BeginPlay (true, ubergraph @786) and EndPlay (false, @939), AnimNotify_BlockCooldown's
/// NotifyBegin (true) and NotifyEnd (false).
pub fn adjust_block_cooldowns(w: &mut World, f: FighterId, block: bool) {
    let a = &mut w.fighter_mut(f).abilities;
    let n = a.block_cooldowns.unwrap_or(0.0);
    a.block_cooldowns = Some(if block { n + 1.0 } else { js::max(n - 1.0, 0.0) });
}

/// `triggerAbilityCheck`: TriggerAbilityCheck (@0..1002): (HasAbilityResources ||
/// DisableCD || IsGameModeCooldownDisabled) && BlockCooldownCount < 1 (cooldownsBlocked). DisableCD is false in the
/// CDO; the tutorial actor writes it on its pawns (`disableCD`); the debug cheat that toggles it
/// (Comp_GameState_Debug @5048) is not ported.
/// A failed check of a pawn whose controller is a player controller (@233): PF_Post_VO_Event(owner, "VO Cooldown
/// Ability 1..3" for slot 0..2, no context actor, probability 1), PF_Post_Global_Event("SFX Cooldown 0..2" for slot
/// 0..2; the Select's default for a later slot is no event), ShowAbilityUINotReady(player, slot) ->
/// UI_Broker.SetCooldownErrorForPlayer (the HUD's 'error' op). The three VO strings are empty in the CDO and no ported
/// pawn sets them: the empty alias goes through the row search as any other (RandomFloat included).
/// The Ability<n>NotReady conditions negate this same check, so they give the feedback too.
pub fn trigger_ability_check(w: &mut World, f: FighterId, slot: i32) -> bool {
    let disable_cd = w.fighter(f).abilities.disable_cd;
    if (has_ability_resources(w, f, slot) || disable_cd || game_mode_cooldown_disabled(w, f))
        && !cooldowns_blocked(w, f)
    {
        return true;
    }
    if !w.fighter(f).controls.bot_controlled {
        let def = &char_data(w, f).def;
        let at = usize::try_from(slot).ok();
        let vo = at.and_then(|i| def.ability_cooldown_vo.get(i)).map_or(Name::NONE, |s| data_name(w, s));
        let ev = at.and_then(|i| def.ability_cooldown_sfx.get(i)).filter(|s| !s.is_empty()).map(|s| data_name(w, s));
        post_vo(w, f, vo, None, 1.0);
        if ev.is_some() {
            sfx(w, f, ev);
        }
        emit(w, f, |fighter| Event::UiAbility { fighter, n: slot, op: UiAbilityOp::Error });
    }
    false
}

/// `triggerAbility`: TriggerAbilityActual / TriggerAbilityServer (locally controlled /
/// authority: both hold offline): with the game mode's cooldowns on (IsGameModeCooldownDisabled false: with the Lab's
/// instant cooldowns a player's trigger starts nothing and spends no ammo), DisableCD false and BlockCooldownCount < 1,
/// UseAbility -> TriggerAbilityTimers. No resource check: a trigger on a running cooldown restarts it. A slot outside
/// the array reaches no container (nothing happens).
/// TriggerAbilityTimers: SetAbilityCooldown(ActiveAbilityCooldown); CurrentAmmo - CountSpentPerTrigger (clamped to
/// 0..MaxCount); the ammo cooldown (GetMaxAmmoCooldown) starts when it is negative, or positive and not running. With
/// BlockCooldownCount >= 1 (TriggerAbilityActual @99 / @336, TriggerAbilityServer @175 / @328) nothing starts either.
pub fn trigger_ability(w: &mut World, f: FighterId, slot: i32) {
    if w.fighter(f).abilities.disable_cd || game_mode_cooldown_disabled(w, f) || cooldowns_blocked(w, f) {
        return;
    }
    use_ability(w, f, slot);
}

/// `useAbility`: UseAbility (ubergraph @5350; UseAbilityServer @5851 adds an authority
/// test, true offline): TriggerAbilityTimers, then UpdateAbilityMulticast with the cooldown pulse. No guard of its
/// own: the game mode's instant cooldowns and BlockCooldownCount are TriggerAbilityActual's / TriggerAbilityServer's
/// (Comp_StevenShield calls UseAbilityServer straight).
pub fn use_ability(w: &mut World, f: FighterId, slot: i32) {
    let Some(a) = ability_row(w, f, slot) else { return };
    let Some(s) = slot_of(w, f, slot) else { return };
    let base = s.active_cd;
    let (active, infinite) = if w.sandbox.is_some() {
        if crate::sandbox::combat::locked(w, f, slot) {
            return;
        }
        let infinite = crate::sandbox::settings(w, f).infinite_ammo
            || (s.ammo_max > 0.0 && crate::sandbox::combat::cooldown_scale(w, f, slot) == 0.0);
        (crate::sandbox::combat::duration(w, f, slot, base), infinite)
    } else {
        // The two room switches are independent. Negative timers wait for a game event
        // (e.g. a thrown object returning) and must not fire a completion here.
        let rules = crate::world::physics::settings(w, f);
        (if rules.instant_cooldowns && base > 0.0 { 0.0 } else { base }, rules.unlimited_ammo)
    };
    set_ability_cooldown(w, f, slot, active);
    // TriggerAbilityTimers @159
    cooldown_updated(w, f, slot, false);
    let Some(s) = slot_mut(w, f, slot) else { return };
    s.ammo =
        if infinite { a.max_count } else { js::min(js::max(s.ammo - a.count_spent_per_trigger, 0.0), a.max_count) };
    let ammo = s.ammo;
    // @507
    ammo_updated(w, f, slot, ammo, false);
    let Some(s) = slot_of(w, f, slot) else { return };
    let (ammo_max, ammo_cd) = (s.ammo_max, s.ammo_cooldown);
    if infinite {
        set_ammo_cooldown(w, f, slot, 0.0);
    } else if ammo_max < 0.0 || (ammo_max > 0.0 && !ammo_cd) {
        start_reload(w, f, slot, ammo_max);
    }
    if base > 0.0 && active == 0.0 {
        ability_cooldown_complete(w, f, slot);
        return;
    }
    // UseAbility's UpdateAbilityMulticast
    ability_ui(w, f, slot, true, false);
}

/// `cooldownUpdated`: the AbilityCooldownUpdated(AbilitySlot, Complete) broadcast: what
/// the pawn binds (`CharHooks::ability_cooldown_updated`), then the actors bound to the fighter (FighterSignal), then a
/// run-time binder's.
pub(super) fn cooldown_updated(w: &mut World, f: FighterId, slot: i32, complete: bool) {
    let h = w.fighter(f).hooks.char.ability_cooldown_updated;
    if let Some(h) = h {
        h(w, f, slot, complete);
    }
    signal_bound(w, f, FighterSignal::AbilityCooldownUpdated, complete, crate::real(slot), Name::NONE, None);
    let call = DelegateCall::AbilityCooldownUpdated { slot, complete };
    broadcast_bound(w, DelegateList::Pawn(f, PawnList::AbilityCooldownUpdated), &call);
}

/// `ammoUpdated`: the AbilityAmmoUpdated(Index, NewAmmo, Increase) broadcast: the
/// fighter's event and what the pawn binds (`CharHooks::ability_ammo_updated`).
pub(super) fn ammo_updated(w: &mut World, f: FighterId, slot: i32, ammo: Real, increase: bool) {
    emit(w, f, |fighter| Event::AbilityAmmo { fighter, slot, ammo, increase });
    let h = w.fighter(f).hooks.char.ability_ammo_updated;
    if let Some(h) = h {
        h(w, f, slot, ammo, increase);
    }
}

/// `setAmmoCooldownOnAuthority`: SetAmmoCooldownOnAuthority(slot, MaxCooldown,
/// RemainingCooldown) (ubergraph @6920-7671, authority): the container's SetMaxAmmoCooldown(max) @7051,
/// SetAmmoCooldown(remaining) when it is above 0 @7203, then UpdateAbilityMulticast with no cooldown pulse and the ammo
/// pulse when remaining > 0 @7671. A slot past the containers reaches none.
pub fn set_ammo_cooldown_on_authority(w: &mut World, f: FighterId, slot: i32, max: Real, remaining: Real) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, slot) {
        return;
    }
    let Some(s) = slot_mut(w, f, slot) else { return };
    s.ammo_max = max;
    if remaining > 0.0 {
        start_reload(w, f, slot, remaining);
    }
    ability_ui(w, f, slot, false, remaining > 0.0);
}

/// `applyAbilityBuffs`: Comp_State_Manager.ApplyAbilityBuffs(AbilityMods) (@0..790), from
/// CalculateBuffValues' LocalAbilityMods (@6948: 1 times each buff's GetAbilityMods().AbilityCooldownMultiplier that
/// is not nearly 1; a stacking buff gives AbilityMods + stacks x AbilityModsPerStack): when it differs from the
/// fighter's Cooldown Multiplier, BPI_SetCooldownMultiplier(new) and the manager's
/// UpdateAbilityCooldownMultiplier(new / old), which runs HandleAbilityCooldownUpdate(slot, that, UpdateUI, the
/// entry's StaticAbilityCooldown, StaticAmmoCooldown) for every container.
/// The buffs with a multiplier: the AbilityCooldownReduction perks (0.9 with one copy of the small one, 0.85 with two).
pub fn apply_ability_buffs(w: &mut World, f: FighterId, mult: Real) {
    let a = &mut w.fighter_mut(f).abilities;
    if a.cooldown_multiplier == mult {
        return;
    }
    let rel = mult / a.cooldown_multiplier;
    a.cooldown_multiplier = mult;
    for k in 0..slot_count(w, f) {
        let row = ability_row(w, f, k).expect("a container's row");
        handle_ability_cooldown_update(w, f, k, rel, true, row.static_ability_cooldown, row.static_ammo_cooldown);
    }
}

/// `handleAbilityCooldownUpdate`: HandleAbilityCooldownUpdate (@0..3386). The ability
/// cooldown, unless static: a DefaultAbilityCooldown other than 0 and -1 is multiplied and written with
/// SetMaxAbilityCooldown (default and active); otherwise an ActiveAbilityCooldown other than 0 and -1 is multiplied and
/// written with SetTemporaryMaxAbilityCooldown; either way a running timer restarts at remaining / old x new. The ammo
/// cooldown, unless static and unless -1: the same on GetMaxAmmoCooldown. With UpdateUI, UpdateAbilityMulticast
/// without a pulse.
/// Deviation: the timer's remaining time is whole timer ticks (the build reads the timer's own float).
/// The slot keeps the whole ticks left, not the expire time on the timer manager's double clock: ticks x
/// DeltaSeconds in float has the bits of that clock's read while the timer's rate is whole ticks; a restarted rate
/// (remaining / old x new) is rounded to ticks.
pub fn handle_ability_cooldown_update(
    w: &mut World,
    f: FighterId,
    slot: i32,
    mult: Real,
    update_ui: bool,
    static_cd: bool,
    static_ammo: bool,
) {
    rescale_cooldowns(w, f, slot, mult, None, static_cd, static_ammo);
    if update_ui && slot_of(w, f, slot).is_some() {
        ability_ui(w, f, slot, false, false);
    }
}

fn rescale_cooldowns(
    w: &mut World,
    f: FighterId,
    slot: i32,
    mult: Real,
    fresh: Option<Real>,
    static_cd: bool,
    static_ammo: bool,
) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, slot) {
        return;
    }
    let Some(s) = slot_mut(w, f, slot) else { return };
    let mut restart_cd = None;
    if !static_cd {
        let temp = s.default_cd == 0.0 || s.default_cd == -1.0;
        let prev = if temp { s.active_cd } else { s.default_cd };
        let next = prev * mult;
        if prev != 0.0 && prev != -1.0 && next != prev {
            s.active_cd = next;
            if !temp {
                s.default_cd = next;
            }
            if s.cd_frames > 0.0 {
                // SetTemporaryAbilityCooldown @13301-13505 reads the pending timer's rate before
                // the first timer pass. Its extra pending tick is not part of that rate.
                let remaining = fresh.unwrap_or(s.cd_frames * DT);
                restart_cd = Some((remaining / prev) * next);
            }
        }
    }
    if let Some(sec) = restart_cd {
        set_ability_cooldown(w, f, slot, sec);
    }
    let Some(s) = slot_mut(w, f, slot) else { return };
    if !static_ammo && s.ammo_max != -1.0 {
        let prev = s.ammo_max;
        let next = prev * mult;
        if next != prev {
            s.ammo_max = next;
            if s.ammo_frames > 0.0 {
                let sec = ((s.ammo_frames * DT) / prev) * next;
                set_ammo_cooldown(w, f, slot, sec);
            }
        }
    }
}

/// `beginAlternateCooldown`: BeginAlternateCooldownOnAuthority(AbilitySlot,
/// AlternateCooldownSlot, ApplyCooldownMultipliers) (ubergraph @14088-14447): with authority, a valid AbilitySlot of the
/// manager's Abilities and a valid AlternateCooldownSlot of that row's AlternateCooldowns,
/// SetTemporaryAbilityCooldownOnAuthority(slot, the entry, the entry, Apply) @14397.
pub fn begin_alternate_cooldown(w: &mut World, f: FighterId, slot: i32, alt: i32, apply_mult: bool) {
    let Some(v) = alternate_cooldown(w, f, slot, alt) else { return };
    set_temporary_ability_cooldown(w, f, slot, v, v, apply_mult);
}

/// `setTemporaryAbilityCooldown`: SetTemporaryAbilityCooldownOnAuthority(AbilitySlot,
/// TemporaryMaxCooldown, TemporaryRemainingCooldown, ApplyCooldownMultipliers) (ubergraph @13018-14083), with
/// authority: the container's SetTemporaryMaxAbilityCooldown (ActiveAbilityCooldown = max; the default stays, so
/// OnAbilityCooldownComplete puts the default back) @13149; a remaining time > 0: its SetAbilityCooldown(remaining)
/// @13301; with Apply, HandleAbilityCooldownUpdate(slot, the owner's BPI_GetCooldownMultiplier (Cooldown Multiplier,
/// absolute: not relative to a 1 the temporary time had), UpdateUI false, StaticAbilityCooldown false,
/// StaticAmmoCooldown false) @13505, whatever the row's Static flags say; then UpdateAbilityMulticast with
/// PulseAbilityCooldown = remaining > 0 and no ammo pulse @13963.
pub fn set_temporary_ability_cooldown(
    w: &mut World,
    f: FighterId,
    slot: i32,
    max: Real,
    remaining: Real,
    apply_mult: bool,
) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, slot) {
        return;
    }
    // Array_Get past AbilityContainers: calls on None
    let Some(s) = slot_mut(w, f, slot) else { return };
    s.active_cd = max;
    finish_set_cooldown(w, f, slot, remaining, apply_mult);
}

/// The tail of SetTemporaryAbilityCooldownOnAuthority and SetAbilityCooldownOnAuthority.
pub(super) fn finish_set_cooldown(w: &mut World, f: FighterId, slot: i32, remaining: Real, apply_mult: bool) {
    if crate::world::physics::settings(w, f).instant_cooldowns && remaining > 0.0 {
        edit_timer(w, f, slot, 0.0);
        return;
    }
    let remaining = if w.sandbox.is_some() && remaining > 0.0 {
        let sec = crate::sandbox::combat::duration(w, f, slot, remaining);
        if sec == 0.0 {
            edit_timer(w, f, slot, 0.0);
            return;
        }
        sec
    } else {
        remaining
    };
    if remaining > 0.0 {
        set_ability_cooldown(w, f, slot, remaining);
    }
    if apply_mult {
        let m = w.fighter(f).abilities.cooldown_multiplier;
        rescale_cooldowns(w, f, slot, m, (remaining > 0.0).then_some(remaining), false, false);
    }
    ability_ui(w, f, slot, remaining > 0.0, false);
}

/// `setAbilityCooldownOnAuthority`: SetAbilityCooldownOnAuthority(slot, MaxCooldown,
/// RemainingCooldown, ApplyCooldownMultiplier) (ubergraph @9288-10329, authority): the container's
/// SetMaxAbilityCooldown(max) @9419 (DefaultAbilityCooldown and ActiveAbilityCooldown both),
/// SetAbilityCooldown(remaining) when it is above 0 @9571, with Apply HandleAbilityCooldownUpdate(slot,
/// BPI_GetCooldownMultiplier, false, false, false) @9775, then UpdateAbilityMulticast with PulseAbilityCooldown =
/// remaining > 0 and no ammo pulse @10233. A slot past the containers reaches none.
pub fn set_ability_cooldown_on_authority(
    w: &mut World,
    f: FighterId,
    slot: i32,
    max: Real,
    remaining: Real,
    apply_mult: bool,
) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, slot) {
        return;
    }
    let Some(s) = slot_mut(w, f, slot) else { return };
    s.default_cd = max;
    s.active_cd = s.default_cd;
    finish_set_cooldown(w, f, slot, remaining, apply_mult);
}

/// `abilityUi`: UpdateAbilityMulticast(slot, the container's GetCooldownData, server
/// time, PulseAbilityCooldown, PulseAmmoCooldown) -> UpdateLocalUI, as the HUD's 'update' op: the remaining and full
/// times in seconds (a flag set without a timer reads -1). Offline the server time is the sender's, so no time is
/// taken off.
pub fn ability_ui(w: &mut World, f: FighterId, slot: i32, pulse: bool, pulse_ammo: bool) {
    let s = slot_of(w, f, slot).expect("an ability container");
    let op = ability_ui_update(w, s, pulse, pulse_ammo);
    emit(w, f, |fighter| Event::UiAbility { fighter, n: slot, op });
}

/// GetCooldownData for a live update or a HUD that missed the start of the timer.
pub fn ability_ui_update(w: &World, s: &AbilityState, pulse: bool, pulse_ammo: bool) -> UiAbilityOp {
    let left = |on: bool, frames: Real, max: Real| {
        if frames > 0.0 {
            js::min(frames * DT, max)
        } else if on {
            -1.0
        } else {
            0.0
        }
    };
    let (cd_max, ammo_max) = if w.sandbox.is_some() {
        // A literal timer can be longer than the row, including a row without an ordinary cooldown.
        let max = |full, frames| if frames > 0.0 { js::max(full, frames * DT) } else { full };
        (max(s.active_cd, s.cd_frames), max(s.ammo_max, s.ammo_frames))
    } else {
        (s.active_cd, s.ammo_max)
    };
    UiAbilityOp::Update {
        ammo: s.ammo,
        cd: left(s.cooldown, s.cd_frames, cd_max),
        cd_max,
        ammo_cd: left(s.ammo_cooldown, s.ammo_frames, ammo_max),
        ammo_max,
        pulse,
        pulse_ammo,
    }
}

/// `actorSpawnAbility`: SpawnedActorParent's spawn (ubergraph 13212):
/// TriggerAbilityOnSpawn (deprecated) triggers the instigator's TriggerAbilityIndex with TriggerAbilityOnSpawnIndex,
/// else its current attack's AbilitySlot; TriggerAbilityOnSpawnIndex alone triggers TriggerAbilityIndex (0 in the
/// parent's CDO).
pub fn actor_spawn_ability(w: &mut World, f: FighterId, p: &Props) {
    let truthy = |k: &str| p.get(k).is_some_and(js_truthy);
    if truthy("TriggerAbilityOnSpawnIndex") {
        let k = p.get("TriggerAbilityIndex").and_then(Value::as_f64).unwrap_or(0.0);
        trigger_ability(w, f, crate::math::dbl::to_int32(k));
    } else if truthy("TriggerAbilityOnSpawn") {
        let k = w.fighter(f).abilities.attack_slot;
        trigger_ability(w, f, k);
    }
}

/// A data value's JavaScript truthiness.
pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        _ => true,
    }
}

/// `cooldownFrames`: AbilityCooldownContainer SetAbilityCooldown / SetAmmoCooldown
/// (HandleCooldownByReference): the timer is cleared, the flag is seconds != 0 and a timer starts for seconds > 0 (a
/// negative time leaves the flag set with no timer). One set in the tick groups is pending for that frame's timer tick
/// (timerFrames).
pub fn cooldown_frames(w: &World, f: FighterId, sec: Real) -> Real {
    if sec > 0.0 {
        timer_ticks(Some(sec)) + if w.fighter(f).abilities.in_ability_timers { 0.0 } else { 1.0 }
    } else {
        0.0
    }
}

/// `setAbilityCooldown`.
pub fn set_ability_cooldown(w: &mut World, f: FighterId, slot: i32, sec: Real) {
    let frames = cooldown_frames(w, f, sec);
    if let Some(s) = slot_mut(w, f, slot) {
        s.cooldown = sec != 0.0;
        s.cd_frames = frames;
    }
}

/// `setAmmoCooldown`.
pub fn set_ammo_cooldown(w: &mut World, f: FighterId, slot: i32, sec: Real) {
    let frames = cooldown_frames(w, f, sec);
    if let Some(s) = slot_mut(w, f, slot) {
        s.ammo_cooldown = sec != 0.0;
        s.ammo_frames = frames;
    }
}

// Sandbox edits reuse the manager's events. Some fighters depend on them to restore a companion,
// update shield charges or restart a reload. Bypass the lock only for an explicit edit.
pub(crate) fn edit_timer(w: &mut World, f: FighterId, slot: i32, sec: Real) {
    let Some(s) = slot_of(w, f, slot) else { return };
    let was_running = s.cooldown;
    set_ability_cooldown(w, f, slot, sec);
    if sec == 0.0 && was_running {
        ability_cooldown_complete(w, f, slot);
    } else {
        if sec != 0.0 && !was_running {
            cooldown_updated(w, f, slot, false);
        }
        ability_ui(w, f, slot, false, false);
    }
}

fn edit_ammo(w: &mut World, f: FighterId, slot: i32, ammo: Real, sec: Real) {
    let Some(s) = slot_mut(w, f, slot) else { return };
    let prev = s.ammo;
    s.ammo = ammo;
    set_ammo_cooldown(w, f, slot, sec);
    if prev != ammo {
        ammo_updated(w, f, slot, ammo, ammo > prev);
    }
}

pub(crate) fn edit_ability(w: &mut World, f: FighterId, slot: i32, empty: bool) {
    let Some(a) = ability_row(w, f, slot) else { return };
    let Some(s) = slot_of(w, f, slot) else { return };
    let mut sec = if empty { s.active_cd } else { 0.0 };
    if empty && sec == 0.0 && a.max_count == 0.0 {
        // Even a slot with no natural cooldown can stay empty until the next manual refill.
        sec = -1.0;
    }
    let reload = if empty { s.ammo_max } else { 0.0 };
    if a.max_count > 0.0 || s.ammo_cooldown {
        edit_ammo(w, f, slot, if empty { 0.0 } else { a.max_count }, reload);
    }
    edit_timer(w, f, slot, sec);
}

pub(crate) fn keep_ammo(w: &mut World, f: FighterId) {
    for slot in 0..slot_count(w, f) {
        let Some(a) = ability_row(w, f, slot) else { continue };
        let Some(s) = slot_of(w, f, slot) else { continue };
        if a.max_count > 0.0
            && (s.ammo != a.max_count || s.ammo_cooldown)
            && !crate::sandbox::combat::locked(w, f, slot)
        {
            edit_ammo(w, f, slot, a.max_count, 0.0);
            ability_ui(w, f, slot, false, false);
        }
    }
}

// Scale only fresh timers. Buff and refund adjustments operate on time left.
fn start_reload(w: &mut World, f: FighterId, slot: i32, sec: Real) {
    if w.sandbox.is_some() {
        let duration = crate::sandbox::combat::duration(w, f, slot, sec);
        if sec > 0.0 && duration == 0.0 {
            if let Some(a) = ability_row(w, f, slot) {
                edit_ammo(w, f, slot, a.max_count, 0.0);
            }
            return;
        }
        set_ammo_cooldown(w, f, slot, duration);
    } else {
        set_ammo_cooldown(w, f, slot, sec);
    }
}

/// `tickAbilities`: the containers' timers (world timers: they run through hitpause and a
/// ring-out). OnAbilityCooldownComplete: AbilityOnCooldown false, ActiveAbilityCooldown = DefaultAbilityCooldown.
/// OnAmmoCooldownComplete: AmmoOnCooldown false, then the manager's UpdateAbilityAmmo(slot,
/// CountRefreshedPerCooldown, true): the ammo (clamped), ui_ability_ammo (PF_Post_Global_Event), and with a positive
/// ammo cooldown (GetMaxAmmoCooldown) SetAmmoCooldown(it while below MaxCount, else 0).
pub fn tick_abilities(w: &mut World, f: FighterId) {
    // Include slots that spawn partly empty and explicit writes by character scripts.
    let rules = crate::world::physics::settings(w, f);
    if rules.unlimited_ammo {
        keep_ammo(w, f);
    }
    // Advance the timer instead of changing its duration, so buffs that rescale a running
    // cooldown never apply the room speed twice. Ammo has its own reload timer.
    let step = crate::world::physics::scale(1.0, rules.cooldown_speed);
    w.fighter_mut(f).abilities.in_ability_timers = true;
    // (forEach visits the slots there at its start.)
    for k in 0..slot_count(w, f) {
        if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, k) {
            continue;
        }
        let Some(s) = slot_mut(w, f, k) else { continue };
        if s.cd_frames > 0.0 {
            s.cd_frames = js::max(0.0, s.cd_frames - step);
            if s.cd_frames == 0.0 {
                ability_cooldown_complete(w, f, k);
            }
        }
        let Some(s) = slot_mut(w, f, k) else { continue };
        if s.ammo_frames > 0.0 {
            s.ammo_frames -= 1.0;
            if s.ammo_frames == 0.0 {
                ammo_cooldown_complete(w, f, k);
            }
        }
    }
    w.fighter_mut(f).abilities.in_ability_timers = false;
}

/// `abilityCooldownComplete`.
pub fn ability_cooldown_complete(w: &mut World, f: FighterId, k: i32) {
    let Some(s) = slot_mut(w, f, k) else { return };
    s.cooldown = false;
    s.active_cd = s.default_cd;
    // the manager's OnAbilityCooldownComplete @3439, ahead of its UpdateAbilityMulticast
    cooldown_updated(w, f, k, true);
    ability_ui(w, f, k, true, false);
}

/// `ammoCooldownComplete`.
pub fn ammo_cooldown_complete(w: &mut World, f: FighterId, k: i32) {
    let a = ability_row(w, f, k).expect("a container's row");
    let Some(s) = slot_mut(w, f, k) else { return };
    s.ammo_cooldown = false;
    s.ammo = js::min(js::max(s.ammo + a.count_refreshed_per_cooldown, 0.0), a.max_count);
    let ammo = s.ammo;
    let ev = crate::name!("ui_ability_ammo");
    sfx(w, f, Some(ev));
    // UpdateAbilityAmmo(slot, CountRefreshedPerCooldown, true) (@2327) -> @4334
    ammo_updated(w, f, k, ammo, a.count_refreshed_per_cooldown > 0.0);
    restart_ammo(w, f, k, &a);
    ability_ui(w, f, k, false, true);
}

/// With a positive ammo cooldown, SetAmmoCooldown(it while below MaxCount, else 0).
pub(super) fn restart_ammo(w: &mut World, f: FighterId, k: i32, a: &AbilityRow) {
    let Some(s) = slot_of(w, f, k) else { return };
    if s.ammo_max > 0.0 {
        let sec = if s.ammo < a.max_count { s.ammo_max } else { 0.0 };
        start_reload(w, f, k, sec);
    }
}

/// `updateAbilityAmmo`: Comp_Pawn_AbilityManager.UpdateAbilityAmmo(slot, change, restart)
/// (ubergraph 3946-5261): CurrentAmmo + change, clamped to 0..MaxCount (AbilityCooldownContainer SetCurrentAmmo @725);
/// ui_ability_ammo; with restart and a positive GetMaxAmmoCooldown, SetAmmoCooldown(it while below MaxCount, else 0)
/// (@4556-4827); the UI update.
pub fn update_ability_ammo(w: &mut World, f: FighterId, slot: i32, change: Real, restart: bool) {
    if change < 0.0 && crate::world::physics::settings(w, f).unlimited_ammo {
        return;
    }
    if w.sandbox.is_some()
        && (crate::sandbox::combat::locked(w, f, slot)
            || (change < 0.0 && crate::sandbox::settings(w, f).infinite_ammo))
    {
        return;
    }
    let Some(a) = ability_row(w, f, slot) else { return };
    let Some(s) = slot_mut(w, f, slot) else { return };
    s.ammo = js::min(js::max(s.ammo + change, 0.0), a.max_count);
    let ammo = s.ammo;
    let ev = crate::name!("ui_ability_ammo");
    sfx(w, f, Some(ev));
    // @4334
    ammo_updated(w, f, slot, ammo, change > 0.0);
    if restart {
        restart_ammo(w, f, slot, &a);
    }
    ability_ui(w, f, slot, false, change > 0.0);
}

/// `updateAbilityCooldown`: UpdateAbilityCooldownServer(slot, Increase, Seconds,
/// PercentOfTotalCD) (Comp_Pawn_AbilityManager ubergraph 2380-3438, authority) -> the container's UpdateAbilityCooldown
/// (AbilityCooldownContainer @0-1194) for the ability cooldown when ActiveAbilityCooldown > 0 and the entry has no
/// StaticAbilityCooldown, and for the ammo cooldown when GetMaxAmmoCooldown > 0 without StaticAmmoCooldown:
/// remaining + (full x Percent + Seconds) x (Increase ? 1 : -1), clamped to 0..full (full = ActiveAbilityCooldown /
/// AmmoCooldown), written with SetAbilityCooldown / SetAmmoCooldown (0 clears the timer and the flag); a time that
/// reaches 0 from above 0 runs the timer's own completion (OnAbilityCooldownComplete / OnAmmoCooldownComplete).
/// GetRemaining reads -1 for a flag set without a timer. Then UpdateAbilityMulticast without a pulse.
/// Callers in the build: Buff_C019_ApplybuffOnOverlap AllowApplication (@2706: (TriggerAbilityIndex, false, 0, 1), 25 s
/// after an ally took the buff; teams only), MarkTeleportProjectile, the AbilityRefund perks, the batarang, C015 /
/// C016. Not ported: the calls of Buff_C019_ApplybuffOnOverlap and MarkTeleportProjectile.
/// Deviation: the remaining time is whole timer ticks (the build reads the timer's own float).
/// The slot keeps the whole ticks left, not the expire time on the timer manager's double clock: ticks x
/// DeltaSeconds in float has the bits of that clock's read while the timer's rate is whole ticks; a restarted rate
/// (remaining / old x new) is rounded to ticks.
pub fn update_ability_cooldown(w: &mut World, f: FighterId, slot: i32, increase: bool, seconds: Real, pct: Real) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, slot) {
        return;
    }
    let Some(a) = ability_row(w, f, slot) else { return };
    if slot_of(w, f, slot).is_none() {
        return;
    }
    let sign = if increase { 1.0 } else { -1.0 };
    let next = |on: bool, frames: Real, full: Real| {
        let left = if frames > 0.0 {
            frames * DT
        } else if on {
            -1.0
        } else {
            0.0
        };
        let add = ((full * pct) * sign) + (seconds * sign);
        js::min(js::max(left + add, 0.0), full)
    };
    let s = slot_of(w, f, slot).expect("checked");
    if s.active_cd > 0.0 && !a.static_ability_cooldown {
        let prev = if s.cd_frames > 0.0 {
            1
        } else if s.cooldown {
            -1
        } else {
            0
        };
        let v = if crate::world::physics::settings(w, f).instant_cooldowns {
            0.0
        } else {
            next(s.cooldown, s.cd_frames, s.active_cd)
        };
        set_ability_cooldown(w, f, slot, v);
        if v == 0.0 && prev > 0 {
            ability_cooldown_complete(w, f, slot);
        }
    }
    let s = slot_of(w, f, slot).expect("checked");
    if s.ammo_max > 0.0 && !a.static_ammo_cooldown {
        let prev = if s.ammo_frames > 0.0 {
            1
        } else if s.ammo_cooldown {
            -1
        } else {
            0
        };
        let v = next(s.ammo_cooldown, s.ammo_frames, s.ammo_max);
        set_ammo_cooldown(w, f, slot, v);
        if v == 0.0 && prev > 0 {
            ammo_cooldown_complete(w, f, slot);
        }
    }
    ability_ui(w, f, slot, false, false);
}

/// `resetAbilities`: ResetAbilities (ResetFighterLogic): each container's ResetAbility,
/// which only acts with RefreshCooldownOnRespawn (start state, both timers cleared, the full times back at the entry's
/// Cooldown and CountCooldown whatever the cooldown multiplier is; Morty's marker slot keeps its cooldown), then
/// HandlePreSpawnCooldowns: for an entry with CooldownAlwaysVisible or without RefreshCooldownOnRespawn
/// SetAbilityCooldownOnAuthority(slot, ActiveAbilityCooldown, 0, false) (SetMaxAbilityCooldown: the default becomes the
/// active time; a remaining time of 0 leaves the timer alone) and the ammo cooldown starts when MaxCount > StartCount.
/// HandlePreSpawnCooldowns runs 1.0 s after CreateAbilities (Comp_Pawn_AbilityManager Delay @9077, from
/// PlayerDataReadyMulticast @142469). Unverified: PlayerDataReady's time against the match clock is not decoded.
/// The UI calls: ClearCooldownClockMulticast per slot (the widget's exit; ResetAbility's own exit for a running
/// cooldown finds the exit animation playing), and HandlePreSpawnCooldowns' UpdateAbilityMulticast(.., true, true) for
/// its entries (its two authority calls before that send the same data without a pulse).
pub fn reset_abilities(w: &mut World, f: FighterId) {
    for k in 0..slot_count(w, f) {
        if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, k) {
            continue;
        }
        let a = ability_row(w, f, k).expect("a container's row");
        emit(w, f, |fighter| Event::UiAbility { fighter, n: k, op: UiAbilityOp::Exit });
        if a.refresh_cooldown_on_respawn
            && let Some(s) = slot_mut(w, f, k)
        {
            refresh(s, &a);
        }
        pre_spawn_cooldown(w, f, k);
    }
}

/// `preSpawnCooldown`.
pub fn pre_spawn_cooldown(w: &mut World, f: FighterId, k: i32) {
    if w.sandbox.is_some() && crate::sandbox::combat::locked(w, f, k) {
        return;
    }
    let a = ability_row(w, f, k).expect("a container's row");
    if a.cooldown_always_visible || !a.refresh_cooldown_on_respawn {
        let Some(s) = slot_mut(w, f, k) else { return };
        s.default_cd = s.active_cd;
        let ammo_max = s.ammo_max;
        if a.max_count > a.start_count && ammo_max > 0.0 {
            start_reload(w, f, k, ammo_max);
        }
        ability_ui(w, f, k, true, true);
    }
}
