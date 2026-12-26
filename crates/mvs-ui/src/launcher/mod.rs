//! The launcher's screens (app/launcher): its own 2D kit (paint.rs: rectangles, rounded rectangles, gradients,
//! strokes, pictures, text from bundled fonts), the splash, the setup steps, the import's progress, Home with the
//! latest releases' patch notes, and the settings overlay. The app crate keeps the launcher's state (the worker,
//! the settings, the routes) and hands a `Model` each frame; the screens draw it and answer the player's choices as
//! `Action`s.
//!
//! The launcher is a program of its own (`mvs-launcher.exe`) in a frameless window of the page's size: the page
//! draws its title bar (its drag band, the minimise and close buttons) and Home its RUNNING state while the game's
//! program it started runs.
//!
//! Deviation: no game log (the game's program writes its lines to its own console; the Game log tab stays off).

pub mod draw;
pub mod fonts;
pub mod import_view;
pub mod mods;
pub mod notes;
pub mod paint;
/// Index of the lowest measured latency, preferring the release server on a tie.
pub fn fastest_region(ms: [Option<u64>; 2]) -> Option<usize> {
    ms.into_iter().enumerate().filter_map(|(i, m)| m.map(|n| (n, i))).min().map(|(_, i)| i)
}

mod edit;
mod screens;
mod sky;
pub mod words;

use std::path::PathBuf;

use mvs_render::gpu::{Gpu, Texture};

use self::draw::{Canvas, Pointer, fit};
use self::fonts::Fonts;
use self::paint::Painter;
use crate::Result;

/// The title bar's height, page pixels (styles.css .titlebar): the window's drag band.
pub const TITLE_BAR: f32 = 48.0;
/// A window button's width (.wbtn): Minimize and Close at the bar's right.
pub const WINDOW_BUTTON: f32 = 50.0;
/// The bar's width at its right that does not drag: the window buttons and Home's settings button left of them
/// (.topright's 34 px button, 12 px from them) and the Mods button left of it.
pub const TITLE_BAR_KEEP: f32 = 2.0 * WINDOW_BUTTON + 12.0 + 34.0 + 38.0;

/// A line's colour (the page's ok / warn / bad notes and log levels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Ok,
    Warn,
    Bad,
}

/// A line of text in its tone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub text: String,
    pub tone: Tone,
}

impl Note {
    pub fn new(text: impl Into<String>, tone: Tone) -> Note {
        Note { text: text.into(), tone }
    }
}

/// The screen showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Splash,
    /// Setup's step 1, the install location.
    Install,
    /// Step 2, the beta's folder.
    Beta,
    /// Step 3, the build.
    Build,
    Home,
}

/// Step 1's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstallStep {
    pub root: String,
    /// The free space line (None while it is asked).
    pub space: Option<Note>,
    /// What is wrong with the place.
    pub problem: Option<Note>,
    pub can_continue: bool,
    pub rejected_path: Option<Note>,
    /// "Back to the default" shows (a chosen root other than the default).
    pub can_default: bool,
    /// Setup was done before: Cancel goes back to Home.
    pub can_cancel: bool,
}

/// A folder of step 2's list (setup.ts SourceCandidate).
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub note: String,
    /// The folder shown (the paks, else the folder looked at).
    pub path: String,
    pub paks: PathBuf,
    /// The open beta with its key: it can be chosen.
    pub usable: bool,
}

/// Step 2's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BetaStep {
    /// Why the folder is asked for again (setup lost it).
    pub why: Option<String>,
    /// The folders found (None while they are looked for).
    pub sources: Option<Vec<Source>>,
    pub checking_folder: bool,
    pub depot_copied: Option<bool>,
    pub steam_open_failed: bool,
    pub chosen: Option<PathBuf>,
    /// (the port's own) Why the folder typed or picked was not taken, under the folder box.
    pub problem: Option<Note>,
}

/// A group's line of the build (launcher.ts runGroups).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseState {
    Done,
    Now,
    Wait,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    pub name: String,
    pub state: PhaseState,
    /// The kinds done of its kinds ('' when done).
    pub n: String,
}

/// A run's progress as the screens draw it (launcher.ts drawRun).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    /// Import is done, waiting for the store check before returning to Home.
    pub verifying: bool,
    /// The run stopped with this message (setup's step shows it; Home goes back to its state).
    pub stopped: Option<String>,
    /// 0..1.
    pub frac: f64,
    /// The step going on.
    pub now: String,
    /// The line under it (bytes checked, a kind's entries).
    pub count: String,
    pub left: String,
    pub written: String,
    /// "Installing to ...".
    pub place: String,
    pub phases: Vec<Phase>,
    /// The details: time, level, text.
    pub log: Vec<(String, Tone, String)>,
}

/// Home's state (launcher.ts HomeState).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeState {
    #[default]
    Ready,
    /// A newer release is out: PLAY updates; the new version starts on Home.
    Update,
    /// The release is being downloaded; the launcher starts again as the new version.
    Updating,
    /// A rebuild runs; the game opens after it.
    Rebuild,
    /// The beta's folder cannot be read.
    Problem,
    /// The game started from PLAY runs: PLAY brings its window forward.
    Running,
}

/// A line of the launcher log.
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// hh:mm:ss.
    pub time: String,
    pub tone: Tone,
    /// A word shown in the level's colour first ('' none: the whole line takes it).
    pub em: String,
    pub text: String,
}

/// Home's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeView {
    pub state: HomeState,
    /// The status line: its dot, its bold words, the rest.
    pub status: (Tone, String, String),
    pub problem: String,
    pub update_problem: Option<String>,
    /// Release offered by the feed, independent of the cached patch notes.
    pub offered_version: Option<String>,
    pub checking_update: bool,
    pub check_failed: bool,
    pub can_rebuild: bool,
    /// Updating: the download's line and its percent.
    pub progress_label: String,
    pub percent: f64,
    /// The more menu's "Check for updates": None hidden (a build with no feed), else whether it can be pressed.
    pub check_updates: Option<bool>,
    /// (the port's own) A Test connection runs: PLAY waits for it.
    pub testing: bool,
    /// (the port's own) The game's last crash, until the player closes its notice.
    pub crash: Option<CrashNotice>,
}

/// (the port's own) A crash of the game as Home tells it: its reason's sentence and its report's file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrashNotice {
    pub text: String,
    pub report: PathBuf,
}

/// The crash notice's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashButton {
    Close,
    Copy,
    Folder,
}

impl CrashNotice {
    /// Button `b`'s action: Copy report hands on the report's text as it is on disk when pressed (None when it
    /// cannot be read).
    pub fn action(&self, b: CrashButton) -> Option<Action> {
        match b {
            CrashButton::Close => Some(Action::DismissCrash),
            CrashButton::Copy => std::fs::read_to_string(&self.report).ok().map(Action::CopyText),
            CrashButton::Folder => Some(Action::OpenCrashFolder),
        }
    }
}

/// The desktop and Start menu shortcuts (bridge.ts ShortcutState).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts {
    /// Shortcuts can be made (a release's exe; not a dev run).
    pub available: bool,
    pub desktop: bool,
    pub start_menu: bool,
}

/// (the port's own) Where custom games or matchmaking go, as the Online tab's summary says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Relay,
    Epic,
    Lan,
    /// A custom game with no connection: a local lobby, this PC's players and bots.
    Local,
    /// The game signs in still.
    SigningIn,
    /// Matchmaking with the relay and Epic both off.
    Off,
    /// Matchmaking with the relay or Epic on, neither signed in.
    SignedOut,
    /// Matchmaking with the relay reached but running another version of the game, and Epic not signed in.
    RelayVersion,
}

/// (the port's own) The Online tab's summary: where custom games and matchmaking go, from the switches while no game
/// runs, else from the game's own net state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnlineSummary {
    pub custom: Way,
    pub queue: Way,
}

/// The settings' Online tab (launcher.ts drawOnline): the config the program runs on and each backend's line. A
/// `Note` with no text is hidden. The boxes' text is the page's while one has the focus.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnlineSettingsView {
    /// (the port's own) Where custom games and matchmaking go, and a change the running game holds until its lobby
    /// or queue closes.
    pub summary: OnlineSummary,
    pub live: bool,
    pub tested_routes: Option<OnlineSummary>,
    pub held: bool,
    /// The relay's address ('' none), kept while its switch is off; the switch.
    pub relay: String,
    pub relay_on: bool,
    /// (the port's own) online.json's relay ('' none: no hint, no "Use default") and where it is hosted ('' not said).
    pub relay_default: String,
    pub relay_na: String,
    pub region_ms: [Option<u64>; 2],
    pub checking_regions: bool,
    pub relay_region: String,
    /// (the port's own) What the default relay's region means for a far player, under the relay's switch while its
    /// address is the default ('' hidden).
    pub relay_far: String,
    pub eos: bool,
    /// LAN's port; None: LAN is off.
    pub lan: Option<u16>,
    /// The port box's text while it has no focus.
    pub lan_port: String,
    pub direct: bool,
    /// The look at the typed address (launcher.ts relayStatus), and the relay's, Epic's, LAN's and the direct
    /// links' lines.
    pub relay_status: Note,
    /// (the port's own) The look's relay is known with another key than it proved: "Trust new key" under its line.
    pub relay_trust: bool,
    pub relay_now: Note,
    pub epic_now: Note,
    pub lan_now: Note,
    /// The boxes' text is not an address / a port.
    pub relay_bad: bool,
    pub port_bad: bool,
    /// (the port's own) The one line of online play, above the test and the switches: its headline, and what it
    /// means or what to do under it ('' none).
    pub line: Note,
    pub line_detail: String,
    /// The last Test connection's lines (none: not run), and a test under way.
    pub test: Vec<Note>,
    pub testing: bool,
    /// (the port's own) The test's relay is one the player chose, known with another key than it proved: "Trust new
    /// key" under the test's lines.
    pub test_trust: bool,
    /// The Advanced fold (LAN's port and the direct links) is open.
    pub advanced: bool,
}

/// The settings overlay's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsView {
    pub version: String,
    pub shortcut_error: bool,
    pub prebuilt: bool,
    pub copied: Option<bool>,
    pub online: Box<OnlineSettingsView>,
    pub root: String,
    pub beta: Option<String>,
    pub data: (Tone, String),
    pub beta_health: (Tone, String),
    /// A run goes on: the folders and the rebuild wait.
    pub busy: bool,
    pub can_rebuild: bool,
    pub shortcuts: Shortcuts,
}

/// What the launcher shows this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub install: InstallStep,
    pub beta: BetaStep,
    pub build: Build,
    pub home: HomeView,
    pub settings: SettingsView,
    /// The launcher's log lines (kept, not drawn).
    pub log: Vec<LogLine>,
    /// A line at the top about the app's own folder.
    pub app_problem: Option<String>,
    /// The splash waits for the update check.
    pub checking: bool,
    /// (the port's own) The latest releases' notes, the newest first: Home's cards and the notes over it.
    pub notes: Vec<notes::PatchNote>,
    /// (the port's own) The Mods page over Home, and Home's "N mods on".
    pub mods: mods::ModsView,
}

/// The player's choices.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Step 1: the folder picker for the install location.
    PickRoot,
    /// Step 1: the default install location again.
    DefaultRoot,
    /// Step 1's Cancel (setup done before): Home.
    CancelSetup,
    /// Step 1's Continue.
    ToBeta,
    /// Step 2's Back.
    BackToInstall,
    /// Step 2: the folder picker for the beta.
    PickBeta,
    /// Step 2: look for the beta's folders again.
    Detect,
    /// Step 2: a usable folder clicked.
    Choose(PathBuf),
    /// The guide's Steam console button.
    SteamConsole,
    /// The guide's Copy: the depot command to the clipboard.
    CopyDepot,
    /// Step 2's Continue: the build.
    StartBuild,
    /// Step 3's Cancel.
    CancelBuild,
    /// Step 3's Try again.
    Retry,
    /// Step 3's Back to setup.
    BackToSetup,
    /// PLAY (ready: play, through a rebuild when parts are stale; problem: step 2).
    Play,
    /// Home's banner's Locate it.
    Locate,
    /// Rebuild everything (the more menu, the settings).
    Rebuild,
    /// The more menu's "Play without updating" (an update offered).
    PlayNow,
    /// The more menu's "Check for updates".
    CheckUpdates,
    DismissUpdateProblem,
    /// (the port's own) The crash notice's close.
    DismissCrash,
    /// (the port's own) The crash notice's Open folder and the settings' Open crash reports: the reports' folder.
    OpenCrashFolder,
    OpenRoot,
    /// The settings opened: the app refreshes its facts.
    SettingsOpened,
    /// The settings' Move: step 1.
    MoveRoot,
    /// The settings' Change: step 2.
    ChangeBeta,
    ShortcutDesktop,
    ShortcutStartMenu,
    /// The relay box's text, RELAY_TYPE_MS after the last key (launcher.ts oninput): looked at, saved when it
    /// answers; an empty box is saved as no relay.
    RelayTyped(String),
    /// Enter in the relay box: saved at once, then looked at.
    RelayEnter(String),
    /// The port box's text, RELAY_TYPE_MS after the last key / on Enter: saved when it is a port.
    PortTyped(String),
    PortEnter(String),
    /// The relay's, Epic's, LAN's and the direct links' switches clicked.
    ToggleRelay,
    ToggleEos,
    ToggleLan,
    ToggleDirect,
    /// (the port's own) Test connection, its Copy (the result as text to the clipboard), and the Advanced fold.
    TestConnection,
    CopyTest,
    ToggleAdvanced,
    RestoreOnline,
    /// (the port's own) "Trust new key": the relay in the box or the test's, known with another key than it proved
    /// now, kept with the new one.
    TrustRelay,
    /// (the port's own) A text box's Ctrl+C / Ctrl+X: its text to the clipboard.
    CopyText(String),
    /// (the port's own) Enter in step 1's install box and in step 2's folder box: the folder typed or pasted.
    RootTyped(String),
    BetaTyped(String),
    /// (the port's own) The Mods page opened: the app looks at the folder at once.
    ModsOpened,
    /// The "Use mods" switch, a mod's switch (its file), a mod moved to a place of the list.
    ToggleUseMods,
    ToggleMod(String),
    MoveMod(String, usize),
    OpenModsFolder,
    BrowseMods,
    /// The file picker for a .pak or .zip.
    AddMod,
    ApplyMods,
    /// After an apply failed: the game without the mod layer.
    PlayWithoutMods,
    /// The title bar's buttons (launcher.ts win-min, win-close).
    Minimize,
    Close,
}

/// A text box that has the keyboard: the Online tab's two, and (the port's own) the setup steps' folder boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    None,
    Relay,
    Port,
    Root,
    Beta,
}

/// The longest folder path a setup box holds.
const PATH_MAX: usize = 1024;

/// How long after the last key a box's text is looked at (launcher.ts RELAY_TYPE_MS), s.
const TYPE_PAUSE: f64 = 0.6;

/// The overlays and the parts the page keeps between frames.
#[derive(Clone, Debug, Default)]
struct PageState {
    featured: usize,
    sweep: Option<screens::Sweep>,
    guide: bool,
    steam_page: usize,
    copying_depot: bool,
    settings: bool,
    tab: usize,
    menu: bool,
    details: bool,
    /// The body's scroll of each setup step, the log's, the details'.
    scroll: [f32; 3],
    /// (the port's own) The Online tab's scroll (its Advanced fold and test lines open).
    online_scroll: f32,
    connections: bool,
    test_details: bool,
    edit_server: bool,
    reset_network: bool,
    applying_server: bool,
    reveal_advanced: bool,
    confirm_rebuild: bool,
    feedback_at: Option<f64>,
    copied_at: Option<f64>,
    /// The picture's fade in started.
    picture_at: Option<f64>,
    from_setup: Option<f64>,
    reveal_at: Option<f64>,
    /// (the port's own) The patch notes over Home: the release shown (its place in the model's notes), its text's
    /// scroll, and when the cards' pictures' fade in started.
    note: Option<usize>,
    note_scroll: f32,
    issue_scroll: f32,
    note_pictures_at: Option<f64>,
    screen: Screen,
    /// The Online tab's boxes: the focus, their text, and the page clock of the last key in each.
    focus: Focus,
    editor: edit::Editor,
    relay_box: String,
    port_box: String,
    typed_at: [Option<f64>; 2],
    /// (the port's own) The setup steps' folder boxes: the install location, the beta's folder.
    root_box: String,
    root_origin: String,
    rejected_root: Option<String>,
    beta_box: String,
    /// The beta step's problem line was scrolled into view (once each time one appears).
    beta_problem_shown: bool,
    /// (the port's own) The Mods page over Home: open, the mod opened in it (its file), the list's scroll, a row
    /// being dragged, the pointer's button last frame (a press starts a drag).
    mods: bool,
    mod_open: Option<String>,
    mods_scroll: f32,
    library_scroll: f32,
    drag: Option<Drag>,
    was_down: bool,
    /// The scroll bar held by the pointer (any pane's).
    bar: Option<draw::Bar>,
}

/// A mod's row held by the pointer: its file, its place when it was taken, the pointer's y then (page pixels), and
/// whether it moved far enough to be a drag (its release is then no click).
#[derive(Clone, Debug, Default, PartialEq)]
struct Drag {
    file: String,
    from: usize,
    y0: f32,
    moved: bool,
}

impl PageState {
    /// Cancel the topmost interaction first.
    fn escape(&mut self, classic: bool) {
        if classic {
            self.bar = None;
            if self.guide {
                self.guide = false;
                self.copying_depot = false;
                return;
            }
            if self.settings {
                if std::mem::take(&mut self.confirm_rebuild) || std::mem::take(&mut self.reset_network) {
                    return;
                }
                if std::mem::take(&mut self.edit_server) {
                    self.applying_server = false;
                    self.focus = Focus::None;
                    return;
                }
            }
            if self.mods && self.drag.take().is_some() {
                return;
            }
            if self.details && self.screen == Screen::Build {
                self.details = false;
                self.scroll[2] = 0.;
                return;
            }
        }
        self.settings = false;
        self.guide = false;
        self.menu = false;
        self.note = None;
        if self.mod_open.take().is_none() {
            self.mods = false;
        } else if classic {
            self.mods_scroll = self.library_scroll;
        }
        self.drag = None;
    }

    /// Apply edits, then submit folder paths or schedule connection checks.
    fn type_into(&mut self, m: &Model, keys: &[&str], typed: &[char], t: f64, out: &mut Vec<Action>) {
        self.editor.shift = keys.contains(&"LeftShift") || keys.contains(&"RightShift");
        let online = self.settings && self.tab == screens::ONLINE_TAB && (!tree_fort_enabled() || self.connections);
        let open = !self.guide
            && match self.focus {
                Focus::None => false,
                Focus::Relay | Focus::Port => online,
                Focus::Root => !self.settings && m.screen == Screen::Install,
                Focus::Beta => !self.settings && m.screen == Screen::Beta,
            };
        if !open {
            self.focus = Focus::None;
            self.editor.bind(Focus::None, "");
            return;
        }
        let (k, max) = match self.focus {
            Focus::Relay => (0, 255),
            Focus::Port => (1, 5),
            _ => (2, PATH_MAX),
        };
        let text = match self.focus {
            Focus::Relay => &mut self.relay_box,
            Focus::Port => &mut self.port_box,
            Focus::Root => &mut self.root_box,
            _ => &mut self.beta_box,
        };
        self.editor.bind(self.focus, text);
        let edited = self.editor.edit(text, max, keys, typed, out);
        let text = text.clone();
        if k == 0 && tree_fort_enabled() {
            if keys.contains(&"Enter") && !text.trim().is_empty() {
                self.applying_server = true;
                out.push(Action::RelayEnter(text));
            }
            return;
        }
        if k == 2 {
            // (a folder box acts on Enter only, then lets the keyboard go: the box shows the folder the launcher took)
            if keys.contains(&"Enter") {
                self.focus = Focus::None;
                if tree_fort_enabled() {
                    if m.screen == Screen::Beta {
                        self.beta_box.clear();
                    } else {
                        self.rejected_root = Some(text.clone());
                    }
                }
                out.push(if m.screen == Screen::Install { Action::RootTyped(text) } else { Action::BetaTyped(text) });
            }
            return;
        }
        if edited {
            self.typed_at[k] = Some(t);
        }
        if keys.contains(&"Enter") {
            self.typed_at[k] = None;
            out.push(if k == 0 { Action::RelayEnter(text) } else { Action::PortEnter(text) });
        } else if self.typed_at[k].is_some_and(|at| t - at >= TYPE_PAUSE) {
            self.typed_at[k] = None;
            out.push(if k == 0 { Action::RelayTyped(text) } else { Action::PortTyped(text) });
        }
    }
}

/// The two fixed pictures precede the variable-length list of patch note pictures.
const HOME_PICTURE: u32 = 0;
const WORDMARK: u32 = 1;
/// Tree Fort is the default. Set MVS_TREE_FORT_HOME=0 to compare with the previous launcher.
pub fn tree_fort_enabled() -> bool {
    static ENABLED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("MVS_TREE_FORT_HOME").as_deref() != Ok("0"));
    *ENABLED
}
const FORT: u32 = 2;
const FORT_ART: u32 = 3;
const FINN: u32 = 4;
const JAKE: u32 = 5;
const VELMA: u32 = 6;
const RICK: u32 = 7;
const NOTE_PICTURES: u32 = 8;

/// The launcher's page on the GPU.
pub struct LauncherUi {
    painter: Painter,
    fonts: Fonts,
    stars: [Vec<sky::Star>; 3],
    hand: bool,
    page: PageState,
}

impl std::fmt::Debug for LauncherUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LauncherUi").finish_non_exhaustive()
    }
}

impl LauncherUi {
    /// Whether the pointer is over a clickable control in the last frame.
    pub fn hand_cursor(&self) -> bool {
        self.hand
    }

    pub fn new(gpu: &Gpu) -> Result<LauncherUi> {
        let mut painter = Painter::new(gpu)?;
        painter.set_picture(WORDMARK, Some(sky::wordmark_texture(gpu)?.into()));
        Ok(LauncherUi { hand: false, painter, fonts: Fonts::new()?, stars: sky::stars(), page: PageState::default() })
    }

    /// Background and full portraits from the imported store.
    pub fn set_tree_fort(&mut self, shot: Option<[std::sync::Arc<Texture>; 3]>) {
        let [scene, finn, jake] = shot.map_or([None, None, None], |textures| textures.map(Some));
        if scene.is_none() {
            self.set_rail_art([None, None]);
        }
        self.painter.set_picture(FORT, scene);
        self.painter.set_picture(FINN, finn);
        self.painter.set_picture(JAKE, jake);
    }
    /// Settings and Mods can each load without the other portrait.
    pub fn set_rail_art(&mut self, [velma, rick]: [Option<std::sync::Arc<Texture>>; 2]) {
        self.painter.set_picture(VELMA, velma);
        self.painter.set_picture(RICK, rick);
    }

    /// The imported portrait on the preview's news card.
    pub fn set_feature_art(&mut self, art: Option<std::sync::Arc<Texture>>) {
        self.painter.set_picture(FORT_ART, art);
    }

    /// Home's picture (the night Treehouse), or none.
    pub fn set_picture(&mut self, t: Option<std::sync::Arc<Texture>>) {
        if t.is_none() {
            self.page.picture_at = None;
        }
        self.painter.set_picture(HOME_PICTURE, t);
    }

    pub fn has_picture(&self) -> bool {
        self.painter.has_picture(HOME_PICTURE)
    }

    /// (the port's own) The note picture `k` (a `PatchNote`'s `picture`), or none: a card without it shows its
    /// plain face.
    pub fn set_note_picture(&mut self, k: usize, t: Option<std::sync::Arc<Texture>>) {
        self.painter.set_picture(NOTE_PICTURES + k as u32, t);
    }

    /// The patch notes opened at the model's note `k` as a click on its card would (a tool's pictures), or closed.
    pub fn open_note(&mut self, k: Option<usize>) {
        self.page.note = k;
        self.page.note_scroll = 0.0;
    }

    /// (the port's own) The Mods page opened over Home (`file`: the mod opened in it), or closed (None): a tool's
    /// pictures, and a file dropped on the window.
    pub fn open_mods(&mut self, open: Option<Option<String>>) {
        self.page.mods = open.is_some();
        self.page.mod_open = open.flatten();
        self.page.mods_scroll = 0.0;
        self.page.drag = None;
        if self.page.mods {
            self.page.settings = false;
            self.page.menu = false;
            self.page.note = None;
        }
    }

    /// Whether the Mods page is open.
    pub fn mods_open(&self) -> bool {
        self.page.mods
    }

    pub fn connections_open(&self) -> bool {
        self.page.settings && self.page.tab == screens::ONLINE_TAB && self.page.connections
    }

    /// The Online tab's Connection settings page shown, or its Overview (a tool's pictures).
    pub fn show_connections(&mut self, on: bool) {
        self.page.connections = on;
    }

    /// The Online tab scrolled `px` down as the wheel would (a tool's pictures; its draw clamps it to the foot).
    pub fn scroll_online(&mut self, px: f32) {
        self.page.online_scroll = px;
    }

    /// An overlay opened as a click would (a tool's pictures of each screen): the guide, the settings at `tab`
    /// (0 General, 1 Game files, 2 Online, 3 About), the more menu, the build's details.
    pub fn open(&mut self, guide: bool, settings: Option<usize>, menu: bool, details: bool) {
        self.page.guide = guide;
        self.page.settings = settings.is_some();
        self.page.tab = settings.unwrap_or(0);
        self.page.menu = menu;
        self.page.details = details;
    }

    /// One frame of `m` drawn over `target` at the page's clock `t` (s): the player's choices. `pointer` in the
    /// target's pixels; `keys` the keys that went down (Escape closes the overlays).
    #[allow(clippy::too_many_arguments)] // the frame's inputs: gpu, target, model, pointer, keys, typed, clock
    pub fn frame(
        &mut self,
        gpu: &Gpu,
        target: &Texture,
        m: &Model,
        pointer: Pointer,
        keys: &[&str],
        typed: &[char],
        t: f64,
    ) -> Result<Vec<Action>> {
        let (size, s) = fit([target.desc.size[0], target.desc.size[1]]);
        let pointer = Pointer { at: pointer.at.map(|p| [p[0] / s, p[1] / s]), ..pointer };
        if keys.contains(&"Escape") {
            self.page.escape(tree_fort_enabled());
        }
        if self.page.note.is_some_and(|k| k >= m.notes.len()) {
            self.page.note = None;
        }
        if m.screen != self.page.screen {
            if tree_fort_enabled() {
                self.page.from_setup = (self.page.screen == Screen::Build
                    && m.screen == Screen::Home
                    && m.build.verifying
                    && matches!(m.home.state, HomeState::Ready | HomeState::Update))
                .then_some(t);
                self.page.reveal_at = None;
                self.page.root_origin.clear();
                self.page.rejected_root = None;
                self.page.beta_box.clear();
            }
            if m.screen != Screen::Home {
                self.page.settings = false;
                self.page.menu = false;
                self.page.note = None;
                self.page.mods = false;
                self.page.mod_open = None;
                self.page.drag = None;
            }
            if m.screen != Screen::Beta {
                self.page.guide = false;
            }
            self.page.scroll = [0.0; 3];
            self.page.screen = m.screen;
        }
        if self.painter.has_picture(HOME_PICTURE) && self.page.picture_at.is_none() && m.screen == Screen::Home {
            self.page.picture_at = Some(t);
        }
        let pictures = m.notes.iter().any(|n| self.painter.has_picture(NOTE_PICTURES + n.picture as u32));
        if !pictures {
            self.page.note_pictures_at = None;
        } else if self.page.note_pictures_at.is_none() && m.screen == Screen::Home {
            self.page.note_pictures_at = Some(t);
        }
        let mut c = Canvas {
            gpu,
            p: &mut self.painter,
            fonts: &mut self.fonts,
            s,
            size,
            pointer,
            t,
            blocked: false,
            hand: false,
            xf: None,
            pressed: pointer.down && !self.page.was_down,
            bar: self.page.bar.take(),
        };
        let mut out = Vec::new();
        self.page.type_into(m, keys, typed, t, &mut out);
        screens::page(&mut c, m, &mut self.page, &self.stars, &mut out);
        self.hand = c.hand;
        // (a bar let go of is dropped)
        self.page.bar = c.bar.filter(|_| pointer.down);
        if !pointer.down {
            self.page.editor.pressed = false;
            self.page.editor.dragging = false;
        }
        self.page.was_down = pointer.down;
        self.painter.draw(gpu, target)?;
        Ok(out)
    }
}

/// hh:mm:ss of the local time now (launcher.ts clock).
pub fn clock_now() -> String {
    clock(local_seconds())
}

/// hh:mm:ss of the local time `at` was (a log line's time).
pub fn clock_at(at: std::time::SystemTime) -> String {
    let ago = std::time::SystemTime::now().duration_since(at).map_or(0, |d| d.as_secs());
    clock(local_seconds() + 86_400 - ago % 86_400)
}

/// hh:mm:ss of seconds since midnight.
pub fn clock(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600 % 24, secs / 60 % 60, secs % 60)
}

/// The local time of day, s (the system's local time; UTC when it cannot be read).
#[cfg(windows)]
fn local_seconds() -> u64 {
    // SAFETY: GetLocalTime only reads the clock.
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    u64::from(st.wHour) * 3600 + u64::from(st.wMinute) * 60 + u64::from(st.wSecond)
}

/// Linux: the local time of day, s, that `localtime_r` gives for `time(NULL)` (the zone `TZ` names, else
/// `/etc/localtime`); UTC when it cannot be read.
#[cfg(not(windows))]
fn local_seconds() -> u64 {
    // SAFETY: time with a null pointer only returns the clock; localtime_r writes only the tm it is given.
    let local = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&now, &mut tm).is_null()).then_some(tm)
    };
    match local {
        Some(tm) => (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec) as u64,
        None => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() % 86_400),
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::{Focus, PageState};

    #[test]
    fn play_hand_follows_the_live_part_of_the_split_button() {
        use super::{Gpu, HomeState, LauncherUi, Model, Pointer, Screen, tree_fort_enabled};
        use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
        use mvs_render::gpu::{TexDesc, TexKind, TexViews};

        if !tree_fort_enabled() {
            return;
        }
        let Ok(gpu) = Gpu::new(None, false) else {
            eprintln!("No GPU for the launcher cursor check");
            return;
        };
        let target = gpu
            .texture(
                &TexDesc {
                    kind: TexKind::D2,
                    size: [1100, 660, 1],
                    mips: 1,
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    views: TexViews { rtv: true, srv: true, ..Default::default() },
                },
                &[],
            )
            .unwrap();
        let mut ui = LauncherUi::new(&gpu).unwrap();
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        for (state, x, hand) in [
            (HomeState::Ready, 150., true),
            (HomeState::Rebuild, 150., false),
            (HomeState::Rebuild, 340., true),
            (HomeState::Ready, 600., false),
        ] {
            m.home.state = state;
            let pointer = Pointer { at: Some([x, 560.]), down: false, click: false, wheel: 0. };
            let actions = ui.frame(&gpu, &target, &m, pointer, &[], &[], 1.).unwrap();
            assert!(actions.is_empty());
            assert_eq!(ui.hand_cursor(), hand, "{state:?} at {x}");
        }
    }

    #[test]
    fn escape_cancels_the_prompt_before_leaving_settings() {
        let mut st = PageState { settings: true, confirm_rebuild: true, ..Default::default() };
        st.escape(true);
        assert!(st.settings && !st.confirm_rebuild);
        st.edit_server = true;
        st.focus = Focus::Relay;
        st.escape(true);
        assert!(st.settings && !st.edit_server && st.focus == Focus::None);
        st.escape(true);
        assert!(!st.settings);
    }

    #[test]
    fn escape_returns_to_the_previous_mod_row() {
        let mut st =
            PageState { mods: true, library_scroll: 275., mod_open: Some("example".into()), ..Default::default() };
        st.escape(true);
        assert!(st.mods && st.mod_open.is_none());
        assert_eq!(st.mods_scroll, 275.);
        st.escape(true);
        assert!(!st.mods);
    }
}

#[cfg(test)]
mod crash_tests {
    use super::{Action, CrashButton, CrashNotice};

    /// The crash notice's buttons: its close, Open folder, and Copy report with the report's text read when pressed
    /// (nothing when the file is gone).
    #[test]
    fn the_crash_notices_buttons_ask_their_actions() {
        let dir = std::env::temp_dir().join(format!("mvs-ui-crash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let report = dir.join("2026-12-19 14-03-22.txt");
        let n = CrashNotice { text: "MVS Classic hit a bug and had to close.".into(), report: report.clone() };
        assert_eq!(n.action(CrashButton::Close), Some(Action::DismissCrash));
        assert_eq!(n.action(CrashButton::Folder), Some(Action::OpenCrashFolder));
        assert_eq!(n.action(CrashButton::Copy), None);
        std::fs::write(&report, "MVS Classic closed unexpectedly.\n\nprogram: game\n").unwrap();
        assert_eq!(
            n.action(CrashButton::Copy),
            Some(Action::CopyText("MVS Classic closed unexpectedly.\n\nprogram: game\n".into()))
        );
        // (written over by the launcher after the notice was made: the text as it is now)
        std::fs::write(&report, "ended: exit code 101 (a panic)\n").unwrap();
        assert_eq!(n.action(CrashButton::Copy), Some(Action::CopyText("ended: exit code 101 (a panic)\n".into())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::{Action, Focus, Model, PageState, Screen, local_seconds};

    /// The setup's folder boxes: typed and pasted characters, Ctrl+C / Ctrl+X / Ctrl+Backspace, and Enter that hands
    /// the folder on and lets the keyboard go; a box of another screen takes nothing.
    #[test]
    fn a_folder_box_takes_typing_copy_and_enter() {
        let m = Model { screen: Screen::Install, ..Model::default() };
        let mut st = PageState { focus: Focus::Root, ..PageState::default() };
        let mut out = Vec::new();
        let typed: Vec<char> = "D:\\Games".chars().collect();
        st.type_into(&m, &[], &typed, 0.0, &mut out);
        assert_eq!((st.root_box.as_str(), out.len()), ("D:\\Games", 0));
        st.type_into(&m, &[], &['\u{1}', '\u{3}'], 0.0, &mut out);
        assert_eq!(out.pop(), Some(Action::CopyText("D:\\Games".into())));
        assert_eq!(st.root_box, "D:\\Games");
        st.type_into(&m, &[], &['\u{18}'], 0.0, &mut out);
        assert_eq!(out.pop(), Some(Action::CopyText("D:\\Games".into())));
        assert!(st.root_box.is_empty());
        st.type_into(&m, &[], &['E', ':', '\\'], 0.0, &mut out);
        st.type_into(&m, &["BackSpace"], &['\u{7f}'], 0.0, &mut out);
        assert!(st.root_box.is_empty());
        st.type_into(&m, &[], &['F', ':', '\\', 'x'], 0.0, &mut out);
        st.type_into(&m, &["BackSpace"], &[], 0.0, &mut out);
        st.type_into(&m, &["Enter"], &[], 0.0, &mut out);
        assert_eq!(out, vec![Action::RootTyped("F:\\".into())]);
        assert_eq!(st.focus, Focus::None);
        // the beta's box on step 1: dropped
        st.focus = Focus::Beta;
        st.type_into(&m, &["Enter"], &['x'], 0.0, &mut out);
        assert_eq!((st.focus, st.beta_box.as_str(), out.len()), (Focus::None, "", 1));
    }

    /// The offset from UTC, s, of the zone `TZ` names: `UTC` or `Etc/GMT±N` (POSIX signs: `Etc/GMT+5` is UTC-5).
    fn tz_offset() -> i64 {
        let tz = std::env::var("TZ").expect("run with TZ set, e.g. TZ=Etc/GMT+5");
        match tz.as_str() {
            "UTC" | "Etc/UTC" => 0,
            _ => {
                let n = tz.strip_prefix("Etc/GMT").expect("TZ is UTC or Etc/GMT+N / Etc/GMT-N");
                -n.parse::<i64>().expect("TZ's hour offset") * 3600
            }
        }
    }

    /// The UTC time of day, s.
    fn utc_seconds() -> i64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
        (now.as_secs() % 86_400) as i64
    }

    // Ignored: it reads the process's TZ, which a test cannot set safely (set_var in a threaded test binary), so it
    // runs on its own with TZ given from outside: `TZ=Etc/GMT+5 <test binary> --ignored local_seconds_follows_tz`.
    #[test]
    #[ignore]
    fn local_seconds_follows_tz() {
        let offset = tz_offset();
        let before = utc_seconds();
        let local = local_seconds() as i64;
        let after = utc_seconds();
        let shifted = |utc: i64| (utc + offset).rem_euclid(86_400);
        assert!(
            local == shifted(before) || local == shifted(after),
            "local {local} s, UTC {before} s shifted by {offset} s is {}",
            shifted(before)
        );
    }
}
