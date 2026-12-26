//! Form multipliers are overlays. Exercise real Prism draws and restore
//! through the transition and expiry without rewriting movement state.
use super::{
    build, meter, press, replay,
    spark::{PRISM, PRISM_WASM},
    special, tap,
};
use mvs_sim::{
    InputState, World,
    fighter::moves,
    package::{Definition, script},
};
use serde_json::json;

fn draw(extra: &str) -> World {
    let source = PRISM.0.replace("scale =", &format!("{extra}, scale ="));
    let mut w = build(2, (&source, PRISM.1), PRISM_WASM);
    tap(&mut w, press);
    replay(&mut w, |w| press(w, special()));
    assert_ne!(meter(&w).form, 0);
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn form_timer_waits_during_time_stop_but_counts_hit_pause() {
    use super::spark::{ECLIPSE, ECLIPSE_WASM};
    let mut w = super::opponents(2, PRISM, PRISM_WASM, Some((ECLIPSE, ECLIPSE_WASM)));
    tap(&mut w, press);
    press(&mut w, special());
    assert_eq!(meter(&w).remaining, 300);
    super::step_pair(&mut w, InputState::default(), special());
    assert_eq!(meter(&w).remaining, 299);
    for _ in 0..6 {
        super::step_pair(&mut w, InputState::default(), InputState::default());
        assert_eq!(meter(&w).remaining, 299);
    }
    let a = w.players[0];
    w.fighter_mut(a).hit.hitpause = 4.;
    super::step_pair(&mut w, InputState::default(), InputState::default());
    assert_eq!(w.fighter(a).hit.hitpause, 3.);
    assert_eq!(meter(&w).remaining, 298);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn form_motion_and_expiry() {
    let mut w = draw("jump = 1.5, gravity = 0.5, air_control = 0");
    let [a, b] = [w.players[0], w.players[1]];
    assert_eq!(moves::jump_velocity(&w, a), 1.5 * moves::jump_velocity(&w, b));
    assert_eq!(moves::jump_height(&w, a), 1.5 * moves::jump_height(&w, b));
    assert_eq!(moves::double_jump_height(&w, a), 1.5 * moves::double_jump_height(&w, b));
    assert_eq!(moves::wall_jump_height(&w, a), 1.5 * moves::wall_jump_height(&w, b));
    assert_eq!(moves::gravity_scale(&w, a), 0.5 * moves::gravity_scale(&w, b));
    assert_eq!(moves::falling_lateral_accel(&w, a, 1.), 0.);
    let mut falling = w.clone();
    replay(&mut falling, |w| {
        w.fighter_mut(a).moves.gravity_scale = 2.;
        w.fighter_mut(a).body.vy = 0.;
        moves::no_collision_move(w, a, 0.01);
    });
    assert_eq!(falling.fighter(a).body.vy, -mvs_sim::consts::GRAVITY_Z * 0.01);
    for _ in 1..meter(&w).remaining {
        press(&mut w, InputState::default());
    }
    replay(&mut w, |w| press(w, InputState::default()));
    assert_eq!(meter(&w).form, 0);
    assert_eq!(moves::gravity_scale(&w, a), moves::gravity_scale(&w, b));
    assert_eq!(moves::jump_velocity(&w, a), moves::jump_velocity(&w, b));
    assert!(moves::falling_lateral_accel(&w, a, 1.) > 0.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn form_zero_gravity_and_jump_are_finite() {
    let mut w = draw("gravity = 0, jump = 0");
    let f = w.players[0];
    assert_eq!(moves::gravity_scale(&w, f), 0.);
    assert_eq!(moves::jump_velocity(&w, f), 0.);
    replay(&mut w, |w| {
        moves::do_jump(w, f, true);
        w.fighter_mut(f).body.vy = 100.;
        moves::no_collision_move(w, f, 0.01);
        assert_eq!(w.fighter(f).body.vy, 100.);
        assert!(w.fighter(f).body.y.is_finite());
    });
}

#[test]
fn rejects_bad_form_profiles() {
    for (field, value) in [
        ("gravity", json!(-1)),
        ("gravity", json!(13000)),
        ("air_control", json!(-1)),
        ("air_control", json!(100000)),
        ("jump", json!(-1)),
        ("jump", json!(50)),
        ("hurt", json!([0, 0, 0, 1])),
        ("hurt", json!([0, 0, 2, 1])),
    ] {
        let mut config = json!({"abi":1,"words":6,"reset":"stock","forms":[{"scale":1,"speed":1}]});
        config["forms"][0][field] = value;
        let config: script::Config = serde_json::from_value(config).unwrap();
        let err = Definition::new("mod.test.form", Default::default())
            .unwrap()
            .with_script(config, PRISM_WASM)
            .err()
            .unwrap();
        assert!(err.contains(field), "{err}");
    }
}
