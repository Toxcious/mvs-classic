//! What a montage does to the movement layer's states (`fighter/anim/machines.rs`): the beta's rules ask the linked
//! anim instance for its own montages, which are none, and count the main instance's (`is_montage_playing`). So a wall
//! jump's rise stays in AirState's Jump1 under its montage, and a montage of a group play counts like any other.
//! Without a store or the baseline it checks nothing.

use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::GroundState;
use mvs_sim::fighter::anim::grouped::{play_grouped, stop_grouped};
use mvs_sim::fighter::is_montage_playing;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim_trace::harness;

/// Rising from a wall jump, its montage playing.
fn rising(w: &World, f: FighterId) -> bool {
    let x = w.fighter(f);
    let jump = x.montages.dash_montage.as_ref().is_some_and(|m| w.names.str(m.montage.name).contains("WallJump"));
    jump && x.moves.cmd_jumped && x.jump.jumps == 1 && x.body.vy > 0.0 && !x.wall.wall_sliding
}

#[test]
fn a_wall_jumps_rise_stays_in_jump1() {
    let first = |w: &World| w.pawns.as_ref().unwrap_or(&w.players).first().is_some_and(|&f| rising(w, f));
    let Some(mut h) = harness::at_baseline_where("tut-walls", 0, first) else { return };
    let f = h.fighter(0);
    // (AirState is entered at Fall, whose first update takes no transition)
    let mut n = 0;
    h.step_recorded();
    h.step_recorded();
    while rising(&h.w, f) {
        assert_eq!(h.w.fighter(f).sm.gs, GroundState::Jump1, "frame {}", h.frame_index());
        n += 1;
        h.step_recorded();
    }
    assert!(n > 3, "the rise lasts: {n} frames");
}

#[test]
fn a_montage_of_a_group_play_counts_until_it_stops() {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("jake"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..300 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    assert!(!is_montage_playing(&h.w, f), "standing");
    let struggle = h.w.names.get("Jake_Eat_Attack_Struggle_Montage").expect("Jake's montage");
    play_grouped(&mut h.w, f, struggle, true, false);
    assert!(is_montage_playing(&h.w, f), "the struggle plays");
    stop_grouped(&mut h.w, f, None, 0.1);
    assert!(!is_montage_playing(&h.w, f), "it blends out");
}
