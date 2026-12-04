//! Paths of Bugs Bunny's items that no trace runs: Rick's-style runner of Item_Meeseek (SelfActivate_Meeseeks_Run_C)
//! spawned from a fighter and stepped. They reach `montage_play` (the shared montage part), so each test waits for
//! that part and is ignored until it lands.

use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

#[test]
fn the_meeseeks_runner_spawns_runs_and_ends() {
    let setup = MatchSetup {
        players: vec![player("bugs", false), player("shaggy", true)],
        mutators: vec!["Mutator_RandomItemSpawns".to_owned()],
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    let cls = h.w.lit("SelfActivate_Meeseeks_Run_C");
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y);
    let id =
        comp_spawn_projectile(&mut h.w, f, cls, x + 68.0, y, [Some(1.0), Some(0.0), Some(0.0)], 1200.0, 1200.0, None)
            .expect("the runner spawns");
    for _ in 0..600 {
        h.step(&[NO_INPUT, NO_INPUT]);
        if h.w.actors.projectiles.get(id).is_none_or(|p| p.dead) {
            return;
        }
    }
    panic!("the runner never ended");
}

/// The runner's side of the knockback: Meeseeks_Run turns the actor by FacingLeft, so a runner sent right knocks a
/// fighter to +x and one sent left to -x (Comp_Spawner's identity rotation gave -x for both).
fn runner_knock(facing: mvs_sim::Real) -> Option<mvs_sim::Real> {
    let setup = MatchSetup {
        players: vec![player("bugs", false), player("shaggy", false)],
        mutators: vec!["Mutator_RandomItemSpawns".to_owned()],
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (f, v) = (h.fighter(0), h.fighter(1));
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y);
    h.w.fighter_mut(f).body.facing_dir = facing;
    let victim = &mut h.w.fighter_mut(v).body;
    victim.x = x + 260.0 * facing;
    victim.prev_x = victim.x;
    victim.y = y;
    let cls = h.w.lit("SelfActivate_Meeseeks_Run_C");
    comp_spawn_projectile(
        &mut h.w,
        f,
        cls,
        x + 68.0 * facing,
        y,
        [Some(1.0), Some(0.0), Some(0.0)],
        1200.0,
        1200.0,
        None,
    )
    .expect("the runner spawns");
    for _ in 0..300 {
        h.step(&[NO_INPUT, NO_INPUT]);
        if h.w.fighter(v).stats.damage > 0.0 {
            // the hit pause first, then the launch: the side the fighter has moved to
            let at = h.w.fighter(v).body.x;
            for _ in 0..40 {
                h.step(&[NO_INPUT, NO_INPUT]);
            }
            return Some(h.w.fighter(v).body.x - at);
        }
    }
    panic!("the runner never hit");
}

#[test]
fn the_meeseeks_runner_knocks_the_way_it_runs() {
    let (Some(right), Some(left)) = (runner_knock(1.0), runner_knock(-1.0)) else { return };
    assert!(right > 0.0, "facing right knocks to +x: moved {right}");
    assert!(left < 0.0, "facing left knocks to -x: moved {left}");
}
