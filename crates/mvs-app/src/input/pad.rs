//! Four controller ids shared by all gamepads (1413a1930 / 1413a0e60).
//! Keep the reader for the life of the session so an SDL and a native view of one pad cannot both join.

use std::time::Instant;

#[cfg(windows)]
use super::sony::SonyPads;
#[cfg(windows)]
#[path = "pad_windows.rs"]
mod native;
#[path = "pad_sdl.rs"]
mod sdl;

/// XINPUT_GAMEPAD_TRIGGER_THRESHOLD: a trigger is its button past 30 / 255.
const TRIGGER_THRESHOLD: u8 = 30;
/// Gamepad_LeftStick_Up from XInput (14162ddf0's stick-as-button): the raw Y past 7849.
const XINPUT_STICK_UP_RAW: i16 = 7849;
/// The same as an axis value (the input tape's pads, read as XInput's).
pub const XINPUT_STICK_UP: f64 = 7849.0 / 32767.0;
pub const SLOTS: usize = 4;

/// One pad's state at a poll: the buttons as bits by the standard mapping's index (mvs_ui::bindings::PAD_BUTTONS), the
/// thumbs as their analog events carry them (up positive), and Gamepad_LeftStick_Up by the reader's own threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: u16,
    pub lx: f64,
    pub ly: f64,
    pub rx: f64,
    pub ry: f64,
    pub stick_up: bool,
}

impl PadState {
    /// A page pad's state (the standard mapping: the axes left X, Y, right X, Y, Y down positive, and the buttons
    /// held as bits by index), as XInput would read it (an input script's pad line, the input tape's pads).
    pub fn of_page(axes: [f64; 4], buttons: u32) -> PadState {
        let ly = -axes[1];
        PadState {
            buttons: (buttons & 0xffff) as u16,
            lx: axes[0],
            ly,
            rx: axes[2],
            ry: -axes[3],
            stick_up: ly > XINPUT_STICK_UP,
        }
    }
}

/// An axis's value as the analog event carries it (14171a330): raw / 32767 positive, raw / 32768 otherwise.
pub fn axis(raw: i16) -> f64 {
    let r = f64::from(raw);
    if raw > 0 { r / 32767.0 } else { r / 32768.0 }
}

/// Which reader's pad holds a controller id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// SDL joystick instance id, unique until the process exits.
    Gamepad(u32),
    #[cfg(windows)]
    /// XInput slot n.
    XInput(u32),
    #[cfg(windows)]
    /// The Sony pad of this serial (`SonyPads`).
    Sony(u32),
}

/// The pads by controller id, polled once a frame.
#[derive(Debug, Default)]
pub struct Pads {
    /// Per controller id: its pad's state.
    pub state: [Option<PadState>; SLOTS],
    /// Per controller id: the pad that holds it.
    pub owner: [Option<Owner>; SLOTS],
    /// SDL gamepad subsystem, started lazily at the first hardware poll.
    started: Option<bool>,
    open: Vec<sdl::OpenPad>,
    /// Nintendo face buttons go by position instead of by letter.
    by_position: bool,
    /// Last motor levels (low and high frequency) per slot and the time sent to SDL.
    sent: [(f64, f64); SLOTS],
    sent_at: [Option<Instant>; SLOTS],
    #[cfg(windows)]
    retry: [Option<Instant>; SLOTS],
    #[cfg(windows)]
    pub sony: SonyPads,
}

impl Pads {
    /// The pad `o`'s state this poll: a newly found pad takes the lowest free id (1413a1930), a gone one frees its
    /// own (1413a0e60).
    fn set(&mut self, o: Owner, s: Option<PadState>) {
        let id = self.owner.iter().position(|x| *x == Some(o));
        match (id, s) {
            (Some(id), Some(s)) => self.state[id] = Some(s),
            (Some(id), None) => {
                self.rumble(id, 0.0, 0.0);
                self.owner[id] = None;
                self.state[id] = None;
            }
            (None, Some(s)) => {
                // (a fifth pad gets no id and is not read)
                if let Some(id) = self.owner.iter().position(Option::is_none) {
                    self.owner[id] = Some(o);
                    self.state[id] = Some(s);
                    self.sent[id] = (0.0, 0.0);
                    self.sent_at[id] = None;
                }
            }
            (None, None) => {}
        }
    }

    /// The first poll selects the backend. A script or input tape never needs to start SDL.
    pub fn poll(&mut self) {
        if *self.started.get_or_insert_with(sdl::start) {
            self.poll_sdl();
        } else {
            #[cfg(windows)]
            self.poll_native();
        }
    }

    pub fn sdl_active(&self) -> bool {
        self.started == Some(true)
    }

    pub fn is_sony(&self, id: usize) -> bool {
        use mvs_ui::controllers::Style;
        match self.owner.get(id) {
            Some(Some(Owner::Gamepad(j))) => matches!(self.detected(*j), Style::Ps4 | Style::Ps5),
            #[cfg(windows)]
            Some(Some(Owner::Sony(_))) => true,
            _ => false,
        }
    }

    /// The native fallback listens for WM_DEVICECHANGE. SDL handles arrivals itself.
    pub fn device_arrived(&mut self) {
        #[cfg(windows)]
        if !self.sdl_active() {
            self.sony.rescan();
        }
    }

    /// The motors of controller id `id` (the low-frequency motor `strong`, the high-frequency one `weak`, 0..1
    /// each), sent on a change over 1e-8: XInput's XINPUT_VIBRATION (14162ddf0), WinDualShock's
    /// ScePadVibrationParam of (int)(v * 255) per motor (1409c5c20).
    pub fn rumble(&mut self, id: usize, strong: f64, weak: f64) {
        if self.owner.get(id).is_none_or(Option::is_none) {
            return;
        }
        let (s0, w0) = self.sent[id];
        if (strong - s0).abs() <= 1e-8 && (weak - w0).abs() <= 1e-8 {
            return;
        }
        self.sent[id] = (strong, weak);
        if self.sdl_active() {
            self.send(id);
        } else {
            #[cfg(windows)]
            self.rumble_native(id, strong, weak);
        }
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        for id in 0..SLOTS {
            self.rumble(id, 0.0, 0.0);
        }
        if self.sdl_active() {
            self.open.clear();
            // SAFETY: balances the one successful init on the window thread, after closing the open pads.
            unsafe { sdl3_sys::init::SDL_QuitSubSystem(sdl3_sys::init::SDL_INIT_GAMEPAD) };
        }
    }
}
