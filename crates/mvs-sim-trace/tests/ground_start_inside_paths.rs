//! A capsule whose move starts inside the stage block (`fighter/moves/physics.rs` `collide`'s and `fly_slide`'s
//! start-inside resolve), which no trace match runs: SafeMoveUpdatedComponent's start-penetrating resolve takes it out
//! of the nearest face by depth + 0.125, not to the block's side (the stage's edge). On a fresh World of Bugs Bunny
//! and a team mate on the trace stage: fighter 0 put in the air 50 under the block's top at its middle, then the
//! team mate teleported by Bugs' tunnel to a place 50 inside the block. Without a store the tests check nothing.

use mvs_sim::chars::bugs::tunnel::{TeleportExt, tunnels_of};
use mvs_sim::combat::buffs::{BuffExt, buff_of, spawn_buff};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::body::{cap_half, cap_radius, capsule_half, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::registry::CharHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::{Real, World};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(0), bot: false, ..MatchPlayer::default() }
}

fn pair() -> Option<Harness> {
    let setup = MatchSetup { players: vec![player("bugs"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    Some(h)
}

/// The block's middle x and its top.
fn block(w: &World) -> (Real, Real) {
    let g = w.stage.ground;
    (((g.left + g.right) / 2.0) as Real, g.top as Real)
}

/// Fighter `f` in the air at the block's middle, 50 under its top, still, his move starting there.
fn sunk(h: &mut Harness, f: FighterId) -> (Real, Real) {
    let (x, top) = block(&h.w);
    let y = top + cap_half(&h.w, f) - 50.0;
    set_grounded(&mut h.w, f, false);
    let b = &mut h.w.fighter_mut(f).body;
    (b.x, b.prev_x, b.y, b.prev_y, b.vx, b.vy) = (x, x, y, y, 0.0, 0.0);
    (x, top)
}

#[test]
fn a_capsule_inside_the_block_at_its_start_goes_out_of_the_top() {
    let Some(mut h) = pair() else { return };
    let f = h.fighter(0);
    let (x, top) = sunk(&mut h, f);
    mvs_sim::fighter::moves::collide(&mut h.w, f, false, None);
    let b = &h.w.fighter(f).body;
    assert_eq!(b.x, x, "x kept: out of the top, not the side");
    let want = top + cap_half(&h.w, f) + 0.125;
    assert!((b.y - want).abs() < 1e-3, "out of the top by depth + 0.125: {} against {want}", b.y);
}

#[test]
fn a_step_from_inside_the_block_keeps_him_over_it() {
    let Some(mut h) = pair() else { return };
    let f = h.fighter(0);
    let (x, top) = sunk(&mut h, f);
    h.step(&NONE);
    let b = &h.w.fighter(f).body;
    assert!((b.x - x).abs() < cap_radius(&h.w, f), "kept over the block's middle: {x} to {}", b.x);
    assert!(b.y > top, "out of the top: {} against {top}", b.y);
}

#[test]
fn a_tunnel_exit_inside_the_block_goes_out_of_the_top() {
    let Some(mut h) = pair() else { return };
    let (b, s) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Tunneling_C");
    spawn_buff(&mut h.w, b, cls, 2.0, Some(0), Some(b), true, Some(b));
    for _ in 0..3 {
        h.step(&NONE);
    }
    let mut hooks = CharHooks::default();
    mvs_sim::chars::bugs::tunnel::hooks(&mut hooks);
    (hooks.jump_pressed.expect("the pawn's jump hook"))(&mut h.w, b);
    h.step(&NONE);
    let ids = tunnels_of(&h.w, b);
    let first = match &h.w.actors.actors.get(ids[0]).expect("the first tunnel").state {
        mvs_sim::actors::WorldActorState::Tunnel(t) => t.x,
        _ => unreachable!(),
    };
    // the team mate crouches on the first tunnel; his destination is then moved 50 into the block's middle
    let tel = h.w.lit("Buff_TunnelTeleport_C");
    let mut teleported = None;
    for _ in 0..90 {
        let fx = h.w.fighter_mut(s);
        (fx.body.x, fx.body.prev_x, fx.body.vx) = (first, first, 0.0);
        h.step(&[NO_INPUT, InputState { y: -1.0, down_btn: true, ..NO_INPUT }]);
        if let Some(r) = buff_of(&h.w, s, tel) {
            teleported = Some(r);
            break;
        }
    }
    let r = teleported.expect("the crouching team mate is teleported");
    let (x, top) = block(&h.w);
    let ay = top + capsule_half(&h.w, s) - 50.0;
    let e = h.w.fighter_mut(s).buffs.buffs.iter_mut().find(|x| x.serial == r.serial).expect("the teleport");
    let BuffExt::TunnelTeleport(TeleportExt { dx, dy, .. }) = &mut e.ext else { panic!("the teleport's extension") };
    (*dx, *dy) = (x, ay);
    for _ in 0..120 {
        h.step(&NONE);
        if buff_of(&h.w, s, tel).is_none() {
            break;
        }
    }
    for _ in 0..5 {
        h.step(&NONE);
    }
    let fx = h.w.fighter(s);
    assert!((fx.body.x - x).abs() < cap_radius(&h.w, s), "kept over the block's middle: {x} to {}", fx.body.x);
    assert!(fx.body.y - cap_half(&h.w, s) >= top - 1.0, "on or over the top: {} against {top}", fx.body.y);
}
