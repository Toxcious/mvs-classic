//! What the Gauntlet's cards do (`docs/gauntlet-plan.md` "The catalogue"), for the cards of the run's pool
//! ([`POOL`]). A card is a stack of a buff class a level (the build's perk or mutator class or the run's own,
//! `classes`), or a mode rule over the run's state that the run reads where it happens (a ring-out, a wave's start,
//! an enemy's spawn, a minion's, gold, XP, heals, the player's seams). No card adds or changes an attack.

use crate::Real;
use crate::combat::buffs::{remove_buff, spawn_buff};
use crate::combat::perks::give_perk_stack;
use crate::fighter::FighterId;
use crate::name;
use crate::names::Name;
use crate::world::World;

use super::catalogue::CardId;
use super::classes;
use super::draft::level_of;
use super::{EnemyTier, GauntletRun, relics, run, run_mut};

/// The cards a draft draws from: every row but the new systems' (56, 63, 64, 65), Helper TV (57), Shockwave
/// Landing (66: its Wonder Woman class is not in a Gauntlet World's data) and the evolutions, all G3's. The cursed
/// rows are in, drawn by the cursed rule (`draft`).
pub const POOL: [u16; 69] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
    32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 58, 59, 60, 61, 62,
    67, 68, 69, 101, 102, 103, 104, 105, 106,
];

pub const HEAVY_FISTS: CardId = CardId(1);
pub const SKY_SPLITTER: CardId = CardId(2);
pub const LAUNCH_PAD: CardId = CardId(3);
pub const METEOR_ARM: CardId = CardId(4);
pub const PILE_ON: CardId = CardId(11);
pub const THICK_SKIN: CardId = CardId(18);
pub const ANCHOR: CardId = CardId(19);
pub const DODGE_ARMOR: CardId = CardId(22);
pub const ARMORED_START: CardId = CardId(25);
pub const TRIPLE_JUMP: CardId = CardId(26);
pub const MOON_BOOTS: CardId = CardId(27);
pub const FLEET_FOOT: CardId = CardId(28);
pub const DODGE_FRENZY: CardId = CardId(31);
pub const QUICK_DRAW: CardId = CardId(33);
pub const ABILITY_FRENZY: CardId = CardId(34);
pub const HIT_REFUND: CardId = CardId(36);
pub const DODGE_REFUND: CardId = CardId(37);
pub const DEEP_POCKETS: CardId = CardId(41);
pub const VAMPIRES_KISS: CardId = CardId(49);
pub const RING_OUT_SNACK: CardId = CardId(50);
pub const MOMENTUM: CardId = CardId(52);
pub const BOUNTY_HUNTER: CardId = CardId(53);
pub const SCHOLAR: CardId = CardId(54);
pub const LUCKY: CardId = CardId(55);
pub const PIE_TIN: CardId = CardId(58);
pub const GIANT_GROWTH: CardId = CardId(62);
pub const RAGE_ENGINE: CardId = CardId(67);
pub const SUMMONER: CardId = CardId(69);
pub const FEATHERWEIGHT_PACT: CardId = CardId(102);
pub const BLOOD_PRICE: CardId = CardId(103);
pub const BOUNTY_BOARD: CardId = CardId(104);
pub const MINIATURE_ME: CardId = CardId(105);

/// The cards that are a mode rule (no class of their own a level: [`class_of`] None).
pub const RULES: [CardId; 20] = [
    ANCHOR,
    ARMORED_START,
    MOON_BOOTS,
    DODGE_FRENZY,
    ABILITY_FRENZY,
    DEEP_POCKETS,
    VAMPIRES_KISS,
    RING_OUT_SNACK,
    MOMENTUM,
    BOUNTY_HUNTER,
    SCHOLAR,
    LUCKY,
    PIE_TIN,
    CardId(59),
    CardId(60),
    CardId(61),
    GIANT_GROWTH,
    RAGE_ENGINE,
    SUMMONER,
    BOUNTY_BOARD,
];

/// Whether card `id` is in the run's pool.
pub fn in_pool(id: CardId) -> bool {
    POOL.contains(&id.0)
}

/// The buff class a level of card `id` stacks, or None for a card that is a mode rule.
pub fn class_of(id: CardId) -> Option<Name> {
    Some(match id.0 {
        1 => name!("Buff_Perk_GroundMeleeDamageBoost_Small_C"),
        2 => name!("Buff_Perk_AirMeleeDamageBoost_Small_C"),
        3 => name!("Buff_Perk_GroundMeleeKnockbackBoost_Small_C"),
        4 => name!("Buff_Perk_AirMeleeKnockbackBoost_Small_C"),
        5 => name!("Buff_Perk_ProjectileDamageBoost_Small_C"),
        6 => name!("Buff_Perk_ProjectileKnockbackBoost_Small_C"),
        7 => name!("Buff_Sniper_C"),
        8 => name!("Buff_Perk_HorizontalDamageBoost_C"),
        9 => name!("Buff_Perk_UpwardDamageBoost_C"),
        10 => classes::BULLY,
        11 => name!("Buff_PaintedTarget_C"),
        12 => name!("Buff_Perk_ChargeArmorBreak_C"),
        13 => name!("Buff_LastStand_C"),
        14 => name!("Mutator_Boost_AttacksBreakArmor_C"),
        15 => classes::COMBO_STARTER,
        16 => classes::FINISHER,
        17 => classes::SPEC_OPS,
        18 => classes::THICK_SKIN,
        20 => classes::BACK_OFF,
        21 => name!("Mutator_GreyHealth_C"),
        22 => name!("Buff_DodgeArmor_C"),
        23 => name!("Buff_DodgeReflect_C"),
        24 => name!("Buff_ProjectileBlock_C"),
        26 => name!("Buff_Perk_JumpCount_C"),
        28 => classes::FLEET_FOOT,
        29 => name!("Mutator_Boost_AdditionalAirSpecial_C"),
        30 => classes::FEATHER_FALL,
        32 => name!("Buff_RefreshingKnockOut_C"),
        33 => classes::QUICK_DRAW,
        35 => name!("Mutator_BigHeadAbilityBoost_C"),
        36 => name!("Buff_Perk_AbilityRefundOnHit_C"),
        37 => name!("Buff_Perk_AbilityRefundOnDodge_C"),
        38 => name!("Buff_Perk_AbilityRefundOnDebuffHit_C"),
        39 => classes::QUICK_CHARGE,
        40 => name!("Mutator_Boost_ChargeFreeze_C"),
        42 => name!("Buff_ProjectileToMeleeFire_C"),
        43 => name!("Buff_IceProjectile_C"),
        44 => name!("Buff_ProjectileApplyBuffAfterGrounded_C"),
        45 => name!("Mutator_Boost_IceGauntlets_C"),
        46 => classes::CHAIN_LIGHTNING,
        47 => classes::BURNING_COMBO,
        48 => name!("Buff_CollateralDamage_C"),
        51 => name!("Buff_KnockOutBounce_C"),
        68 => classes::GRAPPLER,
        101 => classes::GLASS_CANNON,
        102 => classes::FEATHERWEIGHT_PACT,
        103 => classes::BLOOD_PRICE,
        105 => name!("Mutator_Miniature_C"),
        106 => classes::OVERCLOCK,
        _ => return None,
    })
}

/// A card taken (its new level already in the build): its class's stack on the player, a relic's grant, the
/// player's seams, and what else the card gives at its take.
pub fn on_take(w: &mut World, f: FighterId, id: CardId) {
    if let Some(cls) = class_of(id) {
        give_perk_stack(w, f, cls, 1);
    }
    if let Some(rl) = relics::of_card(id) {
        relics::grant(w, rl);
    }
    match id {
        MINIATURE_ME => {
            give_perk_stack(w, f, classes::MINIATURE_ME, 1);
        }
        MOMENTUM => {
            // (a level's class replaces the one below: its stacks start over at the next ring-out)
            let l = level_of(run(w), MOMENTUM);
            if l >= 2 {
                remove_buff(w, f, Some(classes::MOMENTUM[usize::from(l) - 2]), None);
            }
        }
        _ => {}
    }
    set_seams(run_mut(w));
}

// Unverified: the rule cards' values below are set by eye.
/// The share of the damage dealt the player heals by level of Vampire's Kiss.
const LIFESTEAL: [Real; 4] = [0.0, 0.1, 0.2, 0.3];
/// The damage off the player per ring-out by level of Ring-Out Snack.
const SNACK: [Real; 4] = [0.0, 4.0, 7.0, 10.0];
/// The gold more in 100 by level of Bounty Hunter.
const BOUNTY: [i32; 4] = [0, 20, 40, 60];
/// The XP more in 100 by level of Scholar.
const XP_MORE: [i32; 4] = [0, 20, 40, 60];
/// The share of the knockback the player takes by level of Anchor.
const ANCHOR_SHARE: [Real; 4] = [1.0, 0.9, 0.8, 0.7];
/// The seconds of armor at a wave's start by level of Armored Start.
const ARMOR_SECONDS: [Real; 4] = [0.0, 5.0, 10.0, 15.0];
/// The +1 ammo a level of Deep Pockets gives each ammo row.
const POCKETS: [Real; 4] = [0.0, 1.0, 2.0, 3.0];
/// Rage Engine's charge rate and rage length by level.
const RAGE: [Real; 4] = [1.0, 1.25, 1.5, 1.75];
/// Blood Price's share of a heal.
const BLOOD_HEAL: Real = 0.5;
/// Bounty Board's factor on gold.
const BOARD_GOLD: i32 = 2;
/// The build's class an Armored Start gives (an armor token's) and Bounty Board's enemy class (Double Damage).
const ARMOR_PACK: Name = name!("Buff_ArmorPack_C");
const DOUBLE_DAMAGE: Name = name!("Mutator_Boost_WeakenOnHit_C");

fn at<T: Copy>(t: &[T; 4], level: u8) -> T {
    t[usize::from(level).min(3)]
}

/// The run of a World whose player is `f`, None outside a run or for another fighter.
fn player_run(w: &World, f: FighterId) -> Option<&GauntletRun> {
    w.gauntlet.as_deref().filter(|r| r.player == Some(f))
}

/// The player's seams from the build: Anchor's and Featherweight Pact's share of the knockback taken, Moon Boots,
/// Dodge Frenzy.
fn set_seams(r: &mut GauntletRun) {
    let pact = if level_of(r, FEATHERWEIGHT_PACT) > 0 { crate::world::own_rules::FEATHERWEIGHT } else { 1.0 };
    r.seams.knockback = at(&ANCHOR_SHARE, level_of(r, ANCHOR)) * pact;
    r.seams.moon_jump = level_of(r, MOON_BOOTS) > 0;
    r.seams.dodge_frenzy = level_of(r, DODGE_FRENZY) > 0;
}

/// The share of the damage fighter `f` deals that heals it: the player's Vampire's Kiss, Blood Price's half (0 for
/// another fighter, or in a World with no run).
pub fn lifesteal(w: &World, f: FighterId) -> Real {
    player_run(w, f).map_or(0.0, |r| at(&LIFESTEAL, level_of(r, VAMPIRES_KISS)) * heal_mult(r))
}

/// The damage off the player at an enemy's ring-out (Ring-Out Snack, Blood Price's half).
pub fn snack(r: &GauntletRun) -> Real {
    at(&SNACK, level_of(r, RING_OUT_SNACK)) * heal_mult(r)
}

/// `gold` earned: Bounty Hunter's share more, Bounty Board's double, counted in hundredths so that a small sum's
/// share carries to the next (2 gold at +20 % is 2.4: 2 now, 0.4 kept).
pub fn pay(r: &mut GauntletRun, gold: i32) {
    let board = if level_of(r, BOUNTY_BOARD) > 0 { BOARD_GOLD } else { 1 };
    let part = r.gold_part + gold * board * (100 + at(&BOUNTY, level_of(r, BOUNTY_HUNTER)));
    r.gold += part / 100;
    r.gold_part = part % 100;
}

/// A wave's start: Pie Tin's pie in the player's hand, Armored Start's armor.
pub fn wave_start(w: &mut World) {
    let r = run(w);
    let Some(p) = r.player else { return };
    let (pie, armor) = (level_of(r, PIE_TIN) > 0, at(&ARMOR_SECONDS, level_of(r, ARMORED_START)));
    if pie {
        crate::world::items::spawn_and_equip_item(w, p, name!("Item_Pie_C"));
    }
    if armor > 0.0 {
        spawn_buff(w, p, ARMOR_PACK, armor, None, Some(p), true, None);
    }
}

// ---- G2 seams the flow calls (`docs/gauntlet-plan.md` "G2 shapes")

/// An enemy `enemy` of `tier` rung out in a Fight (its quota, XP and gold counted): Ability Frenzy's and Momentum's
/// timed classes, a Giant Growth step every [`classes::GROWTH_EVERY`] of the player's ring-outs.
// Unverified: Ability Frenzy and Momentum count any enemy's ring-out, Giant Growth only those the player scored
// (its PlayerState RingOuts).
pub fn on_ring_out(w: &mut World, enemy: FighterId, tier: EnemyTier) {
    let _ = (enemy, tier);
    let r = run(w);
    let Some(p) = r.player else { return };
    let (frenzy, momentum, growth) = (level_of(r, ABILITY_FRENZY), level_of(r, MOMENTUM), level_of(r, GIANT_GROWTH));
    if frenzy > 0 {
        spawn_buff(w, p, classes::ABILITY_FRENZY, classes::FRENZY_SECONDS, Some(1), Some(p), true, None);
    }
    if momentum > 0 {
        let cls = classes::MOMENTUM[usize::from(momentum.min(3)) - 1];
        spawn_buff(w, p, cls, classes::MOMENTUM_SECONDS, Some(1), Some(p), true, None);
    }
    let outs = w.fighter(p).stats.ring_outs;
    if growth > 0 && outs > 0 && outs % classes::GROWTH_EVERY == 0 {
        give_perk_stack(w, p, classes::GIANT_GROWTH, 1);
    }
}

/// A wave's clear (behind its heal): no card acts on one yet.
pub fn on_clear(w: &mut World) {
    let _ = w;
}

/// Enemy `enemy` of `tier` spawned (its tier's class given): Bounty Board's Double Damage on it.
pub fn on_enemy_spawn(w: &mut World, enemy: FighterId, tier: EnemyTier) {
    let _ = tier;
    if level_of(run(w), BOUNTY_BOARD) > 0 {
        give_perk_stack(w, enemy, DOUBLE_DAMAGE, 1);
    }
}

/// `xp` earned, Scholar's share more (in hundredths kept in `GauntletRun::xp_part`, as `pay`'s gold): the XP to gain.
pub fn scholar(r: &mut GauntletRun, xp: i32) -> i32 {
    let part = r.xp_part + xp * (100 + at(&XP_MORE, level_of(r, SCHOLAR)));
    r.xp_part = part % 100;
    part / 100
}

/// The share of a heal the player gets (Blood Price's half): the flow's heals (a clear's, the shop's) take it, and
/// so do the cards' own ([`lifesteal`], [`snack`]).
pub fn heal_mult(r: &GauntletRun) -> Real {
    if level_of(r, BLOOD_PRICE) > 0 { BLOOD_HEAL } else { 1.0 }
}

/// Lucky's level: the draft's rarity weights move up by it, and a chest's chance (`chest::on_ring_out`) rises.
pub fn luck(r: &GauntletRun) -> u8 {
    level_of(r, LUCKY)
}

// ---- the cards' hooks in shared code (each 0 or x1 outside a run and for another fighter)

/// Deep Pockets: the more MaxCount fighter `f`'s ammo rows have (`fighter::control::ability_row`), 0 but for the
/// run's player.
pub fn more_ammo(w: &World, f: FighterId) -> Real {
    player_run(w, f).map_or(0.0, |r| at(&POCKETS, level_of(r, DEEP_POCKETS)))
}

/// Rage Engine: the factor on fighter `f`'s rage charge rate and its rage's length (`combat::defense`), 1 but for
/// the run's player.
pub fn rage_mult(w: &World, f: FighterId) -> Real {
    player_run(w, f).map_or(1.0, |r| at(&RAGE, level_of(r, RAGE_ENGINE)))
}

/// Minion `m` of `owner` spawned (`world::pawns::spawn_minion`): Summoner's class on the player's, a stack a level.
pub fn on_minion(w: &mut World, m: FighterId, owner: FighterId) {
    let level = player_run(w, owner).map_or(0, |r| level_of(r, SUMMONER));
    if level > 0 {
        spawn_buff(w, m, classes::SUMMONER, 0.0, Some(i32::from(level)), Some(owner), true, None);
    }
}
