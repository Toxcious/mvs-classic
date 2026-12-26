//! The hits as they land: damage, knockback, hitstun, combo decay, the vacuums and the on-hit buffs,
//! Comp_HoldCharge and its notify, and pfgDoDamage's routing of a
//! spawned actor's hit on an actor that is no fighter.
//!
//! A fighter's hit box call is [`apply_hit`]; a spawned actor's on a fighter [`apply_projectile_hit`], over the
//! dealer's fields read once into a [`Dealer`].

use crate::Real;
use crate::actors::{ActorId, ActorRef, ItemId, ProjectileId};
use crate::combat::HitPacket;
use crate::combat::OnHitBuffRow;
use crate::combat::VacuumInfo;
use crate::combat::buffs as buff;
use crate::combat::decay::DecayHit;
use crate::combat::elem;
use crate::combat::hit as fh;
use crate::combat::packet::DataEnum;
use crate::combat::perks::PerkDealer;
use crate::consts as C;
use crate::events::{Event, NotifyRef, PopKind, SoundHit};
use crate::fighter::anim::OpenPose;
use crate::fighter::moves::V2;
use crate::fighter::{self, Fighter, FighterId};
use crate::math::ue;
use crate::math::{max, min, sign};
use crate::names::Name;
use crate::registry::ActorHooks;
use crate::registry::signals::{ActorBuffArg, ActorBuffSignal, BuffSignal, BuffSignalArg, CondSignal};
use crate::world::World;
use mvs_data::CharData;
use mvs_data::fighter::{ActorDef, Notify};
use mvs_data::value::{Props, Value};

mod dealers;
mod direct;
mod vacuum;
pub use dealers::*;
pub use direct::*;
pub use vacuum::*;

/// `DamageCall`: what pfgDoDamage has beside the dealer, the HitActor and the packet.
#[derive(Clone, Copy, Debug, Default)]
pub struct DamageCall<'a> {
    /// A HitBox component (false for a query dealer's pfgDoDamage(null, actor)).
    pub hit_box: bool,
    /// That component's name.
    pub comp: Option<Name>,
    /// IsClankParam (Handle Projectile Clank's reciprocal call).
    pub clank: bool,
    /// OnHitBuffsParam: the caller's own rows, which every read of pfgDoDamage takes. `None`: the handler's own
    /// (the victim-kind rule the routes have); `Some(&[])`: none.
    pub rows: Option<&'a [OnHitBuffRow]>,
}

// ---- the fighter's reads

/// The fighter's character data (its box tables, montages, components and CharDef).
pub(crate) fn char_data<'a>(w: &'a World, f: &Fighter) -> &'a CharData {
    &w.data.chars[w.names.str(f.ch)]
}

/// `meshWX`.
pub(crate) fn mesh_wx(f: &Fighter) -> Real {
    f.body.x + f.body.facing_dir * f.hit.mesh_x
}

/// `meshWY`.
pub(crate) fn mesh_wy(f: &Fighter) -> Real {
    f.body.y + f.hit.mesh_z
}

/// `inHitstun`.
pub(crate) fn in_hitstun(f: &Fighter) -> bool {
    f.hit.hitstun > 0.0
        || (f.hit.hitpause > 0.0 && f.hit.launch.is_some() && !f.hit.free_launch)
        || f.moves.pull.is_some()
        || f.buffs.buff_stunned
}

/// `invulnerable`.
pub(crate) fn invulnerable(f: &Fighter) -> bool {
    f.invuln.invuln_count > 0
}

/// `weight`: a buff's set weight, else Comp_Actor_Damage's Weight of the pawn's data, of the base's, else KB_WEIGHT.
pub(crate) fn weight(w: &World, f: &Fighter) -> Real {
    if let Some(v) = f.body.weight_set {
        return v;
    }
    let cs = &char_data(w, f).fighter.components;
    let of = |c: Option<&mvs_data::fighter::Component>| {
        c.and_then(|c| c.p.as_obj()).and_then(|p| p.get("Weight")).and_then(Value::as_f64)
    };
    crate::math::narrow(
        of(cs.pawn.get("Comp_Actor_Damage_GEN_VARIABLE"))
            .or_else(|| of(cs.base.get("Comp_Actor_Damage_GEN_VARIABLE")))
            .unwrap_or(f64::from(C::KB_WEIGHT)),
    )
}

/// `pendingLaunch`: a launch not yet given its DI.
fn pending_launch(f: &Fighter) -> Option<(Real, Real)> {
    f.hit.launch.as_ref().filter(|l| !l.di).map(|l| (l.vx, l.vy))
}

/// `World.all[n]`: the pawns, else the players, by place (read anew each turn, as a `for of` does).
pub(crate) fn fighter_at(w: &World, n: usize) -> Option<FighterId> {
    w.pawns.as_ref().unwrap_or(&w.players).get(n).copied()
}

/// The notify a `NotifyRef` names: in the fighter's own montages, else (a copy's montage) in another character's.
pub(crate) fn notify_of<'a>(w: &'a World, f: FighterId, n: NotifyRef) -> Option<&'a Notify> {
    let m = w.names.str(n.montage);
    let own = char_data(w, w.fighter(f));
    let pick = |d: &'a CharData| d.fighter.montages.get(m).and_then(|m| m.notifies.get(n.index as usize));
    pick(own).or_else(|| w.data.chars.values().find_map(|d| pick(d)))
}

/// [`hitframe_packet`] into `out`, its lists' buffers reused.
pub(crate) fn hitframe_packet_into(w: &World, f: FighterId, n: NotifyRef, out: &mut HitPacket) {
    match notify_of(w, f, n) {
        Some(nt) => out.read_props(&w.names, &nt.p, Some(n)),
        None => *out = HitPacket { from: Some(n), ..HitPacket::default() },
    }
}

/// The packet of a Hitframe notify (its properties, typed).
pub(crate) fn hitframe_packet(w: &World, f: FighterId, n: NotifyRef) -> HitPacket {
    match notify_of(w, f, n) {
        Some(nt) => HitPacket::from_props(&w.names, &nt.p, Some(n)),
        None => HitPacket { from: Some(n), ..HitPacket::default() },
    }
}

/// `actorDef(own, cls)`: the class's data in the owner's character, then in the match's other
/// fighters', the stage's and the items'.
pub(crate) fn class_def(w: &World, own: Option<FighterId>, cls: Name) -> Option<&ActorDef> {
    let c = w.names.str(cls);
    if let Some(a) = own.and_then(|o| char_data(w, w.fighter(o)).fighter.actors.as_ref()?.get(c)) {
        return Some(a);
    }
    for (_, f) in w.fighters.iter() {
        if let Some(a) = char_data(w, f).fighter.actors.as_ref().and_then(|m| m.get(c)) {
            return Some(a);
        }
    }
    if let Some(a) = w.data.stage.actors.as_ref().and_then(|m| m.get(c)) {
        return Some(a);
    }
    w.data.items.as_ref().and_then(|i| i.actors.get(c))
}

pub(crate) fn obj<'a>(p: &'a Props, k: &str) -> Option<&'a Props> {
    p.get(k).and_then(Value::as_obj)
}

pub(crate) fn truthy(p: &Props, k: &str) -> bool {
    match p.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

/// An enum member as a plain number reads it (`AttackDecayType ?? 0`). Unverified: a member the data holds by
/// name (no ported packet does) is taken as -1, no decay type.
fn enum_int(e: Option<DataEnum>) -> i32 {
    match e {
        None => 0,
        Some(DataEnum::Value(v)) => v,
        Some(DataEnum::Name(_)) => -1,
    }
}

fn enum_real(e: Option<DataEnum>) -> Option<Real> {
    match e {
        None => None,
        Some(DataEnum::Value(v)) => Some(crate::real(v)),
        Some(DataEnum::Name(_)) => Some(Real::NAN),
    }
}

// ---- Comp_HoldCharge
//
// Comp_HoldCharge and AnimNotify_HoldChargeSet, shared classes: the component of any pawn whose data carries it
// (ChargePack {0: 0.6}), its state on the fighter, its functions, the timer and the notify. StartHoldCharge
// @447-1500, EndHoldCHarge (elapsed / ChargeMultiplier @105), UpdateChargeValues @1996-2486, GetCHargeValue,
// UseCharge, ClearCharges, BeginPlay @1543, TimerEvent @1885-1991; the delegates HoldChargeReachedMax /
// HoldChargeEnd / HoldChargeUsed go to the handlers the owner's pawn binds (Pawn_C023A @1150-1278; Arya's pawn binds
// none).
// Unverified: the hold timer. K2_SetTimerDelegate's timer is pending in the frame it is set and made active in that
// frame's timer pass (FTimerManager::Tick: InternalTime += dt, the active heap, then the pending set with ExpireTime =
// InternalTime + Rate); it fires in the pass where InternalTime > ExpireTime (timer_ticks), and
// K2_GetTimerElapsedTimeHandle is InternalTime - (ExpireTime - Rate): 0 while pending, then the passes since its
// start x DeltaSeconds. The stock FTimerManager read, as the port's other timers take it.
// Not ported: OnOwnerEndPlay's ClearCharges (the pawn's end: nothing reads it after).

const HOLD_COMP: &str = "Comp_HoldCharge_GEN_VARIABLE";

pub use crate::fighter::control::HoldCharge;

/// `HoldChargeHandlers`: the pawn's handlers of the component's three delegates,
/// HoldChargeReachedMax, HoldChargeEnd and HoldChargeUsed, bound at the pawn's BeginPlay (Pawn_C023A @1150-1278; Arya's
/// pawn binds none).
#[derive(Clone, Copy, Debug, Default)]
pub struct HoldChargeHandlers {
    pub reached_max: Option<HoldChargeFn>,
    pub ended: Option<HoldChargeFn>,
    pub used: Option<HoldChargeFn>,
}

/// A handler of one of Comp_HoldCharge's delegates: the owner.
pub type HoldChargeFn = fn(&mut World, FighterId);

/// `bindHoldCharge`: a character's handlers, entered in its `CharHooks` (a table by
/// character key: the fighter's own character answers, so under Arya's Disguise of Gizmo her pawn's, none). Entered
/// twice is a bug of the registry.
pub fn bind_hold_charge(h: &mut crate::registry::char_hooks::CharHooks, handlers: HoldChargeHandlers) {
    assert!(h.hold_charge.is_none(), "hold charge handlers entered twice");
    h.hold_charge = Some(handlers);
}

/// The fighter's character's handler of one delegate.
fn hold_charge_handler(
    w: &World,
    f: FighterId,
    pick: fn(&HoldChargeHandlers) -> Option<HoldChargeFn>,
) -> Option<HoldChargeFn> {
    w.fighter(f).hooks.char.hold_charge.as_ref().and_then(pick)
}

/// HoldChargeReachedMax (TimerEvent @1900).
fn reached_max(w: &mut World, f: FighterId) {
    if let Some(h) = hold_charge_handler(w, f, |h| h.reached_max) {
        h(w, f);
    }
}

/// `holdChargeBeginPlay`: ReceiveBeginPlay @1543 of a new pawn (the World's match
/// reset): ChargePackDefaults = ChargePack (the class data), then every pack 0 @30-442. A pawn whose data has no
/// component has none.
pub fn hold_charge_begin_play(w: &mut World, f: FighterId) {
    let h = {
        let fr = w.fighter(f);
        let p = char_data(w, fr).fighter.components.pawn.get(HOLD_COMP).and_then(|c| c.p.as_obj());
        p.map(|p| {
            let rows = p.get("ChargePack").and_then(Value::as_arr).unwrap_or(&[]);
            let key = |r: &Value| match r.as_obj().and_then(|r| r.get("Key")) {
                Some(Value::Num(n)) => crate::math::dbl::to_int32(*n),
                Some(Value::Str(s)) => s.trim().parse::<f64>().map(crate::math::dbl::to_int32).unwrap_or(0),
                _ => 0,
            };
            let val = |r: &Value| {
                r.as_obj().and_then(|r| r.get("Value")).and_then(Value::as_f64).unwrap_or(f64::from(Real::NAN))
            };
            HoldCharge {
                keys: rows.iter().map(key).collect(),
                defaults: rows.iter().map(|r| crate::math::narrow(val(r))).collect(),
                pack: rows.iter().map(|_| 0.0).collect(),
                multiplier: crate::math::narrow(p.get("ChargeMultiplier").and_then(Value::as_f64).unwrap_or(1.0)),
                ..HoldCharge::default()
            }
        })
    };
    w.fighter_mut(f).charge.hold_charge = h;
}

/// `setHoldChargeMultiplier`: MulticastSetChargeMultiplier @2492, from
/// Comp_State_Manager ApplyChargeBuffs @781: the field only. A running timer keeps its length.
pub fn set_hold_charge_multiplier(w: &mut World, f: FighterId, m: Real) {
    if let Some(h) = &mut w.fighter_mut(f).charge.hold_charge {
        h.multiplier = m;
    }
}

/// TimerEvent @1885 -> TimerEventMulticast @1991: the timer cleared @1955, AtMaxCharge = true @1975; the caller then
/// broadcasts HoldChargeReachedMax @1900 ([`reached_max`]).
fn timer_event(h: &mut HoldCharge) {
    h.timer = 0.0;
    h.at_max = true;
}

fn charge_index(h: &HoldCharge, n: i32) -> Option<usize> {
    h.keys.iter().position(|&k| k == n)
}

/// UpdateChargeValues(Charge, TimeCharged, ClearCharge) @1996-2486. True: HoldChargeUsed @2467 is owed (the caller
/// broadcasts it).
fn update_charge_values(h: &mut HoldCharge, n: i32, t: Real, clear: bool) -> bool {
    h.last_hold = crate::real(n);
    if let Some(i) = charge_index(h, n) {
        // SelectFloat(0, FMin(Pack + T, Default))
        h.pack[i] = if clear { 0.0 } else { min(h.pack[i] + t, h.defaults[i]) };
        if !clear {
            return false;
        }
    }
    h.at_max = false; // @2456
    true // HoldChargeUsed @2467
}

/// HoldChargeUsed @2467.
fn used(w: &mut World, f: FighterId) {
    if let Some(h) = hold_charge_handler(w, f, |h| h.used) {
        h(w, f);
    }
}

fn charge_value(h: &HoldCharge, n: i32) -> GetChargeValueOut {
    match charge_index(h, n) {
        None => GetChargeValueOut { pct: 0.0, has: false },
        Some(i) => GetChargeValueOut { pct: (min(h.pack[i], h.defaults[i]) / h.defaults[i]), has: true },
    }
}

/// `startHoldCharge`: StartHoldCharge(Charge) @447-1500, only for a key of both maps.
pub fn start_hold_charge(w: &mut World, f: FighterId, n: i32) {
    let Some(h) = &mut w.fighter_mut(f).charge.hold_charge else { return };
    let Some(i) = charge_index(h, n) else { return };
    let left = h.defaults[i] - h.pack[i];
    if left <= 0.0 {
        timer_event(h); // @851-865
        return reached_max(w, f);
    }
    let rate = left * h.multiplier;
    if rate == 0.0 {
        timer_event(h); // @1110-1158: TimerEventMulticast, the same path
        return reached_max(w, f);
    }
    h.timer = -1.0; // K2_SetTimerDelegate(TimerEvent, rate, false) @1416: pending until the frame's timer pass
    h.timer_ticks = fh::timer_ticks(Some(rate));
}

/// `endHoldCharge`: EndHoldCHarge(Charge): the elapsed time of a live timer /
/// ChargeMultiplier, else the charge's default.
pub fn end_hold_charge(w: &mut World, f: FighterId, n: i32) {
    let Some(h) = &mut w.fighter_mut(f).charge.hold_charge else { return };
    let t = if h.timer != 0.0 {
        let passes = if h.timer < 0.0 { 0.0 } else { h.timer_ticks - h.timer }; // K2_GetTimerElapsedTimeHandle
        let t = (passes * C::DELTA_SECONDS) / h.multiplier;
        h.timer = 0.0; // K2_ClearAndInvalidateTimerHandle @178
        t
    } else {
        charge_index(h, n).map_or(0.0, |i| h.defaults[i]) // Map_Find(ChargePackDefaults) @250-319
    };
    if update_charge_values(h, n, t, false) {
        used(w, f);
    }
    // EndChargeMulticast -> HoldChargeEnd @2520
    if let Some(h) = hold_charge_handler(w, f, |h| h.ended) {
        h(w, f);
    }
}

/// `getChargeValue`: ChargePercent = FMin(Pack, Default) / Default and HasCharge;
/// (0, false) without the component or the key.
pub fn get_charge_value(w: &World, f: FighterId, n: i32) -> GetChargeValueOut {
    match &w.fighter(f).charge.hold_charge {
        Some(h) => charge_value(h, n),
        None => GetChargeValueOut { pct: 0.0, has: false },
    }
}

/// `useCharge`: with HasCharge, UpdateChargeValues(Charge, ChargePercent, true).
pub fn use_charge(w: &mut World, f: FighterId, n: i32) {
    let Some(h) = &mut w.fighter_mut(f).charge.hold_charge else { return };
    let v = charge_value(h, n);
    if v.has && update_charge_values(h, n, v.pct, true) {
        used(w, f);
    }
}

/// `clearCharges`: AtMaxCharge = false, every pack 0 (the timer stays).
pub fn clear_charges(w: &mut World, f: FighterId) {
    if let Some(h) = &mut w.fighter_mut(f).charge.hold_charge {
        h.at_max = false;
        h.pack.iter_mut().for_each(|p| *p = 0.0);
    }
}

/// `holdChargeTimer`: the timer, in the frame's timer pass.
pub fn hold_charge_timer(w: &mut World, f: FighterId) {
    let Some(h) = &mut w.fighter_mut(f).charge.hold_charge else { return };
    if h.timer == 0.0 {
        return;
    }
    if h.timer < 0.0 {
        h.timer = h.timer_ticks; // made active: fires after timer_ticks passes from here
        return;
    }
    h.timer -= 1.0;
    if h.timer == 0.0 {
        timer_event(h);
        reached_max(w, f);
    }
}

/// AnimNotify_HoldChargeSet's ChargeNumber (the notify's, default 0).
fn charge_number(w: &World, f: FighterId, n: NotifyRef) -> i32 {
    notify_of(w, f, n)
        .and_then(|nt| nt.p.get("ChargeNumber"))
        .and_then(Value::as_f64)
        .map_or(0, crate::math::dbl::to_int32)
}

// A package can spend a saved slot at the start of a window instead of
// charging for its duration. The end of that window must never refill it.
#[cfg(feature = "custom-fighters")]
fn spend_limits(w: &World, f: FighterId, n: NotifyRef) -> Option<(Real, Real)> {
    let spend = notify_of(w, f, n)?.p.get("Spend")?.as_obj()?;
    let read = |key: &str| spend.get(key).and_then(Value::as_f64).map(crate::math::narrow);
    Some((read("Damage")?, read("KnockBack")?))
}

#[cfg(feature = "custom-fighters")]
fn spend_charge(c: &mut fighter::ChargeAttack, slot: i32, damage: Real, knockback: Real) -> bool {
    let Some(h) = &mut c.hold_charge else { return false };
    let saved = charge_value(h, slot);
    if !saved.has {
        return false;
    }
    // The timer can reach full before the hold ends and banks the time.
    let amount = if h.at_max { 1. } else { saved.pct };
    if amount > 0. && amount > c.charge_pct {
        c.charge_pct = amount;
        c.charge_dmg_mult = 1. + (damage - 1.) * amount;
        c.charge_mult = 1. + (knockback - 1.) * amount;
    }
    update_charge_values(h, slot, saved.pct, true)
}

fn hold_charge_set_begin(w: &mut World, f: FighterId, n: NotifyRef, _idx: i32) {
    let c = charge_number(w, f, n);
    #[cfg(feature = "custom-fighters")]
    if let Some((damage, knockback)) = spend_limits(w, f, n) {
        if spend_charge(&mut w.fighter_mut(f).charge, c, damage, knockback) {
            used(w, f);
        }
        return;
    }
    start_hold_charge(w, f, c);
}

fn hold_charge_set_end(w: &mut World, f: FighterId, n: NotifyRef, _idx: i32) {
    #[cfg(feature = "custom-fighters")]
    if spend_limits(w, f, n).is_some() {
        return;
    }
    let c = charge_number(w, f, n);
    end_hold_charge(w, f, c);
}

/// AnimNotify_HoldChargeSet: StartHoldCharge(ChargeNumber) at Begin, EndHoldCHarge(ChargeNumber) at End, on
/// MeshComp.GetOwner()'s Comp_HoldCharge. An owner without the component does nothing (the IsValid @191-220).
pub fn register(r: &mut crate::registry::Registry) -> Result<(), crate::registry::RegistryError> {
    r.notifies.enter(
        "AnimNotify_HoldChargeSet_C",
        crate::registry::NotifyHandler {
            begin: Some(hold_charge_set_begin),
            end: Some(hold_charge_set_end),
            ..Default::default()
        },
    )
}

// ---- a spawned dealer's fields

/// The fields of a spawned dealer a hit reads, taken once at the call (one record for every kind).
#[derive(Clone, Copy, Debug)]
pub struct Dealer {
    /// The actor; `None` for a dealer no list holds (a `PerkDealer`, a literal dealer).
    pub a: Option<ActorRef>,
    pub cls: Name,
    /// GetOwner: the team, the hit buffs, the attack decay, the owner hit pause.
    pub owner: Option<FighterId>,
    pub lookup_fighter: Option<FighterId>,
    /// GetInstigator of a Projectile (its override, else the owner); `None` for every other kind.
    pub inst: Option<FighterId>,
    pub x: Real,
    pub y: Real,
    pub vx: Real,
    pub vy: Real,
    pub facing: Real,
    /// A Projectile's `yawX`.
    pub yaw_x: Option<Real>,
    /// The velocity pfgDoDamage reads (`hitVelocity`) of a Projectile or an Item.
    pub hit_velocity: Option<[Real; 2]>,
    pub is_item: bool,
    /// The dealer carries a buff list (`elem`).
    pub has_elem: bool,
    /// It holds charge values (`charge`).
    pub charged: bool,
    pub attack_id: i32,
    pub dead: bool,
    pub age: i32,
    pub has_hit_a_fighter: bool,
}

/// The buff classes whose actor deals a hit, with the class data a dealer reads none of (`DestroyedOnHit`, ...).
// Unverified: Buff_Perk_WonderWoman_FastFallSlam_C (`chars::wonder_woman::perks`) and Buff_ConfettiExplosionCount_C
// (`chars::harley::actors`) are entered ahead of their ports; their data's dealer keys are checked by those ports.
// Buff_Arrested_C (`chars::velma::police`) reads none of its class data (`dealer.p` is `instDef`).
fn buff_actor_dealer(cls: Name) -> bool {
    cls == crate::name!("Buff_DelayKnockUp_C")
        || cls == crate::name!("Buff_BasketballPass_C")
        || cls == crate::name!("Buff_IgnitedBasketballPass_C")
        || cls == crate::name!("Buff_C021_EarthSmashVictim_C")
        || cls == crate::combat::electric::ELECTRIC
        || cls == crate::combat::electric::LOW_ELECTRIC
        || cls == crate::name!("Buff_Perk_WonderWoman_FastFallSlam_C")
        || cls == crate::name!("Buff_ConfettiExplosionCount_C")
        || cls == crate::name!("Buff_Arrested_C")
}

/// The dealer fields of `a` (a Projectile or an Item; another kind is not ported here).
pub fn dealer(w: &World, a: ActorRef) -> Dealer {
    match a {
        ActorRef::Projectile(id) => {
            let p = w.actors.projectiles.get(id).expect("a live projectile");
            let inst = match p.inst_override {
                crate::actors::projectile::OwnerOverride::Unset => p.owner,
                crate::actors::projectile::OwnerOverride::None => None,
                crate::actors::projectile::OwnerOverride::Fighter(f) => Some(f),
            };
            let hv = {
                let (hx, hy) = crate::actors::projectile::hit_velocity(p);
                [hx, hy]
            };
            let side = p.spawn_side.unwrap_or(p.facing);
            Dealer {
                a: Some(a),
                cls: p.cls,
                owner: p.owner,
                lookup_fighter: p.lookup_fighter,
                inst,
                x: p.x,
                y: p.y,
                vx: p.vx,
                vy: p.vy,
                facing: p.facing,
                yaw_x: Some(if matches!(p.ext, crate::actors::projectile::ProjectileExt::Bomb(_)) {
                    p.facing // C017_Bomb_C overrides yawX
                } else if matches!(p.ext, crate::actors::projectile::ProjectileExt::GunShot(_)) {
                    -1.0 // C023B_SpawnedGunShot_C overrides yawX
                } else if matches!(
                    p.ext,
                    crate::actors::projectile::ProjectileExt::MeeseeksSummon(_)
                        | crate::actors::projectile::ProjectileExt::MeeseeksRun(_)
                        | crate::actors::projectile::ProjectileExt::Popcorn(_) // -1 while hidden
                ) {
                    crate::actors::projectile::yaw_x(p)
                } else if p.rot_x != 0.0 && !p.rot_x.is_nan() {
                    p.rot_x
                } else {
                    side
                }),
                hit_velocity: Some(hv),
                is_item: false,
                has_elem: p.elem.is_some(),
                charged: p.charge.is_some(),
                attack_id: p.attack_id,
                dead: p.dead,
                age: p.age,
                has_hit_a_fighter: p.has_hit_a_fighter,
            }
        }
        ActorRef::Item(id) => {
            let it = w.actors.items.get(id).expect("a live item");
            Dealer {
                a: Some(a),
                cls: it.cls,
                owner: it.owner,
                lookup_fighter: it.lookup_fighter,
                inst: None,
                x: it.x,
                y: it.y,
                vx: it.vx,
                vy: it.vy,
                facing: it.facing,
                yaw_x: None,
                hit_velocity: Some({
                    let v = it.hit_velocity();
                    [v.x, v.y]
                }),
                is_item: true,
                has_elem: it.elem.is_some(),
                charged: it.charge.is_some(),
                attack_id: it.attack_id,
                dead: it.dead,
                age: it.age,
                has_hit_a_fighter: it.has_hit_a_fighter,
            }
        }
        ActorRef::Actor(id) => {
            use crate::actors::world_actor::WorldActorState;
            let x = w.actors.actors.get(id).expect("a live world actor");
            // Its place, facing and AttackID by class: a shockwave's and a laser damage actor's own, a flight actor's the
            // owner's (attached).
            let (px, py, pfacing, pattack) = match &x.state {
                WorldActorState::ScriptedBody(s) => (s.x, s.y, s.facing, s.attack_id),
                WorldActorState::Shockwave(sw) => (sw.x, sw.y, sw.facing, sw.attack_id),
                WorldActorState::FlightActor(fl) => (
                    w.fighter(x.owner).body.x,
                    crate::fighter::actor_y(w, x.owner),
                    crate::fighter::facing(w, x.owner),
                    fl.attack_id,
                ),
                WorldActorState::GrabHit(g) => (
                    w.fighter(x.owner).body.x,
                    crate::fighter::actor_y(w, x.owner),
                    crate::fighter::facing(w, x.owner),
                    g.attack_id,
                ),
                WorldActorState::LaserDamage(d) => (d.x, d.y, d.facing, d.attack_id),
                WorldActorState::DisguiseShock(s) => (s.x, s.y, s.facing, s.attack_id),
                WorldActorState::ForceField(_) | WorldActorState::PerkForceField(_) => {
                    crate::chars::black_adam::field::dealer_parts(&x.state).expect("a force field")
                }
                WorldActorState::Bolt(s) => (s.x, s.y, s.facing, s.attack_id),
                WorldActorState::HarleyBomb(b) => crate::chars::harley::bomb::dealer_parts(w, x, b),
                WorldActorState::JackBox(j) => crate::chars::harley::actors::dealer_parts(w, x, j),
                WorldActorState::CannonBurst(b) => (b.x, b.y, b.facing, b.attack_id),
                WorldActorState::AntenaBolts(s) => crate::chars::iron_giant::actor_state::antena_dealer_parts(w, x, s),
                WorldActorState::StompWave(s) => crate::chars::iron_giant::actor_state::stomp_dealer_parts(w, x, s),
                WorldActorState::DownThruster(s) => {
                    crate::chars::iron_giant::actor_state::thruster_dealer_parts(w, x, s)
                }
                WorldActorState::TurretBomb(s) => crate::chars::iron_giant::turret_actors::bomb_dealer_parts(w, x, s),
                WorldActorState::Dogpile(s) => crate::chars::taz::dogpile::dealer_parts(w, x, s),
                WorldActorState::ShockwaveHitBox(s) => crate::chars::garnet::shockwave::dealer_parts(w, x, s),
                WorldActorState::ElectricZone(s) => crate::chars::garnet::zone::dealer_parts(w, x, s),
                WorldActorState::AirFlap(s) => crate::chars::rick::air_flap::dealer_parts(w, x, s),
                WorldActorState::PolymorphGrenade(s) => crate::chars::rick::grenade::dealer_parts(w, x, s),
                WorldActorState::PortalActor(s) => crate::chars::rick::portal::dealer_parts(w, x, s),
                WorldActorState::HighFiveShockwave(s) => crate::chars::finn::high_five::dealer_parts(w, x, s),
                WorldActorState::GemBoostBlast(s) => crate::chars::finn::perks::dealer_parts(w, x, s),
                WorldActorState::FinnShockwave(s) => crate::chars::finn::shockwave::dealer_parts(w, x, s),
                WorldActorState::Beam(s) => crate::chars::velma::beam::dealer_parts(w, x, s),
                WorldActorState::VelmaCarryRun(s) => crate::chars::velma::carry::dealer_parts(w, x, s),
                WorldActorState::Ray(s) => crate::chars::marvin::ray::dealer_parts(w, x, s),
                WorldActorState::RocketExplosion(s) => crate::chars::marvin::ufo::rocket_dealer_parts(w, x, s),
                WorldActorState::AllySaw(s) => crate::chars::stripe::saw::dealer_parts(w, x, s),
                WorldActorState::Stretch(s) => crate::chars::jake::stretch::dealer_parts(w, x, s),
                WorldActorState::JakeHouse(s) => crate::chars::jake::house::dealer_parts(w, x, s),
                WorldActorState::JakeHorse(s) => crate::chars::jake::horse::dealer_parts(w, x, s),
                WorldActorState::SpitHitBox(s) => crate::chars::jake::spit::dealer_parts(w, x, s),
                WorldActorState::JakeSpitAllyHitBox(s) => crate::chars::jake::ally_spit::dealer_parts(w, x, s),
                WorldActorState::JerryActor(s) => crate::chars::tom_and_jerry::jerry::dealer_parts(w, x, s),
                WorldActorState::MouseTrap(s) => crate::chars::tom_and_jerry::trap::dealer_parts(w, x, s),
                WorldActorState::BananaGuard(s) => crate::items::banana_guard::dealer_parts(w, x, s),
                _ => crate::unported!("hits: a dealer of this World.actors class", w, a),
            };
            // A DealerActor: no velocity of its own (vx = vy = 0, no hitVelocity), no yaw; Jerry's actor has a
            // ProjectileMovement of its own (`DealerActor.hitVelocity`: `jerry::dealer_motion`).
            let (pvx, pvy, phv) = match &x.state {
                WorldActorState::JerryActor(s) => crate::chars::tom_and_jerry::jerry::dealer_motion(w, x, s),
                #[cfg(feature = "custom-fighters")]
                WorldActorState::ScriptedBody(s) if s.strike.is_some() => {
                    crate::package::full::strike::dealer_motion(s)
                }
                _ => (0.0, 0.0, None),
            };
            // Unverified: HasHitAFighter is kept on a projectile or an item alone. A flight actor's two packets set
            // HitOnlyOneFighter, but the actor deals one packet and is destroyed (nothing reads the flag again), and
            // the laser damage actor tracks its victims in its own set.
            Dealer {
                a: Some(a),
                cls: x.cls,
                owner: Some(x.owner),
                lookup_fighter: None,
                inst: None,
                x: px,
                y: py,
                vx: pvx,
                vy: pvy,
                facing: pfacing,
                yaw_x: None,
                hit_velocity: phv,
                is_item: false,
                has_elem: x.elem.is_some(),
                charged: x.charge.is_some(),
                attack_id: pattack,
                dead: x.dead,
                age: 0,
                has_hit_a_fighter: false,
            }
        }
        ActorRef::Buff(b) => {
            // A buff actor's own Comp_Pawn_HitBoxHandler (DealerActor.buffActor): at its owner (the victim's x,
            // actorY), no velocity, yaw or charge, no buff list; credited to the class's Instigator.
            let x = crate::combat::buffs::buff(w, b).expect("a live buff");
            // The class data a dealer reads (`pr.p`: DestroyOnBlocked, ApplyHitPauseToOwner, ...) is none: the
            // buff-actor dealers ported (`buff_actor_dealer`: Buff_DelayKnockUp, Buff_BasketballPass,
            // Buff_IgnitedBasketballPass, Buff_C021_EarthSmashVictim, Buff_Damage_Electric and its child
            // Buff_Low_Damage_Electric) have none of them.
            if !buff_actor_dealer(x.cls) {
                crate::unported!("hits: a dealer of this buff actor class", w, a);
            }
            let attack_id = crate::combat::buffs::inst_view(w, b)
                .obj("HitBoxDamage")
                .and_then(|h| h.get("AttackID"))
                .and_then(Value::as_f64)
                .map_or(0, crate::math::dbl::to_int32);
            Dealer {
                a: Some(a),
                cls: x.cls,
                owner: x.ext.actor_owner(),
                lookup_fighter: None,
                inst: None,
                x: w.fighter(b.fighter).body.x,
                y: crate::fighter::actor_y(w, b.fighter),
                vx: 0.0,
                vy: 0.0,
                facing: 1.0,
                yaw_x: None,
                hit_velocity: None,
                is_item: false,
                has_elem: false,
                charged: false,
                attack_id,
                dead: false,
                age: 0,
                has_hit_a_fighter: false,
            }
        }
        ActorRef::Marker(_) | ActorRef::Mortar(_) => crate::chars::morty::actors::dealer(w, a),
        _ => crate::unported!("hits: a dealer of a typed list", w, a),
    }
}

impl Dealer {
    /// The class data (`pr.p`, the actor CDO, and its components).
    fn def<'a>(&self, w: &'a World) -> Option<&'a ActorDef> {
        class_def(w, self.owner.or(self.lookup_fighter), self.cls)
    }

    /// `pr.p`: a projectile's own instance variables where a graph wrote them (`setInstanceVars`), else the class's.
    fn p<'a>(&self, w: &'a World) -> Option<&'a Props> {
        if let Some(ActorRef::Projectile(id)) = self.a
            && let Some(pr) = w.actors.projectiles.get(id)
        {
            return Some(crate::actors::projectile::class_p(w, pr));
        }
        self.def(w).map(|d| &d.p)
    }

    pub(crate) fn flag(&self, w: &World, k: &str) -> bool {
        self.p(w).is_some_and(|p| truthy(p, k))
    }

    /// The class's `On Hit Buffs`.OnHitBuffs rows, or an item's own where its graph wrote them.
    pub fn buffs(&self, w: &World) -> Vec<OnHitBuffRow> {
        if let Some(ActorRef::Item(id)) = self.a
            && let Some(rows) = crate::actors::item::item_own_rows(w, id)
        {
            return rows;
        }
        let rows = self.p(w).and_then(|p| obj(p, "On Hit Buffs")).and_then(|o| o.get("OnHitBuffs"));
        rows.map_or_else(Vec::new, |r| OnHitBuffRow::rows(&w.names, Some(r)))
    }

    /// One of [`Dealer::buffs`] meets `f`; a class's rows are read without a list (an item's own rows are one).
    pub fn any_buff_row(&self, w: &World, f: impl Fn(&OnHitBuffRow) -> bool) -> bool {
        if let Some(ActorRef::Item(id)) = self.a
            && let Some(rows) = crate::actors::item::item_own_rows(w, id)
        {
            return rows.iter().any(f);
        }
        let rows = self.p(w).and_then(|p| obj(p, "On Hit Buffs")).and_then(|o| o.get("OnHitBuffs"));
        rows.is_some_and(|r| OnHitBuffRow::any(&w.names, Some(r), f))
    }

    fn set_has_hit_a_fighter(&self, w: &mut World) {
        match self.a {
            Some(ActorRef::Projectile(id)) => {
                w.actors.projectiles.get_mut(id).expect("a live projectile").has_hit_a_fighter = true
            }
            Some(ActorRef::Item(id)) => w.actors.items.get_mut(id).expect("a live item").has_hit_a_fighter = true,
            _ => {}
        }
    }

    fn is_dead(&self, w: &World) -> bool {
        match self.a {
            Some(ActorRef::Projectile(id)) => w.actors.projectiles.get(id).is_none_or(|p| p.dead),
            Some(ActorRef::Item(id)) => w.actors.items.get(id).is_none_or(|i| i.dead),
            _ => self.dead,
        }
    }

    fn has_elem_now(&self, w: &World) -> bool {
        match self.a {
            Some(ActorRef::Projectile(id)) => w.actors.projectiles.get(id).is_some_and(|p| p.elem.is_some()),
            Some(ActorRef::Item(id)) => w.actors.items.get(id).is_some_and(|i| i.elem.is_some()),
            _ => self.has_elem,
        }
    }
}

// ---- the call surface of pfgDoDamage

/// `doDamage`: pfgDoDamage of a spawned dealer on a HitActor that is no fighter,
/// routed by the two kinds: a spawned actor's hit on an item or an owned projectile (spawned_hit), a dealer's on a
/// projectile, an item, a mortar aim or a World.actors actor. Another pair warns and does nothing.
pub fn do_damage(w: &mut World, dealer: ActorRef, victim: ActorRef, hit: &HitPacket, ctx: &DamageCall) -> bool {
    let spawned = matches!(dealer, ActorRef::Projectile(_) | ActorRef::Item(_));
    let owned_projectile = match victim {
        ActorRef::Projectile(id) => w.actors.projectiles.get(id).is_some_and(|p| p.owner.is_some()),
        _ => false,
    };
    if spawned && (matches!(victim, ActorRef::Item(_)) || owned_projectile) {
        return crate::combat::spawned_hits::spawned_hit(w, dealer, victim, ctx.clank, hit, ctx.rows);
    }
    if !matches!(dealer, ActorRef::Fighter(_)) {
        use crate::combat::spawned_hits as sh;
        match victim {
            ActorRef::Projectile(id) if !spawned => return sh::damage_spawned_actor_call(w, dealer, id, hit, ctx),
            ActorRef::Item(id) => return sh::damage_item(w, dealer, id, hit, ctx),
            ActorRef::Mortar(id) => return sh::damage_mortar(w, dealer, id, hit, ctx),
            ActorRef::Actor(id) => return sh::damage_world_actor(w, dealer, id, hit, None, ctx),
            _ => {}
        }
    }
    crate::fighter::common::warn_once(w, crate::name!("doDamage: a dealer on this HitActor is not routed"));
    false
}

// ---- a hit-box dealer over the actors that are no fighter

/// `HitShape`: the dealer's hit shape in the play plane.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HitShape {
    Sphere {
        x: Real,
        y: Real,
        r: Real,
    },
    Box {
        x: Real,
        y: Real,
        hx: Real,
        hy: Real,
        depth: Real,
    },
    /// A capsule (a sphere of radius r over the segment +- (sx, sy)) moved with its sweep from (x0, y0) to (x, y).
    Capsule {
        x0: Real,
        y0: Real,
        x: Real,
        y: Real,
        sx: Real,
        sy: Real,
        r: Real,
    },
}

/// A dealer's actor is gone or dead (`a.dead`), for the kinds a hit box can overlap.
pub(crate) fn actor_gone(w: &World, a: ActorRef) -> bool {
    match a {
        ActorRef::Projectile(id) => w.actors.projectiles.get(id).is_none_or(|p| p.dead),
        ActorRef::Item(id) => w.actors.items.get(id).is_none_or(|i| i.dead),
        ActorRef::Actor(id) => w.actors.actors.get(id).is_none_or(|x| x.dead),
        ActorRef::Mortar(id) => w.actors.mortars.get(id).is_none_or(|m| m.dead),
        ActorRef::Marker(id) => w.actors.markers.get(id).is_none_or(|m| m.dead),
        ActorRef::Ship(id) => w.actors.ships.get(id).is_none_or(|s| s.dead),
        ActorRef::AimPunch(id) => w.actors.aim_punches.get(id).is_none_or(|s| s.dead),
        ActorRef::Accelerator(id) => w.actors.accelerators.get(id).is_none_or(|s| s.dead),
        ActorRef::Fighter(_) | ActorRef::Stage(_) | ActorRef::Buff(_) => false,
    }
}

/// `hitBoxActorHits`: Comp_Pawn_HitBoxHandler OnComponentBeginOverlap_Event @7466 ->
/// pfgDoDamage @7502: a spawned actor's or a buff's hit box deals to whatever it begins to overlap. The bodies are the
/// trace gather's of the object types the hit box's own template does not ignore (`types`), kept where the body's
/// template does not ignore the hit box's type; the fighters are left out (their hurt shapes are the dealer's own
/// fighter test).
/// `over`: the actors the box overlaps now (an overlap that goes on deals once), cleared with the box off; `once`: the
/// handler's TrackActorsHitByTag list for HitEachActorOnlyOnce (@2883, @5290), cleared by the dealer's HitBoxesOff.
/// The caller takes both sets out of its state for the call and puts them back.
/// A moved capsule begins to overlap what it meets on its way; `over` keeps what it meets where it ends. The stage
/// actors `over` holds are [`spawned_hits::hit_box_stage_hits`]'s.
///
/// [`spawned_hits::hit_box_stage_hits`]: crate::combat::spawned_hits::hit_box_stage_hits
// Deviation: tested at the dealer's tick in the play plane, after its fighter test; the actors in the gather's order.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn hit_box_actor_hits(
    w: &mut World,
    dealer: ActorRef,
    hit: &HitPacket,
    types: &[Real],
    shape: Option<HitShape>,
    over: &mut indexmap::IndexSet<ActorRef>,
    once: &mut indexmap::IndexSet<ActorRef>,
) {
    /// `OBJ.HitBox`.
    const OBJ_HIT_BOX: Real = 7.0;
    let Some(shape) = shape.filter(|_| !types.is_empty() && !actor_gone(w, dealer)) else {
        over.clear();
        return;
    };
    let ignore = [Some(dealer)];
    // What a moved shape overlaps where it ends, when that is not all it met.
    let mut at_end = None;
    let (found, x, y) = match shape {
        HitShape::Sphere { x, y, r } => {
            (crate::fighter::traces::sphere_overlap_actors(w, x, y, r, types, &ignore, OBJ_HIT_BOX), x, y)
        }
        HitShape::Box { x, y, hx, hy, depth } => {
            (crate::fighter::traces::box_overlap_actors(w, x, y, hx, hy, depth, types, &ignore, OBJ_HIT_BOX), x, y)
        }
        HitShape::Capsule { x0, y0, x, y, sx, sy, r } => {
            let sweep = crate::fighter::traces::capsule_sweep_actors;
            if x0 != x || y0 != y {
                at_end = Some(sweep(w, x, y, x, y, sx, sy, r, types, &ignore, OBJ_HIT_BOX));
            }
            (sweep(w, x0, y0, x, y, sx, sy, r, types, &ignore, OBJ_HIT_BOX), x, y)
        }
    };
    over.retain(|o| matches!(o, ActorRef::Stage(_)) || found.contains(o));
    let each_once = hit.hit_each_actor_only_once.unwrap_or(false);
    for v in found {
        if matches!(v, ActorRef::Fighter(_)) || over.contains(&v) || actor_gone(w, v) {
            continue;
        }
        over.insert(v);
        if each_once && once.contains(&v) {
            continue;
        }
        // DoLOSCheck @3298 (ProjectileExplode from the box to the actor), ahead of the track @5290
        if hit.do_los_check.unwrap_or(false)
            && let Some((vx, vy, _)) = crate::actors::world_actor::actor_place(w, v)
            && crate::combat::phases::los_blocked(w, x, y, vx, vy)
        {
            continue;
        }
        if each_once {
            once.insert(v);
        }
        do_damage(w, dealer, v, hit, &DamageCall { hit_box: true, comp: None, clank: false, rows: None });
        if actor_gone(w, dealer) {
            return;
        }
    }
    if let Some(end) = at_end {
        over.retain(|o| matches!(o, ActorRef::Stage(_)) || end.contains(o));
    }
}

// ---- the call surface's argument and return types

/// What `getChargeValue` gives.
#[derive(Clone, Copy, Debug)]
pub struct GetChargeValueOut {
    pub pct: Real,
    pub has: bool,
}

/// What `projectileHitDir` gives.
#[derive(Clone, Copy, Debug)]
pub struct ProjectileHitDirOut {
    pub x: Real,
    pub y: Real,
    pub bkb: Real,
}

/// What `comboDecayPre` gives.
#[derive(Clone, Copy, Debug)]
pub struct ComboDecayPreOut {
    pub dmg: Real,
    pub modifier: Real,
}

/// What `vacuumKnockback` gives.
#[derive(Clone, Copy, Debug)]
pub struct VacuumKnockbackOut {
    pub dist: Real,
    pub vx: Real,
    pub vy: Real,
}

/// What `legacyVacuum` gives.
#[derive(Clone, Copy, Debug)]
pub struct LegacyVacuumOut {
    pub dx: Real,
    pub dy: Real,
    pub bkb: Real,
}

#[cfg(all(test, feature = "custom-fighters"))]
mod tests {
    use super::*;

    #[test]
    fn spend_uses_the_stronger_charge_and_clears_only_the_chosen_slot() {
        let hold =
            HoldCharge { keys: vec![0, 1], defaults: vec![2., 2.], pack: vec![1., 0.5], ..HoldCharge::default() };
        let mut c = fighter::ChargeAttack { hold_charge: Some(hold), ..Default::default() };
        assert!(spend_charge(&mut c, 0, 2., 1.5));
        assert_eq!((c.charge_pct, c.charge_dmg_mult, c.charge_mult), (0.5, 1.5, 1.25));
        assert_eq!(c.hold_charge.as_ref().unwrap().pack, [0., 0.5]);
        assert!(spend_charge(&mut c, 1, 4., 4.));
        assert_eq!((c.charge_pct, c.charge_dmg_mult, c.charge_mult), (0.5, 1.5, 1.25));
        assert_eq!(c.hold_charge.as_ref().unwrap().pack, [0., 0.]);
        c.hold_charge.as_mut().unwrap().at_max = true;
        assert!(!spend_charge(&mut c, 2, 1., 1.));
        assert!(spend_charge(&mut c, 0, 2., 1.5));
        assert_eq!((c.charge_pct, c.charge_dmg_mult, c.charge_mult), (1., 2., 1.5));
        assert!(!c.hold_charge.as_ref().unwrap().at_max);
    }
}
