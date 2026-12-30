//! SDL virtual controllers through the same discovery, polling and player bindings as a real pad.
//! The script and tape tests start after discovery and SDL's mapping of buttons and axes.

use super::controller::Setup;
use super::{Bindings, DeviceKind, Devices, PAD_BUTTONS, PadState, mapping};
use mvs_settings::{ControllerSettings, Settings};
use mvs_ui::controllers::{self as ui, Command, Model, Style};
use sdl3_sys::gamepad::*;
use sdl3_sys::joystick::*;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicU32, Ordering};

#[test]
fn virtual_gamepads() {
    // SDL's event pump and mappings are process-wide. Keep them out of the other tests and
    // have the readers enumerate only our virtual joysticks, even on a PC with pads connected.
    const CHILD: &str = "MVS_VIRTUAL_PADS_ONLY";
    const DONE: &str = "virtual controller checks finished";
    if std::env::var_os(CHILD).is_none() {
        const TEST: &str = "input::virtual_tests::virtual_gamepads";
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .env_remove("MVS_PAD_BACKEND")
            .env_remove("SDL_GAMECONTROLLERCONFIG")
            .env_remove("SDL_GAMECONTROLLERCONFIG_FILE")
            .env("SDL_JOYSTICK_HIDAPI", "0")
            .env("SDL_JOYSTICK_RAWINPUT", "0")
            .env("SDL_JOYSTICK_DIRECTINPUT", "0")
            .env("SDL_JOYSTICK_WGI", "0")
            .env("SDL_XINPUT_ENABLED", "0")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && stdout.contains(DONE), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        return;
    }

    let mut bindings = Bindings::default();
    bindings.add_action_mapping("Jump-P0", PAD_BUTTONS[0]);
    let mut d = Devices::new(bindings.clone(), &[(0, DeviceKind::KbmPad0, 0)]);
    d.poll();
    assert!(d.pads.sdl_active());
    assert_eq!(d.main_pad(), None);
    mixed_controllers(&mut d, bindings);
    d.poll();
    assert_eq!(d.pads.state, [None; 4]);
    controller_variants(&mut d);
    let controls = raw_joystick(&mut d);
    d.poll();
    assert_eq!(d.pads.ids().len(), 0);
    drop(d);
    restored_mapping(&controls);
    saved_profiles();
    println!("{DONE}");
}

struct Virtual {
    id: u32,
    joystick: *mut SDL_Joystick,
    motors: &'static AtomicU32,
}

unsafe extern "C" fn rumble(data: *mut c_void, low: u16, high: u16) -> bool {
    // SAFETY: each descriptor passes its own static AtomicU32, valid through SDL's last callback.
    let motors = unsafe { &*data.cast::<AtomicU32>() };
    motors.store(u32::from(low) << 16 | u32::from(high), Ordering::Relaxed);
    true
}

impl Virtual {
    fn attach(name: &'static CStr, vendor_id: u16, product_id: u16, gamepad: bool, index: usize) -> Self {
        static MOTORS: [AtomicU32; 6] = [const { AtomicU32::new(0) }; 6];
        let motors = &MOTORS[index];
        let desc = SDL_VirtualJoystickDesc {
            name: name.as_ptr(),
            vendor_id,
            product_id,
            r#type: if gamepad { SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16 } else { 0 },
            naxes: if gamepad { 6 } else { 2 },
            nbuttons: if gamepad { 21 } else { 4 },
            nhats: u16::from(!gamepad),
            userdata: std::ptr::from_ref(motors).cast_mut().cast(),
            Rumble: Some(rumble),
            ..SDL_VirtualJoystickDesc::new()
        };
        // SAFETY: SDL copies the descriptor. The name and callback data are static.
        let id = unsafe { SDL_AttachVirtualJoystick(&desc) };
        assert_ne!(id.0, 0, "could not attach {name:?}");
        // SAFETY: the virtual joystick remains attached until Drop.
        let joystick = unsafe { SDL_OpenJoystick(id) };
        assert!(!joystick.is_null());
        Self { id: id.0, joystick, motors }
    }

    fn button(&self, index: i32, pressed: bool) {
        // SAFETY: self owns an open virtual joystick.
        assert!(unsafe { SDL_SetJoystickVirtualButton(self.joystick, index, pressed) });
    }

    fn axis(&self, index: i32, value: i16) {
        // SAFETY: self owns an open virtual joystick.
        assert!(unsafe { SDL_SetJoystickVirtualAxis(self.joystick, index, value) });
    }

    fn hat(&self, value: u8) {
        // SAFETY: self owns the raw virtual joystick with one hat.
        assert!(unsafe { SDL_SetJoystickVirtualHat(self.joystick, 0, value) });
    }

    fn state(&self, d: &Devices) -> PadState {
        d.pads.state[d.pads.slot(self.id).unwrap()].unwrap()
    }

    fn levels(&self) -> u32 {
        self.motors.load(Ordering::Relaxed)
    }
}

impl Drop for Virtual {
    fn drop(&mut self) {
        // SAFETY: release our handle and detach our device. The reader closes its own handle.
        unsafe {
            SDL_CloseJoystick(self.joystick);
            SDL_DetachVirtualJoystick(SDL_JoystickID(self.id));
        }
    }
}

fn check_controls(d: &mut Devices, pad: &Virtual, style: Style) {
    assert_eq!(d.pads.detected(pad.id), style);
    let sony = matches!(style, Style::Ps4 | Style::Ps5);
    let back = if sony { SDL_GAMEPAD_BUTTON_TOUCHPAD } else { SDL_GAMEPAD_BUTTON_BACK };
    let [south, east, west, north] = if style == Style::Nintendo { [1, 0, 3, 2] } else { [0, 1, 2, 3] };
    for (button, bit) in [
        (SDL_GAMEPAD_BUTTON_SOUTH, south),
        (SDL_GAMEPAD_BUTTON_EAST, east),
        (SDL_GAMEPAD_BUTTON_WEST, west),
        (SDL_GAMEPAD_BUTTON_NORTH, north),
        (SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, 4),
        (SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, 5),
        (back, 8),
        (SDL_GAMEPAD_BUTTON_START, 9),
        (SDL_GAMEPAD_BUTTON_LEFT_STICK, 10),
        (SDL_GAMEPAD_BUTTON_RIGHT_STICK, 11),
        (SDL_GAMEPAD_BUTTON_DPAD_UP, 12),
        (SDL_GAMEPAD_BUTTON_DPAD_DOWN, 13),
        (SDL_GAMEPAD_BUTTON_DPAD_LEFT, 14),
        (SDL_GAMEPAD_BUTTON_DPAD_RIGHT, 15),
    ] {
        pad.button(button.0, true);
        d.poll();
        assert_eq!(pad.state(d).buttons, 1 << bit, "{style:?} button {}", button.0);
        assert_eq!(d.pads.state.iter().flatten().filter(|s| s.buttons != 0).count(), 1);
        pad.button(button.0, false);
        d.poll();
        assert_eq!(pad.state(d).buttons, 0);
    }
    let slot = d.pads.slot(pad.id).unwrap();
    pad.axis(4, i16::MAX);
    pad.axis(5, i16::MAX);
    d.poll();
    assert_eq!(pad.state(d).buttons, 0xc0);
    assert_eq!(d.pads.triggers(slot), [1., 1.]);
    pad.axis(4, i16::MIN);
    pad.axis(5, i16::MIN);
    d.poll();
    assert_eq!(pad.state(d).buttons, 0);
    assert_eq!(d.pads.triggers(slot), [0., 0.]);
    d.pads.rumble(slot, 1., 0.);
    assert_eq!(pad.levels(), 0xffff0000);
    assert!(!d.pads.test_rumble(pad.id), "test must not interrupt a match effect");
    d.pads.rumble(slot, 0., 0.);
    assert_eq!(pad.levels(), 0);
}

fn mixed_controllers(d: &mut Devices, mut bindings: Bindings) {
    let xbox = Virtual::attach(c"Xbox One", 0x045e, 0x02d1, true, 0);
    d.poll();
    let ps4 = Virtual::attach(c"PS4", 0x054c, 0x09cc, true, 1);
    d.poll();
    let switch = Virtual::attach(c"Switch Pro", 0x057e, 0x2009, true, 2);
    d.poll();
    let ps5 = Virtual::attach(c"PS5", 0x054c, 0x0ce6, true, 3);
    d.poll();
    let generic = Virtual::attach(c"Generic", 0, 0, true, 4);
    d.poll();
    assert_eq!(d.pads.ids().len(), 5);
    assert_eq!(d.pads.slot(generic.id), None);
    assert_eq!(d.pads.model(generic.id), Model::Generic);
    assert_eq!(d.main_pad(), Some(0));

    switch.axis(0, i16::MAX);
    d.poll();
    assert_eq!(d.main_pad(), Some(0), "stick movement alone must not take over");
    switch.button(1, true); // The one printed A, on the right.
    d.poll();
    assert_eq!(d.main_pad(), Some(2));
    assert_eq!(ui::active_style(), Style::NintendoLetters);
    let input = d.device(0).unwrap().read();
    assert!(input.jump && input.x == 1.);
    switch.button(1, false);
    switch.axis(0, 0);
    d.poll();
    assert!(!d.device(0).unwrap().read().jump);

    for (pad, style) in [(&xbox, Style::Xbox), (&ps4, Style::Ps4), (&switch, Style::Nintendo), (&ps5, Style::Ps5)] {
        check_controls(d, pad, style);
    }

    // SDL's XInput reader expands the two trigger bytes 30 and 31 to signed joystick axes.
    xbox.axis(4, -25058);
    xbox.axis(5, -24801);
    xbox.axis(1, !7849);
    d.poll();
    assert_eq!(xbox.state(d).buttons, 1 << 7);
    assert!(!xbox.state(d).stick_up);
    xbox.axis(1, !7850);
    d.poll();
    assert!(xbox.state(d).stick_up);
    xbox.axis(1, 0);
    xbox.axis(4, i16::MIN);
    xbox.axis(5, i16::MIN);

    // Seat two Local Play humans, then move one binding on just the first player's pad.
    let seats = [(0, DeviceKind::Pad(0), 0), (1, DeviceKind::Pad(1), 1)];
    bindings.add_action_mapping("Jump-P1", PAD_BUTTONS[0]);
    d.seat(bindings.clone(), &seats);
    bindings.remove_action_mapping("Jump-P0", PAD_BUTTONS[0]);
    bindings.add_action_mapping("Jump-P0", PAD_BUTTONS[1]);
    d.rebind(&bindings);
    xbox.button(0, true);
    ps4.button(0, true);
    d.poll();
    assert!(!d.device(0).unwrap().read().jump);
    assert!(d.device(1).unwrap().read().jump);
    xbox.button(0, false);
    xbox.button(1, true);
    d.poll();
    assert!(d.device(0).unwrap().read().jump);
    d.pads.rumble(1, 0., 1.);
    assert_eq!(ps4.levels(), 0xffff);
    ps4.axis(2, i16::MAX);
    generic.axis(2, i16::MIN);
    d.poll();
    assert_eq!(d.device(1).unwrap().read().force_dir, Some(2));
    drop(ps4);
    d.poll();
    assert_eq!(d.device(1).unwrap().read().force_dir, Some(3));
    generic.axis(2, 0);
    d.poll();
    assert!(!d.device(1).unwrap().read().jump, "disconnect releases a held button");
    assert_eq!(d.pads.sdl_id(1), Some(generic.id));
    assert_eq!(ui::player_style(1), Style::Xbox);
    assert_eq!(generic.levels(), 0);
    d.pads.rumble(1, 0., 1.);
    assert_eq!(generic.levels(), 0xffff, "the new device receives even the previous device's last level");
    d.pads.rumble(1, 0., 0.);
    generic.button(0, true);
    d.poll();
    assert!(d.device(1).unwrap().read().jump);

    d.pads.rumble(1, 1., 0.);
    assert_ne!(generic.levels(), 0);
    d.pads.ignore(generic.id, true);
    assert_eq!(generic.levels(), 0, "disabling a controller stops its motors");
    d.poll();
    assert!(d.pads.ignored(generic.id));
    assert_eq!(d.pad_slot(1), None);
    assert!(!d.device(1).unwrap().read().jump);
    d.pads.ignore(generic.id, false);
    d.poll();
    assert_eq!(d.pads.sdl_id(1), Some(generic.id));
    assert!(d.pads.assign(xbox.id, 1));
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(generic.id));
    assert_eq!(d.pads.sdl_id(1), Some(xbox.id));
    d.seat(bindings, &seats);
    d.poll();
    assert!(!d.device(0).unwrap().read().jump && !d.device(1).unwrap().read().jump);
    drop(generic);
    d.poll();
    let twin = Virtual::attach(c"Xbox One", 0x045e, 0x02d1, true, 5);
    twin.button(1, true);
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(twin.id));
    assert_eq!(d.pads.sdl_id(1), Some(xbox.id));
    assert!(d.device(0).unwrap().read().jump, "identical devices stay independent");
    assert!(d.pads.test_rumble(twin.id));
    assert!(d.pads.vibrating(twin.id));
    assert!(!d.pads.vibrating(xbox.id));
    assert_ne!(twin.levels(), 0);
    d.pads.rumble(0, 0., 1.);
    assert_eq!(twin.levels(), 0xffff);
    assert!(!d.pads.vibrating(twin.id), "game feedback has replaced the test pulse");
    d.pads.rumble(0, 0., 0.);
    assert_eq!(twin.levels(), 0);
    assert_eq!(xbox.levels(), 0);
    drop(twin);
    d.poll();
    assert_eq!(d.pad_slot(0), None);
    let reconnected = Virtual::attach(c"PS4", 0x054c, 0x09cc, true, 1);
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(reconnected.id));
    assert_eq!(d.pads.sdl_id(1), Some(xbox.id));
    assert_eq!(d.pads.detected(reconnected.id), Style::Ps4);
    assert!(!d.device(0).unwrap().read().jump);
    let mut mappings = mapping::Mappings::default();
    assert!(mappings.apply(xbox.id, "*,*,a:b1,"));
    d.poll();
    assert!(d.device(1).unwrap().read().jump);
    assert!(mappings.reset(xbox.id));
    d.poll();
    assert!(!d.device(1).unwrap().read().jump);
    assert_eq!(xbox.state(d).buttons, 2, "restore the original mapping without reconnecting");
}

fn controller_variants(d: &mut Devices) {
    // These are already-mapped controls. Check the identity reaching the UI when a device
    // replaces another in the same slot, independently of any real transport or pairing.
    for (name, vendor, product, style, model) in [
        (c"Xbox 360", 0x045e, 0x028e, Style::Xbox, Model::Xbox360),
        (c"DualShock 4", 0x054c, 0x05c4, Style::Ps4, Model::Ps4),
        (c"DualSense Edge", 0x054c, 0x0df2, Style::Ps5, Model::Ps5),
        (c"Joy-Con (L)", 0x057e, 0x2006, Style::Nintendo, Model::JoyLeft),
        (c"Joy-Con (R)", 0x057e, 0x2007, Style::NintendoLetters, Model::JoyRight),
        (c"Joy-Con Pair", 0x057e, 0x2008, Style::NintendoLetters, Model::JoyPair),
        (c"DualShock 4 adapter", 0x054c, 0x0ba0, Style::Ps4, Model::Ps4),
    ] {
        let pad = Virtual::attach(name, vendor, product, true, 0);
        d.poll();
        assert_eq!(d.pads.sdl_id(0), Some(pad.id));
        assert_eq!(ui::player_style(0), style, "{name:?}");
        assert_eq!(d.pads.model(pad.id), model, "{name:?}");
        // A sideways Joy-Con has no printed B at the bottom: arrows on the left one, A on the right one.
        pad.button(0, true);
        d.poll();
        assert_eq!(pad.state(d).buttons, if model == Model::JoyPair { 2 } else { 1 }, "{name:?}");
        pad.button(0, false);
        pad.button(1, true);
        d.poll();
        let right = [(Model::JoyPair, 1), (Model::JoyRight, 4)].into_iter().find(|r| r.0 == model).map_or(2, |r| r.1);
        assert_eq!(pad.state(d).buttons, right, "{name:?}");
    }
    d.poll();
    assert_eq!(d.main_pad(), None);
}

fn raw_joystick(d: &mut Devices) -> ControllerSettings {
    let mut setup = Setup::default();
    let mut settings = ControllerSettings::default();
    let raw = Virtual::attach(c"Unmapped joystick", 0, 0, false, 4);
    ui::send(Command::Show(true));
    setup.frame(d, &mut settings);
    d.poll();
    setup.frame(d, &mut settings);
    assert_eq!(d.pads.slot(raw.id), None);
    assert!(ui::panel().devices.iter().any(|j| j.id == raw.id && !j.mapped));
    ui::send(Command::Map(raw.id));
    for step in 0..20 {
        d.poll();
        setup.frame(d, &mut settings);
        assert!(ui::capturing());
        assert_eq!(ui::panel().wizard.unwrap().step, step);
        match step {
            0 => raw.button(3, true),
            12 => raw.hat(SDL_HAT_UP),
            16 => raw.axis(0, i16::MAX),
            17 => raw.axis(1, i16::MIN),
            _ => {
                ui::send(Command::Skip);
                continue;
            }
        }
        d.poll();
        setup.frame(d, &mut settings);
        assert_eq!(ui::panel().wizard.unwrap().step, step + 1);
        // Holding the control cannot also bind the next step.
        d.poll();
        setup.frame(d, &mut settings);
        assert_eq!(ui::panel().wizard.unwrap().step, step + 1);
        raw.button(3, false);
        raw.hat(SDL_HAT_CENTERED);
        raw.axis(0, 0);
        raw.axis(1, 0);
    }
    setup.frame(d, &mut settings);
    assert!(ui::panel().wizard.unwrap().ready);
    assert!(settings.mappings.is_empty());
    ui::send(Command::Accept);
    setup.frame(d, &mut settings);
    assert_eq!(settings.mappings.len(), 1);
    assert!(ui::suppress_navigation(), "first sample under new bindings must not navigate");
    let saved = settings.clone();
    assert!(!ui::capturing());
    d.poll();
    assert_eq!(d.pads.slot(raw.id), Some(0));
    raw.button(3, true);
    raw.hat(SDL_HAT_UP);
    raw.axis(0, i16::MAX);
    raw.axis(1, i16::MIN);
    d.poll();
    let sample = raw.state(d);
    assert_eq!(sample.buttons, 1 | (1 << 12));
    assert!(sample.lx > 0.99 && sample.ly < -0.99, "the wizard learned an inverted Y axis");
    ui::send(Command::Reset(raw.id));
    setup.frame(d, &mut settings);
    assert!(settings.mappings.is_empty());
    d.poll();
    setup.frame(d, &mut settings);
    // SDL can retain an empty mapping for this connection. The old controls must stop working either way.
    assert_eq!(d.pads.slot(raw.id), None);
    assert!(ui::panel().devices.iter().any(|j| j.id == raw.id && !j.mapped));
    assert!(!d.pads.mapped(raw.id));
    ui::send(Command::Map(raw.id));
    setup.frame(d, &mut settings);
    assert!(ui::capturing());
    drop(raw);
    d.poll();
    setup.frame(d, &mut settings);
    assert!(!ui::capturing(), "disconnect cancels mapping");
    ui::send(Command::Show(false));
    setup.frame(d, &mut settings);
    saved
}

fn restored_mapping(controls: &ControllerSettings) {
    let mut d = Devices::default();
    d.load_controllers(controls);
    d.pads.poll(); // Start SDL before the first frame, with the joystick connected at startup.
    let raw = Virtual::attach(c"Unmapped joystick", 0, 0, false, 4);
    raw.button(3, true);
    d.poll();
    assert_eq!(raw.state(&d).buttons, 1, "restore the custom mapping before the first input frame");
}

fn saved_profiles() {
    let seats = [(0, DeviceKind::Pad(0), 0), (1, DeviceKind::Pad(1), 1)];
    let mut setup = Setup::default();
    let mut settings = Settings::default();
    {
        let mut d = Devices::new(Bindings::default(), &seats);
        d.poll();
        let xbox = Virtual::attach(c"Xbox One", 0x045e, 0x02d1, true, 0);
        let switch = Virtual::attach(c"Switch Pro", 0x057e, 0x2009, true, 2);
        d.poll();
        assert_eq!(ui::player_style(0), Style::Xbox);
        assert_eq!(ui::player_style(1), Style::NintendoLetters);
        ui::send(Command::Show(true));
        ui::send(Command::Assign(switch.id, 0));
        ui::send(Command::Style(xbox.id, Style::Ps5));
        ui::send(Command::ByPosition(true));
        switch.button(1, true);
        ui::send(Command::Test(true));
        setup.frame(&mut d, &mut settings.controllers);
        assert!(ui::capturing());
        xbox.axis(4, i16::MAX);
        xbox.button(2, true);
        d.poll();
        ui::send(Command::Rumble(xbox.id));
        setup.frame(&mut d, &mut settings.controllers);
        let panel = ui::panel();
        let pad = panel.devices.iter().find(|p| p.id == xbox.id).unwrap();
        assert_eq!((pad.detected, pad.style, pad.slot), (Style::Xbox, Style::Ps5, Some(1)));
        assert_eq!((pad.buttons, pad.axes[4]), (0x44, 1.));
        assert_eq!(pad.model, Model::Xbox, "a prompt override does not change the hardware preview");
        assert!(pad.vibrating);
        let other = panel.devices.iter().find(|p| p.id == switch.id).unwrap();
        assert_eq!(other.model, Model::SwitchPro);
        assert!(!other.vibrating);
        assert_eq!(ui::player_style(1), Style::Ps5);
        assert_eq!(ui::player_style(0), Style::Nintendo);
        assert_eq!(switch.state(&d).buttons, 2, "by position, the right button is the build's right one");
        assert_eq!(other.buttons, 2);
        ui::send(Command::Test(false));
        ui::send(Command::Enabled(xbox.id, false));
        ui::send(Command::Show(false));
        setup.frame(&mut d, &mut settings.controllers);
        assert!(!ui::capturing());
        d.poll();
        assert_eq!(d.pad_slot(1), None);
    }
    // A new SDL session has new instance IDs. Restore the options using the saved device identities.
    let saved = Settings::from_value(&serde_json::to_value(&settings).unwrap());
    assert_eq!(saved.controllers, settings.controllers);
    let mut d = Devices::new(Bindings::default(), &seats);
    d.load_controllers(&saved.controllers);
    d.poll();
    let xbox = Virtual::attach(c"Xbox One", 0x045e, 0x02d1, true, 0);
    let switch = Virtual::attach(c"Switch Pro", 0x057e, 0x2009, true, 2);
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(switch.id));
    assert!(d.pads.ignored(xbox.id));
    assert_eq!(ui::player_style(0), Style::Nintendo);
    ui::send(Command::Show(true));
    ui::send(Command::Enabled(xbox.id, true));
    setup.frame(&mut d, &mut settings.controllers);
    d.poll();
    assert_eq!(d.pads.sdl_id(1), Some(xbox.id));
    assert_eq!(ui::player_style(1), Style::Ps5);
    d.seat(Bindings::default(), &seats);
    d.poll();
    assert_eq!(ui::player_style(0), Style::Nintendo);
    assert_eq!(ui::player_style(1), Style::Ps5);
    // Back to letters, then a layout mapped by hand, which stays as the player made it.
    switch.button(1, true);
    d.poll();
    assert_eq!(switch.state(&d).buttons, 2);
    ui::send(Command::ByPosition(false));
    setup.frame(&mut d, &mut settings.controllers);
    assert!(ui::suppress_navigation(), "the held button now means another one");
    d.poll();
    assert_eq!(switch.state(&d).buttons, 1);
    setup.frame(&mut d, &mut settings.controllers);
    let pad = ui::panel().devices.into_iter().find(|p| p.id == switch.id).unwrap();
    assert_eq!((pad.buttons, pad.detected, pad.custom), (2, Style::NintendoLetters, false), "the drawing shows places");
    let model = d.profiles.model_of(switch.id);
    d.profiles.edit_saved(|s| s.mappings.insert(model.clone(), "*,*,a:b1,b:b0,".into()));
    d.poll();
    assert_eq!(switch.state(&d).buttons, 1, "a custom layout is not swapped again");
    assert_eq!(ui::player_style(0), Style::Nintendo);
    ui::send(Command::Reset(switch.id));
    setup.frame(&mut d, &mut settings.controllers);
    d.poll();
    assert_eq!(switch.state(&d).buttons, 1, "by letter again without the custom layout");
    assert_eq!(ui::player_style(0), Style::NintendoLetters);
    ui::send(Command::Style(xbox.id, Style::Auto));
    ui::send(Command::Show(false));
    setup.frame(&mut d, &mut settings.controllers);
    d.poll();
    assert_eq!(ui::player_style(1), Style::Xbox);
    drop(switch);
    d.poll();
    let replacement = Virtual::attach(c"PS4", 0x054c, 0x09cc, true, 1);
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(replacement.id));
    let returning = Virtual::attach(c"Switch Pro", 0x057e, 0x2009, true, 2);
    d.poll();
    assert_eq!(d.pads.sdl_id(0), Some(replacement.id), "saved slot must not steal an active seat");
    assert_eq!(d.pads.sdl_id(2), Some(returning.id));
    use mvs_ui::menu::local_play_match::{self as lobby, Device};
    lobby::set_local_player_devices(vec![Some(Device::Pad(0)), Some(Device::Pad(2))]);
    lobby::listen_pads(true);
    ui::bind_player(1, 2);
    for _ in 0..3 {
        d.poll();
        assert_eq!(ui::active_style(), Style::NintendoLetters, "guest prompt survives idle polls");
    }
    drop(returning);
    d.poll();
    assert_ne!(ui::active_style(), Style::NintendoLetters);
    lobby::listen_pads(false);
    lobby::set_local_player_devices(vec![Some(Device::KbmPad0)]);
}
