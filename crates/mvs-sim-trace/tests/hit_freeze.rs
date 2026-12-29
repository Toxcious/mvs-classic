//! A fighter enters a live projectile before its movement pass. The world's timer starts at frame end.

use mvs_sim::fighter::set_grounded;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

#[test]
fn spit_hits_a_second_fighter_on_the_last_frame_of_a_mid_frame_pause() {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let players = vec![player("creature", 0), player("shaggy", 1), player("shaggy", 1)];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..Default::default() }, 1) else { return };
    let idle = [NO_INPUT; 3];
    for _ in 0..10 {
        h.step(&idle);
    }
    let (owner, first, second) = (h.fighter(0), h.fighter(1), h.fighter(2));
    for f in [first, second] {
        set_grounded(&mut h.w, f, false);
        let b = &mut h.w.fighter_mut(f).body;
        b.x = 900.0;
        b.y = 500.0;
    }
    let cls = h.w.lit("CreatureSpit_C");
    let dir = [Some(0.0), Some(1.0), Some(0.0)];
    let id = comp_spawn_projectile(&mut h.w, owner, cls, 0.0, 500.0, dir, 1800.0, 1800.0, None).expect("spit");
    assert!(h.w.actors.projectiles.get(id).unwrap().hit_pause.is_none());

    h.w.fighter_mut(first).body.x = 0.0;
    h.step(&idle);
    let damage = h.w.fighter(first).stats.damage;
    assert!(damage > 0.0, "the first fighter entered the shot");
    let p = h.w.actors.projectiles.get(id).expect("paused spit");
    assert!(p.destroy_after_pause);
    assert_eq!((p.x, p.y), (0.0, 500.0), "the overlap came before projectile movement");

    // Comp_HitPause @984 sets a world timer. Its first delta is the frame after contact.
    let n = mvs_sim::combat::hit::timer_count(0.1);
    for _ in 1..n {
        h.step(&idle);
    }
    assert_eq!(h.w.fighter(second).stats.damage, 0.0);
    let b = &mut h.w.fighter_mut(second).body;
    b.x = 0.0;
    b.y = 500.0;
    h.step(&idle);
    assert!(h.w.fighter(second).stats.damage > 0.0, "the spit still hits before the timer expires");
    assert_eq!(h.w.fighter(first).stats.damage, damage, "HitEachActorOnlyOnce");

    // The second hit restarts the pause timer. Without another hit it expires on time.
    for left in (1..=n).rev() {
        let p = h.w.actors.projectiles.get(id).expect("renewed pause");
        assert_eq!(p.hit_pause, Some(left));
        assert!(p.destroy_after_pause);
        h.step(&idle);
    }
    assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead));
}
