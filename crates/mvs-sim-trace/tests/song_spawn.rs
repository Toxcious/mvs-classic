//! Pawn_Garnet's Sing Sphere receives the new projectile's begin overlap before Comp_Spawner
//! enables its hit box. The same point-blank throw hits immediately without the song.

use mvs_sim::chars::garnet::garnet;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

#[test]
fn the_song_stops_a_new_sandwich_before_its_spawn_hit() {
    let players =
        ["garnet", "shaggy"].map(|c| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() }).to_vec();
    let setup = MatchSetup { players, ..MatchSetup::default() };
    for singing in [false, true] {
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        let (g, s) = (h.fighter(0), h.fighter(1));
        for _ in 0..30 {
            h.step(&[NO_INPUT; 2]);
        }
        let input = InputState { special: singing, ..NO_INPUT };
        for _ in 0..18 {
            h.step(&[input, NO_INPUT]);
        }
        assert_eq!(garnet(&h.w, g).is_active_singing, singing);
        let before = h.w.fighter(g).stats.damage;
        let (x, y) = (h.w.fighter(g).body.x, h.w.fighter(g).body.y);
        let cls = h.w.lit("ShaggySandwichProjectile_C");
        let dir = [Some(0.0), Some(1.0), Some(0.0)];
        let shot = comp_spawn_projectile(&mut h.w, s, cls, x, y, dir, 3250.0, 3250.0, None).expect("sandwich");
        if !singing {
            assert!(h.w.fighter(g).stats.damage > before, "the throw hits at spawn");
            continue;
        }
        assert_eq!(h.w.fighter(g).stats.damage, before, "the song prevents the spawn hit");
        let p = h.w.actors.projectiles.get(shot).expect("the stopped sandwich");
        assert!(p.no_collision && p.mobility == Some(1));
        let at_spawn = (p.x, p.y);
        h.step(&[input, NO_INPUT]);
        let p = h.w.actors.projectiles.get(shot).expect("still suspended");
        assert_eq!((p.x, p.y), at_spawn);
        assert_eq!(h.w.fighter(g).stats.damage, before);
    }
}
