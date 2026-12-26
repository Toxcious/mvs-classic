//! Jake holding two fighters at once: the second swallow's SpawnBuffActor meets the live Buff_JakEatSlow and spawns
//! none, and the slow still ends with the last release (a deviation from the build: `chars/jake/eat.rs`
//! add_held_fighters). From jake-jake; without a store the test checks nothing.

use mvs_sim::chars::jake::eat::{add_held_fighters, remove_held_fighter};
use mvs_sim::chars::jake::state::jake_of;
use mvs_sim::combat::buffs::buff_of;
use mvs_sim::input::InputState;
use mvs_sim::name;
use mvs_sim_trace::harness;

#[test]
fn the_slow_ends_with_the_last_of_two_released_fighters() {
    let Some(mut h) = harness::at_baseline("jake-jake", 5) else { return };
    let n = h.w.players.len();
    let jake = (0..n).map(|i| h.fighter(i)).find(|f| jake_of(&h.w, *f).is_some()).expect("a Jake");
    let others: Vec<_> = (0..n).map(|i| h.fighter(i)).filter(|f| *f != jake).take(2).collect();
    assert_eq!(others.len(), 2);
    let slowed = |h: &harness::Harness| buff_of(&h.w, jake, name!("Buff_JakEatSlow_C")).is_some();
    assert!(!slowed(&h));
    add_held_fighters(&mut h.w, jake, others[0]);
    assert!(slowed(&h), "one swallow slows");
    add_held_fighters(&mut h.w, jake, others[1]);
    assert!(slowed(&h));
    remove_held_fighter(&mut h.w, jake, others[0]);
    assert!(slowed(&h), "one still held");
    remove_held_fighter(&mut h.w, jake, others[1]);
    let idle = vec![InputState::default(); n];
    h.step(&idle);
    assert!(!slowed(&h), "both let go: no slow");
}
