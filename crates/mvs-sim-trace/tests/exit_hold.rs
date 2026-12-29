//! Buff_HeldByEnemy binds both fighters' OnExitedArena after the grab attaches.
//! Black Adam's C021GrabHit @3006 uses a data-only child that holds its victim above him.

use mvs_sim::combat::buffs::{buff_of, spawn_buff};
use mvs_sim::combat::holds::{hold_exited_arena, hold_follow};
use mvs_sim::fighter::{capsule_half, moves::recall_move};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules};
use mvs_sim::world::blast;
use mvs_sim_trace::harness;

#[test]
fn the_holders_ring_out_releases_the_attached_fighter_at_once() {
    let player = |key: &str| MatchPlayer { character: Some(key.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player("blackadam"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 2.0, duration: 420.0, stocks: false }),
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (holder, held) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Held_By_C021_C");
    spawn_buff(&mut h.w, held, cls, 1.0, Some(0), Some(holder), true, None).expect("a grab");

    // The parent's Delay(0.033) @4747 has yet to resume at @15 and bind Ringed Out.
    hold_exited_arena(&mut h.w, holder);
    assert!(buff_of(&h.w, held, cls).is_some());
    for _ in 0..2 {
        h.step(&[NO_INPUT; 2]);
    }
    let grab = h.w.fighter(held).holds.hold.as_ref().expect("still held");
    assert!(grab.bound && grab.attached && h.w.fighter(held).buffs.grappled);

    // Just the holder crosses the lower edge. The victim is still inside the blast box.
    let y = h.w.stage.blast_outer.bottom - capsule_half(&h.w, holder) - 1.0;
    recall_move(&mut h.w, holder, 0.0, y);
    hold_follow(&mut h.w, &[held]);
    assert_ne!(blast::blast_overlaps(&h.w, held) & 1, 0);
    blast::check_blast(&mut h.w, holder);
    assert!(h.w.fighter(holder).life.dead > 0.0);
    assert_eq!(h.w.fighter(held).life.dead, 0.0);
    assert!(buff_of(&h.w, held, cls).is_none(), "Ringed Out @7586 destroys the hold before respawn");
    assert!(h.w.fighter(held).holds.hold.is_none());
    assert!(!h.w.fighter(held).buffs.grappled);
    assert!(h.w.fighter(holder).holds.hold_victims.is_empty());
}
