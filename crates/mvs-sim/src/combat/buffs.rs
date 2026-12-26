//! Buffs (`FighterBuff`, the shared and the characters' buff classes): a fighter's list of
//! buff entries, the buff stun, the conditions' state. A class's own fields (the entry's `ext` bag) are a [`BuffExt`]
//! variant.

#![allow(clippy::neg_cmp_op_on_partial_ord, reason = "the negated tests are kept for their NaN result")]

use std::borrow::Cow;

use crate::Real;
use crate::State;
use crate::actors::ActorRef;
use crate::combat::BuffClass;
use crate::combat::HitPacket;
use crate::combat::conditions::CondState;
use crate::combat::decay::DecayHit;
use crate::combat::defense::{ArmorPack, absorb_temp_health, add_armor_pack, calculate_armor, remove_armor};
use crate::combat::hit::{
    ffa_damage, note_attacker, receive_light_hit, record_damage, remove_hitstun_from_knock_back, timer_ticks,
};
use crate::combat::holds::{apply_stun_buffs, hold_begin, hold_end, hold_tick, is_hold};
use crate::combat::packet::DataVec;
use crate::combat::pop_text::{GraphPopText, pop_text_on};
use crate::consts::{DAMAGE_DECAY_MOD, DELTA_SECONDS, OFF_LEDGE_TRACE_LENGTH};
use crate::events::{Event, NotifyRef, PopKind, SoundKey, UiStateOp, UiStateParams};
use crate::fighter::FighterId;
use crate::fighter::anim::cond;
use crate::fighter::common::{actor_by, buff_def, latent_frames, peers, timer_frames, warn_once};
use crate::fighter::control::{adjust_block_cooldowns, apply_ability_buffs, apply_charge_buffs};
use crate::fighter::match_side::{ground_trace, post_vo, sfx};
use crate::fighter::moves::{
    Impulse, V2, recalc_misc_movement, recalc_move_folds, recall_move, reset_jump_counts, set_flying_mode,
};
use crate::fighter::{actor_y, set_facing, signal_bound, stand_y};
use crate::math::ue;
use crate::math::{max, min};
use crate::name;
use crate::names::Name;
use crate::registry::entries::{ActorBuffHooks, BuffEntry, BuffHooks};
use crate::registry::signals::{BuffSignal, BuffSignalArg, FighterSignal};
use crate::registry::{Registry, RegistryError};
use crate::world::World;
use crate::world::flow::{DelegateCall, DelegateList, PawnList, broadcast_bound};
use crate::world::stage::ComponentMove;
use indexmap::IndexMap;
use mvs_data::value::{Props, Value};

mod classes;
mod damage_mods;
mod heal_fire;
pub(crate) mod hit_count;
mod mods;
mod spawn;
mod stacks;
pub use classes::*;
pub use damage_mods::*;
pub use heal_fire::*;
pub use mods::*;
pub use spawn::*;
pub use stacks::*;

/// A buff entry by its fighter and its serial (not the entry itself): stays valid while the entry lives,
/// whatever the list's order does.
#[derive(State, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BuffRef {
    pub fighter: FighterId,
    pub serial: u32,
}

/// What a buff class adds to its entry (its `ext`), a variant per class that has one.
#[derive(State, Debug, Default)]
pub enum BuffExt {
    #[default]
    None,
    /// `Buff_ScoobySnack_C`: `{ by }`, the instigator.
    ScoobySnack { by: Option<FighterId> },
    /// `Buff_Shaggy_DyingRage_C`: `DyingRageState`.
    DyingRage { bound: bool, activated: bool },
    /// A perk buff class's own variables (`combat::perks`).
    Perk(crate::combat::perks::PerkExt),
    /// `Buff_JumpIncrease_C`: `{ life }`, the latent ticks left of its Delay(6.0).
    JumpIncrease { life: Real },
    /// `Buff_MoveCompTo_C` and `Buff_MoveCompTo_WithStun_C`: `{ move }`, the running MoveComponentTo.
    MoveCompTo { mv: Option<ComponentMove> },
    /// `Buff_Thorns_C`: `{ per }`, ReflectedDamagePerStack.
    Thorns { per: Real },
    /// `Buff_Ice_C`: `IceExt` (OldIceLevel, Frozen, AllyBreakCount).
    Ice { old: Real, frozen: bool, ally_breaks: Real },
    /// `Buff_FearStack_C`: `{ by }`, the Instigator.
    FearStack { by: Option<FighterId> },
    /// `Buff_PieHeal_C`: `{ left }`, the latent ticks left of its Delay(2.0).
    PieHeal { left: Real },
    /// `Buff_Invisibility_C` and `Buff_Invisibility_Fog_C` (`actors::smoke_bomb`): CurrentlyInvisible (`hidden`) and
    /// the owner's BaseFighter.Occluded this buff set (`occ`).
    Occlusion { hidden: bool, occ: bool },
    /// `Buff_SpeedUp_C`: DelayDestroy's Delay(1.0), the latent ticks left (`None`: not called).
    SpeedUp { left: Option<Real> },
    /// `Buff_DecrementEvadeCount_C`: CurrentDecrements (`n`), the ticks left of the running
    /// Delay(DecrementEvadeOnInterval) (`next`) and of Delay(MaxLifetime) (`life`).
    Evade { n: Real, next: Real, life: Real },
    /// `Buff_PassiveApplyBuffonHit_C`: Active, from the last dealt pass.
    PassiveApply { active: bool },
    /// `Buff_BatmanOnHitApplyBuff_C`: `{ active }`, its DealtDamageModCondition's last answer.
    BatmanOnHit { active: bool },
    /// `Buff_DelayKnockUp_C`: `BombState` (`chars::batman::bomb`).
    DelayKnockUp(crate::chars::batman::bomb::BombState),
    /// `Buff_Superman_FireSlam_C`: `{ wall }`, ActiveFireWall as the wall projectile's spawn count, -1 none.
    FireSlam { wall: i32 },
    /// `Buff_Superman_SniperPunch_C`: `{ bound }`, written by SetMultipliersServer (until then the entry has no ext).
    SniperPunch { bound: bool },
    /// `Buff_BasketballPass_C` and `Buff_IgnitedBasketballPass_C`: `PassState` (`chars::lebron::ball`).
    BasketballPass(crate::chars::lebron::ball::PassState),
    /// `Buff_Arya_Trophy_C`: `TrophyState` (`chars::arya::perks`): the latent ticks left of its BeginPlay Delay(1.0)
    /// (`delay`, 0 once it ran), PlayerKnockedOut bound (`bound`), its Team Index (`team`).
    AryaTrophy { delay: Real, bound: bool, team: i32 },
    /// `Buff_AryaBackStab_C` and `Buff_BackStab_C` (`chars::arya::pawn`): `made`: the `ext` object exists (its
    /// first true DealtDamageModCondition made it; an entry with `BuffExt::None` reads the same as `made` false);
    /// `pop`, the victim BackStabUIMulticast waits to pop the text over.
    BackStab { made: bool, pop: Option<FighterId> },
    /// `Buff_TakeFace_C` (`combat::disguise`): `{ done }`, its BeginPlay passed and its K2_DestroyActor waits for the
    /// buff's first tick (an entry with `done` false reads as no extension).
    TakeFace { done: bool },
    /// `Buff_Creature_FireStorm_C` (`chars::creature::perks`): `StormState`, its AfterSpawnedActor bind made.
    FireStorm { bound: bool },
    /// `C021_Buff_ElectricChainVictim_C` on a fighter (`chars::black_adam::chain`): `VictimExt`, the tick of the next
    /// damage tick (`at`) and the Instigator (`by`).
    ChainVictim { at: Real, by: Option<FighterId> },
    /// `Buff_C021_EarthSmashVictim_C`: `Pillar` (`chars::black_adam::bolt`).
    EarthSmashVictim(crate::chars::black_adam::bolt::Pillar),
    /// `Buff_C021_SetHomingTowardsTarget_C` (`chars::black_adam::field`): `{ done }`, its one scan made.
    SetHoming { done: bool },
    /// `Buff_Damage_Electric_C` (`combat::electric`): `ElectricState`.
    Electric(crate::combat::electric::ElectricState),
    /// The gauntlet classes (`combat::gauntlet`): `GauntletState`, from its begin with an Instigator or its first
    /// hit.
    Gauntlet(crate::combat::gauntlet::GauntletState),
    /// `Buff_NullifyNextHit_C` (`chars::wonder_woman::actors`).
    NullifyNextHit(crate::chars::wonder_woman::actors::NullifyNextHit),
    /// `Buff_Perk_WonderWoman_FastFallSlam_C`: `SlamState` (`chars::wonder_woman::perks`).
    FastFallSlam(crate::chars::wonder_woman::perks::Slam),
    /// `Buff_Perk_WonderWoman_ProjectileBlock_C`: `BlockState` (`chars::wonder_woman::perks`).
    ProjectileBlock(crate::chars::wonder_woman::perks::Block),
    /// `Buff_ConfettiCount_C` (`chars::harley::actors`).
    ConfettiCount(crate::chars::harley::actors::ConfettiCount),
    /// `Buff_ConfettiExplosionCount_C`: `ExplosionState` (`chars::harley::actors`).
    ConfettiExplosion(crate::chars::harley::actors::ConfettiExplosion),
    /// `Buff_C019_Cook_C`: `CookState` (`chars::morty::perks`).
    Cook(crate::chars::morty::perks::Cook),
    /// `Buff_C017_AllyBurst_C`: `AllyBurst` (`chars::iron_giant::actors`).
    AllyBurst(crate::chars::iron_giant::actors::AllyBurst),
    /// `Buff_C017_Ally_Pilot_C`: `PilotHold` (`chars::iron_giant::turret`).
    AllyPilot(crate::chars::iron_giant::turret::PilotHold),
    /// `C017_TempHealth_DamageReflect_Passive_C` (`chars::iron_giant::perks`).
    DamageReflect(crate::chars::iron_giant::perks::DamageReflect),
    /// `Buff_HeldByPlasmaBall_C`: `BallHold` (`chars::iron_giant::plasma`).
    HeldByPlasmaBall(crate::chars::iron_giant::plasma::BallHold),
    /// `Buff_C017_FastWeaponMode_C`: `FastState` (`chars::iron_giant::perks`).
    FastWeaponMode(crate::chars::iron_giant::perks::FastWeapon),
    /// `Buff_C017_ScorchedEarth_C`: `ScorchState` (`chars::iron_giant::perks`).
    ScorchedEarth(crate::chars::iron_giant::perks::Scorch),
    /// `Buff_StevenSharedShield_C`: `{ steven, charges }` (`chars::steven::shield`).
    StevenSharedShield(crate::chars::steven::shield::SharedShield),
    /// `Buff_BubbleCount_C`: `CountExt` (`chars::steven::tether`).
    BubbleCount(crate::chars::steven::tether::BubbleCount),
    /// `Buff_StevenBubbleEnemy_C`: `BubbleExt` (`chars::steven::tether`).
    StevenBubbleEnemy(crate::chars::steven::tether::BubbleEnemy),
    /// `Buff_Steven_GreenThumbDamageBoost_C`: `{ orig, last, pos, rate }` (`chars::steven::watermelon`).
    GreenThumbBoost(crate::chars::steven::watermelon::GreenThumbBoost),
    /// `Buff_Garnet_ElectricGroove_C`: `{ from }` (`chars::garnet::groove`).
    ElectricGroove(crate::chars::garnet::groove::Groove),
    /// `Buff_GarnetStackingSinging_C`: `SingExt` (`chars::garnet::sing`).
    StackingSinging(crate::chars::garnet::sing::SingExt),
    /// `Buff_Chicken_C`: `{ left, block, inst }` (`chars::taz::chicken`).
    Chicken(crate::chars::taz::chicken::ChickenExt),
    /// `Buff_C015AttachToDogpile_C`: `AttachState` and `cloud` (`chars::taz::perks_cloud`).
    AttachToDogpile(crate::chars::taz::perks_cloud::AttachExt),
    /// `Buff_C015_TeamFightCloud_C`: `CloudState` (`chars::taz::perks_cloud`).
    TeamFightCloud(crate::chars::taz::perks_cloud::CloudState),
    /// `Buff_Tasty_C`: `{ inst }` (`chars::taz::tasty`).
    Tasty(crate::chars::taz::tasty::TastyExt),
    /// `Buff_ApplyTasty_C` on a fighter: `{ inst }` (`chars::taz::tasty`).
    ApplyTasty(crate::chars::taz::tasty::ApplyTastyExt),
    /// `Buff_TastyOnHit_C` on a fighter: `{ inst, open }` (`chars::taz::tasty`).
    TastyOnHit(crate::chars::taz::tasty::TastyOnHitExt),
    /// `Buff_TastyBlock_C`: `{ due, duration }` (`chars::taz::tasty`).
    TastyBlock(crate::chars::taz::tasty::TastyBlockExt),
    /// `Buff_c015_ApplybuffOnOverlap_C` (the lick): `LickExt` (`chars::taz::tasty`).
    Lick(crate::chars::taz::tasty::LickExt),
    /// `Buff_Charm_C`: `CharmExt` (`chars::bugs::charm`).
    Charm(crate::chars::bugs::charm::CharmExt),
    /// `Buff_Tunneling_C`: `TunnelingExt` (`chars::bugs::tunnel`).
    Tunneling(crate::chars::bugs::tunnel::TunnelingExt),
    /// `Buff_TunnelTeleport_C`: `TeleportExt` (`chars::bugs::tunnel`).
    TunnelTeleport(crate::chars::bugs::tunnel::TeleportExt),
    /// `C020_Buff_Silenced_C` on a fighter: `SilencedExt` (`chars::rick`).
    C020Silenced(crate::chars::rick::SilencedExt),
    /// `Buff_Teleporting3_C`: `TeleportExt` (`chars::rick::teleport`).
    Teleporting3(crate::chars::rick::teleport::TeleportExt),
    /// `Buff_PortalBuff_C`: `{ left }` (`chars::rick::teleport`).
    PortalBuff(crate::chars::rick::teleport::PortalBuffExt),
    /// `Buff_Finn_GemOnCharge_C`: `GemVars` (`chars::finn::perks`).
    GemOnCharge(crate::chars::finn::perks::GemVars),
    /// `Buff_Finn_GoingOutOfBusiness_C`: `SaleVars` (`chars::finn::perks`).
    GoingOutOfBusiness(crate::chars::finn::perks::SaleVars),
    /// `Finn_Shop_Boots_Buff_C` and `Finn_Shop_Boots_Buff_Ally_C`: `BootsExt` (`chars::finn::shop`).
    ShopBoots(crate::chars::finn::shop::BootsExt),
    /// `Finn_Shop_ArmorBuns_Buff_C` (`chars::finn::shop`).
    ArmorBuns(crate::chars::finn::shop::BunsExt),
    /// `Buff_EvidenceCount_C`: `CountState` (`chars::velma::evidence`).
    EvidenceCount(crate::chars::velma::evidence::CountExt),
    /// `Buff_Studied_C`: `StudiedState` (`chars::velma::perks`).
    Studied(crate::chars::velma::perks::StudiedExt),
    /// `Buff_Arrested_C`: `ArrestedExt` (`chars::velma::police`).
    Arrested(crate::chars::velma::police::ArrestedExt),
    /// `Buff_VelmaHealOverTimeBlast_C`: `BlastExt` (`chars::velma::beam`).
    HealOverTimeBlast(crate::chars::velma::beam::BlastExt),
    /// `Buff_VelmaAttachToAlly_C`: `AttachState` and its own (`chars::velma::capture`).
    VelmaAttachToAlly(crate::chars::velma::capture::CaptureExt),
    /// `Buff_SlowIntoStun_C`: `SlowExt` (`chars::velma::gadgets`).
    SlowIntoStun(crate::chars::velma::gadgets::SlowExt),
    /// `C023B_DashProjectileBlock_C`: `{ closed }` (`chars::stripe::dash`).
    DashProjectileBlock(crate::chars::stripe::dash::BlockExt),
    /// `Buff_Jake_WeaponMaster_C`: `MasterState` (`chars::jake::weapons`).
    JakeWeaponMaster(crate::chars::jake::weapons::MasterExt),
    /// `Buff_Jake_SafetyNet_C`: `SafetyNetState` (`chars::jake::perks`).
    JakeSafetyNet(crate::chars::jake::perks::SafetyNetExt),
    /// `Buff_AirSuperiority_C`: `AirState` (`chars::jake::perks`).
    AirSuperiority(crate::chars::jake::perks::AirExt),
    /// `Buff_Cheese_C`: `{ delay, bound }` (`chars::tom_and_jerry::cheese`).
    Cheese(crate::chars::tom_and_jerry::cheese::CheeseExt),
    /// `Buff_C018HomingVictim_C`: `HomingVictimExt` (`chars::marvin::homing`).
    C018HomingVictim(crate::chars::marvin::homing::HomingVictimExt),
    /// `Buff_DynamicMoveToActor_C`, `Buff_StunnedDynamicMoveToActor_C` and their children: `DynamicMove`
    /// (`combat::dynamic_move`).
    DynamicMove(crate::combat::dynamic_move::DynamicMove),
    /// `Buff_MoveToActor2_C`: `MoveToActor2` (`combat::move_to_actor_2`).
    MoveToActor2(crate::combat::move_to_actor_2::MoveToActor2),
    /// `C023A_BowSlow_C`: `{ adjusted }` (`chars::gizmo::bow`).
    BowSlow(crate::chars::gizmo::bow::BowSlowExt),
    /// `Buff_C023A_Backpack_C`: `{ bound, spawned }` (`chars::gizmo::perks`).
    Backpack(crate::chars::gizmo::perks::BackpackExt),
    /// `C023A_DanceCount_Debuff_C`: `{ from, wait }` (`chars::gizmo::perks`).
    DanceCount(crate::chars::gizmo::perks::DanceCountExt),
    /// `C023A_Music_Buff_C` and `C023A_Music_DeBuff_C`: `{ from }` (`chars::gizmo::music`).
    GizmoMusic(crate::chars::gizmo::music::MusicExt),
    /// `C023A_Car_Buff_C`: `{ base, car }` (`chars::gizmo::car`).
    C023ACarBuff(crate::chars::gizmo::car::CarBuffExt),
    /// `Car_Buff_C` (the item cars'): `{ base, car, canJump }` (`items::car`).
    ItemCarBuff(crate::items::car::ItemCarBuffExt),
    /// `Mutator_InstantKill_C`: `{ left }` (`combat::mutator_buffs`).
    InstantKill(crate::combat::mutator_buffs::InstantKillExt),
    /// The port's reworked mutators (Freeze Touch, Shields Up): `ChaosExt` (`combat::mutator_buffs`).
    Chaos(crate::combat::mutator_buffs::ChaosExt),
    /// `Mutator_GrowWithDamage_C`: `{ dealt }` (`combat::grow_with_damage`).
    GrowWithDamage(crate::combat::grow_with_damage::GrowExt),
    /// An owner-scoped ally grant. The sender distinguishes two instances of one package.
    PackageHitCounter { delay: i32, bound: bool, sender: Option<FighterId> },
}

impl BuffExt {
    /// The dodge variables of the buff actor's own Comp_Pawn_HitBoxHandler (DodgeState), for a
    /// class whose actor deals a hit (`ActorRef::Buff`); `None` for every other class.
    pub fn dodge_mut(&mut self) -> Option<&mut Option<crate::fighter::control::DodgeState>> {
        match self {
            BuffExt::DelayKnockUp(e) => Some(&mut e.dodge),
            BuffExt::BasketballPass(e) => Some(&mut e.dodge),
            BuffExt::EarthSmashVictim(e) => Some(&mut e.dodge),
            BuffExt::FastFallSlam(e) => crate::chars::wonder_woman::perks::slam_dodge_mut(e),
            BuffExt::ConfettiExplosion(e) => crate::combat::confetti::explosion_dodge_mut(e),
            _ => None,
        }
    }

    /// GetOwner of the buff actor whose own Comp_Pawn_HitBoxHandler deals a hit (`ActorRef::Buff`): the Instigator
    /// its class credits the hit to; `None` for every other class.
    pub fn actor_owner(&self) -> Option<FighterId> {
        match self {
            BuffExt::DelayKnockUp(e) => e.by,
            BuffExt::BasketballPass(e) => e.by,
            BuffExt::EarthSmashVictim(e) => e.by,
            BuffExt::FastFallSlam(e) => crate::chars::wonder_woman::perks::slam_owner(e),
            BuffExt::ConfettiExplosion(e) => crate::combat::confetti::explosion_owner(e),
            BuffExt::Arrested(e) => crate::chars::velma::police::arrested_owner(e),
            BuffExt::Electric(e) => e.by,
            _ => None,
        }
    }
}

/// `own`: the variables the entry's own graph has written over its class's defaults (`setBuffValues`), in the order
/// the writes came.
#[derive(Debug, Default)]
pub struct BuffOwn {
    pub values: Props,
}

impl Clone for BuffOwn {
    fn clone(&self) -> Self {
        BuffOwn { values: self.values.clone() }
    }

    /// A save over a save keeps the map's and the keys' storage.
    fn clone_from(&mut self, s: &Self) {
        self.values.clone_from(&s.values);
    }
}

impl crate::state::StateHash for BuffOwn {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        hash_props(&self.values, h);
    }
}

/// A data record into the state hash, its keys in order.
pub(crate) fn hash_props(p: &Props, h: &mut crate::state::StateHasher) {
    h.write_len(p.len());
    for (k, v) in p {
        h.write_bytes(k.as_bytes());
        hash_value(v, h);
    }
}

/// A data value into the state hash, by its kind and contents.
fn hash_value(v: &Value, h: &mut crate::state::StateHasher) {
    match v {
        Value::Null => h.write_u32(0),
        Value::Bool(b) => {
            h.write_u32(1);
            h.write_u32(u32::from(*b));
        }
        Value::Num(n) => {
            h.write_u32(2);
            h.write_u64(n.to_bits());
        }
        Value::Str(s) => {
            h.write_u32(3);
            h.write_bytes(s.as_bytes());
        }
        Value::Arr(a) => {
            h.write_u32(4);
            h.write_len(a.len());
            for x in a {
                hash_value(x, h);
            }
        }
        Value::Obj(o) => {
            h.write_u32(5);
            h.write_len(o.len());
            for (k, x) in o {
                h.write_bytes(k.as_bytes());
                hash_value(x, h);
            }
        }
        Value::F32s(a) => {
            h.write_u32(6);
            h.write_len(a.len());
            for x in a {
                h.write_u32(x.to_bits());
            }
        }
    }
}

/// `FighterBuff`.
#[derive(State, Debug)]
pub struct FighterBuff {
    pub serial: u32,
    pub cls: Name,
    pub class: BuffClass,
    pub frames: Real,
    pub stacks: Real,
    pub stack_frames: Real,
    pub heal: Option<Real>,
    pub heal_amt: Option<Real>,
    pub born: Option<Real>,
    pub rescue: Option<Real>,
    pub by: Option<Real>,
    pub pulled: Option<bool>,
    pub notify: Option<NotifyRef>,
    pub fire: Option<Real>,
    pub fire_dmg: Option<Real>,
    pub src: Option<FighterId>,
    pub ext: BuffExt,
    pub stun: bool,
    pub stun_by: Option<FighterId>,
    pub mods_off: Option<bool>,
    pub own: Option<BuffOwn>,
    pub gate: Option<Real>,
    pub add_age: Option<Real>,
    pub ally_hit: bool,
    pub swept: bool,
}

/// `BuffDecay`: a buff's duration decay (`addBuffDurationDecay`).
#[derive(State, Debug)]
pub struct BuffDecay {
    pub cls: Name,
    pub timer: Real,
    pub stacks: Real,
}

/// `struggle`: a hold's button mash.
#[derive(State, Debug, Default)]
pub struct Struggle {
    pub inc: Real,
    pub max: Real,
    pub count: Real,
    pub avail: Real,
    pub period: Real,
    pub left: Real,
}

/// The fighter's buffs and buff stun.
#[derive(State, Debug, Default)]
pub struct Buffs {
    pub buffs: Vec<FighterBuff>,
    /// The next entry's serial.
    pub next_serial: u32,
    pub speed_mod: Real,
    pub buff_stunned: bool,
    pub buff_stun: Real,
    pub buff_stun_len: Real,
    pub buff_stun_age: Real,
    pub suspended: bool,
    pub grappled: bool,
    pub struggle: Option<Struggle>,
    /// `stunPicks`: calls of `apply_stun_buffs` so far, compared within one call of `tick_buffs` (not state).
    #[state(skip)]
    pub stun_picks: u32,
    /// The times the list was replaced by a filtered copy (a `filter` on `f.buffs`): a walk
    /// begun before a replacement goes on over the list it began with (not state).
    #[state(skip)]
    pub generation: u32,
    /// `condObjs`: the condition classes' state, by class name.
    pub cond_objs: Option<IndexMap<Name, CondState>>,
}

// ---- the entry list

/// The registry entry of a buff class (`BUFFS.get(cls)`).
pub(crate) fn kind_of(w: &World, class: BuffClass) -> Option<&'static BuffEntry> {
    let r: &'static Registry = w.registry;
    class.registered_name().and_then(|n| r.buffs.get(n))
}

/// The entry `b`, while it is in its fighter's list.
pub fn buff(w: &World, b: BuffRef) -> Option<&FighterBuff> {
    w.fighter(b.fighter).buffs.buffs.iter().find(|x| x.serial == b.serial)
}

/// The entry `b` to write, while it is in its fighter's list.
pub fn buff_mut(w: &mut World, b: BuffRef) -> Option<&mut FighterBuff> {
    w.fighter_mut(b.fighter).buffs.buffs.iter_mut().find(|x| x.serial == b.serial)
}

/// Every entry of the list now, as references (`[...f.buffs]`), in a buffer of the World's pool (`put_refs` hands
/// it back; a walk inside a walk takes another).
fn refs(w: &mut World, f: FighterId) -> Vec<BuffRef> {
    let mut v = w.scratch.buff_refs.pop().unwrap_or_default();
    v.clear();
    v.extend(w.fighter(f).buffs.buffs.iter().map(|x| BuffRef { fighter: f, serial: x.serial }));
    v
}

/// A buffer of `refs` or `calc_order` back to the World's pool.
fn put_refs(w: &mut World, v: Vec<BuffRef>) {
    w.scratch.buff_refs.push(v);
}

/// `for (const b of f.buffs)` with a body that may push to the list or replace it: the walk sees what is pushed
/// while the list it began with is the fighter's, and goes on over that one once it is replaced.
struct Walk {
    arr: Vec<BuffRef>,
    generation: u32,
    i: usize,
}

impl Walk {
    fn new(w: &mut World, f: FighterId) -> Self {
        let arr = refs(w, f);
        Walk { arr, generation: w.fighter(f).buffs.generation, i: 0 }
    }

    /// The walk's buffer back to the pool.
    fn done(self, w: &mut World) {
        put_refs(w, self.arr);
    }

    fn next(&mut self, w: &World, f: FighterId) -> Option<BuffRef> {
        let bs = &w.fighter(f).buffs;
        if bs.generation == self.generation && bs.buffs.len() > self.arr.len() {
            let n = self.arr.len();
            self.arr.extend(bs.buffs[n..].iter().map(|x| BuffRef { fighter: f, serial: x.serial }));
        }
        let r = self.arr.get(self.i).copied()?;
        self.i += 1;
        Some(r)
    }
}

/// The list replaced by its live entries (`f.buffs = f.buffs.filter((b) => b.frames > 0)`).
fn filter_live(w: &mut World, f: FighterId) {
    let bs = &mut w.fighter_mut(f).buffs;
    bs.buffs.retain(|b| b.frames > 0.0);
    bs.generation = bs.generation.wrapping_add(1);
}

// ---- a buff's values

/// A buff actor's values: its class defaults under what its own graph has written (`instDef`), read a key at a
/// time; `base` none: a class no fighter of the match has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Def<'a> {
    pub base: Option<&'a Props>,
    pub own: Option<&'a Props>,
}

impl<'a> Def<'a> {
    /// A class's defaults alone (`buffDef`).
    pub fn of(p: Option<&'a Props>) -> Self {
        Def { base: p, own: None }
    }

    /// `d.k` (`{ ...d, ...own }[k]`).
    pub fn get(&self, k: &str) -> Option<&'a Value> {
        self.own.and_then(|o| o.get(k)).or_else(|| self.base.and_then(|d| d.get(k)))
    }

    /// `d` itself was found (`instDef(...) !== undefined`).
    pub fn some(&self) -> bool {
        self.base.is_some() || self.own.is_some()
    }

    /// A number (`d.k`, none for undefined, null or another kind).
    pub fn num(&self, k: &str) -> Option<Real> {
        self.get(k).and_then(Value::as_f64).map(crate::math::narrow)
    }

    /// `!!d.k`.
    pub fn flag(&self, k: &str) -> bool {
        truthy(self.get(k))
    }

    /// An object member (`d.k`).
    pub fn obj(&self, k: &str) -> Option<&'a Props> {
        self.get(k).and_then(Value::as_obj)
    }

    /// The whole record (`{ ...d, ...own }`).
    pub fn merged(&self) -> Option<Cow<'a, Props>> {
        match (self.base, self.own) {
            (b, None) => b.map(Cow::Borrowed),
            (b, Some(o)) => {
                let mut m = b.cloned().unwrap_or_default();
                for (k, v) in o {
                    m.insert(k.clone(), v.clone());
                }
                Some(Cow::Owned(m))
            }
        }
    }
}

/// JavaScript's truthiness of a data value (`undefined` for none).
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A number of a property bag.
fn pnum(p: Option<&Props>, k: &str) -> Option<Real> {
    p.and_then(|p| p.get(k)).and_then(Value::as_f64).map(crate::math::narrow)
}

/// `a || b` over two numbers.
fn or_num(a: Option<Real>, b: Option<Real>) -> Option<Real> {
    match a {
        Some(x) if x != 0.0 && !x.is_nan() => a,
        _ => b,
    }
}

/// The values of a buff of `owner`'s class `cls` with the entry's own (`instDef`), the entry given.
fn def_view<'a>(w: &'a World, owner: ActorRef, cls: Name, own: Option<&'a BuffOwn>) -> Def<'a> {
    Def { base: buff_def(w, owner, cls), own: own.map(|o| &o.values) }
}

/// `instDef(f, b)`: the live buff's values, read a key at a time.
pub fn inst_view(w: &World, b: BuffRef) -> Def<'_> {
    match buff(w, b) {
        Some(x) => def_view(w, ActorRef::Fighter(b.fighter), x.cls, x.own.as_ref()),
        None => Def::default(),
    }
}

/// `instDef`: a buff actor's values, its class defaults under what its own graph has written.
pub fn inst_def_of(w: &World, b: BuffRef) -> Option<Cow<'_, Props>> {
    inst_view(w, b).merged()
}

/// `setBuffValues`: a buff's graph writing its own variables. The graph's own
/// UpdatePlayerStatus / UpdateCurrentStates call, where it has one, is the caller's (`update_states`): a write alone
/// changes nothing on the fighter.
pub fn set_buff_values(w: &mut World, b: BuffRef, values: &Props) {
    let Some(x) = buff_mut(w, b) else { return };
    let own = x.own.get_or_insert_with(BuffOwn::default);
    for (k, v) in values {
        own.values.insert(k.clone(), v.clone());
    }
}

// ---- the class flags

/// `buffThruAtk`'s 'ground' | 'air' | 'rotation'.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuffThruAtkK {
    Ground,
    Air,
    Rotation,
}

/// `buffThruAtk`: a live buff whose class raises that ThruATK counter (BuffKind.thruAtk).
pub fn buff_thru_atk(w: &World, f: FighterId, k: BuffThruAtkK) -> bool {
    let i = match k {
        BuffThruAtkK::Ground => 0,
        BuffThruAtkK::Air => 1,
        BuffThruAtkK::Rotation => 2,
    };
    w.fighter(f)
        .buffs
        .buffs
        .iter()
        .any(|b| b.frames > 0.0 && kind_of(w, b.class).and_then(|e| e.thru_atk).is_some_and(|t| t[i]))
}

/// `buffBlockFastFall`: a live buff whose class sets BPI_SetBlockFastFall(true) in its
/// BeginPlay and (false) in its EndPlay.
pub fn buff_block_fast_fall(w: &World, f: FighterId) -> bool {
    w.fighter(f).buffs.buffs.iter().any(|b| b.frames > 0.0 && kind_of(w, b.class).is_some_and(|e| e.block_fast_fall))
}

/// `buffActiveAttack`: a live buff whose class holds an AddActiveAttack of its own.
pub fn buff_active_attack(w: &World, f: FighterId) -> bool {
    w.fighter(f).buffs.buffs.iter().any(|b| b.frames > 0.0 && kind_of(w, b.class).is_some_and(|e| e.active_attack))
}

/// `buffCollisionOff`: a live buff whose class turns the owner's whole collision off.
/// The registry entry's `actorCollisionOff` is a hook that answers true for such a class.
pub fn buff_collision_off(w: &World, f: FighterId) -> bool {
    for b in &w.fighter(f).buffs.buffs {
        if b.frames <= 0.0 {
            continue;
        }
        let Some(h) = kind_of(w, b.class).and_then(|e| e.hooks.actor_collision_off) else { continue };
        if h(w, f, BuffRef { fighter: f, serial: b.serial }) {
            return true;
        }
    }
    false
}

/// The class name without its `_C`.
fn bare(s: &str) -> &str {
    s.strip_suffix("_C").unwrap_or(s)
}

/// BuffParentActor.IsBuffOfClass (@0-266): a buff actor of class `buff` is of class `of` when `of` is that class
/// (EqualEqual_SoftClassReference @190) or one of its parents (ClassIsChildOf @152), the data's
/// [`mvs_data::BuffSupers`]. Both are class names as the data writes them (`Buff_BasketballPass_C`).
// A store without the parents (the one the trace runs read) leaves this the exact class.
pub fn is_buff_of_class(w: &World, buff: &str, of: &str) -> bool {
    buff == of || buff_parents(w, buff).iter().any(|p| p == of)
}

/// [`is_buff_of_class`] with both names taken with or without their `_C` (CheckHasBuff's readers:
/// `hasBuff` / `buffStacks` compare the names so).
fn is_buff_of_bare(w: &World, buff: &str, of: &str) -> bool {
    let of = bare(of);
    bare(buff) == of || buff_parents(w, buff).iter().any(|p| bare(p) == of)
}

/// A buff class's Blueprint parents, nearest first (none where the store has no BuffSupers entry).
fn buff_parents<'w>(w: &'w World, buff: &str) -> &'w [String] {
    w.data.buff_supers.get(buff).map_or(&[], Vec::as_slice)
}

/// `buffStacks`: BPI_CheckIfHasBuff's stacks (Comp_State_Manager CheckHasBuff):
/// CurrentStackAmount of the last buff actor of the class or a child of it ([`is_buff_of_class`] @757), not the
/// number of actors.
pub fn buff_stacks(w: &World, f: FighterId, cls: &str) -> Real {
    w.fighter(f)
        .buffs
        .buffs
        .iter()
        .rev()
        .find(|x| is_buff_of_bare(w, w.names.str(x.cls), cls))
        .map_or(0.0, |b| b.stacks)
}

/// `hasBuff`: BPI_CheckIfHasBuff's HasBuff (Comp_State_Manager CheckHasBuff @757-840): a
/// live buff actor of the class or a child of it ([`is_buff_of_class`]), whatever its CurrentStackAmount.
pub fn has_buff(w: &World, f: FighterId, cls: Name) -> bool {
    let of = w.names.str(cls);
    w.fighter(f).buffs.buffs.iter().any(|x| x.frames > 0.0 && is_buff_of_bare(w, w.names.str(x.cls), of))
}

// ---- the notify's buffs

/// The properties of a notify of `f`'s montages (or of a montage its second meshes play).
fn notify_p(w: &World, f: FighterId, n: NotifyRef) -> Option<&Props> {
    crate::fighter::anim::montages::any_notify_in(&w.data, w, f, n).map(|x| &x.p)
}

/// The interned name of a data string (a class or condition the data names).
fn data_name(w: &World, s: &str) -> Option<Name> {
    w.names.get(s)
}

/// `applyBuffNotify`: AnimNotify_ApplyBuff begin. BuffSelf: SpawnBuffActor on the owner
/// (after an optional Condition check); otherwise BuffAllAllies spawns it on every other fighter of the same team
/// (@999-2015), which the world does (`applyAllyBuffs`). With DestroyBuffsOnNotifyEnd the spawned actor is filed
/// under the notify (Comp_State_Manager AddNotifySpawnedBuffs) for the notify's end.
pub fn apply_buff_notify(w: &mut World, f: FighterId, n: NotifyRef) {
    let Some(p) = notify_p(w, f, n) else { return };
    let buff_self = match p.get("BuffSelf") {
        None | Some(Value::Null) => true,
        v => truthy(v),
    };
    if !buff_self {
        if truthy(p.get("BuffAllAllies")) && truthy(p.get("Buff")) {
            w.fighter_mut(f).requests.ally_buff_requests.push(n);
        }
        return;
    }
    let condition = p.get("Condition").and_then(Value::as_str).filter(|c| !c.is_empty() && *c != "None");
    let condition = condition.map(|c| data_name(w, c).unwrap_or(Name::NONE));
    let cls = p.get("Buff").and_then(Value::as_str).filter(|c| !c.is_empty()).map(|c| data_name(w, c));
    let duration = pnum(Some(p), "BuffDuration").unwrap_or(1.0);
    // Stacks goes to SpawnBuffActor's StackCount as it is (@396): the notify's default 0 starts the buff at 0 stacks.
    let stacks = pnum(Some(p), "Stacks").unwrap_or(0.0);
    let destroy = truthy(p.get("DestroyBuffsOnNotifyEnd"));
    if let Some(c) = condition
        && !cond(w, f, c)
    {
        return;
    }
    let Some(cls) = cls else { return };
    let Some(cls) = cls else {
        // A class no data of the match has: buffDef's warning, no actor.
        warn_once(w, name!("applyBuffNotify: a buff class the match has no data for"));
        return;
    };
    #[allow(clippy::cast_possible_truncation, reason = "a notify's Stacks is an integer")]
    let b = spawn_buff(w, f, cls, duration, Some(stacks as i32), None, true, None);
    if let Some(b) = b
        && destroy
        && let Some(x) = buff_mut(w, b)
    {
        x.notify = Some(n);
    }
}

/// `removeNotifyBuffs`: AnimNotify_ApplyBuff's Received_NotifyEnd with
/// DestroyBuffsOnNotifyEnd: Comp_State_Manager RemoveNotifySpawnedBuffs(notify, Stacks) (ubergraph 8324, 5047-5611):
/// every buff actor filed under this notify is destroyed when Stacks is 0, else loses that many stacks.
pub fn remove_notify_buffs(w: &mut World, f: FighterId, n: NotifyRef) {
    let stacks = notify_p(w, f, n).and_then(|p| pnum(Some(p), "Stacks")).unwrap_or(0.0);
    let mut any = false;
    let mut walk = Walk::new(w, f);
    while let Some(r) = walk.next(w, f) {
        let Some(b) = buff(w, r) else { continue };
        if b.notify != Some(n) || b.frames <= 0.0 {
            continue;
        }
        if stacks != 0.0 {
            let x = buff_mut(w, r).expect("the walked entry");
            x.stacks -= stacks;
            let (class, s) = (x.class, x.stacks);
            buff_status_update(w, f, class, s, false, false);
            if s > 0.0 {
                update_states(w, f); // RemoveStack @938-1009
                // the class's own RemoveStack
                let h = kind_of(w, class).and_then(|e| e.hooks.stacks);
                if !h.is_some_and(|h| h(w, f, r, false)) {
                    continue;
                }
            }
        }
        if let Some(x) = buff_mut(w, r) {
            x.frames = 0.0;
        }
        any = true;
    }
    walk.done(w);
    if any {
        tick_buffs(w, f, true);
    }
}

// ---- the duration decay

/// `addBuffDurationDecay`: AddBuffDurationDecay(BuffClassParam) @0-803: an entry: stacks + 1,
/// written only while the new count <= len(BuffDurationDecayLevels); none: timer = BuffDurationDecayTime, stacks 1.
fn add_buff_duration_decay(w: &mut World, f: FighterId, cls: Name, levels: Real, time: Real) {
    let list = &mut w.fighter_mut(f).moves.buff_decays;
    if let Some(e) = list.as_mut().and_then(|l| l.iter_mut().find(|x| x.cls == cls)) {
        let n = e.stacks + 1.0;
        if n <= levels {
            e.stacks = n;
        }
        return;
    }
    let ne = BuffDecay { cls, timer: time, stacks: 1.0 };
    match list {
        Some(l) => l.push(ne),
        None => *list = Some(vec![ne]),
    }
}

/// The length of a class's BuffDurationDecayLevels.
fn decay_levels(d: Def<'_>) -> Option<&[Value]> {
    d.get("BuffDurationDecayLevels").and_then(Value::as_arr)
}

/// `decayedBuffDuration`: GetDecayedBuffDuration @0-475: an entry: FMin(levels[stacks - 1],
/// the given duration); none: the given duration. Array_Get out of range gives 0.
fn decayed_buff_duration(w: &World, f: FighterId, cls: Name, d: Def, duration: Real) -> Real {
    let Some(e) = w.fighter(f).moves.buff_decays.as_ref().and_then(|l| l.iter().find(|x| x.cls == cls)) else {
        return duration;
    };
    let i = e.stacks - 1.0;
    let lv = if i >= 0.0 && i.fract() == 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a whole index >= 0")]
        decay_levels(d).and_then(|l| l.get(i as usize)).and_then(Value::as_f64).unwrap_or(0.0)
    } else {
        0.0
    };
    min(crate::math::narrow(lv), duration)
}

/// `tickBuffDurationDecay`: TickBuffDurationDecay @0-1412: timer - 1; at <= 0, stacks - 1
/// and the timer back to the class's BuffDurationDecayTime; the entry is kept only while stacks > 0.
fn tick_buff_duration_decay(w: &mut World, f: FighterId) {
    let Some(list) = w.fighter(f).moves.buff_decays.as_ref() else { return };
    let times: Vec<Real> = list
        .iter()
        .map(|e| pnum(buff_def(w, ActorRef::Fighter(f), e.cls), "BuffDurationDecayTime").unwrap_or(0.0))
        .collect();
    let x = w.fighter_mut(f);
    let list = x.moves.buff_decays.as_mut().expect("checked above");
    let mut i = 0;
    list.retain_mut(|e| {
        let mut t = e.timer - 1.0;
        let mut n = e.stacks;
        if t <= 0.0 {
            n -= 1.0;
            t = times[i];
        }
        i += 1;
        if n > 0.0 {
            e.timer = t;
            e.stacks = n;
            true
        } else {
            false
        }
    });
    if list.is_empty() {
        x.moves.buff_decays = None;
    }
}

/// `buffDecayTick`: Comp_State_Manager HandleBuffDurationDecays' loop (ubergraph @5028 ->
/// @6985 -> @979: Delay(1.0), TickBuffDurationDecay, the same Delay again): a tick every latentFrames(1.0) frames
/// from the pawn's BeginPlay (`decay_t0`), in the end-of-frame latent pass.
/// Unverified: a buff whose life is a Delay on a ticking actor ends in that actor's tick, before the decay; which
/// kind each buff's life is is not read.
pub fn buff_decay_tick(w: &mut World, f: FighterId) {
    let x = w.fighter(f);
    if x.moves.buff_decays.is_none() {
        return;
    }
    let n = crate::real(x.clock.tick) - x.moves.decay_t0.unwrap_or(0.0);
    if n > 0.0 && n % latent_frames(1.0) == 0.0 {
        tick_buff_duration_decay(w, f);
    }
}

/// `buffDecayReset`: World.reset: a new pawn's Comp_State_Manager (an empty map, its own loop
/// from this tick).
pub fn buff_decay_reset(w: &mut World, f: FighterId) {
    let x = w.fighter_mut(f);
    x.moves.buff_decays = None;
    x.moves.decay_t0 = if x.clock.tick != 0 { Some(crate::real(x.clock.tick)) } else { None };
}

/// `isEnlarge`: a class whose graph is Buff_Enlarge's (the class, or Buff_Arcade_Enlarge,
/// which changes only the defaults).
pub fn is_enlarge(cls: Name) -> bool {
    cls == name!("Buff_Enlarge_C") || cls == name!("Buff_Arcade_Enlarge_C")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_seconds_at_is_the_running_sum() {
        assert_eq!(time_seconds_at(-5), 0.0);
        let mut t: Real = 0.0;
        for tick in 0..20_000_000i32 {
            if tick < 1_000_000 || tick % 9973 == 0 {
                assert_eq!(time_seconds_at(tick).to_bits(), t.to_bits(), "tick {tick}");
            }
            t += DELTA_SECONDS;
        }
    }

    fn s(v: &str) -> Value {
        Value::Str(v.to_owned())
    }

    #[test]
    fn mod_type_reads_the_enumerator() {
        assert_eq!(mod_type(Some(&s("BuffModType::NewEnumerator3"))), 0.0);
        assert_eq!(mod_type(Some(&s("BuffModType::NewEnumerator2"))), 1.0);
        assert_eq!(mod_type(Some(&s("BuffModType::NewEnumerator1"))), 2.0);
        assert_eq!(mod_type(Some(&s("NewEnumerator0"))), 3.0);
        assert_eq!(mod_type(Some(&s("NewEnumerator10"))), 0.0);
        assert_eq!(mod_type(Some(&Value::Num(2.0))), 2.0);
        assert_eq!(mod_type(None), 0.0);
        assert_eq!(mod_type(Some(&s("DoNothing"))), 0.0);
    }

    #[test]
    fn normalize_adds_the_percent_changes() {
        assert_eq!(normalize_multiplier_floats(1.0, 1.4), 1.4);
        assert_eq!(normalize_multiplier_floats(1.4, 1.4), (((100.0 + size_pct(1.4)) + size_pct(1.4)) / 100.0));
        assert_eq!(normalize_multiplier_floats(0.0, 1.4), 0.0);
        assert_eq!(normalize_multiplier_floats(0.2, 0.2), 0.0);
    }

    #[test]
    fn per_stack_mod_by_type() {
        let add = s("NewEnumerator1");
        // Buff_Ice's SpeedMod 0.85 with SpeedModPerStack -0.03 (Add) at 3 stacks.
        assert_eq!(per_stack_mod(0.85, 0.85, -0.03, Some(&add), 3.0), (0.85 + (3.0 * -0.03)));
        assert_eq!(per_stack_mod(0.85, 0.85, -0.03, None, 3.0), 0.85);
    }

    #[test]
    fn a_stacking_damage_mod_scales_per_stack() {
        let mut taken = Props::new();
        taken.insert("DamageMod".into(), Value::Num(1.0));
        taken.insert("DamageModType".into(), s("NewEnumerator2"));
        let mut per = Props::new();
        per.insert("DamageMod".into(), Value::Num(0.05));
        per.insert("DamageModType".into(), s("NewEnumerator1"));
        let mut d = Props::new();
        d.insert("TakenDamageMods".into(), Value::Obj(taken));
        d.insert("TakenDamageModPerStack".into(), Value::Obj(per));
        d.insert("CanStack".into(), Value::Bool(true));
        // Buff_Weakened at 5 stacks: 1 + 5 x 0.05 = 1.25.
        let b = Def::of(Some(&d));
        let base = b.obj("TakenDamageMods").expect("set above");
        let v = pnum(Some(base), "DamageMod").unwrap_or(0.0) + (5.0 * 0.05);
        assert_eq!(v, 1.25);
    }

    #[test]
    fn dealt_mods_leave_an_unchanged_packet_borrowed() {
        let p = HitPacket { damage: Some(10.0), ..HitPacket::default() };
        let list: [u8; 0] = [];
        let out = dealt_mods_over(&list, |_| None, |_, _| true, &p);
        assert!(matches!(out, Cow::Borrowed(_)));
        // One Add of 2 to the damage and one Multiply of 1.5: pass 1 then pass 2.
        let mul = DamageMod {
            v: [None, None, None, Some(1.5), None, None, None],
            t: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            ..DamageMod::default()
        };
        let add = DamageMod {
            v: [None, None, None, Some(2.0), None, None, None],
            t: [0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0],
            ..DamageMod::default()
        };
        let list = [add, mul];
        let out = dealt_mods_over(&list, |m| Some(m.clone()), |_, _| true, &p);
        assert_eq!(out.damage, Some(15.0 + 2.0));
    }

    #[test]
    fn a_condition_reads_the_packet_borrowed_until_a_field_changed() {
        let p = HitPacket { damage: Some(10.0), ..HitPacket::default() };
        let add = DamageMod {
            v: [None, None, None, Some(2.0), None, None, None],
            t: [0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0],
            ..DamageMod::default()
        };
        let list = [add.clone(), add];
        let mut seen = Vec::new();
        let out = dealt_mods_over(
            &list,
            |m| Some(m.clone()),
            |_, view| {
                let v = view.packet();
                seen.push((std::ptr::eq(v, &p), v.damage));
                true
            },
            &p,
        );
        // Passes 1 and 2 see the packet itself (the Adds' sum is added behind pass 2); pass 3 sees the changed copy.
        assert_eq!(out.damage, Some(14.0));
        assert_eq!(seen.len(), 6);
        assert!(seen[..4].iter().all(|&(same, d)| same && d == Some(10.0)));
        assert!(seen[4..].iter().all(|&(same, d)| !same && d == Some(14.0)));
    }

    #[test]
    fn the_or_of_two_numbers() {
        assert_eq!(or_num(Some(0.0), None), None);
        assert_eq!(or_num(None, Some(0.0)), Some(0.0));
        assert_eq!(or_num(Some(4.0), Some(0.25)), Some(4.0));
        assert_eq!(or_num(Some(0.0), Some(0.25)), Some(0.25));
    }
}
