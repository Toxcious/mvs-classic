//! What meets the solid floors beside the stage block, on the Haunted Mansion (its centre floor, x 0, and its trapdoors
//! are solids: profile Floor, WorldStatic, top -9): a thrown item (`world/items.rs`) and the two tethers
//! (`chars/steven/tether.rs`, `chars/creature/tether.rs`). No trace match sends one there.

use mvs_sim::Real;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim::world::items::spawn_item;
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim::world::stage_actors::StageActorOwn;
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];
const TOP: Real = -9.0;
const MAPS: [&str; 2] = ["scoobydoo", "scoobydoo_noroof"];

/// `a` against Shaggy on `stage`, 13 ticks in, both away from x 0.
fn on_stage(a: &str, stage: &str, hazards: bool) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup =
        MatchSetup { players: vec![player(a), player("shaggy")], allow_hazards: hazards, ..MatchSetup::default() };
    let mut h = harness::fresh_on(&setup, 1, stage)?;
    step(&mut h, 13);
    for (n, x) in [(0, -600.0), (1, 600.0)] {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = x;
    }
    Some(h)
}

fn step(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step(&NONE);
    }
}

/// A thrown item ignores Platform, not a WorldStatic floor: thrown down at 1500 it stays above the centre floor.
#[test]
fn a_thrown_item_meets_the_centre_floor() {
    for stage in MAPS {
        let Some(mut h) = on_stage("bugs", stage, false) else { return };
        let bugs = h.fighter(0);
        let cls = h.w.lit("Item_Sandwich_C");
        let it = spawn_item(&mut h.w, cls, bugs, 0.0, 600.0, 0.0, 0.0, false, None).expect("the item");
        let i = h.w.actors.items.get_mut(it).expect("alive");
        i.thrown = true;
        i.flying = true;
        i.vy = -1500.0;
        let mut low = Real::INFINITY;
        for _ in 0..90 {
            h.step(&NONE);
            let Some(i) = h.w.actors.items.get(it) else { break };
            low = low.min(i.y);
        }
        assert!(low < 300.0, "{stage}: it came down ({low})");
        assert!(low > TOP, "{stage}: it stays above the floor ({low})");
    }
}

/// A tether `cls` of fighter 0's at (x, y), moving (dx, dy) at 10000.
fn tether(h: &mut Harness, cls: &str, x: Real, y: Real, dx: Real, dy: Real) -> ProjectileId {
    let f = h.fighter(0);
    let cls = h.w.lit(cls);
    let dir = [Some(0.0), Some(dx), Some(dy)];
    comp_spawn_projectile(&mut h.w, f, cls, x, y, dir, 10000.0, 10000.0, None).expect("the tether")
}

fn at(w: &World, id: ProjectileId) -> (Real, Real, bool) {
    let p = w.actors.projectiles.get(id).expect("the tether is alive");
    (p.x, p.y, p.stopped)
}

const TETHERS: [(&str, &str); 2] = [("steven", "StevenTetherStunProjectile_C"), ("creature", "TetherProjectile_C")];

/// Both tethers' Capsules are PhysicsBody and block WorldStatic: shot down over the centre floor, the Capsule's lower
/// end stops on its top (HandleImpact: StopSimulating).
#[test]
fn the_tethers_stop_on_the_centre_floor() {
    for stage in MAPS {
        for (who, cls) in TETHERS {
            let Some(mut h) = on_stage(who, stage, false) else { return };
            let id = tether(&mut h, cls, 0.0, 700.0, 0.0, -1.0);
            step(&mut h, 8);
            let (x, y, stopped) = at(&h.w, id);
            assert!(stopped && x == 0.0 && y > TOP && y < 60.0, "{stage} {cls}: at ({x}, {y}), stopped {stopped}");
            step(&mut h, 2);
            assert_eq!(at(&h.w, id).1, y, "{stage} {cls}: it stays");
        }
    }
}

/// A tether cast in contact with a side wall (pushed out to it with no gap) is hit at time 0 whichever way it flies:
/// it does not move. Clear of the wall it flies.
#[test]
fn a_tether_touching_a_wall_is_hit_as_it_starts() {
    for stage in MAPS {
        for (who, cls) in TETHERS {
            for side in [-1.0, 1.0] {
                for (dx, dy) in [(0.0, 1.0), (-side, 0.0)] {
                    let Some(mut h) = on_stage(who, stage, false) else { return };
                    let id = tether(&mut h, cls, side * 2295.0, 900.0, dx, dy);
                    let (x0, y0, _) = at(&h.w, id);
                    assert!(x0 * side < 2295.0, "{stage} {cls}: pushed out of the wall, to {x0}");
                    step(&mut h, 2);
                    let (x, y, stopped) = at(&h.w, id);
                    assert!(
                        stopped && (x, y) == (x0, y0),
                        "{stage} {cls} {side} ({dx}, {dy}): ({x0}, {y0}) to ({x}, {y}), stopped {stopped}"
                    );
                }
                let Some(mut h) = on_stage(who, stage, false) else { return };
                let id = tether(&mut h, cls, side * 2100.0, 900.0, 0.0, 1.0);
                step(&mut h, 2);
                let (_, y, stopped) = at(&h.w, id);
                assert!(!stopped && y > 1000.0, "{stage} {cls} {side}: clear of the wall it flies, at {y}");
            }
        }
    }
}

/// The place (left, right, top) of the solid `i`'s box now.
fn box_of(w: &World, i: usize) -> (Real, Real, Real) {
    let run = w.stage_run.as_ref().expect("the stage's run");
    let g = run.boxes.iter().find(|b| b.solid as usize == i).expect("its box").ground(run);
    let n = mvs_sim::math::narrow;
    (n(g.left), n(g.right), n(g.top))
}

/// With hazards on, a flipped switch drops its trapdoor 2850 over 1.65 s: a tether shot down over it on its way stops
/// on its top where it is then (before or after that frame's move), not where it was.
#[test]
fn a_tether_meets_a_lowering_trapdoor_where_it_is() {
    for (who, cls) in TETHERS {
        let Some(mut h) = on_stage(who, "scoobydoo", true) else { return };
        let any =
            h.w.registry
                .stage_actors
                .get("ScoobyElevatorSwitch_C")
                .and_then(|k| k.any_damage)
                .expect("the switch's damage hook");
        let slot =
            h.w.stage_run
                .as_ref()
                .and_then(|r| r.actors.iter().position(|a| matches!(a.own, StageActorOwn::ScoobySwitch(_)) && !a.dead))
                .and_then(|i| u32::try_from(i).ok())
                .expect("a switch with hazards on");
        let dy = |h: &Harness| {
            h.w.stage_run.as_ref().expect("the stage's run").solids.iter().map(|s| s.m.dy).collect::<Vec<Real>>()
        };
        let before = dy(&h);
        any(&mut h.w, slot, 1.0, ActorRef::Stage(slot));
        let mut lowered = None;
        for _ in 0..120 {
            h.step(&NONE);
            lowered = dy(&h).iter().zip(&before).position(|(d, b)| d - b < -300.0);
            if lowered.is_some() {
                break;
            }
        }
        let i = lowered.expect("a trapdoor goes down");
        let (l, r, mut top) = box_of(&h.w, i);
        assert!(top < TOP - 250.0, "{cls}: it has left its place ({top})");
        let id = tether(&mut h, cls, (l + r) / 2.0, top + 500.0, 0.0, -1.0);
        let mut hit = None;
        for _ in 0..10 {
            h.step(&NONE);
            let was = top;
            top = box_of(&h.w, i).2;
            let Some(p) = h.w.actors.projectiles.get(id) else { break };
            if p.stopped {
                hit = Some((p.y, was, top));
                break;
            }
        }
        let (y, was, now) = hit.unwrap_or_else(|| panic!("{cls}: nothing stopped it over the trapdoor (top {top})"));
        assert!(now < was, "{cls}: the trapdoor is on its way ({was} to {now})");
        assert!(y > now && y < was + 70.0, "{cls}: on the trapdoor's top ({was} to {now}), at {y}");
    }
}
