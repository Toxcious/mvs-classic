//! Buff_Cheese (Blueprints/Abilities/Shield, offsets of its ubergraph): the
//! mousetrap's bait on a fighter, its stacks and its UI state (CheeseStack, MI_State_CheeseBuff); a fighter buff (no
//! ActorBuffSignal) granted by Jerry's follow @3543 (follower.rs: 0 stacks, Buff Duration 10 s, Instigator Tom), read by
//! MouseTrap_SpawnedActor @4627-4907 (trap.rs: the bait hit and AddStack(1)).
//!
//! Its mods are data (DealtDamageMods: damage +2, knockback x1.05, whatever the stack count; MaxStacks 6, CanStack):
//! the shared buff code.
//! - ReceiveBeginPlay @2378: the parent's, then Delay(0.1) @2191 -> @15: the owner a BPI_BaseFighter -> BPI_PopText
//!   "+ Damage" @134-643 (lifetime 0.5, white, (0, 0, 200), space 3, justification 1, attached to the owner); on
//!   authority SetUiServer(false, CurrentStackAmount) @719, the owner's Comp_Pawn_HitBoxHandler.HitEnemyPlayer ->
//!   UpdateCheeseStacks @743-837, K2_AttachToActor(the owner) @898 (nothing of the sim).
//! - SetUiServer(Debuff, Index) @2557 -> SetUIMulticast @2660 (a texture UI_CheeseBuff_01..04 by Index, which nothing
//!   reads) -> @938: the owner a BaseFighter; not being destroyed and CurrentStackAmount >= 0 -> the UI_Broker's
//!   AddStateForPlayer {id CheeseStack, StateType 2, DisplayType 0, values -1, Timer -1, MI_State_CheeseBuff, Active,
//!   PopText '', AutoRemoveTime -1, no Subicon} @1251-1647; else RemoveStateForPlayer(CheeseStack) @1858.
//! - AddStack(n) @2246 (its override): the parent's AddStack, then on authority SetUiServer(false, CurrentStackAmount)
//!   @2295 and, at 4 stacks or more, K2_DestroyActor @2363 (`stacks`).
//! - UpdateCheeseStacks (HitEnemyPlayer: the owner's own hit on an enemy fighter, BuffSignal HitEnemy) @3479 ->
//!   AddStack(1) @2795, then the owner a BPI_BaseFighter -> BPI_PopText "+2" @2929-3432.
//! - ReceiveEndPlay @1917: the parent's, then RemoveStateForPlayer(CheeseStack) @2132.
//! - HealVisuals @2398 (PS_Heal): no caller (xref): dormant.
//!
//! So a follow's cheese ends after 10 s or at the owner's fourth hit (0 + 4 stacks).
//! The pop texts: the fighter's PopText event, kind TjCheese: stacks 0 for "+ Damage" (the BeginPlay's), 2 for "+2" (a
//! hit's).
// Unverified: the "+2" of the hit that destroyed the buff is not shown: K2_DestroyActor clears the actor's Owner
// (UWorld::DestroyActor's SetOwner(nullptr), stock 4.26, not read in the exe), so GetOwner's cast @2834 fails.
// Unverified: the Delay 0.1 counts the buff's ticks from its spawn (`tick`, as fighter/buffs.rs's latent actions).

use crate::Real;
use crate::State;
use crate::combat::buffs::{BuffExt, buff_mut, buff_of, hit_count, remove_buff, stack_buff};
use crate::combat::{BuffClass, BuffRef};
use crate::events::{Event, PopKind};
use crate::fighter::FighterId;
use crate::fighter::common::latent_frames;
use crate::math::to_int32;
use crate::name;
use crate::names::Name;
use crate::registry::entries::BuffEntry;
use crate::registry::{Registry, RegistryError};
use crate::world::World;

/// The buff's class.
pub const CHEESE: &str = "Buff_Cheese_C";
/// Its UI state (UI_StateParams.id).
pub const CHEESE_STATE: &str = "CheeseStack";
/// Its UI state's icon; the icon's HUD entry is the view's.
pub const CHEESE_ICON: &str = "MI_State_CheeseBuff";

/// `CheeseExt`: the buff's own variables (`BuffExt::Cheese`): the Delay 0.1's ticks left, and UpdateCheeseStacks bound.
#[derive(State, Debug, Default)]
pub struct CheeseExt {
    /// Ticks left of the Delay(0.1) @2191 (0: not running).
    pub delay: i32,
    /// The Delay ran: the UI set and the hit binding live.
    pub bound: bool,
}

/// `addCheeseStack`: Buff_Cheese.AddStack(AddStackCount) on `f`'s Buff_Cheese (none: nothing). Caller: MouseTrap
/// @4627-4907 (trap.rs), after its cast @4627.
pub fn add_cheese_stack(w: &mut World, f: FighterId, n: i32) {
    if let Some(b) = buff_of(w, f, name!("Buff_Cheese_C")) {
        stack_buff(w, f, b, crate::real(n));
    }
}

/// `hasCheese`: `f` holds a Buff_Cheese (the cast MouseTrap makes @4627: Comp_State_Manager CheckHasBuff). Called by
/// trap.rs.
pub fn has_cheese(w: &World, f: FighterId) -> bool {
    buff_of(w, f, name!("Buff_Cheese_C")).is_some()
}

/// `removeCheese`: the follower's Comp_State_Manager.RemoveBuff(Buff_Cheese_C, 0) in Jerry's reset @983-1128 (Tom's
/// overlap with his following Jerry, @15848 -> @940; jerry.rs calls it with the Jerry's `following`). Called by
/// follower.rs's callers.
pub fn remove_cheese(w: &mut World, f: FighterId) {
    remove_buff(w, f, Some(name!("Buff_Cheese_C")), None);
}

struct Cheese;

impl hit_count::Rules for Cheese {
    fn begin(w: &mut World, _: FighterId, b: BuffRef, _: Option<FighterId>, _: Option<Real>) {
        if let Some(x) = buff_mut(w, b) {
            x.ext = BuffExt::Cheese(CheeseExt { delay: to_int32(latent_frames(0.1)), bound: false });
        }
    }

    fn state(w: &mut World, b: BuffRef) -> Option<(&mut i32, &mut bool)> {
        let BuffExt::Cheese(e) = &mut buff_mut(w, b)?.ext else { return None };
        Some((&mut e.delay, &mut e.bound))
    }

    fn limit(_: &World, _: BuffRef) -> Real {
        4.0 // AddStack @2319-2363
    }

    fn icon(_: &World, _: BuffRef) -> Option<(Name, Name)> {
        Some((name!("CheeseStack"), name!("MI_State_CheeseBuff")))
    }

    fn pop(w: &mut World, f: FighterId, _: BuffRef, hit: bool) {
        let fighter = w.fighter(f).id;
        let stacks = if hit { 2.0 } else { 0.0 };
        w.fighter_mut(f).events.push(Event::PopText {
            fighter,
            kind: PopKind::TjCheese,
            stacks,
            gain: None,
            params: None,
        });
    }
}

/// This file's registry entries (Buff_Cheese_C).
pub fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.buffs.enter(CHEESE, BuffEntry::new(BuffClass::BuffCheese, hit_count::hooks::<Cheese>()))?;
    Ok(())
}
