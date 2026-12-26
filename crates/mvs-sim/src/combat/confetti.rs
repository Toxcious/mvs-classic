//! Shared confetti counter, ignition and area burst.
//! Buff_ApplyConfetti and Buff_ConfettiCount (the on-hit row of the bomb, the box and Harley's hit frames):
//! Buff_ApplyConfetti ReceiveBeginPlay @29: the instigator's CheckHasBuff(Buff_Harley_ConfettiExplosion) @110 picks
//! the perk's count class or Buff_ConfettiCount @413; the owner's SpawnBuffActor(that class, the owner, the
//! instigator, this actor's CurrentStackAmount, its BuffDuration) @432; K2_DestroyActor @10.
//! Buff_ConfettiCount (CanStack, PreventStacksWhenReapplied, MaxStacks 5, StackDecayBuffer 5, StackDecayRate 0.5: the
//! data, read by `spawn_buff`): BPI On Fighter Owner Knocked Back -> AddStack(1) @1497 (the knockback of the hit that
//! brings the buff precedes the row's spawn, so that hit is not counted). BPI On Max Stacks @2384:
//! SpawnBuffActor(Buff_Fire, the owner, the instigator, 6 stacks, duration 0) @2475, Confetti Visuals @1136
//! (PS_Explosion_Satchel attached to the owner's mesh at VFX_Root @1235, PS_HarleyDebuff_Confetti at the owner's
//! location at scale 2 with the Team parameter @1423, the UI state ConfettiIgnite: type 1, display 0, values -1,
//! active, PopText, AutoRemoveTime 1 @415-879), K2_DestroyActor @2573.
//! BPI After Status Update Multicast @1521: removed or stacks <= 0 -> RemoveStateForPlayer(UI_ID) @1866, else
//! AddStateForPlayer(UI_ID, type 1, display 0, the stacks of MaxStacks, not active, AutoRemoveTime -1) @1998-2325.
//! AddStack's own status call behind the hook (BuffParentActor @143) runs on the destroyed actor with the cap's count
//! and removed false: the count state EndPlay took away is added again, 5 of 5, and nothing removes it until the next
//! count buff on this fighter ends. `combat::buffs::add_stack` makes that call.
//! Deviation: PS_Explosion_Satchel is sent as an emitter at the owner's place (no attach to VFX_Root in the event).
//! The status's icon is the class's UI_Icon (@612, @2196): MI_State_Ignite here, MI_State_Confetti on the perk's
//! child.
//!
//! Buff_ConfettiExplosionCount (the Confetti Explosion perk's count): a child of Buff_ConfettiCount: its defaults (the
//! same duration, stacks, decay and reapply rule; UI_ID ConfettiExplosionCount, UI_Icon MI_State_Confetti,
//! ExplosionRadius 350, ExplosionHitBox) from the data; the knocked-back AddStack and the status are the parent's. Its
//! own BPI On Max Stacks @853 (no parent call: no Buff_Fire): IgnoreActors = the Instigator's
//! Comp_Actor_Destructible.GetAllies @924, plus the Instigator @1016; SphereOverlapActors(the owner's location,
//! ExplosionRadius, [Pawn], BP_FighterCharacter, IgnoreActors) @1178. The owner is not ignored: it is in its own
//! sphere. For each result @15-555: ExplosionHitBox.KnockBackDirectionVector = (result.Y - owner.Y, ExplosionRadius)
//! @291-337 (UE Y: the sim's -x, so the world direction is (vic.x - owner.x, 350): away from the owner, straight up
//! on the owner itself), then the buff's own Comp_Pawn_HitBoxHandler.pfgDoDamage(null, result, ExplosionHitBox, null,
//! [], [], false, false) @432 (a DealerActor with buffActor, credited to the Instigator, as Buff_DelayKnockUp's).
//! After the loop ExplosionVisuals @768 (@1258: PS_SupermanSPU_Impact attached to the owner's Mesh at VFX_Root, scale
//! ExplosionRadius / 350, Team @1432-1742; PS_HarleyDebuff_Confetti at the owner's location, scale 2, Team
//! @1914-2179; the UI state ConfettiExplosion: type 1, display 0, values -1, timer -1, UI_Icon, active, "Exploded",
//! AutoRemoveTime 1 @2388-2856) and K2_DestroyActor @782.
//! Unverified: the build runs all of it inside the AddStack of the owner's KnockedBack broadcast (DamageAndLaunch
//! @10471, after the hit's HitReactionMulticast stored its KnockBackVelocity @9984), so the owner's launch is the
//! explosion's (its own AddHitStunFromKnockBack stores last). The port sends that broadcast ahead of the hit's launch
//! (receiveHit), where a nested hit's launch would be overwritten by the outer one: the hook marks the buff and the
//! explosion runs in the frame's timer pass (`BuffHooks::timer`), after the hit that reached the cap, or earlier at a
//! Buff_ApplyConfetti on the owner (below): a confetti hit's On Hit Buffs come after its KnockedBack (pfgDoDamage's
//! rows behind DamageAndLaunch @10471), and in the build SpawnBuffActor @432 then meets no count (the capped one was
//! destroyed @782) and starts a fresh one; the port runs the pending explosion and its destroy first, so the row's
//! spawn starts that fresh count too. A second knockback of the owner in between is a stack at the cap (nothing); in
//! the build the actor is gone by then.
//! Consequences of the deferral (deviation): (a) chained explosions: an explosion that caps another fighter's count
//! only marks it; when that fighter is earlier in the fighters' order (the timer pass's) or the cap comes from a hit
//! after the timer pass (an item's throw hits), it explodes a tick later, where the build nests it inside the first
//! one's loop. (b) The outer DamageAndLaunch's tail (KnockedBackIncludeSelf @10564,
//! HitDispatchMulticast(VSize(KnockbackLaunchVelocity)) @10701, @3589 on) reads the explosion's merged launch in the
//! build; the port runs that tail first, with the outer hit's own.
//! Simplification: no DODGED text for the explosion's handler (attackDodged on an invulnerable victim, no dodgeTick
//! host).
//! Deviation: PS_SupermanSPU_Impact is sent as an emitter at the owner's place (no attach to VFX_Root), as the
//! parent's.
//! Unverified: GetAllies taken as the Instigator's team mates in play (as Black Adam's pillar, bolt.rs).

use mvs_data::value::Props;

use crate::Real;
use crate::State;
use crate::actors::ActorRef;
use crate::combat::HitPacket;
use crate::combat::buff_class::BuffClass;
use crate::combat::buffs::{BuffExt, BuffRef, buff, buff_mut, buff_of, end_buff, spawn_buff, stack_buff};
use crate::combat::hits::{apply_projectile_hit, dealer};
use crate::combat::packet::DataVec;
use crate::consts::DELTA_SECONDS;
use crate::events::{Event, UiStateOp, UiStateParams};
use crate::fighter::common::warn_once;
use crate::fighter::control::{DodgeState, attack_dodged, dodge_over};
use crate::fighter::moves::V2;
use crate::fighter::traces::{OBJ_PAWN, sphere_overlap_actors};
use crate::fighter::{FighterId, actor_y, invulnerable};
use crate::math::to_int32;
use crate::name;
use crate::names::Name;
use crate::registry::entries::{BuffEntry, BuffHooks};
use crate::registry::props::{num, text};
use crate::registry::signals::{BuffSignal, BuffSignalArg};
use crate::registry::{Registry, RegistryError};
use crate::world::World;
use crate::world::pawns::{is_match_fighter, match_fighters};

const COUNT: &str = "Buff_ConfettiCount_C";
const EXPLOSION: &str = "Buff_ConfettiExplosionCount_C";

/// Buff_ConfettiCount_C's extension (`{ from }`).
#[derive(State, Debug, Default)]
pub struct ConfettiCount {
    /// The extension is made (the buff's begin ran).
    pub begun: bool,
    /// GetInstigator.
    pub from: Option<FighterId>,
}

/// Buff_ConfettiExplosionCount_C's extension (`ExplosionState`: `{ from, boom }`).
#[derive(State, Debug, Default)]
pub struct ConfettiExplosion {
    /// The extension is made (the buff's begin ran).
    pub begun: bool,
    /// GetInstigator.
    pub from: Option<FighterId>,
    /// The cap was reached: the explosion runs in the frame's timer pass.
    pub boom: bool,
    /// The buff actor's Comp_Pawn_HitBoxHandler dodge variables (a `host` made new for each explosion: not
    /// recorded).
    pub dodge: Option<DodgeState>,
}

/// The dodge variables of the explosion's buff actor handler (a `host` made new for each explosion).
pub fn explosion_dodge_mut(e: &mut ConfettiExplosion) -> Option<&mut Option<DodgeState>> {
    Some(&mut e.dodge)
}

/// The fighter the explosion's buff actor credits its hits to (`ExplosionState.from`, the Instigator).
pub fn explosion_owner(e: &ConfettiExplosion) -> Option<FighterId> {
    e.from
}

fn explosion_of(w: &World, b: BuffRef) -> Option<&ConfettiExplosion> {
    match &buff(w, b)?.ext {
        BuffExt::ConfettiExplosion(e) => Some(e),
        _ => None,
    }
}

fn explosion_mut(w: &mut World, b: BuffRef) -> Option<&mut ConfettiExplosion> {
    match &mut buff_mut(w, b)?.ext {
        BuffExt::ConfettiExplosion(e) => Some(e),
        _ => None,
    }
}

/// A UI state of the confetti buffs: type 1, display 0, timer -1, no subicon.
#[allow(clippy::too_many_arguments, reason = "the UI state's fields")]
fn ui_add(id: Name, icon: Name, current: Real, max: Real, active: bool, pop: Name, auto_remove: Real) -> UiStateOp {
    UiStateOp::Add(UiStateParams {
        id,
        state_type: 1,
        display_type: 0,
        current_value: current,
        max_value: max,
        timer: -1.0,
        icon_material: icon,
        active,
        pop_text: pop,
        auto_remove_time: auto_remove,
        subicon: None,
    })
}

/// `d.UI_Icon ?? or` of a buff class's data.
fn icon_of(w: &World, f: FighterId, cls: Name, or: Name) -> Name {
    // A package target normally uses the store's shared class before its
    // own defaults. The selected material is presentation-only.
    #[cfg(feature = "custom-fighters")]
    if cls == name!("Buff_ConfettiCount_C")
        && let Some(icon) = text(&crate::fighter::common::data_of(w, f).fighter.pawn, "@counter_icon")
    {
        return w.lit(icon);
    }
    let d = crate::fighter::common::buff_def(w, ActorRef::Fighter(f), cls);
    d.and_then(|d| text(d, "UI_Icon")).map_or(or, |s| w.lit(s))
}

/// `countStatus` (BPI After Status Update Multicast @1521): removed or stacks <= 0 -> RemoveStateForPlayer(UI_ID)
/// @1866, else AddStateForPlayer(UI_ID, type 1, display 0, the stacks of MaxStacks, not active, AutoRemoveTime -1)
/// @1998-2325.
fn count_status(w: &mut World, f: FighterId, class: BuffClass, stacks: Real, _applied: bool, removed: bool) {
    let cls = w.lit(class.registered_name().expect("a registered class"));
    let d = crate::fighter::common::buff_def(w, ActorRef::Fighter(f), cls);
    let id = d.and_then(|d| text(d, "UI_ID")).map_or(name!("ConfettiIgniteCount"), |s| w.lit(s));
    let op = if removed || stacks <= 0.0 {
        UiStateOp::Remove(id)
    } else {
        let max = d.and_then(|d| num(d, "MaxStacks")).unwrap_or(1.0);
        ui_add(id, icon_of(w, f, cls, name!("MI_State_Ignite")), stacks, max, false, Name::NONE, -1.0)
    };
    w.fighter_mut(f).controls.ui_state_ops.push(op);
}

/// `projectileDeath` of the fighter's own events at the owner's place.
fn fighter_emitter(w: &mut World, f: FighterId, cls: Name, vfx: Name, scale: Real) {
    let (fid, x, y) = (w.fighter(f).id, w.fighter(f).body.x, actor_y(w, f));
    let e = Event::ProjectileDeath {
        cls,
        fighter: fid,
        vfx: Some(vfx),
        x,
        y,
        ox: 0.0,
        rot: [0.0; 3],
        scale,
        tint: None,
        to: None,
    };
    w.fighter_mut(f).events.push(e);
}

/// `countStack`: BPI On Fighter Owner Knocked Back -> AddStack(1) @1497.
fn count_on(w: &mut World, f: FighterId, b: BuffRef, s: BuffSignal, _a: &BuffSignalArg) -> bool {
    if s == BuffSignal::KnockedBack {
        stack_buff(w, f, b, 1.0);
    }
    false
}

fn count_begin(w: &mut World, _f: FighterId, b: BuffRef, from: Option<FighterId>, _duration: Option<Real>) {
    if let Some(e) = buff_mut(w, b) {
        e.ext = BuffExt::ConfettiCount(ConfettiCount { begun: true, from });
    }
}

/// BPI On Max Stacks @2384. True: K2_DestroyActor (EndPlay's status, removed, then AddStack's own behind the hook).
fn count_max_stacks(w: &mut World, f: FighterId, b: BuffRef) -> bool {
    let from = match buff(w, b).map(|e| &e.ext) {
        Some(BuffExt::ConfettiCount(e)) => e.from,
        _ => None,
    };
    spawn_buff(w, f, name!("Buff_Fire_C"), 0.0, Some(6), from, true, None);
    let cls = name!("Buff_ConfettiCount_C");
    fighter_emitter(w, f, cls, name!("PS_Explosion_Satchel"), 1.0);
    fighter_emitter(w, f, cls, name!("PS_HarleyDebuff_Confetti"), 2.0);
    let icon = icon_of(w, f, cls, name!("MI_State_Ignite"));
    w.fighter_mut(f).controls.ui_state_ops.push(ui_add(
        name!("ConfettiIgnite"),
        icon,
        -1.0,
        -1.0,
        true,
        name!("Ignited"),
        1.0,
    ));
    true
}

fn explosion_begin(w: &mut World, _f: FighterId, b: BuffRef, from: Option<FighterId>, _duration: Option<Real>) {
    if let Some(e) = buff_mut(w, b) {
        e.ext = BuffExt::ConfettiExplosion(ConfettiExplosion { begun: true, from, boom: false, dodge: None });
    }
}

/// BPI On Max Stacks @853: the explosion and the destroy run in the timer pass (the deviation above).
fn explosion_max_stacks(w: &mut World, _f: FighterId, b: BuffRef) -> bool {
    if let Some(e) = explosion_mut(w, b) {
        e.boom = true;
    }
    false
}

fn explosion_timer(w: &mut World, f: FighterId, b: BuffRef) -> bool {
    if explosion_of(w, b).is_some_and(|e| e.boom) {
        boom(w, f, b);
    }
    false
}

/// The pending explosion of a capped count (`explosion_max_stacks` marked it): the hits, the visuals, K2_DestroyActor
/// (EndPlay's status, removed). The rest of the AddStack that reached the cap runs on the pending-kill actor, whose
/// Owner DestroyActor nulled (`combat::buffs::add_stack`): its status finds no fighter owner and adds nothing.
fn boom(w: &mut World, f: FighterId, b: BuffRef) {
    explode(w, f, b);
    end_buff(w, f, b);
}

fn explode(w: &mut World, f: FighterId, b: BuffRef) {
    let cls = name!("Buff_ConfettiExplosionCount_C");
    let inst = explosion_of(w, b).and_then(|e| e.from);
    let d = crate::combat::buffs::inst_view(w, b);
    let radius = d.num("ExplosionRadius").unwrap_or(350.0);
    let base = HitPacket::from_props(&w.names, d.obj("ExplosionHitBox").unwrap_or(&Props::new()), None);
    let icon = text_of_icon(w, b);
    match inst {
        None => warn_once(w, name!("Buff_ConfettiExplosionCount_C without an Instigator: no hit")),
        Some(inst) => {
            let team = w.fighter(inst).team.team;
            // the dodge entries of the buff actor's handler (`attack_dodged`): it hits once
            if let Some(e) = explosion_mut(w, b) {
                e.dodge = None;
            }
            let mut ignore: Vec<Option<ActorRef>> = match_fighters(w)
                .into_iter()
                .filter(|&o| o != inst && w.fighter(o).team.team == team && w.fighter(o).life.dead <= 0.0)
                .map(|o| Some(ActorRef::Fighter(o)))
                .collect();
            ignore.push(Some(ActorRef::Fighter(inst)));
            let (fx, fy) = (w.fighter(f).body.x, actor_y(w, f));
            let list = sphere_overlap_actors(w, fx, fy, radius, &[crate::real(OBJ_PAWN)], &ignore, -1.0);
            for a in list {
                let ActorRef::Fighter(vic) = a else { continue };
                if !is_match_fighter(w, vic) {
                    continue; // ActorClassFilter BP_FighterCharacter
                }
                let ux = fx - w.fighter(vic).body.x; // result.Y - owner.Y in UE (the sim's x is UE -Y)
                let mut hit = base.clone();
                hit.knock_back_direction_vector = Some(DataVec { x: Some(ux), y: Some(radius), z: None });
                if crate::combat::phases::no_hit_by(w, inst, vic) {
                    continue;
                }
                let me = ActorRef::Buff(b);
                let attack_id = hit.attack_id.unwrap_or(0);
                if invulnerable(w, vic) {
                    // AttackingActor: the buff actor
                    let tick = w.flow.tick;
                    attack_dodged(w, me, vic, attack_id, hit.base_knock_back.unwrap_or(0.0), tick, None, false);
                } else {
                    dodge_over(w, me, vic);
                    let mut dl = dealer(w, me);
                    dl.attack_id = attack_id;
                    dl.x = fx;
                    dl.y = fy;
                    // HitLocation of a null HitCollision: the victim's capsule. The packet's IgnoreFacing X is UE +Y:
                    // world -x.
                    let at = V2 { x: w.fighter(vic).body.x, y: actor_y(w, vic) };
                    apply_projectile_hit(w, &dl, vic, &hit, &[], at, Some(V2 { x: -ux, y: radius }), &[], 0.0);
                }
            }
        }
    }
    fighter_emitter(w, f, cls, name!("PS_SupermanSPU_Impact"), radius / 350.0);
    fighter_emitter(w, f, cls, name!("PS_HarleyDebuff_Confetti"), 2.0);
    w.fighter_mut(f).controls.ui_state_ops.push(ui_add(
        name!("ConfettiExplosion"),
        icon,
        -1.0,
        -1.0,
        true,
        name!("Exploded"),
        1.0,
    ));
}

/// `d.UI_Icon ?? 'MI_State_Confetti'` of the live buff's values.
fn text_of_icon(w: &World, b: BuffRef) -> Name {
    let d = crate::combat::buffs::inst_view(w, b);
    d.get("UI_Icon").and_then(mvs_data::value::Value::as_str).map_or(name!("MI_State_Confetti"), |s| w.lit(s))
}

/// Buff_ApplyConfetti ReceiveBeginPlay @29.
fn apply_begin(w: &mut World, f: FighterId, b: BuffRef, from: Option<FighterId>, _duration: Option<Real>) {
    let Some(x) = buff(w, b) else { return };
    // BuffDuration as SpawnBuffActor left it: 0 (no life timer) on every row of the data.
    let seconds = if x.frames == Real::INFINITY { 0.0 } else { (x.frames - 1.0) * DELTA_SECONDS };
    let stacks = x.stacks;
    // A count capped earlier in this tick is gone in the build (deviation above): its pending explosion runs now.
    let capped = w
        .fighter(f)
        .buffs
        .buffs
        .iter()
        .find(|x| {
            x.cls == name!("Buff_ConfettiExplosionCount_C")
                && x.frames > 0.0
                && matches!(&x.ext, BuffExt::ConfettiExplosion(e) if e.boom)
        })
        .map(|x| BuffRef { fighter: f, serial: x.serial });
    if let Some(c) = capped {
        boom(w, f, c);
    }
    // @110-432: the Instigator's CheckHasBuff(Buff_Harley_ConfettiExplosion) picks the class (no Instigator: false).
    let perk = from.is_some_and(|g| buff_of(w, g, name!("Buff_Harley_ConfettiExplosion_C")).is_some());
    #[cfg(feature = "custom-fighters")]
    let perk = perk || from.is_some_and(|g| crate::package::full::status::markers::burst(w, g));
    let cls = if perk { name!("Buff_ConfettiExplosionCount_C") } else { name!("Buff_ConfettiCount_C") };
    spawn_buff(w, f, cls, seconds, Some(to_int32(stacks)), from, true, None);
    end_buff(w, f, b);
}

/// Kept at the same place in the registry's insertion order.
pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.buffs.enter(
        "Buff_ApplyConfetti_C",
        BuffEntry::new(BuffClass::BuffApplyConfetti, BuffHooks { begin: Some(apply_begin), ..BuffHooks::default() }),
    )?;
    r.buffs.enter(
        EXPLOSION,
        BuffEntry::new(
            BuffClass::BuffConfettiExplosionCount,
            BuffHooks {
                begin: Some(explosion_begin),
                on: Some(count_on),
                max_stacks: Some(explosion_max_stacks),
                timer: Some(explosion_timer),
                status: Some(count_status),
                ..BuffHooks::default()
            },
        ),
    )?;
    r.buffs.enter(
        COUNT,
        BuffEntry::new(
            BuffClass::BuffConfettiCount,
            BuffHooks {
                begin: Some(count_begin),
                on: Some(count_on),
                max_stacks: Some(count_max_stacks),
                status: Some(count_status),
                ..BuffHooks::default()
            },
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_explosion_buff_actor_credits_its_instigator() {
        let mut e = ConfettiExplosion::default();
        assert_eq!(explosion_owner(&e), None);
        assert!(explosion_dodge_mut(&mut e).is_some_and(|d| d.is_none()));
        let mut c = ConfettiCount::default();
        assert!(!c.begun);
        c.begun = true;
        assert_eq!(c.from, None);
    }

    #[test]
    fn a_confetti_status_is_a_type_one_state() {
        let op = ui_add(name!("a"), name!("b"), 2.0, 5.0, false, name!("c"), -1.0);
        let UiStateOp::Add(p) = op else { panic!("an add op") };
        assert_eq!((p.state_type, p.display_type), (1, 0));
        assert_eq!((p.current_value, p.max_value, p.timer), (2.0, 5.0, -1.0));
        assert!(p.subicon.is_none());
    }
}
