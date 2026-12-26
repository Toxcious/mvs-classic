//! Play the first ground attack through a prepared package. Sample the live
//! match camera and the controller curves without opening an output device.
use crate::rumble::RumbleMixer;
use mvs_sim::{
    Event, InputState,
    input::{Dir, NO_INPUT},
};
use mvs_view::camera::MatchCamera;

#[test]
#[ignore = "needs MVS_STORE"]
fn ground_attack_shakes_the_camera_and_rumbles_only_for_its_player() {
    let mut w = super::reference_world("package-feedback");
    for _ in 0..120 {
        w.step(&[NO_INPUT; 2]);
        w.events.clear();
    }
    // Keep the opponent beyond the hit box. Neither cue relies on a hit reaction.
    for (f, x) in [(w.players[0], 0.), (w.players[1], -680.)] {
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
    }
    let owner = w.fighter(w.players[0]).id;
    let mut camera = MatchCamera::new(&w, 16. / 9.);
    let mut mixer = RumbleMixer::default();
    let mut shook = false;
    let mut rumbled = false;
    let mut pulses = 0;
    for tick in 0..120 {
        let attack = InputState { attack: true, atk_dir: Some(Dir::Down), ..NO_INPUT };
        w.step(&[if tick == 0 { attack } else { NO_INPUT }, NO_INPUT]);
        camera.step(&w);
        for event in w.events.drain(..) {
            match event {
                Event::CameraShake { cls } => {
                    assert_eq!(w.names.str(cls), "CameraShakeMedium_C");
                    shook |= camera.rig.shaker.x != 0. || camera.rig.shaker.z != 0.;
                }
                Event::Rumble { fighter, name, looping, play_while_paused, .. } => {
                    assert_eq!(fighter, owner);
                    assert_eq!(w.names.str(name), "MediumForceFeedbackRumbleEffect");
                    let fx = w.data.rumble(w.names.str(name)).unwrap();
                    mixer.play(name, fx, None, looping, play_while_paused);
                    pulses += 1;
                }
                Event::Hit { .. } => panic!("expected the attack to miss"),
                _ => {}
            }
        }
        mixer.update(1. / 60., false);
        rumbled |= mixer.strong > 0. || mixer.weak > 0.;
    }
    assert_eq!(pulses, 1);
    assert!(rumbled && mixer.idle());
    assert!(shook && camera.rig.shaker.x == 0. && camera.rig.shaker.z == 0.);
}
