//! Creature_AnimBP's COM spin reads IsFalling as Base_AnimBP does: with no speed along the stage, Reindog turns while
//! he falls and holds the angle while a stun holds him in the air or his movement is off.

use mvs_sim::chars::creature::state::{reindog, reindog_w};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

/// The spin after two updates in the air at rest, begun at -90, with `hold` set on each.
fn spin(hold: impl Fn(&mut mvs_sim::fighter::Fighter)) -> Option<f32> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("creature"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..400 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.y += 600.0;
    mvs_sim::fighter::set_grounded(&mut h.w, f, false);
    let s = reindog_w(&mut h.w, f);
    s.com_spin = true;
    s.spin_rotation = -90.0;
    for _ in 0..2 {
        hold(h.w.fighter_mut(f));
        h.step(&[NO_INPUT, NO_INPUT]);
        assert!(!h.w.fighter(f).body.on_floor, "in the air");
        assert!(reindog(&h.w, f).com_spin, "the spin is on");
    }
    Some(reindog(&h.w, f).spin_rotation)
}

#[test]
fn the_spin_holds_while_he_does_not_fall() {
    let Some(falling) = spin(|_| {}) else { return };
    assert!(falling < -90.0, "turns while he falls: {falling}");
    assert_eq!(spin(|x| x.buffs.suspended = true), Some(-90.0), "held by a stun");
    assert_eq!(spin(|x| x.moves.move_none = true), Some(-90.0), "movement off");
}
