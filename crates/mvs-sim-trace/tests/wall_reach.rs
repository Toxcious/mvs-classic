//! BaseFighter HandleWallSlideCheck measures wall reach during Rick's PolymorphGrenade enlargement.

use mvs_sim::combat::buffs::spawn_buff;
use mvs_sim::fighter::{cap_half, cap_radius, moves, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::narrow;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn enlargement_extends_wall_reach_without_raising_the_trace() {
    let player = |name: &str| MatchPlayer { character: Some(name.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("rick"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    let f = h.fighter(0);
    set_grounded(&mut h.w, f, false);
    let right = narrow(h.w.stage.ground.right);
    // BaseFighter @80854, @81251. The trace's bottom just clears the ledge at this centre height.
    let edge_y = narrow(h.w.stage.ground.top) - cap_half(&h.w, f) * 0.45 + 60.0;
    let radius = cap_radius(&h.w, f);
    let fi = h.w.fighter_mut(f);
    fi.body.facing_dir = -1.0;
    fi.air.last_move_in = -1.0;
    fi.body.vy = -100.0;
    fi.body.x = right + radius + 35.0;
    fi.body.y = edge_y - 5.0;
    assert!(moves::wall_trace(&h.w, f), "ordinary reach just below the ledge");
    h.w.fighter_mut(f).body.x = right + radius * 1.4 + 35.0;
    assert!(!moves::wall_trace(&h.w, f), "beyond ordinary reach");

    // PolymorphGrenade @728-949. The extra reach comes from the scaled radius (@80965-81015).
    let buff = h.w.lit("Buff_Enlarge_C");
    spawn_buff(&mut h.w, f, buff, 3.75, Some(1), Some(f), true, None).expect("Rick enlarges himself");
    assert!(cap_radius(&h.w, f) > radius);
    h.w.fighter_mut(f).body.y = edge_y + 5.0;
    assert!(!moves::wall_trace(&h.w, f), "still above the ledge");
    let fi = h.w.fighter_mut(f);
    fi.body.y = edge_y - 5.0;
    fi.jump.jumps = 2;
    fi.air.air_evades = 2;
    fi.air.air_specials = 2;
    moves::wall_slide_check(&mut h.w, f, &[]);
    let fi = h.w.fighter(f);
    assert!(fi.wall.wall_sliding, "the enlarged fighter reaches the wall at the same height");
    assert_eq!((fi.jump.jumps, fi.air.air_evades, fi.air.air_specials), (0, 0, 0));
}
