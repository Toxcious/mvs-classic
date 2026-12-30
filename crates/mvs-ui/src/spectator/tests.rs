//! Spectator input over several frames, including a held button, a hidden dock and a live key edit.

use super::*;
use crate::menu::input::{MenuInput, MenuPad};

fn key(key: &'static str) -> MenuInput {
    MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }
}

fn pad(buttons: u32) -> MenuInput {
    MenuInput::Pad { pad: 0, player: 0, state: MenuPad { buttons, ..Default::default() } }
}

fn frame(c: &mut Controls, now: f64, events: &[MenuInput]) -> bool {
    c.frame(events, now, 2, |_, _| None)
}

#[test]
fn the_versus_card_defers_auto_hide_and_keeps_cuts_and_tab_live() {
    let mut c = Controls { versus_card: true, display: Display::Auto, ..Controls::default() };
    frame(&mut c, 0., &[key("Six"), key("S")]);
    assert_eq!(c.camera, Camera::Ledge);
    assert_eq!(c.panel, None);
    assert!(c.is_hidden() && !c.show_cursor());
    frame(&mut c, 2.7, &[]);
    let mut hidden = Controls { versus_card: true, ..Controls::default() };
    frame(&mut hidden, 2.7, &[key("Tab")]);
    for controls in [&mut c, &mut hidden] {
        controls.versus_card = false;
        frame(controls, 2.8, &[]);
    }
    assert!(hidden.is_hidden());
    frame(&mut c, 5.7, &[]);
    assert!(c.show_cursor());
    frame(&mut c, 6., &[]);
    assert!(c.is_hidden());
}

#[test]
fn a_direct_cut_keeps_the_dock_hidden_and_only_an_idle_hide_wakes_on_motion() {
    let mut c = Controls::default();
    c.apply(Action::Display(Display::Auto), 2);
    let motion = MenuInput::MouseMove { x: 120.0, y: 80.0 };
    frame(&mut c, 0.0, &[]);
    frame(&mut c, 3.08, &[]);
    assert!(c.alpha > 0.0 && c.alpha < 1.0);
    frame(&mut c, 3.2, &[key("Six")]);
    assert_eq!(c.camera, Camera::Ledge);
    assert!(c.is_hidden());
    frame(&mut c, 6.4, &[]);
    frame(&mut c, 6.5, &[key("E")]);
    assert_eq!(c.camera, Camera::Low);
    assert!(c.is_hidden());
    frame(&mut c, 6.6, &[motion]);
    assert!(c.show_cursor());
    frame(&mut c, 6.7, &[key("Tab"), key("Q"), MenuInput::MouseMove { x: 150.0, y: 80.0 }]);
    assert!(c.is_hidden());
    assert_eq!(c.camera, Camera::Ledge);
    frame(&mut c, 6.8, &[key("R"), key("Tab")]);
    assert_eq!(c.camera, Camera::Match);
    assert!(c.show_cursor());
}

#[test]
fn rebinding_cannot_exit_or_steal_reset_and_an_occupied_key_swaps_for_the_session() {
    let mut c = Controls::default();
    frame(&mut c, 0.0, &[key("C")]);
    c.apply(Action::Bind(5), 2);
    assert!(!frame(&mut c, 0.1, &[key("V"), key("R"), key("W")]));
    assert!(c.bad_key);
    assert_eq!(c.rebinding, Some(5));
    frame(&mut c, 0.2, &[key("Escape")]);
    assert_eq!(c.panel, Some(Panel::Cameras));
    c.apply(Action::Bind(5), 2);
    frame(&mut c, 0.3, &[key("Two")]);
    assert_eq!((c.keys[1], c.keys[5]), ('6', '2'));
    c.apply(Action::Bind(6), 2);
    frame(&mut c, 0.4, &[key("L")]);
    let mut next = Controls::new(c.preferences(), &Pointer::default());
    frame(&mut next, 0.0, &[key("NumPadTwo")]);
    assert_eq!(next.camera, Camera::Ledge);
    frame(&mut next, 0.1, &[key("L")]);
    assert_eq!(next.camera, Camera::Low);
    next.apply(Action::ResetKeys, 2);
    assert_eq!(next.keys, DEFAULT_KEYS);
    assert!(frame(&mut next, 0.2, &[key("V")]));
    assert!(!frame(&mut next, 0.3, &[key("V")]));
}

#[test]
fn a_held_button_cannot_leave_and_trigger_chords_cut_without_cycling() {
    let mut c = Controls::default();
    c.apply(Action::Display(Display::Auto), 2);
    assert!(!frame(&mut c, 0.0, &[pad(1 << 2)]));
    assert!(!frame(&mut c, 0.1, &[pad(1 << 2)]));
    frame(&mut c, 0.2, &[pad((1 << 6) | (1 << 15))]);
    assert_eq!(c.camera, Camera::Sky);
    frame(&mut c, 0.22, &[pad(1 << 8)]);
    frame(&mut c, 0.24, &[pad(1 << 13)]);
    assert_eq!(c.camera, Camera::Split);
    frame(&mut c, 0.3, &[pad(1 << 9)]);
    frame(&mut c, 0.4, &[pad(1 << 13)]);
    assert_eq!(c.panel, Some(Panel::Display));
    assert_eq!(c.focus, 1);
    frame(&mut c, 0.5, &[pad(1)]);
    assert_eq!(c.display, Display::Pinned);
    frame(&mut c, 5.0, &[pad(0)]);
    assert!(c.pad && !c.is_hidden());
    assert!(frame(&mut c, 5.1, &[pad(1 << 2)]));
}

#[test]
fn all_eight_players_are_reachable_without_moving_the_nine_bindings() {
    let mut c = Controls::default();
    let mut cut = |events: &[MenuInput]| {
        c.frame(events, 0.0, 8, |_, _| None);
        c.camera
    };
    assert_eq!(cut(&[key("Q")]), Camera::Follow(7));
    assert_eq!(cut(&[key("Nine"), key("E")]), Camera::Follow(2));
    assert_eq!(cut(&[key("C"), key("Down"), key("SpaceBar")]), Camera::Follow(3));
    assert_eq!(cut(&[key("Four")]), Camera::Split);
}

#[test]
fn free_look_works_with_the_dock_hidden_and_does_not_change_the_shot() {
    let mut c = Controls::default();
    let click = |down| MenuInput::MouseButton { button: 0, down };
    let motion = |x| MenuInput::MouseMove { x, y: 220.0 };
    frame(&mut c, 0.0, &[key("Nine"), motion(150.0), click(true)]);
    frame(&mut c, 0.1, &[motion(250.0), click(false)]);
    assert!(!c.is_hidden());
    assert_ne!(c.free, FreeCam::default());
    let before = c.free;
    frame(&mut c, 0.2, &[key("Tab"), click(true), motion(295.0), click(false)]);
    assert_ne!(c.free, before);
    // A one-pixel adjustment and one wheel notch continue to settle on quiet frames.
    frame(&mut c, 0.21, &[key("Nine"), click(true), motion(296.0), click(false)]);
    let first = c.free;
    assert_ne!(first, FreeCam::default());
    frame(&mut c, 0.22, &[]);
    assert_ne!(c.free, first);
    frame(&mut c, 0.23, &[key("Nine"), MenuInput::Wheel { notches: 1. }]);
    let first = c.free;
    assert_ne!(first, FreeCam::default());
    frame(&mut c, 0.24, &[]);
    assert_ne!(c.free, first);
    frame(&mut c, 0.25, &[key("Nine")]);
    assert_eq!(c.free, FreeCam::default());
    let before = c.free;
    frame(&mut c, 0.3, &[key("Left")]);
    assert_ne!(c.free, before);
    assert_eq!(c.camera, Camera::Free);
    assert!(c.is_hidden());
    assert!(frame(&mut c, 0.4, &[key("V")]));
}

#[test]
fn flight_releases_on_panels_and_chat_and_never_steals_ctrl_v() {
    let mut c = Controls::default();
    frame(&mut c, 0., &[key("Nine")]);
    frame(&mut c, 0.1, &[key("S"), key("D"), key("SpaceBar")]);
    assert_eq!(c.panel, None);
    assert_ne!(c.free, FreeCam::default());
    let before = c.free;
    frame(&mut c, 0.2, &[]);
    assert_ne!(c.free, before);
    // Nothing drew the frame to consume its travel. Opening a panel must cancel that step too.
    let mut stopped = c.free;
    stopped.fly([0.; 3]);
    frame(&mut c, 0.3, &[key("F1")]);
    assert_eq!(c.panel, Some(Panel::Stats));
    assert_eq!(c.free, stopped);
    frame(&mut c, 0.4, &[key("F2")]);
    assert_eq!(c.panel, Some(Panel::Display));
    frame(&mut c, 0.5, &[key("Escape")]);
    assert_eq!(c.free, stopped);
    assert!(!frame(&mut c, 0.6, &[key("LeftControl"), key("W"), key("V")]));
    assert_ne!(c.free, stopped);
    c.suspend();
    assert_eq!(c.free, stopped);
    frame(&mut c, 0.7, &[]);
    frame(&mut c, 0.8, &[]);
    assert_eq!(c.free, stopped);
    frame(&mut c, 0.9, &[key("R"), key("S")]);
    assert_eq!(c.camera, Camera::Match);
    assert_eq!(c.panel, Some(Panel::Stats));
}

#[test]
fn the_trigger_selects_free_camera_then_lifts_it_on_the_next_press() {
    let mut c = Controls::default();
    let trigger = pad(1 << 7);
    frame(&mut c, 0.0, &[pad(0)]);
    frame(&mut c, 0.1, &[trigger]);
    frame(&mut c, 0.2, &[trigger]);
    assert_eq!(c.camera, Camera::Free);
    assert_eq!(c.free, FreeCam::default());
    frame(&mut c, 0.3, &[pad(0)]);
    frame(&mut c, 0.4, &[trigger]);
    assert_ne!(c.free, FreeCam::default());
    frame(&mut c, 0.5, &[pad(0)]);
    frame(&mut c, 0.6, &[pad((1 << 6) | (1 << 15))]);
    assert_eq!(c.camera, Camera::Sky);
}

#[test]
fn only_tab_the_hide_button_and_the_top_face_button_toggle_the_dock() {
    let mut c = Controls::default();
    let click = [MenuInput::MouseButton { button: 0, down: true }, MenuInput::MouseButton { button: 0, down: false }];
    frame(&mut c, 0.0, &[MenuInput::MouseMove { x: 800.0, y: 450.0 }]);
    frame(&mut c, 0.1, &click);
    assert!(!c.is_hidden());
    frame(&mut c, 0.2, &[key("H")]);
    assert!(!c.is_hidden());
    frame(&mut c, 0.3, &[key("Escape")]);
    assert!(!c.is_hidden());
    c.frame(&click, 0.4, 2, |_, _| Some(Action::Hide));
    assert!(c.is_hidden());
    frame(&mut c, 0.5, &click);
    assert!(c.is_hidden());
    frame(&mut c, 0.6, &[key("Escape")]);
    assert!(c.is_hidden());
    frame(&mut c, 0.7, &[key("Tab")]);
    assert!(!c.is_hidden());
    frame(&mut c, 0.8, &[pad(1 << 3)]);
    assert!(c.is_hidden());
    frame(&mut c, 0.9, &[pad(0)]);
    frame(&mut c, 1.0, &[pad(1 << 3)]);
    assert!(!c.is_hidden());
    frame(&mut c, 1.1, &[key("C"), key("Down")]);
    assert!(c.keyboard_navigation);
    frame(&mut c, 1.2, &click);
    assert_eq!(c.panel, Some(Panel::Cameras));
    assert!(!c.keyboard_navigation);
    frame(&mut c, 1.3, &[key("Escape")]);
    assert_eq!(c.panel, None);
    frame(&mut c, 10.0, &[]);
    assert_eq!(c.preferences(), Preferences::default());
    assert!(!c.is_hidden());
}

#[test]
fn catch_up_has_only_exit_and_chat_can_take_a_key_release() {
    let mut c = Controls::default();
    c.frame(&[key("Tab"), key("S"), key("Nine")], 0., 0, |_, _| None);
    c.frame(&[], 8., 0, |_, _| None);
    assert_eq!(c.camera, Camera::Match);
    assert_eq!(c.panel, None);
    frame(&mut c, 9.0, &[key("LeftControl"), key("V")]);
    assert!(c.show_cursor());
    c.suspend();
    frame(&mut c, 9.2, &[key("Two")]);
    assert_eq!(c.camera, Camera::Follow(0));
}
