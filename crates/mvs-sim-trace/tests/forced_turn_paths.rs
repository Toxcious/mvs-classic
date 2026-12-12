//! A directional attack against the held stick (`fighter/moves/physics.rs` `pawn_move_input`, RotationLockedFromRightStick):
//! no trace record carries a forced press out of an evade. A fresh World, the fighter holding left in the air, an
//! "attack right" press with and without an air evade first; the attack must face right either way. Without a store
//! the test checks nothing and says so.

use mvs_sim::input::{AttackBtn, InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

/// The facing (and whether a montage plays) on each of the 20 ticks after the press, or `None` without a store.
fn facings(dodge: bool, wait: usize) -> Option<Vec<(f32, bool)>> {
    let setup = MatchSetup { players: vec![player("shaggy", false), player("shaggy", true)], ..MatchSetup::default() };
    let mut h: Harness = harness::fresh(&setup, 1)?;
    let f = h.fighter(0);
    for _ in 0..30 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let left = InputState { x: -1.0, rsx: Some(0.0), rsy: Some(0.0), ..NO_INPUT };
    h.step(&[InputState { jump: true, ..left }, NO_INPUT]);
    for _ in 0..8 {
        h.step(&[left, NO_INPUT]);
    }
    if dodge {
        h.step(&[InputState { dodge: true, ..left }, NO_INPUT]);
    }
    for _ in 0..wait {
        h.step(&[left, NO_INPUT]);
    }
    assert!(h.w.fighter(f).body.facing_dir < 0.0, "holding left faces left");
    let press =
        InputState { attack: true, force_dir: Some(2), force_press: Some(AttackBtn::Attack), force: true, ..left };
    h.step(&[press, NO_INPUT]);
    let mut out = Vec::new();
    for _ in 0..20 {
        let me = h.w.fighter(f);
        out.push((me.body.facing_dir, me.montages.montage.is_some()));
        h.step(&[InputState { attack: true, ..left }, NO_INPUT]);
    }
    Some(out)
}

/// Out of an air evade the stopped evade's proxy clears the attack's BeginAttack before its attacking flag begins;
/// the right-stick lock still keeps MoveX from turning the attack back.
#[test]
fn a_directional_attack_out_of_an_air_evade_keeps_its_side() {
    let Some(plain) = facings(false, 2) else {
        eprintln!("no store: nothing checked");
        return;
    };
    assert!(plain[0].1 && plain[0].0 > 0.0, "without an evade the attack faces right");
    for wait in [2, 8, 14] {
        let after = facings(true, wait).unwrap();
        assert!(after[0].1, "an attack started (wait {wait})");
        assert!(after.iter().take(15).all(|&(d, _)| d > 0.0), "the attack keeps facing right (wait {wait})");
    }
}
