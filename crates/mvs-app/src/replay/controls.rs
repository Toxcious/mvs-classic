//! (the port's own) A replay's controls while it plays: the keys, a pad's buttons and the pointer on the bar's
//! timeline read into what the player asked for, and what the bar shows. The match loop does what they ask
//! (`run.rs`: the clock's speed and hold, the seeks, the leave) and draws the bar (`mvs_ui::hud::replay_bar`).
//!
//! Keys: Space (or K) plays and holds; Left / Right (or J / L) go back and on 5 s; Up / Down a speed faster and
//! slower; H hides the HUD and the bar and shows them again; Escape (or Backspace) leaves. A pad: A (or Start) plays
//! and holds, LB / RB and the d-pad's left and right 5 s, the d-pad's up and down the speed, Y hides, B leaves. A press
//! on the timeline seeks to its spot, a drag of it on release. The bar shows while it is used and SHOW_FOR seconds
//! after, and always while the playback holds.

use mvs_ui::hud::lab_review::PadNames;
use mvs_ui::hud::replay_bar::{BarState, on_track};
use mvs_ui::menu::input::MenuInput;

/// The speeds, slowest first.
pub const SPEEDS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
/// The speed a replay starts at (1x).
const START_SPEED: usize = 2;
/// A skip back or on: 5 s.
pub const SKIP: u32 = 5 * 60;
/// How long the bar stays up after its last use, s.
pub const SHOW_FOR: f64 = 3.0;

/// A pad's buttons (the standard mapping's indexes, `mvs_ui::bindings::PAD_BUTTONS`).
const PAD_A: u32 = 1 << 0;
const PAD_B: u32 = 1 << 1;
const PAD_Y: u32 = 1 << 3;
const PAD_LB: u32 = 1 << 4;
const PAD_RB: u32 = 1 << 5;
const PAD_START: u32 = 1 << 9;
const PAD_UP: u32 = 1 << 12;
const PAD_DOWN: u32 = 1 << 13;
const PAD_LEFT: u32 = 1 << 14;
const PAD_RIGHT: u32 = 1 << 15;

/// What the player asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Play or hold.
    Toggle,
    /// SKIP ticks back (negative) or on.
    Skip(i64),
    /// A speed faster (1) or slower (-1).
    Speed(i32),
    /// Hide the HUD and the bar, or show them again.
    Hide,
    Leave,
    /// The timeline's spot, 0 to 1.
    Seek(f64),
}

/// The controls' state.
#[derive(Clone, Debug)]
pub struct Controls {
    pub paused: bool,
    speed: usize,
    /// The HUD and the bar hidden.
    pub hidden: bool,
    /// The replay has played to its end: it holds there.
    pub ended: bool,
    /// The controls' clock (the frames' real time, s) and the time the bar goes at.
    clock: f64,
    shown_until: f64,
    /// Playback remembers its first mismatch through seeks. Show the warning just once.
    drift_announced: bool,
    /// Each pad's buttons at the last frame.
    pads: Vec<u32>,
    /// Whose button names to show for the last pad used, or None for the keyboard.
    pub pad: Option<PadNames>,
    /// The pointer's last place, device pixels.
    pointer: Option<(f64, f64)>,
    /// The knob held by the pointer: where on the timeline.
    pub held: Option<f64>,
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            paused: false,
            speed: START_SPEED,
            hidden: false,
            ended: false,
            clock: 0.0,
            shown_until: SHOW_FOR,
            drift_announced: false,
            pads: Vec::new(),
            pad: None,
            pointer: None,
            held: None,
        }
    }
}

impl Controls {
    /// The clock's speed.
    pub fn speed(&self) -> f64 {
        SPEEDS[self.speed]
    }

    /// (dev) A filmed replay's: the bar does not show at its start.
    pub fn no_bar_at_start(&mut self) {
        self.shown_until = 0.0;
    }

    /// The bar is drawn.
    pub fn bar_shown(&self) -> bool {
        !self.hidden && (self.paused || self.ended || self.held.is_some() || self.clock < self.shown_until)
    }

    /// The bar's state at `tick` of `length`, `drifted` once the match is no longer the one recorded.
    pub fn bar(&self, tick: u32, length: u32, drifted: bool) -> BarState {
        BarState {
            tick,
            length,
            paused: self.paused,
            ended: self.ended,
            speed: self.speed(),
            held: self.held,
            pad: self.pad,
            drifted,
        }
    }

    /// Give the first mismatch a full three seconds on the bar. Hiding the HUD still takes precedence.
    pub fn show_drift(&mut self) {
        if !self.drift_announced {
            self.drift_announced = true;
            self.used();
        }
    }

    /// The bar shown for SHOW_FOR more seconds.
    fn used(&mut self) {
        self.shown_until = self.clock + SHOW_FOR;
    }

    /// One frame's input (the window's, a script's) after `dt` s on a canvas of `size`: what it asks, in order. The
    /// asks that change the controls' own state (the speed, the hold, hiding) are done here as well.
    pub fn frame(
        &mut self,
        input: &[MenuInput],
        dt: f64,
        size: [u32; 2],
        mut is_sony: impl FnMut(usize) -> bool,
    ) -> Vec<Ask> {
        self.clock += dt;
        let mut asks = Vec::new();
        for i in input {
            match *i {
                MenuInput::Key { key, down: true, repeat, .. } => {
                    let ask = match key {
                        "SpaceBar" | "K" if !repeat => Ask::Toggle,
                        "Left" | "J" => Ask::Skip(-1),
                        "Right" | "L" => Ask::Skip(1),
                        "Up" if !repeat => Ask::Speed(1),
                        "Down" if !repeat => Ask::Speed(-1),
                        "H" if !repeat => Ask::Hide,
                        "Escape" | "BackSpace" if !repeat => Ask::Leave,
                        _ => continue,
                    };
                    self.pad = None;
                    asks.push(ask);
                }
                MenuInput::Pad { pad, state, .. } => {
                    if self.pads.len() <= pad {
                        self.pads.resize(pad + 1, 0);
                    }
                    let pressed = state.buttons & !self.pads[pad];
                    self.pads[pad] = state.buttons;
                    let before = asks.len();
                    for (bit, ask) in [
                        (PAD_A | PAD_START, Ask::Toggle),
                        (PAD_LB | PAD_LEFT, Ask::Skip(-1)),
                        (PAD_RB | PAD_RIGHT, Ask::Skip(1)),
                        (PAD_UP, Ask::Speed(1)),
                        (PAD_DOWN, Ask::Speed(-1)),
                        (PAD_Y, Ask::Hide),
                        (PAD_B, Ask::Leave),
                    ] {
                        if pressed & bit != 0 {
                            asks.push(ask);
                        }
                    }
                    if asks.len() > before {
                        self.pad = Some(if is_sony(pad) { PadNames::PlayStation } else { PadNames::Xbox });
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    if self.pointer.is_some_and(|p| p != (x, y)) {
                        self.used();
                    }
                    self.pointer = Some((x, y));
                    if self.held.is_some() {
                        self.held = on_track(size, x, y, true);
                    }
                }
                MenuInput::MouseButton { button: 0, down } => {
                    let Some((x, y)) = self.pointer else { continue };
                    if down && self.bar_shown() {
                        self.held = on_track(size, x, y, false);
                    } else if !down && let Some(f) = self.held.take() {
                        asks.push(Ask::Seek(f));
                    }
                    self.used();
                }
                _ => {}
            }
        }
        for a in &asks {
            match *a {
                Ask::Toggle => self.paused = !self.paused,
                Ask::Speed(d) => {
                    self.speed = self.speed.saturating_add_signed(d as isize).min(SPEEDS.len() - 1);
                }
                Ask::Hide => self.hidden = !self.hidden,
                Ask::Skip(_) | Ask::Leave | Ask::Seek(_) => {}
            }
            self.used();
        }
        asks
    }

    /// The tick a seek of `ask` goes to from `tick` of `length`; None for an ask that is no seek.
    pub fn target(ask: Ask, tick: u32, length: u32) -> Option<u32> {
        match ask {
            Ask::Skip(d) => {
                let to = i64::from(tick) + d * i64::from(SKIP);
                Some(u32::try_from(to.clamp(0, i64::from(length))).unwrap_or(0))
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 ..= the length")]
            Ask::Seek(f) => Some((f.clamp(0.0, 1.0) * f64::from(length)).round() as u32),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use mvs_ui::menu::input::MenuPad;

    use super::*;

    fn key(key: &'static str) -> MenuInput {
        MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }
    }

    const SIZE: [u32; 2] = [1920, 1080];

    #[test]
    fn keys_and_buttons_ask_and_the_bar_follows() {
        let mut c = Controls::default();
        assert!(c.bar_shown(), "at the start");
        assert_eq!(c.frame(&[], SHOW_FOR, SIZE, |_| false), []);
        assert!(!c.bar_shown(), "idle");
        assert_eq!(c.frame(&[key("SpaceBar")], 0.1, SIZE, |_| false), [Ask::Toggle]);
        assert!(c.paused && c.bar_shown());
        assert_eq!(c.frame(&[], 10.0, SIZE, |_| false), []);
        assert!(c.bar_shown(), "held: always shown");
        c.frame(&[key("K")], 0.1, SIZE, |_| false);
        assert!(!c.paused);
        assert_eq!(c.frame(&[key("Up"), key("Up"), key("Up")], 0.1, SIZE, |_| false).len(), 3);
        assert_eq!(c.speed(), 4.0, "the fastest, and no further");
        c.frame(&[key("Down"); 5], 0.1, SIZE, |_| false);
        assert_eq!(c.speed(), 0.25);
        assert_eq!(c.frame(&[key("Left"), key("L")], 0.1, SIZE, |_| false), [Ask::Skip(-1), Ask::Skip(1)]);
        c.frame(&[key("H")], 0.1, SIZE, |_| false);
        assert!(c.hidden && !c.bar_shown());
        let pad = |buttons| MenuInput::Pad { pad: 0, player: 0, state: MenuPad { axes: [0.0; 4], buttons } };
        assert_eq!(c.frame(&[pad(PAD_RB | PAD_Y)], 0.1, SIZE, |_| false), [Ask::Skip(1), Ask::Hide]);
        assert!(!c.hidden);
        assert_eq!(c.pad, Some(PadNames::Xbox));
        assert_eq!(c.frame(&[pad(PAD_RB | PAD_Y)], 0.1, SIZE, |_| false), [], "held, not pressed again");
        let sony = MenuInput::Pad { pad: 2, player: 0, state: MenuPad { axes: [0.0; 4], buttons: PAD_LB } };
        assert_eq!(c.frame(&[sony], 0.1, SIZE, |id| id == 2), [Ask::Skip(-1)]);
        assert_eq!(c.bar(60, 120, false).pad, Some(PadNames::PlayStation));
        assert_eq!(c.frame(&[pad(0), pad(PAD_B)], 0.1, SIZE, |_| false), [Ask::Leave]);
        assert_eq!(c.pad, Some(PadNames::Xbox));
        assert_eq!(c.frame(&[key("Escape")], 0.1, SIZE, |_| false), [Ask::Leave]);
        assert_eq!(c.pad, None, "the keys' hints again");
    }

    #[test]
    fn only_the_first_mismatch_shows_the_idle_bar_and_never_unhides_the_hud() {
        let mut c = Controls::default();
        c.frame(&[], 10.0, SIZE, |_| false);
        assert!(!c.bar_shown());
        c.show_drift();
        assert!(c.bar_shown() && c.bar(600, 1800, true).drifted);
        c.frame(&[], SHOW_FOR / 2.0, SIZE, |_| false);
        c.show_drift();
        assert!(c.bar_shown());
        c.frame(&[], SHOW_FOR / 2.0, SIZE, |_| false);
        c.show_drift();
        assert!(!c.bar_shown(), "the mismatch persists without keeping the bar open");

        let mut c = Controls::default();
        c.frame(&[key("H")], 0.1, SIZE, |_| false);
        c.frame(&[], 10.0, SIZE, |_| false);
        c.show_drift();
        assert!(c.hidden && !c.bar_shown());
        c.frame(&[key("H")], 0.1, SIZE, |_| false);
        assert!(c.bar_shown() && c.bar(600, 1800, true).drifted);
    }

    #[test]
    fn a_press_on_the_timeline_seeks_on_release() {
        let mut c = Controls::default();
        let [tx, ty, tw, th] = mvs_ui::hud::replay_bar::track(SIZE);
        let y = ty + th / 2.0;
        let input = [
            MenuInput::MouseMove { x: tx + tw / 2.0, y },
            MenuInput::MouseButton { button: 0, down: true },
            MenuInput::MouseMove { x: tx + tw * 0.75, y: y - 100.0 },
        ];
        assert_eq!(c.frame(&input, 0.1, SIZE, |_| false), []);
        assert_eq!(c.held, Some(0.75), "dragged off its height, still held");
        assert_eq!(
            c.frame(&[MenuInput::MouseButton { button: 0, down: false }], 0.1, SIZE, |_| false),
            [Ask::Seek(0.75)]
        );
        assert_eq!(c.held, None);
        // (a press off the timeline holds nothing)
        let off = [MenuInput::MouseMove { x: tx, y: 10.0 }, MenuInput::MouseButton { button: 0, down: true }];
        c.frame(&off, 0.1, SIZE, |_| false);
        assert_eq!(c.held, None);
    }

    #[test]
    fn a_skip_stops_at_the_ends() {
        assert_eq!(Controls::target(Ask::Skip(-1), 100, 1000), Some(0));
        assert_eq!(Controls::target(Ask::Skip(1), 100, 1000), Some(400));
        assert_eq!(Controls::target(Ask::Skip(1), 900, 1000), Some(1000));
        assert_eq!(Controls::target(Ask::Seek(0.5), 900, 1000), Some(500));
        assert_eq!(Controls::target(Ask::Toggle, 900, 1000), None);
    }
}
