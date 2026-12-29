//! A directional attack against the held stick (`fighter/moves/physics.rs` `pawn_move_input`, RotationLockedFromRightStick):
//! no trace record carries a forced press out of an evade. A fresh World, the fighter holding left in the air, an
//! "attack right" press with and without an air evade first; the attack must face right either way. Without a store
//! the test checks nothing and says so.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::input::{AttackBtn, Btn, INPUT_BYTES, InputState, NO_INPUT, Order, decode_input, encode_input};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

/// Up Attack then Left Special out of a right evade. Losing Up to the second binding makes the
/// first press read the held right direction instead and jab underneath the jumping opponent.
#[test]
fn each_directional_press_out_of_an_evade_uses_its_own_direction() {
    let setup = MatchSetup {
        players: vec![
            MatchPlayer { team: Some(0), ..player("shaggy", false) },
            MatchPlayer { team: Some(1), ..player("batman", false) },
        ],
        rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_800_101, "m011") else { return };
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    let (shaggy, batman) = (h.fighter(0), h.fighter(1));
    let right = InputState { x: 1.0, ..NO_INPUT };
    let left = InputState { x: -1.0, ..NO_INPUT };
    for t in 0..20 {
        h.step(&[InputState { dodge: t == 2, ..right }, InputState { jump: t == 13, ..left }]);
    }
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(20, &h.w);
    let mut both = InputState { attack: true, special: true, ..right };
    both.set_press_dir(AttackBtn::Attack, 0, true);
    both.set_press_dir(AttackBtn::Special, 3, true);
    let order = |a, b| Some(Order { btns: [Some(a), Some(b), None, None, None], len: 2, ..Order::default() });
    both.order = order(Btn::Special, Btn::Attack);
    h.step(&[both, left]);
    let m = active_montage_name(&h.w, shaggy).expect("Left Special");
    assert_eq!(h.w.names.str(m), "Shaggy_Charge_Montage");
    assert!(h.w.fighter(shaggy).body.facing_dir < 0.0);

    assert!(ring.load(20, &mut h.w));
    both.order = order(Btn::Attack, Btn::Special);
    h.step(&[both, left]);
    let m = active_montage_name(&h.w, shaggy).expect("Up Attack");
    assert_eq!(h.w.names.str(m), "Shaggy_Heavy_U_Montage");
    let straight = hash_of(&h.w);

    assert!(ring.load(20, &mut h.w));
    let mut bytes = [0; INPUT_BYTES];
    encode_input(&both, &mut bytes);
    h.step(&[decode_input(&bytes), left]);
    assert_eq!(hash_of(&h.w), straight);
    for t in 21..=31 {
        let travel = if t < 23 { right } else { NO_INPUT };
        let held = InputState { attack: t == 21, special: t == 21, ..travel };
        assert_eq!(h.w.fighter(batman).stats.damage, 0.0);
        h.step(&[held, if t < 27 { left } else { NO_INPUT }]);
    }
    assert!(h.w.fighter(batman).stats.damage > 0.0);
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
