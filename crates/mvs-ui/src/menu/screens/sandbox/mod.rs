//! Offline Lab Tools editor. Only the app applies commands or converts a point on screen to the stage.
mod build;
pub use build::{BuildInput, BuildView};
mod controls;
mod display;
mod fighters;
mod match_rules;
pub mod paint;
mod play;
mod presets;
mod spawn;
#[cfg(test)]
mod tests;

use crate::menu::custom_text::sandbox as words;
use controls::{Control, Edit};
pub use display::Display;
pub use fighters::{fighter_number, fighter_tag};
use mvs_sim::World;
use mvs_sim::sandbox::{self as sim, Command, Target};
use paint::Row;
pub use paint::draw;

pub const BLOCKED_SOUND: &str = "ui_prematch_perk_block_error";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Build(BuildInput),
    Up,
    Down,
    Left,
    Right,
    Previous,
    Next,
    Subtab(i32),
    Accept,
    Back,
    Toggle,
    Reset,
    Pointer([f32; 2]),
    Click([f32; 2]),
    /// Vertical movement in design pixels, positive upwards.
    Scroll(f32),
    Release,
    Pad(bool),
    Freeze,
    Spawn,
    Refill,
    Text(char),
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Train {
    SelectCheckpoint(usize),
    Save(usize),
    Load(usize),
    Possess(Target),
    Record(usize),
    Stop,
    Play(usize, Target),
    Clear(usize),
    Loop(bool),
    Rotate(bool),
    Random(bool),
    Mirror(bool),
    Delay(u32),
    OnInput(bool),
    OnKo(bool),
    Team(usize, Target),
    RandomDi(Target, bool),
    Dodge(Target, u32),
    Attack(Target, usize),
}

#[derive(Clone, Debug, Default)]
pub struct Training {
    pub checkpoint: usize,
    pub checkpoints: [bool; 4],
    pub tracks: [usize; 8],
    pub cursor: usize,
    pub limit: usize,
    pub recording: Option<usize>,
    pub waiting: bool,
    pub playing: Option<usize>,
    pub looping: bool,
    pub rotate: bool,
    pub random: bool,
    pub mirror: bool,
    pub delay: u32,
    pub on_input: bool,
    pub on_ko: bool,
    pub reactions: Option<Target>,
    pub random_di: bool,
    pub dodge: u32,
    pub attack: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preset {
    Save(usize),
    Load(usize),
    Undo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Build,
    ClearBuild,
    Snap,
    UndoBuild,
    RedoBuild,
    Sim(Command),
    Place(Command, [f32; 2]),
    /// The placement counter already says FULL while marking spots.
    SpawnBlocked(Option<&'static str>),
    FinishPlacement(Vec<[f32; 2]>, sim::Spawn),
    Pick([f32; 2]),
    Exit,
    Step,
    Freeze,
    Speed(f32),
    Camera(Option<Target>),
    Reset,
    Display(Display),
    Train(Train),
    Preset(Preset),
}

pub struct SandboxMenu {
    pub open: bool,
    pub build: BuildView,
    pub pad: bool,
    /// Window pixels. None when the D-pad or keyboard owns navigation.
    pub pad_cursor: Option<[f32; 2]>,
    pub sony: bool,
    pub display: Display,
    display_labels: display::Labels,
    pub hud_bottom: bool,
    pub size: [f32; 2],
    pub notice: String,
    pub notice_pulse: f32,
    pub extras: usize,
    pub loading: bool,
    pub frozen: bool,
    pub speed: f32,
    pub camera: Option<Target>,
    pub free: bool,
    pub direct_keys: [&'static str; 3],
    pub open_button: Option<usize>,
    pub open_key: String,
    control_targets: fighters::ControlTargets,
    pub target: Target,
    pub placing: bool,
    pub placement: [f32; 2],
    pub ghosts: Vec<[f32; 2]>,
    pub placement_name: String,
    pub placement_fighter: String,
    /// Normalized screen positions. Stay on the same paused frame until the batch is confirmed.
    pub pending: Vec<[f32; 2]>,
    pub placement_limit: usize,
    pub placement_action: &'static str,
    pub typing: Option<String>,
    pub training: Training,
    pub presets: [Option<(String, usize)>; 10],
    pub preset_icon: usize,
    saving_preset: bool,
    pub include_tracks: bool,
    pub settings_only: bool,
    pub name: String,

    pub page: usize,
    pub rows: Vec<Row>,
    pub focus: usize,
    pub index: usize,
    pub scroll: f64,
    pub free_scroll: bool,
    pub reset_focus: bool,
    dropdown: Option<controls::Dropdown>,
    drag_offset: Option<f64>,
    pub rail: bool,

    controls: Vec<Control>,
    effect_tiles: Vec<fighters::EffectTile>,
    tabs: [usize; words::paint::PAGES.len()],
    draft: Draft,
    spawn: sim::Spawn,
    placing_command: Option<Command>,
    pub leave_prompt: bool,
    typing_name: bool,
    selected_bots: [Option<(usize, u32)>; 3],
}

/// Selections that have not yet produced a command. Applied values are read back from the live world.
#[derive(Default)]
struct Draft {
    bot: usize,
    item: usize,
    shot: usize,
    side: usize,
    mode: usize,
    behavior: usize,
    endless: bool,
    replacements: f32,
    facing: usize,
    period: f32,
    quota: f32,
    damage: f32,
    size: f32,
    ability: usize,
    seconds: f32,
    stacks: f32,
    duration: usize,
    effect_seconds: f32,
    copies: f32,
    mutator: usize,
    show_pool: bool,
    track: usize,
    ai: usize,
    featured: usize,
    preset: usize,
}

impl Default for SandboxMenu {
    fn default() -> Self {
        Self {
            open: false,
            build: BuildView { snap: true, ..Default::default() },
            pad: false,
            pad_cursor: None,
            sony: false,
            display: Display::default(),
            display_labels: display::Labels::default(),
            hud_bottom: false,
            size: [1600., 900.],
            notice: String::new(),
            notice_pulse: 0.,
            extras: 0,
            loading: false,
            frozen: false,
            speed: 1.,
            camera: Some(Target::All),
            free: false,
            direct_keys: ["F3", "F4", "End"],
            open_button: Some(11),
            open_key: "F1".into(),
            control_targets: fighters::ControlTargets::One,
            target: Target::Me,
            placing: false,
            placement: [0.5, 0.55],
            ghosts: Vec::new(),
            placement_name: String::new(),
            placement_fighter: String::new(),
            pending: Vec::new(),
            placement_limit: 0,
            placement_action: words::SPAWN,
            typing: None,
            training: Training::default(),
            presets: Default::default(),
            preset_icon: 0,
            saving_preset: false,
            include_tracks: true,
            settings_only: true,
            name: String::new(),
            page: 0,
            rows: Vec::new(),
            focus: 1,
            index: 0,
            scroll: 0.,
            free_scroll: false,
            reset_focus: false,
            dropdown: None,
            drag_offset: None,
            rail: false,
            controls: Vec::new(),
            effect_tiles: Vec::new(),
            tabs: [0; words::paint::PAGES.len()],
            draft: Draft {
                period: 1.,
                size: 1.,
                seconds: 5.,
                effect_seconds: 5.,
                stacks: 1.,
                copies: 1.,
                ..Draft::default()
            },
            spawn: sim::Spawn::default(),
            placing_command: None,
            leave_prompt: false,
            typing_name: false,
            selected_bots: [None; 3],
        }
    }
}

impl SandboxMenu {
    /// A drill starts on the stage. Reopening the editor brings its Stop control into view.
    /// The caller invokes this only once the target and track have been accepted.
    pub fn start_drill(&mut self, command: Train) -> bool {
        match command {
            Train::Record(i) | Train::Play(i, _) | Train::Team(i, _) => {
                self.set_page(5, 1);
                self.draft.track = i;
            }
            Train::Possess(_) => {}
            _ => return false,
        }
        self.open = false;
        self.frozen = false;
        self.notice.clear();
        true
    }

    /// Discard unfinished commands as well as the visible modal.
    pub fn reset_editor(&mut self) {
        self.draft = Self::default().draft;
        self.tabs.fill(0);
        self.build = BuildView { snap: true, ..Default::default() };
        self.display = Display::default();
        self.placing_command = None;
        self.selected_bots.fill(None);
        self.typing = None;
        self.placing = false;
        self.name.clear();
        self.preset_icon = 0;
        self.ghosts.clear();
        self.pending.clear();
        self.placement = [0.5, 0.55];
        self.set_page(0, 0);
    }

    /// Turning Lab Tools off in the Lab may discard recordings.
    pub fn request_exit(&mut self) -> Option<Action> {
        if self.training.tracks.iter().all(|&n| n == 0) && self.training.recording.is_none() {
            return Some(Action::Exit);
        }
        self.close_lists();
        self.open = true;
        self.leave_prompt = true;
        self.rail = false;
        self.index = 0;
        self.focus = 2;
        self.scroll = 0.;
        None
    }

    pub fn placement_command(&self) -> Option<&Command> {
        self.placing_command.as_ref()
    }

    pub fn refresh(&mut self, w: &World, roster: &[(String, String)]) {
        self.rows.clear();
        self.controls.clear();
        self.effect_tiles.clear();
        self.resolve_controls(w);
        self.extras = sim::crowd::extras(w).len();
        self.page = self.page.min(self.tabs.len() - 1);
        if self.leave_prompt {
            self.heading(words::RECORDINGS);
            self.text(words::UNSAVED);
            self.buttons([(words::SAVE_PRESET, Edit::SaveDrill), (words::BACK, Edit::CancelExit)], false);
            self.buttons([(words::DISCARD, Edit::App(Action::Exit))], true);
        } else {
            match self.page {
                0 => self.spawn_rows(w, roster),
                1 => self.fighter_rows(w, roster),
                2 => self.effects_rows(w, roster),
                3 => self.world_rows(w, roster),
                4 => self.build_rows(w),
                5 => self.training_rows(w, roster),
                _ => self.preset_rows(),
            }
        }
        self.fix_focus();
    }

    pub fn set_page(&mut self, page: usize, tab: usize) {
        self.saving_preset = false;
        self.page = page.min(self.tabs.len() - 1);
        self.tabs[self.page] = tab;
        self.focus = if self.page == 0 { 1 } else { 0 };
        self.scroll = 0.;
        self.free_scroll = false;
        self.reset_focus = false;
        self.dropdown = None;
        self.drag_offset = None;
        self.index = 0;
        self.rail = false;
        self.leave_prompt = false;
    }
}
