//! Classic's spectator controls. Camera cuts and panel input stay local to the viewer.
//! Hiding the controls keeps both the match HUD and the camera shortcuts working.

use crate::menu::input::{PadPoller, Pointer};
pub use mvs_view::spectator::{FreeCam, Shot as Camera};

mod input;
pub mod stats;
#[cfg(test)]
mod tests;

const DEFAULT_KEYS: [char; 9] = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];
const HIDE_AFTER: f64 = 3.0;
const FADE: f64 = 0.17;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Display {
    Auto,
    #[default]
    Pinned,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Cameras,
    Stats,
    Display,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A panel background takes the click without hiding the controls.
    None,
    Panel(Panel),
    Previous,
    Next,
    Camera(Camera),
    Bind(usize),
    ResetKeys,
    Display(Display),
    Prompts,
    Hide,
    Back,
    Exit,
}

/// Only these choices follow the viewer to the next match of this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    keys: [char; 9],
    display: Display,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { keys: DEFAULT_KEYS, display: Display::default() }
    }
}

#[derive(Debug)]
pub struct Controls {
    pub camera: Camera,
    pub free: FreeCam,
    pub panel: Option<Panel>,
    pub focus: usize,
    /// Arrow navigation takes precedence over a stationary mouse pointer.
    pub keyboard_navigation: bool,
    pub display: Display,
    /// The opening matchup hides the dock without changing the viewer's choice.
    pub versus_card: bool,
    pub alpha: f32,
    pub keys: [char; 9],
    pub rebinding: Option<usize>,
    pub bad_key: bool,
    pub pad: bool,
    /// Client pixels, as in MenuInput::MouseMove.
    pub pointer: Option<[f64; 2]>,
    pub leaving: bool,
    // A deliberate hide stays in effect through mouse movement and camera cuts.
    manual_hide: bool,
    idle_since: Option<f64>,
    last_frame: Option<f64>,
    drag: Option<[f64; 2]>,
    flight: input::Flight,
    pads: PadPoller,
    modifiers: u8,
    left_trigger: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            camera: Camera::Match,
            free: FreeCam::default(),
            panel: None,
            focus: 0,
            keyboard_navigation: false,
            display: Display::default(),
            versus_card: false,
            alpha: 1.0,
            keys: DEFAULT_KEYS,
            rebinding: None,
            bad_key: false,
            pad: false,
            pointer: None,
            leaving: false,
            manual_hide: false,
            idle_since: None,
            last_frame: None,
            drag: None,
            flight: input::Flight::default(),
            pads: PadPoller::new(),
            modifiers: 0,
            left_trigger: false,
        }
    }
}

impl Controls {
    pub fn new(prefs: Preferences, pointer: &Pointer) -> Self {
        let hidden = prefs.display == Display::Hidden;
        Self {
            display: prefs.display,
            keys: prefs.keys,
            alpha: if hidden { 0.0 } else { 1.0 },
            manual_hide: hidden,
            pointer: pointer.at,
            pad: pointer.interaction.last_type == 0,
            ..Self::default()
        }
    }

    pub fn preferences(&self) -> Preferences {
        Preferences { keys: self.keys, display: self.display }
    }

    pub fn is_hidden(&self) -> bool {
        self.versus_card || self.alpha == 0.0
    }

    pub fn show_cursor(&self) -> bool {
        !self.pad && !self.is_hidden() && !self.leaving
    }

    /// The chat can take a button release or the rest of a drag.
    pub fn suspend(&mut self) {
        self.last_frame = None;
        self.modifiers = 0;
        self.left_trigger = false;
        self.stop_motion();
    }

    fn stop_motion(&mut self) {
        self.flight = input::Flight::default();
        // A KO zoom can have taken the screen before the last flight step was drawn.
        self.free.fly([0.; 3]);
        self.drag = None;
    }

    fn show(&mut self, visible: bool) {
        self.manual_hide = !visible;
        self.alpha = if visible { 1.0 } else { 0.0 };
        self.idle_since = None;
    }

    fn fade(&mut self, now: f64) {
        let since = *self.idle_since.get_or_insert(now);
        if !self.manual_hide && self.display == Display::Auto && self.panel.is_none() && self.drag.is_none() {
            self.alpha = ((since + HIDE_AFTER + FADE - now) / FADE).clamp(0.0, 1.0) as f32;
        }
    }

    fn cuts(players: usize) -> usize {
        Camera::PRESETS.len() + players.saturating_sub(2)
    }

    fn available(camera: Camera, players: usize) -> bool {
        match camera {
            Camera::Follow(slot) => slot < players,
            Camera::Split => players >= 2,
            _ => true,
        }
    }

    fn select(&mut self, camera: Camera, players: usize) {
        if !Self::available(camera, players) {
            return;
        }
        self.camera = camera;
        self.panel = None;
        self.stop_motion();
        if camera == Camera::Free {
            self.free = FreeCam::default();
        }
    }

    fn panel(&mut self, panel: Panel) {
        self.stop_motion();
        self.show(true);
        self.panel = (self.panel != Some(panel)).then_some(panel);
        self.focus = match panel {
            Panel::Cameras => self.camera.index(),
            Panel::Stats => match self.camera {
                Camera::Follow(i) => i,
                _ => 0,
            },
            Panel::Display => self.display as usize,
        };
    }

    fn navigate(&mut self, next: bool, players: usize) {
        let count = match self.panel {
            Some(Panel::Cameras) => Self::cuts(players),
            Some(Panel::Stats) => players.max(1),
            Some(Panel::Display) => 4,
            None => return,
        };
        self.focus = step(self.focus, count, next);
        self.keyboard_navigation = !self.pad;
    }

    fn confirm(&self) -> Action {
        match self.panel {
            Some(Panel::Cameras) => Action::Camera(Camera::at(self.focus)),
            Some(Panel::Stats) => Action::Camera(Camera::Follow(self.focus)),
            Some(Panel::Display) => match self.focus {
                0 => Action::Display(Display::Auto),
                1 => Action::Display(Display::Pinned),
                2 => Action::Display(Display::Hidden),
                _ => Action::Prompts,
            },
            None => Action::Panel(Panel::Stats),
        }
    }

    fn apply(&mut self, action: Action, players: usize) {
        // The catch-up cover has no live lineup yet. Only Exit is on that screen.
        if self.leaving || action == Action::None || (players == 0 && action != Action::Exit) {
            return;
        }
        // Camera cuts and Tab still work during the intro. Never open an invisible menu.
        if self.versus_card && matches!(action, Action::Panel(_)) {
            return;
        }
        if action == Action::Back && self.panel.is_none() {
            return;
        }
        if self.alpha > 0.0 {
            self.show(true);
        }
        self.bad_key = false;
        let editing = self.rebinding.take().is_some();
        match action {
            Action::Panel(panel) => self.panel(panel),
            Action::Camera(camera) => self.select(camera, players),
            Action::Previous | Action::Next => {
                let advance = |i| step(i, Self::cuts(players), action == Action::Next);
                let mut index = advance(self.camera.index());
                while !Self::available(Camera::at(index), players) {
                    index = advance(index);
                }
                self.select(Camera::at(index), players);
            }
            Action::Bind(i) if i < self.keys.len() => self.rebinding = Some(i),
            Action::ResetKeys => self.keys = DEFAULT_KEYS,
            Action::Display(mode) => {
                self.display = mode;
                self.panel = None;
                self.show(mode != Display::Hidden);
            }
            Action::Prompts => self.pad = !self.pad,
            Action::Back if editing => {}
            Action::Back => self.panel = None,
            Action::Hide => {
                self.panel = None;
                self.drag = None;
                self.show(self.alpha == 0.0);
            }
            Action::Exit => {
                self.panel = None;
                self.leaving = true;
            }
            Action::None | Action::Bind(_) => {}
        }
    }
}

fn step(index: usize, count: usize, next: bool) -> usize {
    (index + if next { 1 } else { count - 1 }) % count
}
