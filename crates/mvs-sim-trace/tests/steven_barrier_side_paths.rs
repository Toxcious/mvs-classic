//! A knockback that crosses Steven's barrier's mid-plane in one frame, no trace match runs (`fighter/body.rs`
//! `collide_platforms`' side branch for a move that did not start inside). steven-shaggy's first frame
//! from 258 with the barrier standing and Shaggy (fighter 1) just hit, his launch pending: Shaggy is put 119.6 left
//! of the barrier's centre (the oracle probe's place) and his launch set to 8000 u/s to the right, 1000 up (a level
//! launch from where he stands keeps him walking, where the walk's sweep meets the box). The barrier's boxes are
//! 55.4 wide: the launch's first frame takes his centre past the mid-plane, where the nearer face of the end place
//! is the far one (the TS oracle put him out there, then bounced him back into the barrier). The build's swept move
//! stops at the face it meets: out of the left face, the bounce off it sends him back left.

use mvs_sim::actors::{WorldActor, WorldActorClass};
use mvs_sim::fighter::body::cap_radius;
use mvs_sim::input::NO_INPUT;
use mvs_sim_trace::harness;

fn barrier(a: &WorldActor) -> bool {
    !a.dead && a.class == WorldActorClass::StevenShieldActor
}

#[test]
fn a_knockback_across_the_barrier_stops_on_the_near_face_and_bounces_back() {
    let Some(mut h) = harness::at_baseline_where("steven-shaggy", 258, |w| {
        let shaggy = w.fighter(w.pawns.as_ref().unwrap_or(&w.players)[1]);
        w.actors.actors.iter().any(|(_, a)| barrier(a)) && shaggy.hit.launch.is_some() && shaggy.hit.hitpause > 0.0
    }) else {
        return;
    };
    let f = h.fighter(1);
    let r = cap_radius(&h.w, f);
    let (_, a) = h.w.actors.actors.iter().find(|(_, a)| barrier(a)).expect("the barrier");
    let s = &a.plat.as_ref().expect("the barrier's boxes").solids()[0];
    let (left, right) = (s.left, s.right);
    let start = (left + right) * 0.5 - 119.6;
    let b = &mut h.w.fighter_mut(f).body;
    (b.x, b.prev_x) = (start, start);
    let l = h.w.fighter_mut(f).hit.launch.as_mut().expect("Shaggy's pending launch");
    (l.vx, l.vy) = (8000.0, 1000.0);
    while h.w.fighter(f).hit.hitpause > 0.0 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    h.step(&[NO_INPUT, NO_INPUT]);
    let x = h.w.fighter(f);
    assert!(x.hit.kb_mode, "the launch taken");
    assert_eq!(x.body.x, left - r, "out of the left face, where the move came from");
    assert!(x.hit.hitpause > 0.0, "the bounce's pause");
    let l = x.hit.launch.as_ref().expect("the bounce's launch");
    assert!(l.wall && l.vx < 0.0, "the bounce goes back left: {l:?}");
    let held = x.body.x;
    while h.w.fighter(f).hit.hitpause > 0.0 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    h.step(&[NO_INPUT, NO_INPUT]);
    let x = h.w.fighter(f).body.x;
    assert!(x < held - 50.0, "the bounce's first move takes him back left: {held} to {x}");
}
