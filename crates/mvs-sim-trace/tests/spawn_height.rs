//! PandaGameMode adds the pawn's SpawnOffset to the player start on both entry and respawn.

use mvs_sim::fighter::grounded;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::flow;
use mvs_sim_trace::harness;

#[test]
fn iron_giant_starts_and_respawns_above_the_stage_markers() {
    let player =
        |key: &str, team| MatchPlayer { character: Some(key.to_owned()), team: Some(team), ..Default::default() };
    let setup = MatchSetup { players: vec![player("irongiant", 0), player("shaggy", 1)], ..Default::default() };
    let Some(mut h) = harness::fresh_on(&setup, 1, "m011_smallnoplat") else { return };
    let giant = h.fighter(0);
    let shaggy = h.fighter(1);

    // Both starts clear the floor when the offset is applied before the floor check.
    assert_eq!(h.w.fighter(giant).body.y, h.w.stage.spawns[0].y + 250.0);
    assert!(!grounded(&h.w, giant));
    assert_eq!(h.w.fighter(shaggy).body.y, h.w.stage.spawns[1].y);
    for _ in 0..30 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(grounded(&h.w, giant));

    flow::respawn(&mut h.w, giant);
    flow::respawn(&mut h.w, shaggy);
    assert_eq!(h.w.fighter(giant).body.y, h.w.stage.respawns[0].y + 250.0);
    assert_eq!(h.w.fighter(shaggy).body.y, h.w.stage.respawns[1].y);
    for _ in 0..3 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(!grounded(&h.w, giant), "from the unadjusted marker he already lands on tick three");
}
