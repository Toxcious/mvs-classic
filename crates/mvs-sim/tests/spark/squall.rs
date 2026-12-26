//! One package uses all three profiles, including overrides on top of a form.
use super::{
    build, meter, press, read, replay,
    spark::{SQUALL, SQUALL_WASM},
    special,
};
use mvs_sim::{InputState, World, fighter};

fn body(w: &World) -> (f32, f32, f32) {
    let pose = fighter::anim::sampled_boxes(w, w.players[0]).unwrap();
    (pose[3], pose[6], pose[8])
}

#[test]
#[ignore = "needs MVS_STORE"]
fn squall_rewinds_across_move_form_and_base() {
    let mut w = build(2, SQUALL, SQUALL_WASM);
    let base = body(&w);
    assert_eq!(base, (-50., 50., 1.));
    replay(&mut w, |w| press(w, special()));
    let form = body(&w);
    assert_eq!(form, (-28., 28., 0.8));
    let a = w.players[0];
    assert_eq!(fighter::cap_half(&w, a), 90.);
    for _ in 0..10 {
        replay(&mut w, |w| press(w, InputState { jump: true, ..Default::default() }));
    }
    assert!(fighter::in_air(&w, a));
    let mut tucked = false;
    for tick in 0..22 {
        replay(&mut w, |w| press(w, InputState { attack: tick == 0, ..Default::default() }));
        tucked |= body(&w) == (0., 0., 0.75);
    }
    assert!(tucked, "{:?}", read(&w).notice);
    assert_eq!(body(&w), form);
    replay(&mut w, |w| press(w, special()));
    assert_eq!(meter(&w).form, 0);
    assert_eq!(body(&w), base);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn squall_gust_outlives_the_form() {
    let mut w = build(2, SQUALL, SQUALL_WASM);
    press(&mut w, special());
    let mut growing = false;
    for tick in 0..52 {
        replay(&mut w, |w| press(w, InputState { attack: tick == 1, special: tick == 32, ..Default::default() }));
        if let Some((_, shot)) = w.actors.projectiles.iter().next()
            && shot.age > 41
        {
            assert_eq!(meter(&w).form, 0);
            assert!((shot.vx.abs() - 240.).abs() < 0.01);
            assert!((shot.hit_radius - 60.).abs() < 0.001);
            growing = true;
        }
    }
    assert!(growing, "{:?}", read(&w).notice);
}
