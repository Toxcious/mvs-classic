//! ItemHelper_BananaGuard_C's spear against another guard's capsule, the walk stopped at a ledge and
//! a base lost while walking. Both teams have Bugs so the store supplies the guard for each owner.
//! A random item drop in mut-mini may never produce a running guard. Without a store these tests skip.

use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::input::NO_INPUT;
use mvs_sim::items::banana_guard::{BananaGuard, GuardMode, GuardSolid, spawn_at, spear_pose};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn guard(h: &Harness, id: ActorId) -> &BananaGuard {
    match &h.w.actors.actors.get(id).expect("the guard").state {
        WorldActorState::BananaGuard(g) => g,
        _ => unreachable!(),
    }
}

fn guard_mut(h: &mut Harness, id: ActorId) -> &mut BananaGuard {
    match &mut h.w.actors.actors.get_mut(id).expect("the guard").state {
        WorldActorState::BananaGuard(g) => g,
        _ => unreachable!(),
    }
}

/// Let the guard land and turn on its spear through its own RunDelayTime.
fn walking_guard() -> Option<(Harness, ActorId)> {
    let bugs = |team| MatchPlayer { character: Some("bugs".into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![bugs(0), bugs(1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&[NO_INPUT; 2]);
    }
    let f = h.fighter(0);
    let cls = h.w.lit("ItemHelper_BananaGuard_C");
    let top = mvs_sim::math::narrow(h.w.stage.ground.top);
    let id = spawn_at(&mut h.w, f, cls, 0.0, top + 600.0);
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
        let g = guard(&h, id);
        if g.hit_on && g.mode == GuardMode::Walk {
            assert!(!h.w.actors.actors.get(id).expect("the guard").dead);
            assert_eq!(g.base, Some(GuardSolid::Ground));
            return Some((h, id));
        }
    }
    panic!("the guard did not land and start its run");
}

#[test]
fn the_spear_hits_another_teams_guard_once() {
    let Some((mut h, id)) = walking_guard() else { return };
    let mine = h.w.actors.actors.get(id).expect("the guard").owner;
    let team = guard(&h, id).team;
    let other = (0..h.w.fighters.len()).map(|n| h.fighter(n)).find(|&f| h.w.fighter(f).team.team != team);
    let other = other.expect("a fighter of another team");
    assert_ne!(other, mine);
    let spear = spear_pose(&mut h.w, id).expect("the data has the spear's track");
    let cls = h.w.actors.actors.get(id).expect("the guard").cls;
    let y = guard(&h, id).y;
    let b = spawn_at(&mut h.w, other, cls, spear.x, y);
    // (the new guard's own spear is off until its RunDelayTime)
    h.step(&[NO_INPUT; 2]);
    let g = guard(&h, id);
    assert!(g.hit_actors.contains(&ActorRef::Actor(b)), "the spear met the other guard's capsule: {:?}", g.hit_actors);
    let n = g.hit_actors.len();
    h.step(&[NO_INPUT; 2]);
    assert_eq!(guard(&h, id).hit_actors.len(), n, "HitEachActorOnlyOnce keeps it to one hit");
}

#[test]
fn the_walk_stops_at_a_ledge() {
    let Some((mut h, id)) = walking_guard() else { return };
    let right = mvs_sim::math::narrow(h.w.stage.ground.right);
    let g = guard_mut(&mut h, id);
    assert_eq!(g.mode, GuardMode::Walk);
    let x0 = right + g.perch - 10.0;
    g.x = x0;
    g.vel_x = g.max_walk;
    g.input = 1.0;
    g.run_gate = true; // (the run past 500)
    h.step(&[NO_INPUT; 2]);
    let g = guard(&h, id);
    assert_eq!(g.mode, GuardMode::Walk, "bCanWalkOffLedges false: it does not fall");
    assert_eq!(g.x, x0, "the move past the perch radius is reverted");
    assert_eq!(g.vel_x, 0.0, "with the velocity zeroed");
    assert!(!g.run_gate && !g.hit_on && g.stop_at >= 0, "the stop turns the run off and sets the turn's Delay");
}

#[test]
fn a_lost_base_is_left_for_the_floor_under_it() {
    let Some((mut h, id)) = walking_guard() else { return };
    let g = guard_mut(&mut h, id);
    g.base = Some(GuardSolid::Static(0));
    h.step(&[NO_INPUT; 2]);
    let g = guard(&h, id);
    assert_eq!(g.mode, GuardMode::Walk);
    assert_eq!(g.base, Some(GuardSolid::Ground), "a stage solid's box (no `on`) is lost, the ground found under it");
}
