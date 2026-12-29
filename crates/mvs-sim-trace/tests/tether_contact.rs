//! Gizmo's backpack disables actor collision (@2430). Dismounting restores it (@799)
//! and allows a new overlap even when he never left the shape.

use mvs_sim::actors::tether_shape::gem_of;
use mvs_sim::actors::{ProjectileExt, ProjectileId};
use mvs_sim::chars::gizmo::attach::ally_attach;
use mvs_sim::fighter::{FighterId, actor_collision_off, actor_y, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim::{Real, World};
use mvs_sim_trace::harness::{self, Harness};

fn mounted(caster: &str, teammates: bool) -> Option<Harness> {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let (a, b) = if teammates { ("gizmo", "shaggy") } else { ("shaggy", "gizmo") };
    let setup = MatchSetup {
        players: vec![player(caster, 0), player(a, 0), player("shaggy", 1), player(b, 1)],
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..45 {
        h.step(&[NO_INPUT; 4]);
    }
    let seat = if teammates { 0 } else { 2 };
    let (carrier, gizmo) = (h.fighter(seat), h.fighter(seat + 1));
    h.w.fighter_mut(carrier).body.x = 0.0;
    let attach = ally_attach(&h.w, gizmo).unwrap().attach_to_actor;
    attach(&mut h.w, gizmo, Some(carrier), true);
    assert!(actor_collision_off(&h.w, gizmo));
    Some(h)
}

fn dismount(w: &mut World, gizmo: FighterId) {
    let attach = ally_attach(w, gizmo).unwrap().attach_to_actor;
    attach(w, gizmo, None, false);
    assert!(!actor_collision_off(w, gizmo));
}

fn spawn(h: &mut Harness, cls: &str, x: Real, y: Real) -> ProjectileId {
    let owner = h.fighter(0);
    let cls = h.w.lit(cls);
    comp_spawn_projectile(&mut h.w, owner, cls, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("spawn")
}

#[test]
fn allied_tethers_and_markers_bind_only_after_gizmo_dismounts() {
    for (caster, cls, wait) in [
        ("creature", "TetherProjectile_C", 0),
        ("steven", "StevenTetherStunProjectile_C", 0),
        ("garnet", "GarnetMarker2_C", 15),
    ] {
        let Some(mut h) = mounted(caster, true) else { return };
        let g = h.fighter(1);
        let y = actor_y(&h.w, g);
        let id = spawn(&mut h, cls, 0.0, y);
        for _ in 0..wait {
            h.step(&[NO_INPUT; 4]);
        }
        let bound = |w: &World| match &w.actors.projectiles.get(id).unwrap().ext {
            ProjectileExt::TetherProjectile(t) => t.ally,
            ProjectileExt::StevenTether(t) => t.ally,
            ProjectileExt::GarnetMarker2(m) => m.attach_parent,
            _ => panic!("unexpected {cls}"),
        };
        assert_eq!(bound(&h.w), None, "{cls} attached to the rider");
        dismount(&mut h.w, g);
        h.step(&[NO_INPUT; 4]);
        assert_eq!(bound(&h.w), Some(g), "{cls} missed the dismount");
    }
}

#[test]
fn stevens_beam_skips_a_rider_between_its_ends() {
    let Some(mut h) = mounted("steven", false) else { return };
    let (steven, ally, g) = (h.fighter(0), h.fighter(1), h.fighter(3));
    let cls = "StevenTetherStunProjectile_C";
    let y = actor_y(&h.w, g);
    let (_, gem) = gem_of(&h.w, steven, h.w.lit(cls));
    set_grounded(&mut h.w, steven, false);
    set_grounded(&mut h.w, ally, false);
    h.w.fighter_mut(steven).body.x = -850.0;
    h.w.fighter_mut(steven).body.y += y - gem;
    h.w.fighter_mut(ally).body.x = 850.0;
    h.w.fighter_mut(ally).body.y = y;
    let id = spawn(&mut h, cls, 850.0, y);
    let on_beam = |w: &World| {
        let ProjectileExt::StevenTether(t) = &w.actors.projectiles.get(id).unwrap().ext else { panic!("tether") };
        assert_eq!(t.ally, Some(ally));
        t.overlapped.contains(&g)
    };
    h.step(&[NO_INPUT; 4]);
    assert!(!on_beam(&h.w));
    dismount(&mut h.w, g);
    h.step(&[NO_INPUT; 4]);
    assert!(on_beam(&h.w));
}

#[test]
fn marvins_flag_skips_the_rider_until_dismount() {
    let Some(mut h) = mounted("marvin", false) else { return };
    let (carrier, g) = (h.fighter(2), h.fighter(3));
    let y = actor_y(&h.w, g);
    // Let PlayerOverlap replace the flag's initial hit box before bringing the pair into range.
    let id = spawn(&mut h, "C018AirFlag_C", 900.0, y);
    for _ in 0..16 {
        h.step(&[NO_INPUT; 4]);
    }
    h.w.fighter_mut(carrier).body.x = 900.0;
    let marked = |w: &World| {
        let ProjectileExt::C018Flag(flag) = &w.actors.projectiles.get(id).unwrap().ext else { panic!("flag") };
        assert!(flag.overlap_on);
        flag.enemies.contains(&g)
    };
    h.step(&[NO_INPUT; 4]);
    assert!(actor_collision_off(&h.w, g));
    assert!(!marked(&h.w));
    dismount(&mut h.w, g);
    h.step(&[NO_INPUT; 4]);
    assert!(marked(&h.w));
}
