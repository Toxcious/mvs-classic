//! Moves into Steven's barrier from beside it, which no trace match runs (`fighter/body.rs` `collide_platforms`'
//! sweep for a move that did not start inside). steven-shaggy's first frame from 258 with the barrier
//! standing and Shaggy (fighter 1) just hit, his launch pending: Shaggy is put 119.6 beside the barrier's centre (the
//! oracle probe's place) and his launch set across it (a level launch from where he stands keeps him walking, where
//! the walk's sweep meets the box). The barrier's boxes are 55.4 wide: an 8000 u/s launch's first frame takes his
//! centre past the mid-plane, where the nearer face of the end place is the far one (the TS oracle put him out there,
//! then bounced him back into the barrier); a 15000 u/s one takes him clear of the box (the port without a sweep let
//! him through). The build's swept move stops at the face it meets: out of the near face, the bounce off it sends him
//! back.

use mvs_sim::actors::{WorldActor, WorldActorClass};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::body::{cap_half, cap_radius, collide_platforms};
use mvs_sim::input::NO_INPUT;
use mvs_sim_trace::harness::{self, Harness};

fn barrier(a: &WorldActor) -> bool {
    !a.dead && a.class == WorldActorClass::StevenShieldActor
}

/// The frame with the barrier up and Shaggy's launch pending; Shaggy, the barrier's first box (left, right, bottom,
/// top) and his capsule's radius.
fn setup() -> Option<(Harness, FighterId, [f32; 4], f32)> {
    let h = harness::at_baseline_where("steven-shaggy", 258, |w| {
        let shaggy = w.fighter(w.pawns.as_ref().unwrap_or(&w.players)[1]);
        w.actors.actors.iter().any(|(_, a)| barrier(a)) && shaggy.hit.launch.is_some() && shaggy.hit.hitpause > 0.0
    })?;
    let f = h.fighter(1);
    let r = cap_radius(&h.w, f);
    let (_, a) = h.w.actors.actors.iter().find(|(_, a)| barrier(a)).expect("the barrier");
    let s = &a.plat.as_ref().expect("the barrier's boxes").solids()[0];
    let (left, right) = (s.left, s.right);
    let (bottom, top) = (s.y - s.hy, s.y + s.hy);
    Some((h, f, [left, right, bottom, top], r))
}

/// Shaggy put `off` from the barrier's centre and launched at (vx, vy); his place after the launch's first frame.
fn launch(h: &mut Harness, f: FighterId, b: [f32; 4], off: f32, vx: f32, vy: f32) -> f32 {
    let start = (b[0] + b[1]) * 0.5 + off;
    let body = &mut h.w.fighter_mut(f).body;
    (body.x, body.prev_x) = (start, start);
    let l = h.w.fighter_mut(f).hit.launch.as_mut().expect("Shaggy's pending launch");
    (l.vx, l.vy) = (vx, vy);
    while h.w.fighter(f).hit.hitpause > 0.0 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    h.step(&[NO_INPUT, NO_INPUT]);
    assert!(h.w.fighter(f).hit.kb_mode, "the launch taken");
    start
}

/// The bounce off the face at `side` (-1 the left) holds him there and its first move takes him back that way.
fn bounces_back(h: &mut Harness, f: FighterId, side: f32) {
    let x = h.w.fighter(f);
    assert!(x.hit.hitpause > 0.0, "the bounce's pause");
    let l = x.hit.launch.as_ref().expect("the bounce's launch");
    assert!(l.wall && l.vx * side > 0.0, "the bounce goes back: {l:?}");
    let held = x.body.x;
    while h.w.fighter(f).hit.hitpause > 0.0 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    h.step(&[NO_INPUT, NO_INPUT]);
    let x = h.w.fighter(f).body.x;
    assert!((x - held) * side > 50.0, "the bounce's first move takes him back: {held} to {x}");
}

#[test]
fn a_knockback_across_the_barrier_stops_on_the_near_face_and_bounces_back() {
    let Some((mut h, f, b, r)) = setup() else { return };
    launch(&mut h, f, b, -119.6, 8000.0, 1000.0);
    assert_eq!(h.w.fighter(f).body.x, b[0] - r, "out of the left face, where the move came from");
    bounces_back(&mut h, f, -1.0);
}

#[test]
fn a_knockback_across_the_barrier_from_the_right_stops_on_the_right_face() {
    let Some((mut h, f, b, r)) = setup() else { return };
    launch(&mut h, f, b, 119.6, -8000.0, 1000.0);
    assert_eq!(h.w.fighter(f).body.x, b[1] + r, "out of the right face, where the move came from");
    bounces_back(&mut h, f, 1.0);
}

#[test]
fn a_knockback_that_clears_the_barrier_in_one_frame_stops_on_the_near_face() {
    let Some((mut h, f, b, r)) = setup() else { return };
    // with the barrier gone, the launch's first frame takes him clear of its far side
    let Some((mut free, g, ..)) = setup() else { return };
    let ids: Vec<_> = free.w.actors.actors.iter().filter(|(_, a)| barrier(a)).map(|(id, _)| id).collect();
    for id in ids {
        let a = free.w.actors.actors.get_mut(id).expect("the barrier");
        a.plat.as_mut().expect("the barrier's boxes").parts.iter_mut().for_each(|s| s.dead = true);
    }
    launch(&mut free, g, b, -119.6, 15000.0, 1000.0);
    let past = free.w.fighter(g).body.x;
    assert!(past > b[1] + r, "a move that clears the box: to {past}, box {b:?}, r {r}");
    launch(&mut h, f, b, -119.6, 15000.0, 1000.0);
    assert_eq!(h.w.fighter(f).body.x, b[0] - r, "out of the left face, the first it meets");
    bounces_back(&mut h, f, -1.0);
}

#[test]
fn a_rising_move_that_clears_the_box_over_its_far_corner_stops_on_the_near_face() {
    let Some((mut h, f, b, r)) = setup() else { return };
    let half = cap_half(&h.w, f);
    let hs = half - r;
    // from beside the left face, the axis's foot 20 under the top, up and right past the far side: the left face is
    // met with the axis level with the box; the end place is clear of the box (its centre past the right side by
    // more than the radius), its axis's foot over the top
    let (x0, y0) = (b[0] - r - 10.0, b[3] - 20.0 + hs);
    let (x1, y1) = (b[1] + r + 20.0, y0 + 60.0);
    assert!(y1 - hs > b[3], "the end's axis over the top: {b:?} r {r} hs {hs}");
    let body = &mut h.w.fighter_mut(f).body;
    (body.prev_x, body.prev_y, body.x, body.y) = (x0, y0, x1, y1);
    (body.vx, body.vy) = (x1 - x0, 3600.0);
    collide_platforms(&mut h.w, f, false, None);
    let body = &h.w.fighter(f).body;
    assert_eq!((body.x, body.y), (b[0] - r, y1), "out of the left face, its end height kept");
    assert_eq!(body.vx, 0.0, "no speed into the face");
}
