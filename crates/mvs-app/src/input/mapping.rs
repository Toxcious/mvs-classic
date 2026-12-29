//! Controller Setup. Read the joystick beneath SDL's gamepad mapping, including devices with no mapping yet.
//! The wizard only collects inputs. Dropping it cancels without changing the controls.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::ptr::{self, NonNull};

use sdl3_sys::gamepad::{SDL_GetGamepadMappingForID, SDL_IsGamepad, SDL_SetGamepadMapping};
use sdl3_sys::guid::SDL_GUIDToString;
use sdl3_sys::init::{SDL_INIT_JOYSTICK, SDL_InitSubSystem, SDL_QuitSubSystem};
use sdl3_sys::joystick::*;
use sdl3_sys::stdinc::SDL_free;

#[derive(Clone, Debug)]
pub struct Joystick {
    pub id: u32,
    pub guid: String,
    pub name: String,
    pub mapped: bool,
    pub serial: Option<String>,
}

fn guid(id: SDL_JoystickID) -> Option<String> {
    let mut text = [0; 33];
    // SAFETY: SDL returns a zero GUID for a missing device. SDL_GUIDToString writes up to 33 bytes including NUL.
    unsafe {
        let value = SDL_GetJoystickGUIDForID(id);
        if value.data == [0; 16] {
            return None;
        }
        SDL_GUIDToString(value, text.as_mut_ptr(), 33);
        Some(CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned())
    }
}

fn current(id: SDL_JoystickID) -> Option<CString> {
    // SAFETY: SDL returns an allocated NUL-terminated mapping or null. Copy before freeing the original.
    unsafe {
        let text = SDL_GetGamepadMappingForID(id);
        if text.is_null() {
            return None;
        }
        let mapping = CStr::from_ptr(text).to_owned();
        SDL_free(text.cast());
        Some(mapping)
    }
}

/// SDL still reports a gamepad with just a GUID, name and metadata after clearing its last binding.
fn has_controls(mapping: &CStr) -> bool {
    mapping.to_bytes().split(|&c| c == b',').skip(2).any(|field| {
        let mut parts = field.splitn(2, |&c| c == b':');
        if parts.next() == Some(b"crc") {
            return false;
        }
        let Some(input) = parts.next() else { return false };
        let input = input.strip_prefix(b"+").or_else(|| input.strip_prefix(b"-")).unwrap_or(input);
        matches!(input, [b'a' | b'b' | b'h', b'0'..=b'9', ..])
    })
}

fn describe(id: SDL_JoystickID) -> Option<Joystick> {
    // SAFETY: The input thread owns the open joysticks. Borrow the existing handle only long enough to copy its
    // serial. Name and serial may both be null. Neither string needs freeing.
    unsafe {
        #[cfg(test)]
        if std::env::var_os("MVS_VIRTUAL_PADS_ONLY").is_some() && !SDL_IsJoystickVirtual(id) {
            return None;
        }
        let guid = guid(id)?;
        let name = SDL_GetJoystickNameForID(id);
        let name = if name.is_null() { String::new() } else { CStr::from_ptr(name).to_string_lossy().into_owned() };
        let joystick = SDL_GetJoystickFromID(id);
        let mut serial = None;
        if !joystick.is_null() {
            let value = SDL_GetJoystickSerial(joystick);
            if !value.is_null() {
                let s = CStr::from_ptr(value).to_string_lossy();
                if !s.is_empty() {
                    serial = Some(s.into_owned());
                }
            }
        }
        let mapped = SDL_IsGamepad(id) && current(id).as_deref().is_some_and(has_controls);
        Some(Joystick { id: id.0, guid, name, mapped, serial })
    }
}

/// All connected joysticks, including ones SDL_GetGamepads omits. Call after the gamepad subsystem starts.
pub fn joysticks() -> Vec<Joystick> {
    let mut count = 0;
    // SAFETY: SDL writes the count and returns its own array of that many IDs or null on error.
    unsafe {
        let ids = SDL_GetJoysticks(&mut count);
        if ids.is_null() {
            return Vec::new();
        }
        let devices =
            std::slice::from_raw_parts(ids, count.max(0) as usize).iter().copied().filter_map(describe).collect();
        SDL_free(ids.cast());
        devices
    }
}

/// Even SDL_SetGamepadMapping(instance_id, ...) changes the mapping for that GUID. Retain the first mapping
/// across edits, identical devices and unplugging. Passing null alone would erase the factory controls.
#[derive(Debug, Default)]
pub struct Mappings {
    original: BTreeMap<String, Option<CString>>,
}

impl Mappings {
    pub fn apply(&mut self, id: u32, mapping: &str) -> bool {
        let id = SDL_JoystickID(id);
        if !valid(mapping) {
            return false;
        }
        let (Some(key), Ok(text)) = (guid(id), CString::new(mapping)) else { return false };
        self.original.entry(key).or_insert_with(|| current(id));
        // SAFETY: SDL copies from the live NUL-terminated string before returning.
        unsafe { SDL_SetGamepadMapping(id, text.as_ptr()) }
    }

    pub fn reset(&mut self, id: u32) -> bool {
        let id = SDL_JoystickID(id);
        let Some(key) = guid(id) else { return false };
        let Some(original) = self.original.get(&key) else { return true };
        let text = original.as_ref().map_or(ptr::null(), |s| s.as_ptr());
        // SAFETY: the saved string lives through this call. Null clears the mapping for a formerly raw device.
        if unsafe { SDL_SetGamepadMapping(id, text) } {
            self.original.remove(&key);
            true
        } else {
            false
        }
    }
}

// First the 16 positions in mvs_ui::bindings::PAD_BUTTONS order, then each stick's right and down.
const TARGETS: [&str; 20] = [
    "a",
    "b",
    "x",
    "y",
    "leftshoulder",
    "rightshoulder",
    "lefttrigger",
    "righttrigger",
    "back",
    "start",
    "leftstick",
    "rightstick",
    "dpup",
    "dpdown",
    "dpleft",
    "dpright",
    "leftx",
    "lefty",
    "rightx",
    "righty",
];

/// Only the wizard's subset of SDL mapping syntax may be loaded from settings.
fn valid(mapping: &str) -> bool {
    let Some(fields) = mapping.strip_prefix("*,*,").and_then(|s| s.strip_suffix(',')) else { return false };
    let mut previous = None;
    for field in fields.split(',') {
        let Some((target, input)) = field.split_once(':') else { return false };
        let Some(step) = TARGETS.iter().position(|&s| s == target) else { return false };
        if previous.is_some_and(|p| step <= p) {
            return false;
        }
        previous = Some(step);
        if matches!(input.as_bytes(), [b'h', b'0'..=b'9', b'.', b'1' | b'2' | b'4' | b'8']) {
            continue;
        }
        let number = if let Some(axis) = input.strip_prefix('a') {
            axis.strip_suffix('~').unwrap_or(axis)
        } else if let Some(n) =
            input.strip_prefix('b').or_else(|| input.strip_prefix("+a")).or_else(|| input.strip_prefix("-a"))
        {
            n
        } else {
            return false;
        };
        if number.len() > 3 || !number.as_bytes().iter().all(u8::is_ascii_digit) || number.parse::<u8>().is_err() {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Button(usize),
    Hat(usize, u8),
    // A centred axis can supply one digital control on each side, such as a shared pair of triggers.
    Half(usize, bool),
    Axis(usize, bool),
}

impl Source {
    fn conflicts(self, other: Self) -> bool {
        match (self, other) {
            (Self::Axis(a, _), Self::Axis(b, _) | Self::Half(b, _)) | (Self::Half(a, _), Self::Axis(b, _)) => a == b,
            _ => self == other,
        }
    }

    fn binding(self) -> String {
        match self {
            Self::Button(i) => format!("b{i}"),
            Self::Hat(i, direction) => format!("h{i}.{direction}"),
            Self::Half(i, negative) => format!("{}a{i}", if negative { '-' } else { '+' }),
            Self::Axis(i, inverted) => format!("a{i}{}", if inverted { "~" } else { "" }),
        }
    }
}

#[derive(Debug, Default)]
struct Raw {
    buttons: Vec<bool>,
    hats: Vec<u8>,
    axes: Vec<i16>,
}

impl Raw {
    fn read(joystick: NonNull<SDL_Joystick>) -> Self {
        let j = joystick.as_ptr();
        // SAFETY: Wizard owns the open joystick until drop. Read only the indices SDL reports for this device.
        // SDL's mapping format takes just one digit for a hat, and its control indices fit in a byte.
        unsafe {
            Self {
                buttons: (0..SDL_GetNumJoystickButtons(j).min(256)).map(|k| SDL_GetJoystickButton(j, k)).collect(),
                hats: (0..SDL_GetNumJoystickHats(j).min(10)).map(|k| SDL_GetJoystickHat(j, k)).collect(),
                axes: (0..SDL_GetNumJoystickAxes(j).min(256)).map(|k| SDL_GetJoystickAxis(j, k)).collect(),
            }
        }
    }
}

// Require a clear motion and then a return to rest. A noisy stick must not answer the next prompt.
const PRESS: i32 = 18000;
const RELEASE: i32 = 9000;

#[derive(Debug, Default)]
struct Capture {
    rest: Option<Vec<i16>>,
    armed: bool,
    inputs: Vec<Option<Source>>,
}

impl Capture {
    fn sample(&mut self, raw: Raw) {
        let step = self.inputs.len();
        if step >= TARGETS.len() {
            return;
        }
        let rest = self.rest.get_or_insert_with(|| raw.axes.clone());
        let button = raw.buttons.iter().position(|&b| b).map(Source::Button);
        let hat = raw.hats.iter().copied().enumerate().find(|&(_, h)| h != 0);
        let axis = raw
            .axes
            .iter()
            .zip(rest)
            .enumerate()
            .map(|(i, (&value, center))| (i, i32::from(value) - i32::from(*center), i32::from(*center)))
            .max_by_key(|&(_, delta, _)| delta.abs());
        if !self.armed {
            self.armed = button.is_none() && hat.is_none() && axis.is_none_or(|(_, delta, _)| delta.abs() < RELEASE);
            return;
        }
        let axis = axis.and_then(|(i, delta, center)| {
            if delta.abs() < PRESS {
                None
            } else if step >= 16 || center.abs() > PRESS {
                Some(Source::Axis(i, delta < 0))
            } else {
                Some(Source::Half(i, delta < 0))
            }
        });
        let direction = hat.and_then(|(i, h)| matches!(h, 1 | 2 | 4 | 8).then_some(Source::Hat(i, h)));
        let source = match step {
            16.. => axis,
            6 | 7 => axis.or(button).or(direction),
            12..=15 => direction.or(button).or(axis),
            _ => button.or(direction).or(axis),
        };
        if let Some(input) = source {
            self.armed = false;
            if !self.inputs.iter().flatten().any(|&old| input.conflicts(old)) {
                self.inputs.push(Some(input));
            }
        }
    }

    fn finish(&self) -> Option<String> {
        if self.inputs.len() != TARGETS.len() || self.inputs.iter().all(Option::is_none) {
            return None;
        }
        let mut mapping = String::from("*,*,");
        for (target, input) in TARGETS.iter().zip(&self.inputs) {
            if let Some(input) = input {
                mapping.push_str(target);
                mapping.push(':');
                mapping.push_str(&input.binding());
                mapping.push(',');
            }
        }
        Some(mapping)
    }
}

/// Read from the same raw joystick throughout capture. A reconnect always gets a new instance ID.
#[derive(Debug)]
pub struct Wizard {
    id: u32,
    joystick: NonNull<SDL_Joystick>,
    capture: Capture,
}

impl Wizard {
    pub fn new(id: u32) -> Option<Self> {
        // SAFETY: opened on the main thread. Take a joystick subsystem reference of our own in case the regular
        // gamepad reader closes first. Balance both references in Drop or the error branch.
        unsafe {
            if !SDL_InitSubSystem(SDL_INIT_JOYSTICK) {
                return None;
            }
            let Some(joystick) = NonNull::new(SDL_OpenJoystick(SDL_JoystickID(id))) else {
                SDL_QuitSubSystem(SDL_INIT_JOYSTICK);
                return None;
            };
            Some(Self { id, joystick, capture: Capture::default() })
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn step(&self) -> usize {
        self.capture.inputs.len()
    }

    pub fn armed(&self) -> bool {
        self.capture.armed
    }

    pub fn skip(&mut self) {
        if self.step() < TARGETS.len() {
            self.capture.inputs.push(None);
        }
    }

    /// Call after the regular SDL pump. False cancels capture on disconnect.
    pub fn poll(&mut self) -> bool {
        // SAFETY: the handle stays open even when the device is unplugged.
        if !unsafe { SDL_JoystickConnected(self.joystick.as_ptr()) } {
            return false;
        }
        self.capture.sample(Raw::read(self.joystick));
        true
    }

    /// None while incomplete or if every control was skipped.
    pub fn finish(&self) -> Option<String> {
        self.capture.finish()
    }
}

impl Drop for Wizard {
    fn drop(&mut self) {
        // SAFETY: release exactly the references taken by new, on the same thread.
        unsafe {
            SDL_CloseJoystick(self.joystick.as_ptr());
            SDL_QuitSubSystem(SDL_INIT_JOYSTICK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_controls_and_repeats_cannot_answer_the_next_prompt() {
        let mut capture = Capture::default();
        let press = |button| Raw { buttons: vec![button], ..Raw::default() };
        capture.sample(press(true));
        capture.sample(press(false));
        assert!(capture.inputs.is_empty());
        capture.sample(press(true));
        capture.sample(press(true));
        capture.sample(press(false));
        capture.sample(press(true));
        assert_eq!(capture.inputs, [Some(Source::Button(0))]);
        assert!(capture.finish().is_none());
    }

    #[test]
    fn independent_and_shared_triggers_and_reversed_sticks() {
        let raw = |a, b, c| Raw { axes: vec![a, b, c], ..Raw::default() };
        let mut capture = Capture { inputs: vec![None; 6], ..Capture::default() };
        capture.sample(raw(i16::MIN, i16::MAX, 0));
        capture.sample(raw(i16::MAX, i16::MAX, 0));
        capture.sample(raw(i16::MIN, i16::MAX, 123));
        capture.sample(raw(i16::MIN, i16::MIN, 0));
        capture.inputs.resize(16, None);
        capture.sample(raw(i16::MIN, i16::MAX, 500));
        capture.sample(raw(i16::MIN, i16::MAX, -31000));
        capture.inputs.resize(20, None);
        let text = capture.finish().unwrap();
        assert_eq!(text, "*,*,lefttrigger:a0,righttrigger:a1~,leftx:a2~,");
        assert!(valid(&text));

        let mut shared = Capture { inputs: vec![None; 6], ..Capture::default() };
        for a in [0, -32000, 0, 32000] {
            shared.sample(raw(a, 0, 0));
        }
        shared.inputs.resize(20, None);
        let text = shared.finish().unwrap();
        assert_eq!(text, "*,*,lefttrigger:-a0,righttrigger:+a0,");
        assert!(valid(&text));
    }

    #[test]
    fn a_diagonal_hat_is_ambiguous_and_empty_or_malformed_profiles_are_not_applied() {
        let mut capture = Capture { inputs: vec![None; 12], ..Capture::default() };
        let hat = |value| Raw { hats: vec![value], ..Raw::default() };
        capture.sample(hat(0));
        capture.sample(hat(3));
        assert_eq!(capture.inputs.len(), 12);
        capture.sample(hat(1));
        capture.inputs.resize(20, None);
        let text = capture.finish().unwrap();
        assert_eq!(text, "*,*,dpup:h0.1,");
        assert!(valid(&text));
        for malformed in ["*,*,", "*,*,a:,", "*,*,a:b0,a:b1,", "*,*,x:h0.3,", "*,*,a:b256,", "*,*,a:b1,hint:test,"] {
            assert!(!valid(malformed));
        }
        assert!(!has_controls(c"0000,*,crc:b012,platform:Windows,"));
        assert!(has_controls(c"0000,*,dpup:h0.1,"));
    }
}
