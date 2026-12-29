//! Marvin's flag expands into an enemy for one tick. Without the imported store the test checks nothing.

use mvs_sim::actors::ProjectileExt;
use mvs_sim::combat::buffs::buff_of;
use mvs_sim::fighter::{actor_y, cap_radius};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

#[test]
fn the_flag_marks_an_enemy_on_the_tick_its_growth_reaches_them() {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("marvin"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (m, v) = (h.fighter(0), h.fighter(1));
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    // AirFlag activates on spawn. Keep the enemy clear until PlayerOverlap replaces the hit box (@40).
    h.w.fighter_mut(m).body.x = -650.0;
    h.w.fighter_mut(v).body.x = 650.0;
    let cls = h.w.lit("C018AirFlag_C");
    let mark = h.w.lit("Buff_C018HomingVictim_C");
    let y = actor_y(&h.w, v);
    let id =
        comp_spawn_projectile(&mut h.w, m, cls, -650.0, y, [Some(0.0); 3], 0.0, 0.0, None).expect("the flag spawns");
    for _ in 0..15 {
        h.step(&[NO_INPUT; 2]);
    }
    let previous = h.w.actors.projectiles.get(id).unwrap().hit_radius;
    h.step(&[NO_INPUT; 2]);
    let p = h.w.actors.projectiles.get(id).unwrap();
    let ProjectileExt::C018Flag(flag) = &p.ext else { panic!("a flag") };
    assert!(flag.overlap_on && !flag.is_max_size);
    let growth = p.hit_radius - previous;
    assert!(growth > 0.0);

    // One more step still misses. The next SetRelativeScale3D (@2273) triggers BeginOverlap (@5797).
    let distance = p.hit_radius + 1.5 * growth;
    h.w.fighter_mut(v).body.x = p.x + distance + cap_radius(&h.w, v);
    h.step(&[NO_INPUT; 2]);
    assert!(h.w.actors.projectiles.get(id).unwrap().hit_radius < distance);
    assert!(buff_of(&h.w, v, mark).is_none());
    h.step(&[NO_INPUT; 2]);
    assert!(h.w.actors.projectiles.get(id).unwrap().hit_radius > distance);
    assert!(buff_of(&h.w, v, mark).is_some(), "the growth applies the mark at once");
    assert!(buff_of(&h.w, m, mark).is_none());

    // Leaving on the following tick keeps the mark for Debuff Duration (@8318).
    h.w.fighter_mut(v).body.x = 650.0;
    h.step(&[NO_INPUT; 2]);
    let ProjectileExt::C018Flag(flag) = &h.w.actors.projectiles.get(id).unwrap().ext else { panic!("a flag") };
    assert!(!flag.enemies.contains(&v));
    assert!(buff_of(&h.w, v, mark).is_some(), "a one-tick overlap leaves the mark");
}
