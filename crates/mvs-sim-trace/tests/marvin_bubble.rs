//! Marvin's bubble and a team mate's Jerry. Only the slingshot's Jerry has his hit box on in flight.

use mvs_sim::actors::{ActorRef, ProjectileExt};
use mvs_sim::chars::marvin::pawn::is_viable_for_projectile_tweaks;
use mvs_sim::chars::tom_and_jerry::jerry::{jerry_mut, jerry_of, spawn_jerry};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile};
use mvs_sim_trace::harness;

#[test]
fn marvins_bubble_carries_and_releases_an_allied_slingshot_jerry() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let players = vec![player("marvin", 0), player("tomandjerry", 0), player("shaggy", 1), player("shaggy", 1)];
    let setup = MatchSetup { players, ..MatchSetup::default() };
    for temporary in [true, false] {
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..10 {
            h.step(&[NO_INPUT; 4]);
        }
        let (m, t) = (h.fighter(0), h.fighter(1));
        let (x, y) = (h.w.fighter(t).body.x, h.w.fighter(t).body.y + 600.0);
        let j = spawn_jerry(&mut h.w, t, x, y, 1500.0, 0.0, temporary, 3500.0).expect("Jerry");
        let actor = ActorRef::Actor(j);
        assert_eq!(is_viable_for_projectile_tweaks(&h.w, actor), !temporary);
        let cls = h.w.lit("C018BubbleProj_C");
        let up = [Some(0.0), Some(0.0), Some(1.0)];
        let b = comp_spawn_projectile(&mut h.w, m, cls, x, y, up, 800.0, 800.0, None).expect("bubble");
        h.step(&[NO_INPUT; 4]);
        let p = h.w.actors.projectiles.get(b).expect("bubble in flight");
        let ProjectileExt::BubbleProj(e) = &p.ext else { panic!("bubble") };
        if temporary {
            assert!(p.overlapping.contains(&actor), "the bubble met the temporary Jerry");
            assert_eq!(e.captured, None);
            assert!(!jerry_of(&h.w, j).unwrap().no_collision);
            continue;
        }
        assert_eq!(e.captured, Some(actor));
        let start_y = p.y;
        h.step(&[NO_INPUT; 4]);
        let p = h.w.actors.projectiles.get(b).expect("moving bubble");
        let held = jerry_of(&h.w, j).unwrap();
        assert!(p.y > start_y, "the bubble rises");
        assert_eq!((held.x, held.y, held.no_collision), (p.x, p.y, true));
        let velocity = (held.vx, held.vy);
        // Buff_C018BubbledProjectile @1093-1129 restores VelocityBeforeStop on release.
        let held = jerry_mut(&mut h.w, j).unwrap();
        (held.vx, held.vy) = (0.0, 1.0);
        destroy_projectile(&mut h.w, b, false);
        let free = jerry_of(&h.w, j).unwrap();
        assert!(!free.no_collision);
        assert_eq!((free.vx, free.vy), velocity);
        assert!(h.w.actors.actors.get(j).unwrap().mobility.is_none());
        let release_x = free.x;
        h.step(&[NO_INPUT; 4]);
        assert!(jerry_of(&h.w, j).unwrap().x > release_x, "Jerry resumes his flight");
    }
}
