//! The Windows fallback for machines where SDL could not start or the player chose the native reader.
//! FXInputInterface's poll (14162ddf0) and WinDualShock share the same controller ids.

use std::time::{Duration, Instant};

use windows::Win32::UI::Input::XboxController::*;

use super::{Owner, PadState, Pads, SLOTS, TRIGGER_THRESHOLD, XINPUT_STICK_UP_RAW, axis};

/// How often a slot found empty is asked again (an empty slot's XInputGetState is slow).
const EMPTY_RETRY: Duration = Duration::from_secs(1);

/// The XInput buttons in the standard mapping's order (the triggers apart).
const XBUTTONS: [(usize, XINPUT_GAMEPAD_BUTTON_FLAGS); 14] = [
    (0, XINPUT_GAMEPAD_A),
    (1, XINPUT_GAMEPAD_B),
    (2, XINPUT_GAMEPAD_X),
    (3, XINPUT_GAMEPAD_Y),
    (4, XINPUT_GAMEPAD_LEFT_SHOULDER),
    (5, XINPUT_GAMEPAD_RIGHT_SHOULDER),
    (8, XINPUT_GAMEPAD_BACK),
    (9, XINPUT_GAMEPAD_START),
    (10, XINPUT_GAMEPAD_LEFT_THUMB),
    (11, XINPUT_GAMEPAD_RIGHT_THUMB),
    (12, XINPUT_GAMEPAD_DPAD_UP),
    (13, XINPUT_GAMEPAD_DPAD_DOWN),
    (14, XINPUT_GAMEPAD_DPAD_LEFT),
    (15, XINPUT_GAMEPAD_DPAD_RIGHT),
];

/// XInput slot `k`'s pad, None when the slot is empty.
fn xinput(k: u32) -> Option<PadState> {
    let mut s = XINPUT_STATE::default();
    // SAFETY: a slot index below XUSER_MAX_COUNT and a valid out-pointer.
    if unsafe { XInputGetState(k, &mut s) } != 0 {
        return None;
    }
    let g = s.Gamepad;
    let mut buttons = 0u16;
    for (bit, f) in XBUTTONS {
        if g.wButtons.0 & f.0 != 0 {
            buttons |= 1 << bit;
        }
    }
    if g.bLeftTrigger > TRIGGER_THRESHOLD {
        buttons |= 1 << 6;
    }
    if g.bRightTrigger > TRIGGER_THRESHOLD {
        buttons |= 1 << 7;
    }
    Some(PadState {
        buttons,
        lx: axis(g.sThumbLX),
        ly: axis(g.sThumbLY),
        rx: axis(g.sThumbRX),
        ry: axis(g.sThumbRY),
        stick_up: g.sThumbLY > XINPUT_STICK_UP_RAW,
    })
}

impl Pads {
    /// Every pad read: the XInput slots (an empty one at most once a second), then the Sony pads.
    pub(super) fn poll_native(&mut self) {
        let now = Instant::now();
        for k in 0..SLOTS {
            if self.retry[k].is_some_and(|t| now < t) {
                continue;
            }
            let s = xinput(k as u32);
            self.retry[k] = if s.is_none() { Some(now + EMPTY_RETRY) } else { None };
            self.set(Owner::XInput(k as u32), s);
        }
        self.sony.poll();
        for id in 0..SLOTS {
            if let Some(Owner::Sony(n)) = self.owner[id]
                && !self.sony.open(n)
            {
                self.owner[id] = None;
                self.state[id] = None;
            }
        }
        // Unverified: of two Sony pads found on one poll, the one opened first takes the lower id (libScePad's
        // assignment of pads to WinDualShock's four scePadOpen users 1..4 is not read).
        let sony: Vec<_> = self.sony.states().collect();
        for (n, s) in sony {
            self.set(Owner::Sony(n), s);
        }
        self.sony.flush();
    }

    pub(super) fn rumble_native(&mut self, id: usize, strong: f64, weak: f64) {
        match self.owner[id] {
            Some(Owner::XInput(k)) => {
                let v = XINPUT_VIBRATION {
                    wLeftMotorSpeed: (strong.clamp(0.0, 1.0) * 65535.0) as u16,
                    wRightMotorSpeed: (weak.clamp(0.0, 1.0) * 65535.0) as u16,
                };
                // SAFETY: a slot index below XUSER_MAX_COUNT and a valid vibration struct.
                unsafe {
                    XInputSetState(k, &v);
                }
            }
            Some(Owner::Sony(n)) => {
                // (the float's int, a negative one 0)
                let byte = |v: f64| ((v as f32 * 255.0) as i32).max(0) as u8;
                self.sony.rumble(n, byte(strong), byte(weak));
            }
            Some(Owner::Gamepad(_)) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_go_to_the_lowest_free() {
        let mut p = Pads::default();
        let s = Some(PadState::default());
        p.set(Owner::XInput(2), s);
        p.set(Owner::Sony(0), s);
        assert_eq!(p.owner[..2], [Some(Owner::XInput(2)), Some(Owner::Sony(0))]);
        assert_eq!([0, 1, 2, 9].map(|id| p.is_sony(id)), [false, true, false, false]);
        p.set(Owner::XInput(2), None);
        assert!(p.state[0].is_none() && p.state[1].is_some());
        p.set(Owner::XInput(0), s);
        assert_eq!(p.owner[0], Some(Owner::XInput(0)));
    }
}
