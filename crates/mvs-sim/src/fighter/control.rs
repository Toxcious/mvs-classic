//! Input, abilities, the charge attack and the evade.

use crate::Real;
use crate::State;
use crate::actors::ActorRef;
use crate::actors::world_actor::{world_actor_delayed_dodge_text, world_actor_dodge};
use crate::combat::buffs::buff_signal;
use crate::combat::defense::rage_release_input;
use crate::combat::disguise::mirror_section_jump;
use crate::combat::disguise::stop_copy_montage;
use crate::combat::hit::timer_ticks;
use crate::combat::hits::set_hold_charge_multiplier;
use crate::consts::AIR_SPECIAL_MAX;
use crate::consts::DELTA_SECONDS;
use crate::consts::DT;
use crate::consts::{ATTACK_SPAM_WINDOW, RECENT_ATTACK_QUEUE};
use crate::consts::{EVADE_BLINK_FRESNEL, MAX_EVADE_COUNT};
use crate::events::Event;
use crate::events::Fid;
use crate::events::NotifyRef;
use crate::events::PopKind;
use crate::events::SoundKey;
use crate::events::UiAbilityOp;
use crate::events::UiStateOp;
use crate::fighter::Fighter;
use crate::fighter::FighterId;
use crate::fighter::anim::ForcedPress;
use crate::fighter::anim::GroupedEntry;
use crate::fighter::anim::{
    ChargeBtn, MontageKey, MontageSlot, MontageState, QueuedBtn, active_instance, owner_of, resolve,
};
use crate::fighter::anim::{
    LateBranch, Override, QueuedPress, RowOkR, active_grouped, buffer_press, clear_queued_attack, open_windows,
    override_attack, row_ok, stop_dash_montage, stop_grouped_entry, taunt_branch, window_press, write_press,
};
use crate::fighter::anim::{
    SetRef, active_of, clear_foreign_windows, conds_ok, has_active, proxy_clear, start_montage, stop_active_grouped,
    stop_anim_montage, stop_montage,
};
use crate::fighter::body::{PlatformRef, handle_platform_collision};
use crate::fighter::common::strip_enum;
use crate::fighter::common::{actor_by, latent_frames, timer_frames, warn_text};
use crate::fighter::match_side::branch_row_tutorial;
use crate::fighter::match_side::{
    EvadeTutorialByteKind, TutorialEvent, evade_tutorial_byte, handle_air_move_desaturation, tutorial_event_of,
    tutorial_world,
};
use crate::fighter::match_side::{branch_attack_tutorial, free_attack_tutorial, item_override};
use crate::fighter::match_side::{post_vo, sfx};
use crate::fighter::moves::{
    attack_enabled, branch_evade, clear_attack_cancelled, evade_enabled, is_falling, is_flying, jump_enabled,
    max_jumps, try_jump,
};
use crate::fighter::moves::{
    clear_evade_recharge_fold, end_jump_at_start, evade_base_invuln, evade_play_rate, evade_recharge,
    lateral_friction_event,
};
use crate::fighter::moves::{dash_dance, set_crouching};
use crate::fighter::moves::{input_type_direction_enabled, input_type_disabled_any};
use crate::fighter::signal_bound;
use crate::fighter::{grounded, has_attack_inst, in_air, in_hitstun, is_attacking, set_facing};
use crate::input::AttackBtn;
use crate::input::get_direction;
use crate::input::{Btn, Dir, InputState};
use crate::input::{get8_way, get8_way_no_facing};
use crate::math as js;
use crate::names::Name;
use crate::registry::entries::ActorHooks;
use crate::registry::signals::FighterSignal;
use crate::registry::signals::{BuffSignal, BuffSignalArg};
use crate::setup::InputPrefs;
use crate::world::World;
use crate::world::flow::{DelegateCall, DelegateList, PawnList, broadcast_bound};
use crate::world::own_rules::air_evade_max;
use crate::world::spawned_platform::platform_can_pass_through;
use indexmap::IndexMap;
use mvs_anim::montage::{
    MontagePlayer, MontageProxy, PROXY_ATTACK, PROXY_BRANCH_ATTACK, PROXY_EVADE, PROXY_EVADE_DROP, PROXY_NONE,
};
use mvs_data::def::{AbilityDef, NavSet};
use mvs_data::fighter::{AttackEntry, Branch, Montage, Notify};
use mvs_data::value::Props;
use mvs_data::value::Value;
use mvs_data::{CharData, GameData};

mod abilities;
mod actions;
mod charge;
mod evade;
pub use abilities::*;
pub use actions::*;
pub use charge::*;
pub use evade::*;

/// `spamDelayed`: a press held back by the attack spam rule.
#[derive(State, Debug)]
pub struct SpamDelayed {
    pub b: Btn,
    pub d: Dir,
    pub at: Real,
    pub force: Option<u8>,
    pub u: Option<Dir>,
}

/// The input and what the press rules keep.
#[derive(State, Debug, Default)]
pub struct Controls {
    pub prev: InputState,
    pub inp: InputState,
    /// The device's stick and buttons of the last tick the pawn took no input (the match's `match_input_open`, or
    /// InputDisabledCounter above 0: `moves::input_enabled`), for a player's device; taken as `prev` by the first
    /// tick that takes input again. The build gates only the pawn:
    /// PFGPlayerController writes RawAnalogXMove / YMove every frame of the intro (@159826 / @159933, @160639 /
    /// @160746), which a press handler of the opening frame reads (BaseFighter @17131, @38559), and a key held through
    /// the intro fired its press there, refused (NormalAttackPressed @117582, SpecialAttackPressed @118100
    /// GetInputEnabled), so it is no press on the opening frame.
    /// Not in the trace's record: a World loaded at a closed frame has none, and its opening tick reads a neutral
    /// `prev` as the oracle does.
    pub held_closed: Option<InputState>,
    /// The player's input preferences: the set-up's, not state.
    #[state(skip)]
    pub prefs: InputPrefs,
    pub bot_controlled: bool,
    /// `recentAttacks`: button and montage.
    pub recent_attacks: Vec<(Btn, Option<Name>)>,
    pub attack_spam_times: IndexMap<Option<Name>, Real>,
    pub spam_delayed: Option<SpamDelayed>,
    pub rot_lock_until: Real,
    pub rot_thru_atk_count: Option<i32>,
    /// BPI-written: the taunt slot.
    pub taunt_slot: Option<i32>,
    pub block_taunt_anims: bool,
    /// The UI state operations of the step, for the HUD: output, not state.
    #[state(skip)]
    pub ui_state_ops: Vec<UiStateOp>,
    /// `preSent`: this fighter is the one the frame's pre-triggers were last sent for (at
    /// most one fighter of the World holds it); a marker between calls, not state.
    #[state(skip)]
    pub pre_sent: bool,
    /// `preMask`: the buttons whose pre-trigger went out, while `pre_sent`.
    #[state(skip)]
    pub pre_mask: i32,
    /// `jumpSent`: as `pre_sent`, for the jump press's dispatch.
    #[state(skip)]
    pub jump_sent: bool,
}

/// `AbilityState`.
#[derive(State, Debug, Default)]
pub struct AbilityState {
    pub cooldown: bool,
    pub cd_frames: Real,
    pub ammo: Real,
    pub ammo_cooldown: bool,
    pub ammo_frames: Real,
    /// DefaultAbilityCooldown.
    pub default_cd: Real,
    /// ActiveAbilityCooldown.
    pub active_cd: Real,
    /// AmmoCooldown (GetMaxAmmoCooldown).
    pub ammo_max: Real,
}

/// Abilities and cooldowns.
#[derive(State, Debug, Default)]
pub struct Abilities {
    pub abilities: Vec<AbilityState>,
    pub attack_slot: i32,
    pub in_ability_timers: bool,
    pub instant_cooldowns: bool,
    pub cooldown_multiplier: Real,
    pub block_cooldowns: Option<Real>,
    /// `abilityOver`: the rows a graph wrote over the template's and passed to OverrideAbility, by slot.
    pub ability_over: Option<IndexMap<i32, AbilityOver>>,
    pub disable_cd: bool,
}

/// `HoldCharge`: Comp_HoldCharge's variables.
#[derive(State, Debug)]
pub struct HoldCharge {
    /// ChargePack (TMap<int, float>: the seconds held per charge number), in the map's order: keys[i] -> pack[i].
    pub keys: Vec<i32>,
    pub pack: Vec<Real>,
    /// ChargePackDefaults (BeginPlay @1548: the class data's ChargePack, each pack then set to 0 @30-442).
    pub defaults: Vec<Real>,
    /// The hold timer (K2_SetTimerDelegate(TimerEvent, (Default - Pack) x ChargeMultiplier, false) @1416, its handle
    /// Timer @1473): 0 none, -1 pending (set this frame: it starts in the frame's timer pass), else the timer passes
    /// left before it fires.
    pub timer: Real,
    /// The passes the timer fires after (`timerTicks`).
    pub timer_ticks: Real,
    /// ChargeMultiplier (EndHoldCHarge reads elapsed / ChargeMultiplier @105).
    pub multiplier: Real,
    /// AtMaxCharge.
    pub at_max: bool,
    /// LastHoldCHarge (UpdateChargeValues @1996).
    pub last_hold: Real,
}

impl Default for HoldCharge {
    /// The field initialisers.
    fn default() -> Self {
        HoldCharge {
            keys: Vec::new(),
            pack: Vec::new(),
            defaults: Vec::new(),
            timer: 0.0,
            timer_ticks: 0.0,
            multiplier: 1.0,
            at_max: false,
            last_hold: 0.0,
        }
    }
}

/// `chargeTimer`.
#[derive(State, Debug, Default)]
pub struct ChargeTimer {
    pub left: Real,
    pub ticks: Real,
    pub sec: Option<Name>,
}

/// The charge attack and the attacking flags.
#[derive(State, Debug, Default)]
pub struct ChargeAttack {
    pub charge_mult: Real,
    pub charge_dmg_mult: Real,
    pub charge_buff_mult: Real,
    pub charge_notify: i32,
    pub charge_start_time: Real,
    /// `chargeUi`: start, total.
    pub charge_ui: (Real, Real),
    /// How many times `chargeUi` was written, an equal value included: the HUD sends SetChargeAttackForPlayer on every
    /// write, as the build does. Not state: a restore keeps it counting up (a count taken back could equal the HUD's
    /// last seen one and hide a write), and it is no part of the hash or the trace.
    #[state(skip)]
    pub charge_ui_writes: u32,
    pub total_charged_time: Real,
    pub charge_released: bool,
    pub charge_attack_multiplier: Option<Real>,
    pub charge_total_time: Option<Real>,
    pub charge_timer: Option<ChargeTimer>,
    pub hold_charge: Option<HoldCharge>,
    pub charge_pct: Real,
    pub charge_hit_small_at: Real,
    pub charge_hit_large_at: Real,
    pub begin_attack: bool,
    pub attack_is_active: i32,
    pub anim_attack_off: i32,
    pub layer_missed: bool,
}

impl ChargeAttack {
    /// Every write of `chargeUi` goes through here, so the write count sees it.
    pub fn set_charge_ui(&mut self, v: (Real, Real)) {
        self.charge_ui = v;
        self.charge_ui_writes = self.charge_ui_writes.wrapping_add(1);
    }
}

/// A dodging fighter's entry of `DodgeState.fighters`.
#[derive(State, Debug, Default)]
pub struct DodgeEntry {
    /// The AttackID the entry holds (`null`: none yet).
    pub id: Option<i32>,
    /// The frame each AttackID was last over the fighter, by AttackID.
    pub seen: IndexMap<i32, i32>,
    /// The frame the entry was last confirmed in.
    pub at: i32,
}

/// `DodgeState`: a Comp_Pawn_HitBoxHandler's dodge variables, on a fighter or a spawned actor.
#[derive(State, Debug, Default)]
pub struct DodgeState {
    /// By the dodging fighter's id.
    pub fighters: IndexMap<i32, DodgeEntry>,
    pub gate: Real,
    pub fx_gate: Real,
    pub quest_gate: Real,
}

/// The evade and the evade meter.
#[derive(State, Debug, Default)]
pub struct Evade {
    pub evading: bool,
    /// EvadeGate. The air dodge and platform drop have separate Delays that reopen it.
    pub gate: crate::fighter::common::DelayGate<2>,
    pub last_evade_time: Real,
    /// EvadeCount: the meter, in steps of EvadeMeterCost (8.3): a float.
    pub evade_count: Real,
    pub evade_invuln_time: Real,
    pub evade_invuln: Real,
    pub last_evade_spent_meter: bool,
    pub dodged_successfully: bool,
    pub evade_regen_start: Real,
    pub evade_regen_once: bool,
    pub evade_crouch_rate: bool,
    pub dodge: Option<DodgeState>,
    pub no_ground_evade: bool,
    pub block_evade_montage: bool,
    /// (the port's own Parry) The parry's state (`combat::parry`).
    pub parry: crate::combat::parry::Parry,
    /// The UI_Broker ShowArmorUnavailableForPlayer calls of BPI_ArmorDodgeCooldown (BaseFighter @108184, an
    /// AnimNotify_Armor refused on a full meter), counted: the HUD's player marker plays DodgeMeterEmpty
    /// (UI_IGv3_PlayerMarker OnArmorUnavailable @3602) when it goes up. Not in the record (nothing reads it): a
    /// load keeps it.
    pub armor_unavailable: i32,
}

/// `DodgeBy`: what a dodge reads of the thing it dodged.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DodgeBy {
    pub actor: crate::actors::ActorRef,
    pub fighter: Option<crate::fighter::FighterId>,
    pub team: i32,
    pub projectile: bool,
    pub is_projectile: bool,
    pub attack_type: i32,
}

/// `KEY_STRIDE`: a notify's key is its montage instance x KEY_STRIDE + its index.
pub const KEY_STRIDE: i32 = 4096;

// ---- the readers this module and `combat::defense` share

/// `f.data`: the fighter's character data (by its current key `ch`).
pub fn char_data(w: &World, f: FighterId) -> &CharData {
    char_data_in(&w.data, w, f)
}

/// [`char_data`] borrowed from `data` (the World's `Arc`, cloned by a caller that writes the World meanwhile).
pub fn char_data_in<'a>(data: &'a GameData, w: &World, f: FighterId) -> &'a CharData {
    &data.chars[w.names.str(w.fighter(f).ch)]
}

/// `f.data.components.pawn[comp]?.p`.
pub fn pawn_comp_in<'a>(data: &'a GameData, w: &World, f: FighterId, comp: &str) -> Option<&'a Props> {
    char_data_in(data, w, f).fighter.components.pawn.get(comp)?.p.as_obj()
}

/// `f.data.components.base[comp]?.p`.
pub fn base_comp_in<'a>(data: &'a GameData, w: &World, f: FighterId, comp: &str) -> Option<&'a Props> {
    char_data_in(data, w, f).fighter.components.base.get(comp)?.p.as_obj()
}

/// `f.data.components.pawn[comp]?.p[prop]` as a number.
pub fn pawn_num(w: &World, f: FighterId, comp: &str, prop: &str) -> Option<Real> {
    pawn_comp_in(&w.data, w, f, comp)?.get(prop)?.as_f64().map(crate::math::narrow)
}

/// `f.data.components.base[comp]?.p[prop]` as a number.
pub fn base_num(w: &World, f: FighterId, comp: &str, prop: &str) -> Option<Real> {
    base_comp_in(&w.data, w, f, comp)?.get(prop)?.as_f64().map(crate::math::narrow)
}

/// `f.data.pawn[prop]` as a number.
pub fn pawn_prop(w: &World, f: FighterId, prop: &str) -> Option<Real> {
    char_data(w, f).fighter.pawn.get(prop)?.as_f64().map(crate::math::narrow)
}

/// The name of a string of the data (a montage, an icon, a sound event the character data names), interned at bind.
pub fn data_name(w: &World, s: &str) -> Name {
    data_name_in(&w.names, s)
}

/// [`data_name`] in `names`.
pub fn data_name_in(names: &crate::names::Names, s: &str) -> Name {
    names.get(s).unwrap_or_else(|| panic!("the data's string {s:?} was not interned at bind"))
}

/// `f.events.push(ev)`: `make` gets the fighter's id.
pub fn emit(w: &mut World, f: FighterId, make: impl FnOnce(Fid) -> Event) {
    let me = w.fighter_mut(f);
    let ev = make(me.id);
    me.events.push(ev);
}

/// The montage `name` of the fighter's data.
pub fn montage_def<'a>(data: &'a GameData, w: &World, f: FighterId, name: Name) -> Option<&'a Montage> {
    char_data_in(data, w, f).fighter.montages.get(w.names.str(name))
}

/// Runs `then` on the player of `slot` (a montage player a caller holds); `None` when the slot holds no
/// montage or its montage is not in the fighter's data.
pub fn with_player<R>(
    w: &mut World,
    f: FighterId,
    slot: MontageSlot,
    then: impl FnOnce(&mut MontagePlayer<'_, MontageKey>) -> R,
) -> Option<R> {
    let data = w.data.clone();
    let key = slot_state(w.fighter(f), slot)?.montage;
    let m = montage_def(&data, w, f, key.name)?;
    let s = slot_state_mut(w.fighter_mut(f), slot)?;
    Some(then(&mut MontagePlayer { m, s }))
}

/// The state a slot names.
pub fn slot_state(me: &Fighter, slot: MontageSlot) -> Option<&MontageState> {
    let ms = &me.montages;
    match slot {
        MontageSlot::Main => ms.montage.as_ref(),
        MontageSlot::Dash => ms.dash_montage.as_ref(),
        MontageSlot::Fading(i) => ms.fading.get(usize::try_from(i).ok()?).map(|e| &e.m),
        MontageSlot::Grouped(i) => ms.grouped.as_ref()?.0.get(usize::try_from(i).ok()?).map(|e| &e.m),
        MontageSlot::Foreign => me.shapes.disguise.as_ref()?.copy.as_ref().map(|c| &c.m),
        MontageSlot::Poly => me.shapes.polymorph.as_ref()?.play.as_ref().map(|c| &c.m),
    }
}

/// [`slot_state`], to write.
pub fn slot_state_mut(me: &mut Fighter, slot: MontageSlot) -> Option<&mut MontageState> {
    let ms = &mut me.montages;
    match slot {
        MontageSlot::Main => ms.montage.as_mut(),
        MontageSlot::Dash => ms.dash_montage.as_mut(),
        MontageSlot::Fading(i) => ms.fading.get_mut(usize::try_from(i).ok()?).map(|e| &mut e.m),
        MontageSlot::Grouped(i) => ms.grouped.as_mut()?.0.get_mut(usize::try_from(i).ok()?).map(|e| &mut e.m),
        MontageSlot::Foreign => me.shapes.disguise.as_mut()?.copy.as_mut().map(|c| &mut c.m),
        MontageSlot::Poly => me.shapes.polymorph.as_mut()?.play.as_mut().map(|c| &mut c.m),
    }
}

/// Air specials before landing. Air Show and other temporary overrides keep priority over the room limit.
pub fn air_special_max(w: &World, f: FighterId) -> Real {
    w.fighter(f).air.air_special_max_set.unwrap_or_else(|| match crate::world::physics::settings(w, f).air_specials {
        2 => AIR_SPECIAL_MAX,
        6 => Real::MAX,
        n => Real::from(n),
    })
}

// ---- the call surface's argument and return types

/// `execute`'s 'branch' | 'jump' | 'dodge'.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExecuteKind {
    Branch,
    Jump,
    Dodge,
}

#[cfg(test)]
mod tests {
    use super::{ChargeAttack, dir_num, dir_of};
    use crate::input::Dir;
    use crate::state::{StateHash, StateHasher};

    #[test]
    fn direction_bytes_round_trip() {
        for n in 0..10 {
            let d = dir_of(n).expect("a byte of EActionDirection");
            assert_eq!(dir_num(d), n);
        }
        assert_eq!(dir_of(10), None);
        assert_eq!(dir_of(-1), None);
        assert_eq!(dir_num(Dir::Neutral), 4);
    }

    /// An equal chargeUi written twice counts twice; the count is neither hashed nor restored.
    #[test]
    fn charge_ui_write_count() {
        let mut c = ChargeAttack::default();
        let mut h0 = StateHasher::default();
        c.hash_state(&mut h0);
        c.set_charge_ui((0.0, 0.0));
        c.set_charge_ui((0.0, 0.0));
        assert_eq!(c.charge_ui_writes, 2);
        let mut h1 = StateHasher::default();
        c.hash_state(&mut h1);
        assert_eq!(h0.finish(), h1.finish());
        let mut d = ChargeAttack::default();
        d.clone_from(&c);
        assert_eq!(d.charge_ui_writes, 0);
    }
}
