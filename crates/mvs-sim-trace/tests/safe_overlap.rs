//! BugsBunnySafe's Hitbox begins overlaps when it turns on, before the next move
//! (SetHitbox @6434, Hitbox BeginOverlap @4248–4660).
use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::chars::bugs::safe::BugsBunnySafe;
use mvs_sim::combat::hits::hit_by;
use mvs_sim::combat::phases::detect_projectile_hits;
use mvs_sim::fighter::{cap_radius, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim::{Real, World};
use mvs_sim_trace::harness::{self, Harness};

fn ready() -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("bugs"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    for (n, x) in [(0, -900.0), (1, 900.0)] {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = x;
    }
    Some(h)
}

fn spawn(h: &mut Harness, y: Real) -> ProjectileId {
    let bugs = h.fighter(0);
    let down = [Some(0.0), Some(0.0), Some(-1.0)];
    comp_spawn_projectile(&mut h.w, bugs, name!("BugsBunnySafe_C"), 0.0, y, down, 5000.0, 5000.0, None)
        .expect("Bugs drops the safe")
}

fn safe(w: &World, id: ProjectileId) -> &BugsBunnySafe {
    let ProjectileExt::BugsBunnySafe(s) = &w.actors.projectiles.get(id).expect("a live safe").ext else {
        panic!("a safe")
    };
    s
}

#[test]
fn knocking_the_safe_away_hits_only_the_fighter_already_inside() {
    let Some(mut h) = ready() else { return };
    let (bugs, shaggy) = (h.fighter(0), h.fighter(1));
    let id = spawn(&mut h, 1500.0);
    for _ in 0..150 {
        h.step(&[NO_INPUT; 2]);
    }
    let s = safe(&h.w, id);
    assert!(s.landed && !s.box_on && s.safe_hits.is_empty());
    let edge = h.w.actors.projectiles.get(id).unwrap().x - s.st.unwrap().hit_hx - cap_radius(&h.w, shaggy);
    let vid = h.w.fighter(shaggy).id;
    for (offset, damage, hp) in [(-5.0, 0.0, 12.5), (5.0, 6.0, 9.5)] {
        let mut w = h.w.clone();
        w.fighter_mut(shaggy).body.x = edge + offset;
        // An ally's blow turns the box on. It costs 0.5 HP, as does the safe's own overlap.
        hit_by(&mut w, id, true, 1.0, 0.0, 2000.0, 0, Some(ActorRef::Fighter(bugs)));
        let s = safe(&w, id);
        assert!(s.box_on && s.bvx > 0.0, "the knock sends it right, away from Shaggy");
        assert_eq!(w.fighter(shaggy).stats.damage, damage, "at activation, offset {offset}");
        assert_eq!(s.safe_hits.contains(&vid), offset > 0.0);
        assert_eq!(s.hp, hp, "only a successful hit costs another 3 HP");
    }
}

#[test]
fn a_spawn_moved_in_begin_play_hits_before_the_hp_reset() {
    for (clamp, hp) in [(false, 10.5), (true, 14.0)] {
        let Some(mut h) = ready() else { return };
        let shaggy = h.fighter(1);
        let y = if clamp { h.w.stage.blast_outer.top } else { 1500.0 };
        set_grounded(&mut h.w, shaggy, false);
        let body = &mut h.w.fighter_mut(shaggy).body;
        (body.x, body.y) = (0.0, y - 100.0);
        let id = spawn(&mut h, if clamp { 9000.0 } else { y });
        assert_eq!(h.w.actors.projectiles.get(id).unwrap().y, y);
        let s = safe(&h.w, id);
        assert!(s.safe_hits.contains(&h.w.fighter(shaggy).id));
        assert_eq!(h.w.fighter(shaggy).stats.damage, 6.0);
        assert_eq!(s.hp, hp, "the clamp moves the box before CurrentHP = MaxHP @3512");
        // Check the ongoing overlap before the blast zone can ring Shaggy out.
        detect_projectile_hits(&mut h.w);
        assert_eq!(h.w.fighter(shaggy).stats.damage, 6.0);
        assert_eq!(safe(&h.w, id).hp, hp);
    }
}
