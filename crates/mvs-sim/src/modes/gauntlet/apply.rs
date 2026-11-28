//! What the Gauntlet's cards do (`docs/gauntlet-plan.md` "The catalogue"), for the cards of the run's pool
//! ([`POOL`]). A card is a stack of a buff class a level (the build's perk class or the run's own, `classes`), or a
//! mode rule over the run's state that the run reads where it happens (a ring-out, a wave's start, gold, the damage
//! dealt). No card adds or changes an attack, and none fires on its own.

use crate::Real;
use crate::fighter::FighterId;
use crate::name;
use crate::names::Name;
use crate::world::World;

use super::catalogue::CardId;
use super::classes;
use super::draft::level_of;
use super::{EnemyTier, GauntletRun, run};

/// The cards a draft draws from: the catalogue's cards built so far (the rest add attacks' rules, bosses' drops or
/// the shop, which are not built).
pub const POOL: [u16; 16] = [1, 2, 3, 4, 11, 18, 22, 26, 28, 33, 36, 37, 49, 50, 53, 58];

pub const HEAVY_FISTS: CardId = CardId(1);
pub const SKY_SPLITTER: CardId = CardId(2);
pub const LAUNCH_PAD: CardId = CardId(3);
pub const METEOR_ARM: CardId = CardId(4);
pub const PILE_ON: CardId = CardId(11);
pub const THICK_SKIN: CardId = CardId(18);
pub const DODGE_ARMOR: CardId = CardId(22);
pub const TRIPLE_JUMP: CardId = CardId(26);
pub const FLEET_FOOT: CardId = CardId(28);
pub const QUICK_DRAW: CardId = CardId(33);
pub const HIT_REFUND: CardId = CardId(36);
pub const DODGE_REFUND: CardId = CardId(37);
pub const VAMPIRES_KISS: CardId = CardId(49);
pub const RING_OUT_SNACK: CardId = CardId(50);
pub const BOUNTY_HUNTER: CardId = CardId(53);
pub const PIE_TIN: CardId = CardId(58);
pub const LUCKY: CardId = CardId(55);
pub const SCHOLAR: CardId = CardId(54);

/// Whether card `id` is in the run's pool.
pub fn in_pool(id: CardId) -> bool {
    POOL.contains(&id.0)
}

/// The buff class a level of card `id` stacks, or None for a card that is a mode rule.
pub fn class_of(id: CardId) -> Option<Name> {
    Some(match id {
        HEAVY_FISTS => name!("Buff_Perk_GroundMeleeDamageBoost_Small_C"),
        SKY_SPLITTER => name!("Buff_Perk_AirMeleeDamageBoost_Small_C"),
        LAUNCH_PAD => name!("Buff_Perk_GroundMeleeKnockbackBoost_Small_C"),
        METEOR_ARM => name!("Buff_Perk_AirMeleeKnockbackBoost_Small_C"),
        PILE_ON => name!("Buff_PaintedTarget_C"),
        THICK_SKIN => classes::THICK_SKIN,
        DODGE_ARMOR => name!("Buff_DodgeArmor_C"),
        TRIPLE_JUMP => name!("Buff_Perk_JumpCount_C"),
        FLEET_FOOT => classes::FLEET_FOOT,
        QUICK_DRAW => classes::QUICK_DRAW,
        HIT_REFUND => name!("Buff_Perk_AbilityRefundOnHit_C"),
        DODGE_REFUND => name!("Buff_Perk_AbilityRefundOnDodge_C"),
        _ => return None,
    })
}

/// A card taken (its new level already in the build): its class's stack on the player.
pub fn on_take(w: &mut World, f: FighterId, id: CardId) {
    if let Some(cls) = class_of(id) {
        crate::combat::perks::give_perk_stack(w, f, cls, 1);
    }
}

// Unverified: the rule cards' values below are set by eye.
/// The share of the damage dealt the player heals by level of Vampire's Kiss.
const LIFESTEAL: [Real; 4] = [0.0, 0.1, 0.2, 0.3];
/// The damage off the player per ring-out by level of Ring-Out Snack.
const SNACK: [Real; 4] = [0.0, 4.0, 7.0, 10.0];
/// The gold more in 100 by level of Bounty Hunter.
const BOUNTY: [i32; 4] = [0, 20, 40, 60];

fn at<T: Copy>(t: &[T; 4], level: u8) -> T {
    t[usize::from(level).min(3)]
}

/// The share of the damage fighter `f` deals that heals it: the player's Vampire's Kiss (0 for another fighter, or
/// in a World with no run).
pub fn lifesteal(w: &World, f: FighterId) -> Real {
    match w.gauntlet.as_deref() {
        Some(r) if r.player == Some(f) => at(&LIFESTEAL, level_of(r, VAMPIRES_KISS)),
        _ => 0.0,
    }
}

/// The damage off the player at an enemy's ring-out (Ring-Out Snack).
pub fn snack(r: &GauntletRun) -> Real {
    at(&SNACK, level_of(r, RING_OUT_SNACK))
}

/// `gold` earned: Bounty Hunter's share more, counted in hundredths so that a small sum's share carries to the next
/// (2 gold at +20 % is 2.4: 2 now, 0.4 kept).
pub fn pay(r: &mut GauntletRun, gold: i32) {
    let part = r.gold_part + gold * (100 + at(&BOUNTY, level_of(r, BOUNTY_HUNTER)));
    r.gold += part / 100;
    r.gold_part = part % 100;
}

/// A wave's start: Pie Tin's pie in the player's hand.
pub fn wave_start(w: &mut World) {
    let r = run(w);
    let Some(p) = r.player else { return };
    if level_of(r, PIE_TIN) > 0 {
        crate::world::items::spawn_and_equip_item(w, p, name!("Item_Pie_C"));
    }
}

// ---- G2 seams the flow calls (`docs/gauntlet-plan.md` "G2 shapes"); owner: sim-b

/// An enemy `enemy` of `tier` rung out in a Fight (its quota, XP and gold counted): the cards that act on a ring-out
/// (Ability Frenzy, Momentum, Giant Growth, Send-Off's burst ...).
pub fn on_ring_out(w: &mut World, enemy: FighterId, tier: EnemyTier) {
    let _ = (w, enemy, tier);
}

/// A wave's clear (behind its heal): the cards that act on one.
pub fn on_clear(w: &mut World) {
    let _ = w;
}

/// Enemy `enemy` of `tier` spawned (its tier's class given): the cards that act on the enemies (Bounty Board's
/// Double Damage).
pub fn on_enemy_spawn(w: &mut World, enemy: FighterId, tier: EnemyTier) {
    let _ = (w, enemy, tier);
}

/// `xp` earned, Scholar's share more (in hundredths kept in `GauntletRun::xp_part`, as `pay`'s gold): the XP to gain.
pub fn scholar(r: &mut GauntletRun, xp: i32) -> i32 {
    let _ = r;
    xp
}

/// The share of a heal the player gets (Blood Price's half): the flow's heals (a clear's, the shop's) take it.
pub fn heal_mult(r: &GauntletRun) -> Real {
    let _ = r;
    1.0
}

/// Lucky's level: the draft's rarity weights move up by it, and a chest's chance (`chest::on_ring_out`) rises.
pub fn luck(r: &GauntletRun) -> u8 {
    level_of(r, LUCKY)
}
