//! C017_AntenaBolts spends the Giant's bolts and restarts the running ammo timer before triggering slot 0.

use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn spending_bolts_restarts_the_fifteen_second_recharge() {
    let giant = |team| MatchPlayer { character: Some("irongiant".into()), team: Some(team), ..MatchPlayer::default() };
    let players = vec![giant(0), giant(1)];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
    let fighters = [h.fighter(0), h.fighter(1)];
    let bolts = |h: &harness::Harness| fighters.map(|f| h.w.fighter(f).abilities.abilities[0].ammo);
    for _ in 0..600 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(bolts(&h), [2.0, 2.0]);
    assert!(fighters.iter().all(|&f| h.w.fighter(f).abilities.abilities[0].ammo_cooldown));

    // Only the first Giant uses neutral special. The second keeps the original recharge deadline.
    h.step(&[InputState { special: true, ..NO_INPUT }, NO_INPUT]);
    assert_eq!(bolts(&h), [0.0, 2.0]);
    // The actor spawns after this frame's ability timers. The next boundary arms the
    // pending timer, then 900 ticks elapse before it grants another bolt.
    for _ in 0..900 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(bolts(&h), [0.0, 3.0], "the original deadline passed, the new one has a tick left");
    h.step(&[NO_INPUT; 2]);
    assert_eq!(bolts(&h), [1.0, 3.0]);
}
