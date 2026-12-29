//! Morty's portal speeds up Marvin's swap shot until HitAnything or ReflectedDispatch.

use mvs_sim::actors::lists::Accelerator;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::chars::morty::accelerator_tick;
use mvs_sim::combat::hits::hit_anything;
use mvs_sim::combat::reflect::reflect_projectile;
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::ue::size2d;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness::{self, Harness};

fn boosted() -> Option<(Harness, ProjectileId)> {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player("marvin", 0), player("tomandjerry", 1), player("morty", 0), player("shaggy", 1)],
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT; 4]);
    }
    let (marvin, morty) = (h.fighter(0), h.fighter(2));
    let w = &mut h.w;
    // C018_SwapRifle_Montage releases the aimed shot with both speeds at 1750.
    let cls = w.lit("C018SwapProjectile_C");
    let dir = [Some(0.0), Some(1.0), Some(0.0)];
    let (x, y) = (0.0, w.fighter(marvin).body.y + 500.0);
    let id = mvs_sim::world::spawning::comp_spawn_projectile(w, marvin, cls, x, y, dir, 1750.0, 1750.0, None)
        .expect("swap shot");
    let cls = w.lit("ProjectileAccelerator_C");
    let portal = w.actors.accelerators.insert(Accelerator {
        cls,
        owner: morty,
        x,
        y,
        facing: 1.0,
        seq: 1,
        age: 0,
        dead: false,
        blast_at: 0.1,
        blast_bounds: Default::default(),
        inside: Default::default(),
        doom: None,
        end_tick: 0,
    });
    let p = w.actors.projectiles.get(id).unwrap();
    assert_eq!((size2d([p.vx, p.vy]), p.max_speed), (1750.0, 1750.0));
    // Crossing again before the buff ends cannot double its multiplier.
    accelerator_tick(w, portal);
    w.actors.accelerators.get_mut(portal).unwrap().x = x + 500.0;
    accelerator_tick(w, portal);
    w.actors.accelerators.get_mut(portal).unwrap().x = x;
    accelerator_tick(w, portal);
    let p = w.actors.projectiles.get(id).unwrap();
    assert_eq!((size2d([p.vx, p.vy]), p.max_speed, p.sped_up), (3500.0, 3500.0, true));
    Some((h, id))
}

#[test]
fn the_reflected_shot_loses_the_portal_boost_after_the_velocity_write() {
    let Some((mut h, id)) = boosted() else { return };
    let tom = h.fighter(1);
    assert!(reflect_projectile(&mut h.w, tom, ActorRef::Projectile(id), V2 { x: 1.0, y: 0.0 }, None));
    let p = h.w.actors.projectiles.get(id).unwrap();
    assert_eq!(p.owner, Some(tom));
    // Reflect first writes 3500 (above MinReflectSpeed), then ReflectedDispatch removes the x2.
    assert_eq!(p.max_speed, 1750.0);
    assert!((size2d([p.vx, p.vy]) - 1750.0).abs() < 0.01);
    assert!(!p.sped_up);
}

#[test]
fn the_first_hit_ends_the_portal_boost_once() {
    let Some((mut h, id)) = boosted() else { return };
    let victim = ActorRef::Fighter(h.fighter(1));
    for _ in 0..2 {
        hit_anything(&mut h.w, ActorRef::Projectile(id), victim);
        let p = h.w.actors.projectiles.get(id).unwrap();
        assert_eq!((size2d([p.vx, p.vy]), p.max_speed, p.sped_up), (1750.0, 1750.0, false));
    }
}
