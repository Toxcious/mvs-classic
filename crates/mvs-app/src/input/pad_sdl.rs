//! SDL3 gamepads converted to FXInputInterface and WinDualShock input and motor levels.

use std::ptr::NonNull;
use std::time::{Duration, Instant};

use mvs_ui::controllers::{Model, Style};
use sdl3_sys::gamepad::*;
use sdl3_sys::hints::{SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, SDL_SetHint};
use sdl3_sys::init::{SDL_INIT_GAMEPAD, SDL_InitSubSystem};
use sdl3_sys::joystick::SDL_JoystickID;
use sdl3_sys::stdinc::SDL_free;

use super::{Owner, PadState, Pads, SLOTS, TRIGGER_THRESHOLD, XINPUT_STICK_UP_RAW, axis};

/// SDL ends a rumble after its duration (SDL_MAX_RUMBLE_DURATION_MS, 65535 ms at most); XInput's motors run until
/// told otherwise, so a level held this long is sent again.
const RUMBLE_MS: u32 = 0xffff;
const TEST_RUMBLE_MS: u32 = 220;
const RUMBLE_AGAIN: Duration = Duration::from_secs(60);
/// The Sony pads `sony.rs` reads (SONY_VID, Model::of): DualShock 4 (two), its wireless adapter, DualSense, DualSense
/// Edge.
const SONY_VID: u16 = 0x054c;
const SONY_PIDS: [u16; 5] = [0x05c4, 0x09cc, 0x0ba0, 0x0ce6, 0x0df2];

/// Which Windows reader's values a pad gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// FXInputInterface's reading.
    // Deviation: every pad SDL makes a gamepad (a Switch pad, a third-party PlayStation pad, a generic one) is read
    // as XInput's; the build reads only XInput pads and the Sony pads below.
    XInput,
    /// `sony.rs`'s reading of the Sony pads.
    Sony,
}

impl Family {
    fn of(vendor: u16, product: u16) -> Family {
        if vendor == SONY_VID && SONY_PIDS.contains(&product) { Family::Sony } else { Family::XInput }
    }
}

/// A pad as SDL's gamepad API gives it: the buttons as bits by SDL_GamepadButton, the axes by SDL_GamepadAxis (the
/// sticks -32768..32767 with Y down positive, the triggers 0..32767).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Snapshot {
    buttons: u32,
    axes: [i16; 6],
}

impl Snapshot {
    fn held(&self, b: SDL_GamepadButton) -> bool {
        self.buttons & (1 << b.0) != 0
    }

    fn axis(&self, a: SDL_GamepadAxis) -> i16 {
        self.axes[a.0 as usize]
    }
}

/// SDL's buttons in the standard mapping's order (the triggers and Gamepad_Special_Left apart): XInput's A, B, X, Y
/// are SDL's south, east, west, north, and so are Sony's Cross, Circle, Square, Triangle.
const SDL_BUTTONS: [(usize, SDL_GamepadButton); 13] = [
    (0, SDL_GAMEPAD_BUTTON_SOUTH),
    (1, SDL_GAMEPAD_BUTTON_EAST),
    (2, SDL_GAMEPAD_BUTTON_WEST),
    (3, SDL_GAMEPAD_BUTTON_NORTH),
    (4, SDL_GAMEPAD_BUTTON_LEFT_SHOULDER),
    (5, SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER),
    (9, SDL_GAMEPAD_BUTTON_START),
    (10, SDL_GAMEPAD_BUTTON_LEFT_STICK),
    (11, SDL_GAMEPAD_BUTTON_RIGHT_STICK),
    (12, SDL_GAMEPAD_BUTTON_DPAD_UP),
    (13, SDL_GAMEPAD_BUTTON_DPAD_DOWN),
    (14, SDL_GAMEPAD_BUTTON_DPAD_LEFT),
    (15, SDL_GAMEPAD_BUTTON_DPAD_RIGHT),
];

/// XInput's raw value of an SDL stick axis: SDL's XInput reader gives Y as the raw value's bitwise not
/// (SDL_xinputjoystick.c), undone here; X is XInput's own.
fn xinput_y(v: i16) -> i16 {
    !v
}

/// XInput's trigger byte of an SDL trigger: SDL carries a byte b as (int)(b * 257 / 65535 * 32767).
fn trigger_byte(v: i16) -> u8 {
    ((i32::from(v.max(0)) * 255 + 16383) / 32767) as u8
}

/// The report's byte of an SDL stick axis: SDL's PlayStation readers carry a byte b as b * 257 - 32768.
// Unverified: exact for SDL's HIDAPI PS4 / PS5 readers; through the kernel's evdev device SDL scales the kernel's
// range instead, which for hid-playstation's 0..255 gives the same values.
fn sony_byte(v: i16) -> u8 {
    ((i32::from(v) + 32768) / 257) as u8
}

/// A stick byte as WinDualShock's analog event carries it (1409c5150): (b - 128) / 128, up positive for Y (the
/// caller passes 255 - b).
fn stick(b: u8) -> f64 {
    (f64::from(b) - 128.0) * 0.0078125
}

/// The pad's state as the Windows reader of its family gives it.
fn state_of(f: Family, s: &Snapshot, touchpad: bool) -> PadState {
    let mut buttons = 0u16;
    for (bit, b) in SDL_BUTTONS {
        if s.held(b) {
            buttons |= 1 << bit;
        }
    }
    // WinDualShock maps touchpad click, leaving Share/Create unused. Some adapters expose only Back.
    let special_left = if touchpad { SDL_GAMEPAD_BUTTON_TOUCHPAD } else { SDL_GAMEPAD_BUTTON_BACK };
    if s.held(special_left) {
        buttons |= 1 << 8;
    }
    // Deviation: a Sony pad's L2 / R2 are its report's own button bits in WinDualShock; SDL gives only the analog
    // triggers, so they press past XInput's threshold as an XInput pad's do.
    if trigger_byte(s.axis(SDL_GAMEPAD_AXIS_LEFT_TRIGGER)) > TRIGGER_THRESHOLD {
        buttons |= 1 << 6;
    }
    if trigger_byte(s.axis(SDL_GAMEPAD_AXIS_RIGHT_TRIGGER)) > TRIGGER_THRESHOLD {
        buttons |= 1 << 7;
    }
    let (lx, ly) = (s.axis(SDL_GAMEPAD_AXIS_LEFTX), s.axis(SDL_GAMEPAD_AXIS_LEFTY));
    let (rx, ry) = (s.axis(SDL_GAMEPAD_AXIS_RIGHTX), s.axis(SDL_GAMEPAD_AXIS_RIGHTY));
    match f {
        Family::XInput => PadState {
            buttons,
            lx: axis(lx),
            ly: axis(xinput_y(ly)),
            rx: axis(rx),
            ry: axis(xinput_y(ry)),
            stick_up: xinput_y(ly) > XINPUT_STICK_UP_RAW,
        },
        Family::Sony => PadState {
            buttons,
            lx: stick(sony_byte(lx)),
            ly: stick(255 - sony_byte(ly)),
            rx: stick(sony_byte(rx)),
            ry: stick(255 - sony_byte(ry)),
            stick_up: sony_byte(ly) < 0x40,
        },
    }
}

/// The four face buttons, by place in `buttons`, as the ones with the letters printed on them.
fn by_letter(buttons: u16, letters: [usize; 4]) -> u16 {
    letters.iter().enumerate().fold(buttons & !0xf, |out, (place, letter)| out | (((buttons >> place) & 1) << letter))
}

/// The motor levels SDL_RumbleGamepad takes for strong / weak (0..1): XInput's XINPUT_VIBRATION speeds, or
/// WinDualShock's (int)(v * 255) per motor (1409c5c20) as the 16-bit level whose high byte SDL's Sony readers send.
fn motor_levels(f: Family, strong: f64, weak: f64) -> (u16, u16) {
    match f {
        Family::XInput => ((strong.clamp(0.0, 1.0) * 65535.0) as u16, (weak.clamp(0.0, 1.0) * 65535.0) as u16),
        Family::Sony => {
            // (the float's int, a negative one 0)
            let byte = |v: f64| u16::from(((v as f32 * 255.0) as i32).clamp(0, 255) as u8);
            (byte(strong) * 257, byte(weak) * 257)
        }
    }
}

/// A pad SDL lists at a poll.
#[derive(Clone, Copy, Debug)]
struct Found {
    owner: Owner,
    /// SDL's gamepad type is an Xbox 360 or Xbox One pad's (an XInput pad on Windows).
    xbox: bool,
    state: PadState,
}

/// The SDL handle is owned until this instance leaves. Keep the handle even if SDL stops
/// returning it from a lookup by id on disconnect.
#[derive(Debug)]
pub(super) struct OpenPad {
    id: u32,
    handle: NonNull<SDL_Gamepad>,
    family: Family,
    model: Model,
    pulse: Option<Instant>,
    style: Style,
    touchpad: bool,
    ignored: bool,
    /// The player mapped this model by hand: its buttons are already the ones they chose.
    custom: bool,
    /// The face buttons go by letter (the last read).
    letters: bool,
    state: Option<PadState>,
    /// `state`'s buttons by their place on the pad.
    placed: u16,
    triggers: [f32; 2],
}

impl Drop for OpenPad {
    fn drop(&mut self) {
        // SAFETY: this is the reference obtained by OpenPad::new, closed once before the subsystem quits.
        unsafe { SDL_CloseGamepad(self.handle.as_ptr()) };
    }
}

impl OpenPad {
    fn new(id: u32) -> Option<Self> {
        // SAFETY: an instance id listed by SDL. A disconnect can give a null pointer.
        let handle = NonNull::new(unsafe { SDL_OpenGamepad(SDL_JoystickID(id)) })?;
        // SAFETY: the handle was just opened.
        let (vendor, product, kind) = unsafe {
            let g = handle.as_ptr();
            (SDL_GetGamepadVendor(g), SDL_GetGamepadProduct(g), SDL_GetRealGamepadType(g))
        };
        Some(Self {
            id,
            handle,
            family: Family::of(vendor, product),
            model: model(kind, vendor, product),
            pulse: None,
            style: Style::Auto,
            touchpad: false,
            ignored: false,
            custom: false,
            letters: false,
            state: None,
            placed: 0,
            triggers: [0.; 2],
        })
    }

    /// Read the effective mapping on each poll. A mapping wizard can change it without a hotplug.
    fn read(&mut self, by_position: bool) -> Option<Found> {
        let g = self.handle.as_ptr();
        let mut s = Snapshot::default();
        // SAFETY: the open gamepad belongs to self and all button and axis indices are SDL's.
        let kind = unsafe {
            let kind = SDL_GetGamepadType(g);
            self.style = style(kind, SDL_GetGamepadButtonLabel(g, SDL_GAMEPAD_BUTTON_SOUTH));
            self.touchpad =
                matches!(self.style, Style::Ps4 | Style::Ps5) && SDL_GamepadHasButton(g, SDL_GAMEPAD_BUTTON_TOUCHPAD);
            // Clearing the mapping on a previously unknown joystick can leave a gamepad with no bindings.
            // Keep it available for setup without taking a seat.
            if !(0..SDL_GAMEPAD_BUTTON_COUNT.0).any(|b| SDL_GamepadHasButton(g, SDL_GamepadButton(b)))
                && !(0..SDL_GAMEPAD_AXIS_COUNT.0).any(|a| SDL_GamepadHasAxis(g, SDL_GamepadAxis(a)))
            {
                self.state = None;
                self.triggers = [0.; 2];
                return None;
            }
            for b in 0..SDL_GAMEPAD_BUTTON_COUNT.0 {
                if SDL_GetGamepadButton(g, SDL_GamepadButton(b)) {
                    s.buttons |= 1 << b;
                }
            }
            for (a, v) in s.axes.iter_mut().enumerate() {
                *v = SDL_GetGamepadAxis(g, SDL_GamepadAxis(a as i32));
            }
            kind
        };
        self.triggers = [SDL_GAMEPAD_AXIS_LEFT_TRIGGER, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER]
            .map(|a| f32::from(s.axis(a).max(0)) / 32767.);
        let mut state = state_of(self.family, &s, self.touchpad);
        self.placed = state.buttons;
        // SDL reports places. Steam Input, which a Nintendo pad needed to reach the build's XInput reader, sends by
        // default the Xbox button with the letter that is printed, so the letters decide here too.
        let letters = self.model.letters().filter(|_| self.style == Style::Nintendo && !self.custom && !by_position);
        self.letters = letters.is_some();
        if let Some(letters) = letters {
            state.buttons = by_letter(state.buttons, letters);
        }
        self.state = Some(state);
        (!self.ignored).then_some(Found {
            owner: Owner::Gamepad(self.id),
            xbox: kind == SDL_GAMEPAD_TYPE_XBOX360 || kind == SDL_GAMEPAD_TYPE_XBOXONE,
            state,
        })
    }
}

/// Prefer the original device type over any mapping override. Known ids cover adapters
/// and newer revisions that older SDL runtimes can classify as standard gamepads.
fn model(kind: SDL_GamepadType, vendor: u16, product: u16) -> Model {
    match (vendor, product) {
        (SONY_VID, 0x05c4 | 0x09cc | 0x0ba0) => Model::Ps4,
        (SONY_VID, 0x0ce6 | 0x0df2) => Model::Ps5,
        (0x057e, 0x2006) => Model::JoyLeft,
        (0x057e, 0x2007) => Model::JoyRight,
        (0x057e, 0x2008) => Model::JoyPair,
        (0x057e, 0x2009) => Model::SwitchPro,
        _ => match kind {
            SDL_GAMEPAD_TYPE_PS4 => Model::Ps4,
            SDL_GAMEPAD_TYPE_PS5 => Model::Ps5,
            SDL_GAMEPAD_TYPE_XBOXONE => Model::Xbox,
            SDL_GAMEPAD_TYPE_XBOX360 => Model::Xbox360,
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO => Model::SwitchPro,
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_LEFT => Model::JoyLeft,
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT => Model::JoyRight,
            SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR => Model::JoyPair,
            _ => Model::Generic,
        },
    }
}

/// A type supplied by a mapping is useful for labels, never for deciding the precision of the sticks.
fn style(kind: SDL_GamepadType, south: SDL_GamepadButtonLabel) -> Style {
    match kind {
        SDL_GAMEPAD_TYPE_PS5 => Style::Ps5,
        SDL_GAMEPAD_TYPE_PS3 | SDL_GAMEPAD_TYPE_PS4 => Style::Ps4,
        SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO
        | SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_LEFT
        | SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT
        | SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR => Style::Nintendo,
        _ if south == SDL_GAMEPAD_BUTTON_LABEL_B => Style::Nintendo,
        _ if south == SDL_GAMEPAD_BUTTON_LABEL_CROSS => Style::Ps4,
        _ => Style::Xbox,
    }
}

impl Pads {
    /// SDL instance ids include ignored pads and any that are waiting for an available seat.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.open.iter().map(|p| p.id)
    }

    pub fn sdl_id(&self, slot: usize) -> Option<u32> {
        match self.owner.get(slot)? {
            Some(Owner::Gamepad(id)) => Some(*id),
            _ => None,
        }
    }

    pub fn slot(&self, id: u32) -> Option<usize> {
        self.owner.iter().position(|o| *o == Some(Owner::Gamepad(id)))
    }

    fn opened(&self, id: u32) -> Option<&OpenPad> {
        self.open.iter().find(|p| p.id == id)
    }

    /// Setup can identify a waiting or ignored controller without assigning it to a player first. The buttons are
    /// by their place on the pad.
    pub fn sample(&self, id: u32) -> Option<(PadState, [f32; 2])> {
        let pad = self.opened(id)?;
        Some((PadState { buttons: pad.placed, ..pad.state? }, pad.triggers))
    }

    /// How the face buttons of Nintendo pads are read from the next poll on. True if that changed.
    pub fn set_by_position(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.by_position, on) != on
    }

    /// Whether the player mapped this pad's model by hand. True if that changed.
    pub fn set_custom(&mut self, id: u32, on: bool) -> bool {
        self.open.iter_mut().find(|p| p.id == id).is_some_and(|p| std::mem::replace(&mut p.custom, on) != on)
    }

    pub fn by_letter(&self, id: u32) -> bool {
        self.opened(id).is_some_and(|p| p.letters)
    }

    pub fn triggers(&self, slot: usize) -> [f32; 2] {
        self.sdl_id(slot).and_then(|id| self.opened(id)).map_or([0.; 2], |p| p.triggers)
    }

    pub fn model(&self, id: u32) -> Model {
        self.opened(id).map_or(Model::Generic, |pad| pad.model)
    }

    pub fn vibrating(&self, id: u32) -> bool {
        self.opened(id)
            .and_then(|pad| pad.pulse)
            .is_some_and(|start| start.elapsed() < Duration::from_millis(u64::from(TEST_RUMBLE_MS)))
    }

    pub fn detected(&self, id: u32) -> Style {
        self.opened(id).map_or(Style::Auto, |p| p.style)
    }

    pub fn touchpad(&self, id: u32) -> bool {
        self.opened(id).is_some_and(|p| p.touchpad)
    }

    pub fn ignored(&self, id: u32) -> bool {
        self.opened(id).is_some_and(|p| p.ignored)
    }

    /// An external remapper can leave two independent SDL devices. Ignore just the one the player
    /// selected. Shared vendor or product ids and simultaneous inputs do not identify duplicate pads.
    pub fn ignore(&mut self, id: u32, ignored: bool) {
        if let Some(pad) = self.open.iter_mut().find(|p| p.id == id) {
            pad.ignored = ignored;
            let state = if ignored { None } else { pad.state };
            self.set(Owner::Gamepad(id), state);
        }
    }

    /// Swap two assigned pads. A pad waiting for a slot can replace a seated one.
    pub fn assign(&mut self, id: u32, slot: usize) -> bool {
        let Some(state) = self.opened(id).filter(|p| !p.ignored && slot < SLOTS).and_then(|p| p.state) else {
            return false;
        };
        let old = self.slot(id);
        if old == Some(slot) {
            return true;
        }
        self.rumble(slot, 0., 0.);
        if let Some(previous) = old {
            self.rumble(previous, 0., 0.);
            self.owner[previous] = self.owner[slot];
            self.state[previous] = self.state[slot];
            self.sent_at[previous] = None;
        }
        self.owner[slot] = Some(Owner::Gamepad(id));
        self.state[slot] = Some(state);
        self.sent_at[slot] = None;
        true
    }

    /// One poll's pads into the ids: a pad no longer listed frees its id, then the listed ones are set, the Xbox-style
    /// ones first (FWindowsApplication's PollGameDeviceState 141628950 runs the XInput poll before WinDualShock's, so
    /// on the frame both find a pad the XInput one takes the lower id), each kind in SDL's order.
    fn take(&mut self, found: &[Found]) {
        for o in self.owner {
            if let Some(o) = o
                && !found.iter().any(|f| f.owner == o)
            {
                self.set(o, None);
            }
        }
        for xbox in [true, false] {
            for f in found.iter().filter(|f| f.xbox == xbox) {
                self.set(f.owner, Some(f.state));
            }
        }
    }

    pub(super) fn poll_sdl(&mut self) {
        // Windows keeps its Win32 mouse, keyboard and window. There is no SDL video loop to update
        // gamepads or drain unused SDL input events. Linux's platform_sdl pumps the full event queue.
        #[cfg(windows)]
        {
            use sdl3_sys::events::*;
            // SAFETY: the hardware poll runs on the window thread after gamepad initialization.
            unsafe {
                SDL_PumpEvents();
                SDL_FlushEvents(SDL_EVENT_JOYSTICK_AXIS_MOTION.0, SDL_EVENT_GAMEPAD_STEAM_HANDLE_UPDATED.0);
            }
        }
        #[cfg(not(windows))]
        {
            use sdl3_sys::init::{SDL_INIT_VIDEO, SDL_WasInit};
            // SAFETY: a headless probe has no window to pump input.
            unsafe {
                if SDL_WasInit(SDL_INIT_VIDEO).0 == 0 {
                    SDL_UpdateGamepads();
                }
            }
        }
        let ids = gamepads();
        self.open.retain(|p| ids.contains(&p.id));
        for id in ids {
            if self.opened(id).is_none()
                && let Some(p) = OpenPad::new(id)
            {
                self.open.push(p);
            }
        }
        let found: Vec<_> = self.open.iter_mut().filter_map(|p| p.read(self.by_position)).collect();
        self.take(&found);
        self.rumble_again();
    }

    pub fn mapped(&self, id: u32) -> bool {
        self.opened(id).is_some_and(|p| p.state.is_some())
    }

    /// A short, self-terminating pulse, including on an unseated device. Do not interrupt a match effect.
    pub fn test_rumble(&mut self, id: u32) -> bool {
        if self.slot(id).is_some_and(|k| self.sent[k] != (0., 0.)) {
            return false;
        }
        let Some(pad) = self.open.iter_mut().find(|p| p.id == id) else { return false };
        // SAFETY: the open pad is held for this call and SDL stops its motors after the given duration.
        let ok = unsafe { SDL_RumbleGamepad(pad.handle.as_ptr(), 0x7fff, 0x7fff, TEST_RUMBLE_MS) };
        pad.pulse = ok.then(Instant::now);
        ok
    }

    pub(super) fn send(&mut self, slot: usize) {
        let Some(id) = self.sdl_id(slot) else { return };
        let Some(pad) = self.open.iter_mut().find(|p| p.id == id) else { return };
        pad.pulse = None;
        let (strong, weak) = self.sent[slot];
        let (low, high) = motor_levels(pad.family, strong, weak);
        // SAFETY: this slot still belongs to the open gamepad.
        unsafe { SDL_RumbleGamepad(pad.handle.as_ptr(), low, high, RUMBLE_MS) };
        self.sent_at[slot] = Some(Instant::now());
    }

    /// The motors running since RUMBLE_AGAIN sent again, before SDL's duration ends them.
    fn rumble_again(&mut self) {
        for id in 0..SLOTS {
            if self.sent[id] != (0.0, 0.0) && self.sent_at[id].is_some_and(|t| t.elapsed() >= RUMBLE_AGAIN) {
                self.send(id);
            }
        }
    }
}

/// SDL's gamepad subsystem started (on the main thread, from the first poll); false when it would not start.
pub(super) fn start() -> bool {
    #[cfg(windows)]
    if std::env::var("MVS_PAD_BACKEND").as_deref() == Ok("legacy") {
        return false;
    }
    // (SDL drops a pad's input while no window of the program has the keyboard, SDL_joystick.c's
    // SDL_PrivateJoystickShouldIgnoreEvent; XInput, which the Windows file reads, does not, so the pads are read in the
    // background here too)
    // SAFETY: a hint set and SDL_InitSubSystem, from the thread that runs the window's event pump; the strings are
    // static and nul-terminated.
    unsafe {
        SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
        // The Bluetooth PS4/PS5 basic reports carry touchpad click. Defer enhanced reports until
        // using effects such as rumble: switching modes can disrupt other DirectInput apps until
        // the pad is power cycled. SDL's Switch reader still uses full reports for wired pads and Joy-Cons.
        #[cfg(windows)]
        SDL_SetHint(sdl3_sys::hints::SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"auto".as_ptr());
        let ready = SDL_InitSubSystem(SDL_INIT_GAMEPAD);
        if !ready {
            let error = std::ffi::CStr::from_ptr(sdl3_sys::error::SDL_GetError());
            eprintln!("mvs: SDL gamepad initialization failed: {}", error.to_string_lossy());
        }
        ready
    }
}

/// The instance ids of the gamepads SDL lists, in its order.
fn gamepads() -> Vec<u32> {
    let mut n = 0;
    // SAFETY: SDL_GetGamepads writes the count and returns an array SDL allocated (null on failure), freed here.
    unsafe {
        let p = SDL_GetGamepads(&mut n);
        if p.is_null() {
            return Vec::new();
        }
        let ids = std::slice::from_raw_parts(p, n.max(0) as usize).iter().map(|j| j.0);
        #[cfg(test)]
        let ids = ids.filter(|&j| {
            std::env::var_os("MVS_VIRTUAL_PADS_ONLY").is_none()
                || sdl3_sys::joystick::SDL_IsJoystickVirtual(SDL_JoystickID(j))
        });
        let ids = ids.collect();
        SDL_free(p.cast());
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(n: u32, xbox: bool) -> Found {
        Found { owner: Owner::Gamepad(n), xbox, state: PadState::default() }
    }

    #[test]
    fn a_pad_takes_the_lowest_free_id() {
        let mut p = Pads::default();
        p.take(&[pad(7, false)]);
        p.take(&[pad(7, false), pad(3, false)]);
        assert_eq!(p.owner, [Some(Owner::Gamepad(7)), Some(Owner::Gamepad(3)), None, None]);
        p.take(&[pad(3, false)]);
        assert!(p.state[0].is_none() && p.state[1].is_some());
        p.take(&[pad(3, false), pad(9, false)]);
        assert_eq!(p.owner[..2], [Some(Owner::Gamepad(9)), Some(Owner::Gamepad(3))]);
    }

    #[test]
    fn an_id_comes_back_when_its_pad_goes() {
        let mut p = Pads::default();
        p.take(&[pad(1, false), pad(2, false)]);
        p.take(&[pad(2, false)]);
        assert_eq!(p.owner, [None, Some(Owner::Gamepad(2)), None, None]);
        assert_eq!(p.state[0], None);
        // (the same pad back, under SDL's new instance id)
        p.take(&[pad(2, false), pad(5, false)]);
        assert_eq!(p.owner[..2], [Some(Owner::Gamepad(5)), Some(Owner::Gamepad(2))]);
        assert!(p.state[0].is_some());
    }

    #[test]
    fn two_arrivals_in_one_poll_xbox_style_first() {
        let mut p = Pads::default();
        p.take(&[pad(1, false), pad(2, true)]);
        assert_eq!(p.owner[..2], [Some(Owner::Gamepad(2)), Some(Owner::Gamepad(1))]);
        // (a pad already holding its id keeps it whatever arrives)
        p.take(&[pad(1, false), pad(2, true), pad(3, true)]);
        assert_eq!(p.owner[..3], [Some(Owner::Gamepad(2)), Some(Owner::Gamepad(1)), Some(Owner::Gamepad(3))]);
    }

    #[test]
    fn a_fifth_pad_gets_no_id() {
        let mut p = Pads::default();
        p.take(&[pad(1, true), pad(2, true), pad(3, true), pad(4, true), pad(5, true)]);
        assert!(!p.owner.contains(&Some(Owner::Gamepad(5))));
        assert_eq!(p.state.iter().flatten().count(), SLOTS);
        p.take(&[pad(2, true), pad(3, true), pad(4, true), pad(5, true)]);
        assert_eq!(p.owner[0], Some(Owner::Gamepad(5)));
    }

    /// SDL's trigger value of an XInput trigger byte (SDL_xinputjoystick.c's b * 257 - 32768, mapped by
    /// SDL_GetGamepadAxis to 0..32767).
    fn sdl_trigger(b: u8) -> i16 {
        ((f32::from(b) * 257.0 / 65535.0) * 32767.0) as i16
    }

    fn snapshot(buttons: &[SDL_GamepadButton], axes: [i16; 6]) -> Snapshot {
        Snapshot { buttons: buttons.iter().fold(0, |m, b| m | 1 << b.0), axes }
    }

    #[test]
    fn an_sdl_pad_reads_as_xinput_does() {
        // XInput: A, LB, Back, d-pad left; thumbs L (-32768, 7850), R (32767, -100); triggers 31 and 30. As SDL's
        // XInput reader gives it: Y as its bitwise not.
        let s = snapshot(
            &[
                SDL_GAMEPAD_BUTTON_SOUTH,
                SDL_GAMEPAD_BUTTON_LEFT_SHOULDER,
                SDL_GAMEPAD_BUTTON_BACK,
                SDL_GAMEPAD_BUTTON_DPAD_LEFT,
                SDL_GAMEPAD_BUTTON_GUIDE,
            ],
            [-32768, !7850, 32767, !-100, sdl_trigger(31), sdl_trigger(30)],
        );
        let want = PadState {
            buttons: 1 | 1 << 4 | 1 << 6 | 1 << 8 | 1 << 14,
            lx: -1.0,
            ly: 7850.0 / 32767.0,
            rx: 1.0,
            ry: -100.0 / 32768.0,
            stick_up: true,
        };
        assert_eq!(state_of(Family::XInput, &s, false), want);
        // (7849 is not past XInput's threshold; a full trigger is pressed)
        let s = snapshot(&[], [0, !7849, 0, 0, sdl_trigger(255), 0]);
        assert!(!state_of(Family::XInput, &s, false).stick_up);
        assert_eq!(state_of(Family::XInput, &s, false).buttons, 1 << 6);
    }

    #[test]
    fn a_sony_pad_reads_as_windualshock_does() {
        // (bytes: L (0, 63), R (255, 128); Cross, Options, the touch pad's click; Share is no key)
        let b = |b: i32| (b * 257 - 32768) as i16;
        let s = snapshot(
            &[SDL_GAMEPAD_BUTTON_SOUTH, SDL_GAMEPAD_BUTTON_START, SDL_GAMEPAD_BUTTON_TOUCHPAD, SDL_GAMEPAD_BUTTON_BACK],
            [b(0), b(63), b(255), b(128), 0, 0],
        );
        let want =
            PadState { buttons: 1 | 1 << 8 | 1 << 9, lx: -1.0, ly: 0.5, rx: 0.9921875, ry: -0.0078125, stick_up: true };
        assert_eq!(state_of(Family::Sony, &s, true), want);
        let back = snapshot(&[SDL_GAMEPAD_BUTTON_BACK], [0; 6]);
        assert_eq!(state_of(Family::Sony, &back, true).buttons, 0, "Share is not a touchpad click");
        assert_eq!(state_of(Family::Sony, &back, false).buttons, 1 << 8, "adapters without a touchpad can go back");
        assert!(!state_of(Family::Sony, &snapshot(&[], [0, b(64), 0, 0, 0, 0]), true).stick_up);
    }

    #[test]
    fn the_motors_scale_as_each_reader_sends_them() {
        assert_eq!(motor_levels(Family::XInput, 0.5, 2.0), (32767, 65535));
        assert_eq!(motor_levels(Family::Sony, 0.5, -1.0), (127 * 257, 0));
        assert_eq!(Family::of(0x054c, 0x0ce6), Family::Sony);
        assert_eq!(Family::of(0x0e6f, 0x0259), Family::XInput);
    }
}
