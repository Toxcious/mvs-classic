//! Perks as a match gives them, the paths no recorded match runs: the ability cooldown perks' amounts on the player and
//! the team-mate, Rick's downward whip hit, Finn's gem and Velma's first clue. The expected values are the build's
//! (the buffs' class defaults and graphs). Without a store the tests check nothing and say so.

use mvs_sim::chars::velma::evidence::evidence_count;
use mvs_sim::combat::buffs::buff_signal;
use mvs_sim::fighter::control::set_ability_cooldown;
use mvs_sim::input::{Btn, Dir, InputState, NO_INPUT, Order};
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, team: u8, perks: &[&str]) -> MatchPlayer {
    let perks = perks.iter().map(|p| (*p).to_owned()).collect();
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), perks, ..MatchPlayer::default() }
}

fn started(players: Vec<MatchPlayer>, ticks: usize) -> Option<Harness> {
    let n = players.len();
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 5)?;
    for _ in 0..ticks {
        h.step(&vec![NO_INPUT; n]);
    }
    Some(h)
}

/// The full cooldown of the slot 0 of the first two players (a pair of Batmen), with these perks each.
fn full_cooldowns(a: &[&str], b: &[&str]) -> Option<[f32; 2]> {
    let h = started(vec![player("batman", 0, a), player("batman", 0, b), player("superman", 1, &[])], 5)?;
    Some([0, 1].map(|n| h.w.fighter(h.fighter(n)).abilities.abilities[0].active_cd))
}

/// AbilityCooldownReduction_Small: 0.9 for the whole team with one copy, 0.85 with the ally's too.
#[test]
fn the_cooldown_perk_shortens_the_teams_cooldowns() {
    const PERK: &str = "Perk_General_AbilityCooldownReduction_Small";
    let Some(base) = full_cooldowns(&[], &[]) else { return };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    let one = full_cooldowns(&[PERK], &[]).expect("a store");
    let two = full_cooldowns(&[PERK], &[PERK]).expect("a store");
    for n in 0..2 {
        assert!(base[n] > 0.0);
        assert!(near(one[n], base[n] * 0.9), "one copy: {} of {}", one[n], base[n]);
        assert!(near(two[n], base[n] * 0.85), "two copies: {} of {}", two[n], base[n]);
    }
}

/// AbilityRefundOnDodge: an evaded attack gives 10% of the full cooldown back, to the ally as well.
#[test]
fn a_dodge_refunds_the_teams_cooldowns() {
    let perks = ["Perk_General_AbilityRefundOnDodge"];
    let players = vec![player("batman", 0, &perks), player("batman", 0, &[]), player("superman", 1, &[])];
    let Some(mut h) = started(players, 5) else { return };
    let fs = [h.fighter(0), h.fighter(1)];
    let full = h.w.fighter(fs[0]).abilities.abilities[0].active_cd;
    for f in fs {
        set_ability_cooldown(&mut h.w, f, 0, full * 0.5);
    }
    buff_signal(&mut h.w, fs[0], BuffSignal::EvadedAttack, BuffSignalArg::default());
    for f in fs {
        let left = h.w.fighter(f).abilities.abilities[0].cd_frames / 60.0;
        assert!((left - full * 0.4).abs() < 0.05, "{left} s left of {full}");
    }
}

/// One fully charged attack in a direction on a foe held just in front: the vertical launch of each hit (0 for one
/// that launches nobody), and whether an item (Finn's gem) appeared.
fn full_charge(c: &str, perks: &[&str], x: f32, y: f32) -> Option<(Vec<f32>, bool)> {
    let mut h = started(vec![player(c, 0, perks), player("superman", 1, &[])], 200)?;
    let (f, v) = (h.fighter(0), h.fighter(1));
    let dir = if h.w.fighter(v).body.x >= h.w.fighter(f).body.x { 1.0 } else { -1.0 };
    let (mut hits, mut gem) = (Vec::new(), false);
    for t in 0..200 {
        let mut i = NO_INPUT;
        if t < 100 {
            h.w.fighter_mut(v).body.x = h.w.fighter(f).body.x + dir * 130.0;
            i = InputState { x: x * dir, y, attack: true, atk_dir: (y > 0.0).then_some(Dir::Up), ..NO_INPUT };
        }
        if t == 0 {
            let mut btns = [None; 5];
            btns[0] = Some(Btn::Attack);
            i.order = Some(Order { len: 1, btns, ..Order::default() });
        }
        let before = h.w.fighter(v).stats.damage;
        h.step(&[i, NO_INPUT]);
        if h.w.fighter(v).stats.damage != before {
            hits.push(h.w.fighter(v).hit.launch.as_ref().map_or(0.0, |l| l.vy));
        }
        gem |= h.w.actors.items.iter().count() > 0;
    }
    Some((hits, gem))
}

/// C020_ChargedWithPerk: the fully charged whip's second hit sends the foe down instead of up (its (0, 1) becomes
/// (0, -1)); the floor then bounces the foe, which is a hit of its own.
#[test]
fn ricks_whip_perk_turns_the_full_charges_second_hit_down() {
    let Some((plain, _)) = full_charge("rick", &[], 0.0, 1.0) else { return };
    let (perk, _) = full_charge("rick", &["Perk_C020_Whip"], 0.0, 1.0).expect("a store");
    assert!(plain.len() == 2 && plain[1] > 0.0, "{plain:?}");
    assert!(perk.len() == 3 && perk[0] == plain[0] && perk[1] == -plain[1] && perk[2] > 0.0, "{perk:?}");
}

/// Buff_Finn_GemOnCharge: a fully charged ground attack that hits throws a gem.
#[test]
fn finns_full_charge_throws_a_gem_with_the_perk() {
    let Some((hits, gem)) = full_charge("finn", &[], 1.0, 0.0) else { return };
    assert_eq!((hits.len(), gem), (1, false));
    assert_eq!(full_charge("finn", &["Perk_Finn_GemOnCharge"], 1.0, 0.0), Some((hits, true)));
}

/// Buff_Studied: a Velma with no clue starts with one.
#[test]
fn velma_studied_starts_with_a_clue() {
    let clues = |p: &[&str]| {
        let h = started(vec![player("velma", 0, p), player("superman", 1, &[])], 60)?;
        evidence_count(&h.w, h.fighter(0))
    };
    let Some(none) = clues(&[]) else { return };
    assert_eq!((none, clues(&["Perk_Velma_Studied"])), (0, Some(1)));
}
