//! Arya's copy of a victim's neutral attack (Buff_Disguise, AnimNotify_EquipFace NormalNeutral) spawns the class the
//! victim's montage spawns, with Arya as its owner: the classes whose entries are marked `foreign_owner` (their graphs
//! read the owner through the fighter casts alone). No baseline match has Arya copy these victims.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::combat::disguise::disguise_as;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::InputState;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

/// The spawned actors of class `cls` and owner `f`: projectiles and items.
fn owned(h: &Harness, f: FighterId, cls: &str) -> usize {
    let Some(c) = h.w.names.get(cls) else { return 0 };
    let p = h.w.actors.projectiles.iter().filter(|(_, p)| p.cls == c && p.owner == Some(f)).count();
    let i = h.w.actors.items.iter().filter(|(_, i)| i.cls == c && i.owner == Some(f)).count();
    p + i
}

/// The warnings of the World that name a refused spawn.
fn refused(h: &Harness) -> Vec<String> {
    h.w.warned.borrow().iter().filter(|m| m.contains("refused")).map(|m| m.to_string()).collect()
}

/// A fresh Arya against `victim`, landed, disguised as the victim; then, in the air (`air`: a jump, 6 ticks up)
/// or on the ground, the start of her copied neutral (Arya_CopyCat_Ground / _Air_montage, whose EquipFace plays the
/// victim's). Returns the harness and Arya.
fn copy(victim: &str, air: bool) -> Option<(Harness, FighterId)> {
    let setup = MatchSetup { players: vec![player("arya", false), player(victim, true)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let none = [InputState::default(), InputState::default()];
    for _ in 0..10 {
        h.step(&none);
    }
    let (a, v) = (h.fighter(0), h.fighter(1));
    disguise_as(&mut h.w, a, v, false);
    h.step(&none);
    if air {
        h.step(&[InputState { jump: true, ..InputState::default() }, InputState::default()]);
        for _ in 0..6 {
            h.step(&none);
        }
    }
    let m = h.w.lit(if air { "Arya_CopyCat_Air_montage" } else { "Arya_CopyCat_Ground_montage" });
    start_montage(&mut h.w, a, m, &PROXY_NONE, None);
    Some((h, a))
}

/// The copy's spawn of `cls`: one at least, owned by Arya, and no refused spawn. Returns the harness and Arya.
fn spawns(victim: &str, air: bool, cls: &str) -> Option<(Harness, FighterId)> {
    let (mut h, a) = copy(victim, air)?;
    let mut seen = false;
    for _ in 0..90 {
        h.step(&[InputState::default(), InputState::default()]);
        seen |= owned(&h, a, cls) > 0;
    }
    assert!(seen, "{victim} (air {air}): no {cls} of Arya");
    assert!(refused(&h).is_empty(), "{victim} (air {air}): {:?}", refused(&h));
    Some((h, a))
}

#[test]
fn batman_ground_throws_the_batarang() {
    spawns("batman", false, "Item_BatarangV2_C");
}

#[test]
fn batman_air_throws_the_batarang() {
    spawns("batman", true, "Item_BatarangV2_C");
}

#[test]
fn velma_air_throws_the_mark() {
    spawns("velma", true, "VelmaMarkProjectile_C");
}

/// The ground copy throws the mark (NoMarkProjectileVelmaCondition: Arya has none); a second copy while it lives
/// throws the aim projectile at it (MarkProjectileVelmaCondition reads Arya's Comp_Spawner list).
#[test]
fn velma_ground_throws_the_mark_then_the_aim_projectile() {
    let Some((mut h, a)) = spawns("velma", false, "VelmaMarkProjectile_C") else { return };
    assert_eq!(owned(&h, a, "VelmaMarkProjectile_C"), 1);
    let m = h.w.lit("Arya_CopyCat_Ground_montage");
    start_montage(&mut h.w, a, m, &PROXY_NONE, None);
    let mut seen = false;
    for _ in 0..60 {
        h.step(&[InputState::default(), InputState::default()]);
        seen |= owned(&h, a, "VelmaAimProjectile_C") > 0;
    }
    assert!(seen, "no VelmaAimProjectile_C of Arya");
    assert!(refused(&h).is_empty(), "{:?}", refused(&h));
}

#[test]
fn stripe_ground_throws_the_saw() {
    spawns("stripe", false, "C023B_SawBlade_EdgeTrace_StartOnGround_C");
}
