//! Hardware preferences follow the device. Only the resulting buttons and axes reach the match.
use super::{Devices, mapping, pad::Pads};
use mvs_settings::{ControllerSettings, ControllerStyle};
use mvs_ui::controllers::{self as ui, Command, Style};
use mvs_ui::menu::custom_text as words;
use std::time::{Duration, Instant};

#[derive(Debug)]
struct Unit {
    info: mapping::Joystick,
    model: String,
    key: String,
}

fn units(found: Vec<mapping::Joystick>, previous: &[Unit]) -> Vec<Unit> {
    let mut list = Vec::<Unit>::new();
    for info in found {
        let model = format!("{}-{}", std::env::consts::OS, info.guid);
        // Keep a connected unit's suffix even if an earlier identical controller goes away.
        // On devices without a serial, connection order is all that distinguishes units on restart.
        let key = if let Some(old) = previous.iter().find(|u| u.info.id == info.id) {
            old.key.clone()
        } else {
            let prefix = match info.serial.as_deref() {
                None => model.clone(),
                Some(serial) => {
                    // A stable local identifier without writing the hardware serial to settings.
                    let hash = serial
                        .bytes()
                        .fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
                    format!("{model}-{hash:016x}")
                }
            };
            let mut n = 0;
            loop {
                let key = format!("{prefix}-{n}");
                if !list.iter().any(|u| u.key == key) && !previous.iter().any(|u| u.key == key) {
                    break key;
                }
                n += 1;
            }
        };
        list.push(Unit { info, model, key });
    }
    list
}

#[derive(Debug, Default)]
pub(super) struct Profiles {
    saved: ControllerSettings,
    units: Vec<Unit>,
    ids: Vec<u32>,
    mappings: mapping::Mappings,
    applied: Vec<String>,
    last: Option<Instant>,
    showing: bool,
    status: &'static str,
}

impl Devices {
    pub fn load_controllers(&mut self, saved: &ControllerSettings) {
        self.profiles.saved = saved.clone();
    }
}

impl Profiles {
    fn unit(&self, id: u32) -> Option<&Unit> {
        self.units.iter().find(|u| u.info.id == id)
    }
    #[cfg(test)]
    pub(super) fn model_of(&self, id: u32) -> String {
        self.unit(id).unwrap().model.clone()
    }
    #[cfg(test)]
    pub(super) fn edit_saved<T>(&mut self, edit: impl FnOnce(&mut ControllerSettings) -> T) {
        edit(&mut self.saved);
        self.last = None;
    }
    fn style(&self, id: u32) -> Style {
        let Some(p) = self.unit(id).and_then(|u| self.saved.profiles.get(&u.key)) else { return Style::Auto };
        match p.style {
            ControllerStyle::Auto => Style::Auto,
            ControllerStyle::Xbox => Style::Xbox,
            ControllerStyle::Ps4 => Style::Ps4,
            ControllerStyle::Ps5 => Style::Ps5,
            ControllerStyle::Nintendo => Style::Nintendo,
        }
    }

    /// The first poll after a connection restores the saved slots before delivering any presses.
    pub(super) fn apply(&mut self, pads: &mut Pads) {
        if !pads.sdl_active() {
            return;
        }
        let changed = !pads.ids().eq(self.ids.iter().copied());
        let need_raw = self.showing || !self.saved.mappings.is_empty();
        if !changed && self.last.is_some_and(|t| !need_raw || t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        self.last = Some(Instant::now());
        let found = mapping::joysticks();
        self.units.retain(|u| found.iter().any(|i| i.id == u.info.id));
        self.units = units(found, &self.units);
        let mut remapped = false;
        let mut changed = pads.set_by_position(self.saved.by_position);
        for u in &self.units {
            let id = u.info.id;
            changed |= pads.set_custom(id, self.saved.mappings.contains_key(&u.model));
            if !self.applied.contains(&u.model)
                && let Some(map) = self.saved.mappings.get(&u.model)
            {
                if self.mappings.apply(id, map) {
                    remapped = true;
                } else {
                    self.status = words::PAD_MAPPING_FAILED;
                }
                self.applied.push(u.model.clone());
            }
        }
        // Never feed the factory binding to the game for one frame before a saved layout takes effect.
        if remapped || changed {
            pads.poll();
        }
        for u in &mut self.units {
            let id = u.info.id;
            if remapped {
                u.info.mapped = pads.mapped(id);
            }
            if !self.ids.contains(&id)
                && let Some(profile) = self.saved.profiles.get(&u.key)
            {
                if profile.disabled {
                    pads.ignore(id, true);
                } else if let Some(slot) = profile.slot
                    && pads.sdl_id(slot).is_none_or(|owner| !self.ids.contains(&owner))
                {
                    // A returning controller cannot displace a player already using this seat.
                    pads.assign(id, slot);
                }
            }
        }
        self.ids.clear();
        self.ids.extend(pads.ids());
    }
}

fn detected(pads: &Pads, id: u32) -> Style {
    match pads.detected(id) {
        Style::Ps4 if !pads.touchpad(id) => Style::Ps4Back,
        Style::Ps5 if !pads.touchpad(id) => Style::Ps5Back,
        Style::Nintendo if pads.by_letter(id) => Style::NintendoLetters,
        style => style,
    }
}

pub(super) fn update_styles(devices: &Devices) {
    let pads = &devices.pads;
    let slots = std::array::from_fn(|i| {
        if let Some(id) = pads.sdl_id(i) {
            devices.profiles.style(id).effective(detected(pads, id))
        } else if pads.is_sony(i) {
            Style::Ps4
        } else {
            Style::Xbox
        }
    });
    let mut active = devices.main_pad().unwrap_or(0);
    let mut players = std::array::from_fn(|i| devices.pad_slot(i));
    if mvs_ui::menu::local_play_match::separate_pointers() {
        let last = ui::active_slot();
        if pads.state.get(last).is_some_and(Option::is_some) {
            active = last;
        }
        // lobby_input supplies the lobby's own seats after handling joins.
        players.fill(None);
    }
    ui::set_styles(slots, active, players);
}

#[derive(Default)]
pub struct Setup {
    wizard: Option<mapping::Wizard>,
    testing: bool,
}

impl Setup {
    pub fn frame(&mut self, devices: &mut Devices, settings: &mut ControllerSettings) {
        ui::mapping_changed(false);
        let profiles = &mut devices.profiles;
        let pads = &mut devices.pads;
        let commands = ui::commands();
        if !commands.is_empty() {
            for command in commands {
                self.command(command, profiles, pads);
            }
            if *settings != profiles.saved {
                settings.clone_from(&profiles.saved);
            }
            if !profiles.showing {
                ui::publish(ui::Panel::default());
            }
        }
        if !profiles.showing {
            return;
        }
        if self.wizard.as_mut().is_some_and(|w| !w.poll()) {
            self.wizard = None;
            profiles.status = words::PAD_UNAVAILABLE;
        }
        let wizard = self.wizard.as_ref().map(|w| {
            let step = w.step();
            let total = words::PAD_STEPS.len();
            ui::Wizard {
                id: w.id(),
                step,
                total,
                prompt: words::PAD_STEPS.get(step).copied().unwrap_or_default().into(),
                ready: step == total,
                armed: w.armed(),
            }
        });
        let devices = profiles
            .units
            .iter()
            .map(|u| {
                let id = u.info.id;
                let slot = pads.slot(id);
                let (state, [lt, rt]) = pads.sample(id).unwrap_or_default();
                ui::Device {
                    id,
                    name: u.info.name.clone(),
                    slot,
                    model: pads.model(id),
                    vibrating: pads.vibrating(id),
                    detected: detected(pads, id),
                    style: profiles.style(id),
                    enabled: !pads.ignored(id),
                    mapped: u.info.mapped,
                    custom: profiles.saved.mappings.contains_key(&u.model),
                    buttons: state.buttons,
                    axes: [state.lx as f32, state.ly as f32, state.rx as f32, state.ry as f32, lt, rt],
                }
            })
            .collect();
        ui::publish(ui::Panel {
            devices,
            wizard,
            testing: self.testing,
            by_position: profiles.saved.by_position,
            status: profiles.status.into(),
        });
    }

    fn command(&mut self, command: Command, p: &mut Profiles, pads: &mut Pads) {
        p.status = "";
        match command {
            Command::Show(show) => {
                p.showing = show;
                if show && !pads.sdl_active() {
                    p.status = words::PAD_UNAVAILABLE;
                }
                p.last = None;
                if !show {
                    *self = Self::default();
                }
            }
            Command::ByPosition(on) => {
                p.saved.by_position = on;
                p.last = None;
                // The button that chose this, still held, now means another one.
                ui::mapping_changed(true);
            }
            Command::Test(test) => self.testing = test,
            Command::Skip => {
                if let Some(w) = &mut self.wizard {
                    w.skip()
                }
            }
            Command::Cancel => *self = Self::default(),
            Command::Map(id) => {
                self.wizard = mapping::Wizard::new(id);
                if self.wizard.is_none() {
                    p.status = words::PAD_UNAVAILABLE;
                }
            }
            Command::Accept => {
                let Some(w) = self.wizard.take() else { return };
                let id = w.id();
                if let Some(map) = w.finish()
                    && let Some(model) = p.unit(id).map(|u| u.model.clone())
                    && p.mappings.apply(id, &map)
                {
                    p.applied.retain(|k| k != &model);
                    p.applied.push(model.clone());
                    p.saved.mappings.insert(model, map);
                    p.last = None;
                    ui::mapping_changed(true);
                    p.status = words::PAD_MAPPING_SAVED;
                } else {
                    p.status = words::PAD_MAPPING_FAILED;
                }
            }
            Command::Rumble(id) => {
                if !pads.test_rumble(id) {
                    p.status = words::PAD_NO_RUMBLE;
                }
            }
            Command::Reset(id) => {
                if let Some(model) = p.unit(id).map(|u| u.model.clone())
                    && p.mappings.reset(id)
                {
                    p.saved.mappings.remove(&model);
                    p.applied.retain(|k| k != &model);
                    p.last = None;
                    ui::mapping_changed(true);
                    p.status = words::PAD_MAPPING_RESET;
                } else {
                    p.status = words::PAD_MAPPING_FAILED;
                }
            }
            Command::Style(id, style) => {
                if let Some(key) = p.unit(id).map(|u| u.key.clone()) {
                    p.saved.profiles.entry(key).or_default().style = match style {
                        Style::Auto => ControllerStyle::Auto,
                        Style::Xbox => ControllerStyle::Xbox,
                        Style::Ps4 | Style::Ps4Back => ControllerStyle::Ps4,
                        Style::Ps5 | Style::Ps5Back => ControllerStyle::Ps5,
                        Style::Nintendo | Style::NintendoLetters => ControllerStyle::Nintendo,
                    };
                }
            }
            Command::Enabled(id, on) => {
                if let Some(key) = p.unit(id).map(|u| u.key.clone()) {
                    pads.ignore(id, !on);
                    let profile = p.saved.profiles.entry(key).or_default();
                    profile.disabled = !on;
                    if on && let Some(slot) = profile.slot {
                        if pads.sdl_id(slot).is_none() {
                            pads.assign(id, slot);
                        }
                        profile.slot = pads.slot(id);
                    }
                }
            }
            Command::Assign(id, slot) => {
                let old = pads.sdl_id(slot);
                if pads.assign(id, slot) {
                    for u in &p.units {
                        if u.info.id == id || Some(u.info.id) == old {
                            p.saved.profiles.entry(u.key.clone()).or_default().slot = pads.slot(u.info.id);
                        }
                    }
                } else {
                    p.status = words::PAD_UNAVAILABLE;
                }
            }
        }
    }
}
