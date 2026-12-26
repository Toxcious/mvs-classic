//! A projectile Blocked by a shield the build raises before the projectile's own actor tick (its own move into the
//! shield, or the shield moving with its fighter) is destroyed in the frame of the block: SpawnedActorParent Blocked
//! @18642's Delay(0.0) resumes in that tick (the decoded timing, cases a and
//! b). Finn's shoulder bash (Finn_Shoulder_Bash_Montage) dashes behind its WW_ShieldActor_C: a ball it blocks must
//! not live into the next frame, where his dash carries his hurt shapes into it. On fresh Worlds; without a store
//! they check nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::shield_actor::shield_of;
use mvs_sim::actors::{ActorId, ProjectileId};
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

/// Finn (the first) at x = -300 facing +x and Tom and Jerry at 600 facing him, enemies, both landed.
fn world() -> Option<Harness> {
    let players = [("finn", 0), ("tomandjerry", 1)]
        .iter()
        .map(|&(c, team)| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() })
        .collect();
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..40 {
        h.step(&NONE);
    }
    for (n, x, fc) in [(0, -300.0, 1.0), (1, 600.0, -1.0)] {
        let f = h.fighter(n);
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = fc;
    }
    h.step(&NONE);
    Some(h)
}

/// The live shield of the shoulder bash.
fn shield_id(h: &Harness) -> Option<ActorId> {
    let cls = h.w.lit("WW_ShieldActor_C");
    h.w.actors.actors.iter().find(|(_, a)| a.cls == cls && !a.dead).map(|(id, _)| id)
}

fn blocks(h: &Harness) -> usize {
    let ev = h.w.lit("sfx_cha_wonderwoman_bracerblock");
    h.w.events.iter().filter(|e| matches!(e, Event::Sound { ev: x, .. } if *x == ev)).count()
}

fn live(h: &Harness, pr: ProjectileId) -> bool {
    h.w.actors.projectiles.get(pr).is_some_and(|p| !p.dead)
}

/// Tom's tennis ball, 400 in front of the bash's shield, flying at Finn at 1500 u/s: the frame its block's sound
/// plays, it is gone, and Finn's dash behind the shield takes nothing from it.
#[test]
fn a_blocked_ball_is_gone_in_the_frame_of_its_block() {
    let Some(mut h) = world() else {
        eprintln!("note: no store; nothing checked");
        return;
    };
    let (finn, tom) = (h.fighter(0), h.fighter(1));
    let m = h.w.lit("Finn_Shoulder_Bash_Montage");
    start_montage(&mut h.w, finn, m, &PROXY_NONE, None);
    let mut id = None;
    for _ in 0..30 {
        h.step(&NONE);
        id = shield_id(&h);
        if id.is_some() {
            break;
        }
    }
    let id = id.expect("a WW_ShieldActor_C from Finn_Shoulder_Bash_Montage");
    let s = shield_of(h.w.actors.actors.get(id).expect("the shield")).expect("a shield actor");
    let (x, y) = (s.x + 400.0, s.y);
    let cls = h.w.lit("Tom_and_Jerry_TennisBall_C");
    let none = [Some(0.0), Some(0.0), Some(0.0)];
    let ball = comp_spawn_projectile(&mut h.w, tom, cls, x, y, none, 0.0, 0.0, None).expect("the tennis ball");
    {
        let p = h.w.actors.projectiles.get_mut(ball).expect("the ball");
        (p.vx, p.vy) = (-1500.0, 0.0);
    }
    let before = h.w.fighter(finn).stats.damage;
    let mut live_at_block = None;
    for n in 0..30 {
        h.w.events.clear();
        h.step(&NONE);
        if blocks(&h) > 0 {
            live_at_block = Some(live(&h, ball));
            break;
        }
        assert!(live(&h, ball), "the ball flies until the block (frame {n})");
    }
    for _ in 0..3 {
        h.step(&NONE);
    }
    let taken = h.w.fighter(finn).stats.damage - before;
    eprintln!("ball live in the block's frame: {live_at_block:?}; Finn's damage after: {taken}");
    assert_eq!(live_at_block, Some(false), "the shield blocks the ball and it is gone in that frame");
    assert_eq!(taken, 0.0, "the blocked ball deals Finn nothing");
}
