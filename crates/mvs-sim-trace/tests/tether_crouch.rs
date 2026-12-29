//! Reindog's TetherProjectile checks the live root capsule for both Cylinder and PlayerAttachCollision.

use mvs_sim::actors::tether_shape::{rect_hits, sphere_hits};
use mvs_sim::fighter::cap_half;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::{Real, World};
use mvs_sim_trace::harness;

#[test]
fn crouching_under_reindogs_tether_clears_the_beam_and_attach_sphere() {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("creature"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..30 {
        h.step(&[NO_INPUT; 2]);
    }
    let s = h.fighter(1);
    let b = &h.w.fighter(s).body;
    assert!(b.on_floor && !h.w.fighter(s).capsule.cmc_crouched);
    let x = b.x;
    let feet = b.y - cap_half(&h.w, s);
    // Test the two shapes separately, each centered over Shaggy with the same lower edge.
    let hits = |w: &World, bottom: Real| {
        let beam = rect_hits(w, x - 300.0, bottom + 25.0, 1.0, 0.0, 600.0, 25.0, s);
        let attach = sphere_hits(w, x, bottom + 400.0, 400.0, s);
        (beam, attach)
    };
    // His capsule reaches 380 standing and 148 crouched. Keeping the standing height
    // around the lowered center would still reach 264.
    assert_eq!(hits(&h.w, feet + 195.0), (true, true));
    for _ in 0..5 {
        h.step(&[NO_INPUT, InputState { y: -1.0, down_btn: true, ..NO_INPUT }]);
    }
    assert!(h.w.fighter(s).capsule.cmc_crouched);
    assert_eq!(hits(&h.w, feet + 195.0), (false, false));
    assert_eq!(hits(&h.w, feet + 125.0), (true, true));
}
