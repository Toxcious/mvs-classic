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
mod edit;
pub mod fonts;
pub mod import_view;
mod library;
pub mod mods;
pub mod notes;
pub mod paint;
mod screens;
mod sky;
pub mod words;

use std::path::PathBuf;

use mvs_render::gpu::{Gpu, Texture};
use mvs_settings::ModTab;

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
    /// The install location is inside the chosen Open Beta folder.
    pub overlap: bool,
    pub default_inside_beta: bool,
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
    pub recovering: bool,
    /// A report can be copied after setup or a rebuild fails.
    pub diagnostics: bool,
    pub copied: Option<bool>,
    /// Setup's build stopped with this message. Rebuilds report failures on Home.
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

/// A full rebuild from Game files can fail while the current files are still playable.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayProblem {
    Play(String),
    Rebuild(String),
}

impl PlayProblem {
    pub fn message(&self) -> &str {
        match self {
            Self::Play(msg) | Self::Rebuild(msg) => msg,
        }
    }
}

/// Home's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeView {
    pub state: HomeState,
    /// The status line: its dot, its bold words, the rest.
    pub status: (Tone, String, String),
    pub problem: String,
    pub play_problem: Option<PlayProblem>,
    pub update_problem: Option<String>,
    /// (the port's own) The update problem is one the player gets past by unzipping the release: its page offered.
    pub update_by_hand: bool,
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

/// (the port's own) A match server's ping on the Online page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ping {
    #[default]
    Checking,
    Ms(u64),
    NoAnswer,
    /// It answered, and takes no matches of this version of the game.
    OtherVersion,
}

/// (the port's own) A match server's row on the Online page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerRow {
    pub address: String,
    /// Its name ('' none: a player's own, shown by its address).
    pub name: String,
    pub on: bool,
    /// The player added it and can remove it.
    pub added: bool,
    pub ping: Ping,
}

/// The settings' Online page: the config the program runs on and each backend's line. A `Note` with no text is
/// hidden. The boxes' text is the page's while one has the focus.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnlineSettingsView {
    /// (the port's own) The one line of online play at the top, and what it means or what to do under it ('' none).
    pub line: Note,
    pub line_detail: String,
    /// (the port's own) A change the running game holds until its lobby or queue closes.
    pub held: bool,
    /// (the port's own) The match servers, the main one first; no more can be added.
    pub servers: Vec<ServerRow>,
    pub servers_full: bool,
    /// (the port's own) Why the address typed was not added, and how many were since the launcher opened (each closes
    /// the page's box).
    pub add_note: Note,
    pub added: u32,
    pub eos: bool,
    /// Epic's and LAN's lines.
    pub epic_now: Note,
    pub lan_now: Note,
    /// LAN's port; None: LAN is off.
    pub lan: Option<u16>,
    /// The port box's text while it has no focus, and whether what was typed is no port.
    pub lan_port: String,
    pub port_bad: bool,
    pub direct: bool,
    /// The last Test connection's lines (none: not run), and a test under way.
    pub test: Vec<Note>,
    pub testing: bool,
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

#[cfg(feature = "custom-fighters")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FighterView {
    pub folder: String,
    pub checking: bool,
    pub on: bool,
    pub note: String,
    /// The fighter to replace waits for the player's answer.
    pub replace: Option<FighterSwap>,
    pub rows: Vec<FighterRow>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FighterName {
    pub name: String,
    pub creator: String,
    pub version: u32,
}
/// Two versions with one id. Anyone can give a mod the id of another creator's.
#[derive(Clone, Debug, PartialEq)]
pub struct FighterSwap {
    pub old: FighterName,
    pub new: FighterName,
}
#[cfg(feature = "custom-fighters")]
#[derive(Clone, Debug, PartialEq)]
pub struct FighterRow {
    /// Installed through the launcher and eligible for replacement.
    pub managed: bool,
    pub portrait: Option<std::sync::Arc<crate::element::LabAtlas>>,
    pub id: String,
    pub name: String,
    pub creator: String,
    pub page: String,
    pub version: u32,
    pub on: bool,
}
#[cfg(feature = "custom-fighters")]
#[derive(Clone, Debug, PartialEq)]
pub enum FighterAction {
    Master,
    Toggle(String),
    Confirm,
    Cancel,
}

/// One category of gameplay mods. The launcher owns validation and file changes.
#[derive(Debug, Default, PartialEq)]
pub struct LibraryView {
    pub on: bool,
    pub checking: bool,
    pub notes: Vec<Note>,
    pub replace: Option<FighterSwap>,
    pub rows: Vec<LibraryRow>,
}

impl Clone for LibraryView {
    fn clone(&self) -> Self {
        Self {
            on: self.on,
            checking: self.checking,
            notes: self.notes.clone(),
            replace: self.replace.clone(),
            rows: self.rows.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        // The launcher refreshes these every frame. Reuse unchanged rows and strings between scans.
        self.on = source.on;
        self.checking = source.checking;
        if self.rows != source.rows {
            self.rows.clone_from(&source.rows);
        }
        if self.notes != source.notes {
            self.notes.clone_from(&source.notes);
        }
        if self.replace != source.replace {
            self.replace.clone_from(&source.replace);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryRow {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub on: bool,
    pub included: bool,
    pub managed: bool,
    /// A failed check blocks enabling this entry. Its owner can still turn it off.
    pub problem: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LibraryAction {
    Master,
    Toggle(String),
    Confirm,
    Cancel,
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
    pub adding_mod: bool,
    /// A ZIP copied into the library is offered once, before extraction.
    pub archive: Option<String>,
    #[cfg(feature = "custom-fighters")]
    pub fighters: FighterView,
    pub stages: LibraryView,
    pub rules: LibraryView,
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
    /// Step 2: restore the default install location or pick another if the default also overlaps.
    UseRecommended,
    /// Copy the last failed build's diagnostics.
    CopyDiagnostics,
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
    DismissPlayProblem,
    DismissUpdateProblem,
    /// (the port's own) The update problem's Download update: the release's web page.
    OpenUpdatePage,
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
    /// (the port's own) Add in the box for a match server's address, or Enter in it.
    AddServer(String),
    /// (the port's own) The match server at this address: its Remove, its switch.
    RemoveServer(String),
    ToggleServer(String),
    /// The port box's text, saved a moment after the last key / on Enter: saved when it is a port.
    PortTyped(String),
    PortEnter(String),
    /// Epic's, LAN's and the direct links' switches clicked.
    ToggleEos,
    ToggleLan,
    ToggleDirect,
    /// (the port's own) Test connection, and its Copy (the result as text to the clipboard).
    TestConnection,
    CopyTest,
    RestoreOnline,
    /// (the port's own) A text box's Ctrl+C / Ctrl+X: its text to the clipboard.
    CopyText(String),
    /// (the port's own) Enter in step 1's install box and in step 2's folder box: the folder typed or pasted.
    RootTyped(String),
    BetaTyped(String),
    /// (the port's own) The Mods page opened: the app looks at the folder at once.
    ModsOpened,
    InstallArchive(bool),
    ReplaceCosmetic(bool),
    #[cfg(feature = "custom-fighters")]
    Fighters(FighterAction),
    Stages(LibraryAction),
    Rules(LibraryAction),
    /// Pause or resume cosmetics without changing any individual switch.
    ToggleUseMods,
    ToggleMod(String),
    MoveMod(String, usize),
    BrowseMods,
    ModdingGuide,
    OpenModsFolder,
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
    /// The Online page's box for a match server's address.
    Server,
    Port,
    Root,
    Beta,
}

/// The longest folder path a setup box holds.
const PATH_MAX: usize = 1024;

/// How long after the last key a box's text is looked at, s.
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
    /// (the port's own) The Online page's scroll, and its test lines open.
    online_scroll: f32,
    test_details: bool,
    /// (the port's own) The box for a match server's address is open; `OnlineSettingsView::added` as last seen.
    add_server: bool,
    servers_added: u32,
    /// Whether that box was open, and with a line on what is wrong, at the last frame.
    add_shown: (bool, bool),
    reset_network: bool,
    confirm_rebuild: bool,
    rebuild_space: Option<String>,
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
    /// The Online page's boxes: the focus, their text, and the page clock of the last key in the port's.
    focus: Focus,
    editor: edit::Editor,
    server_box: String,
    /// The text last tried with Add or Enter.
    server_tried: String,
    port_box: String,
    typed_at: Option<f64>,
    /// (the port's own) The setup steps' folder boxes: the install location, the beta's folder.
    root_box: String,
    root_origin: String,
    rejected_root: Option<String>,
    beta_box: String,
    /// The beta step's problem line was scrolled into view (once each time one appears).
    beta_problem_shown: bool,
    mods: bool,
    mod_tab: ModTab,
    mod_cursor: library::Cursor,
    mod_review: Option<(ModTab, FighterSwap)>,
    mods_scroll: f32,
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
                if std::mem::take(&mut self.add_server) {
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
        self.mods = false;
        self.drag = None;
    }

    /// Apply edits, then submit folder paths or schedule connection checks.
    fn type_into(&mut self, m: &Model, keys: &[&str], typed: &[char], t: f64, out: &mut Vec<Action>) {
        self.editor.shift = keys.contains(&"LeftShift") || keys.contains(&"RightShift");
        let online = self.settings && self.tab == screens::ONLINE_TAB;
        let open = !self.guide
            && match self.focus {
                Focus::None => false,
                Focus::Server => online && self.add_server,
                Focus::Port => online,
                Focus::Root => !self.settings && m.screen == Screen::Install,
                Focus::Beta => !self.settings && m.screen == Screen::Beta,
            };
        if !open {
            self.focus = Focus::None;
            self.editor.bind(Focus::None, "");
            return;
        }
        let max = match self.focus {
            Focus::Server => 255,
            Focus::Port => 5,
            _ => PATH_MAX,
        };
        let text = match self.focus {
            Focus::Server => &mut self.server_box,
            Focus::Port => &mut self.port_box,
            Focus::Root => &mut self.root_box,
            _ => &mut self.beta_box,
        };
        self.editor.bind(self.focus, text);
        let edited = self.editor.edit(text, max, keys, typed, out);
        let text = text.clone();
        if self.focus == Focus::Server {
            if keys.contains(&"Enter") && !text.trim().is_empty() {
                self.server_tried.clone_from(&text);
                out.push(Action::AddServer(text));
            }
            return;
        }
        if self.focus != Focus::Port {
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
            self.typed_at = Some(t);
        }
        if keys.contains(&"Enter") {
            self.typed_at = None;
            out.push(Action::PortEnter(text));
        } else if self.typed_at.is_some_and(|at| t - at >= TYPE_PAUSE) {
            self.typed_at = None;
            out.push(Action::PortTyped(text));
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
/// Keep the portrait cache bounded and separate from patch notes.
pub const FIGHTER_PICTURES: usize = 64;
const NOTE_PICTURES: u32 = 8 + FIGHTER_PICTURES as u32;

/// The launcher's page on the GPU.
pub struct LauncherUi {
    painter: Painter,
    #[cfg(feature = "custom-fighters")]
    portraits: Vec<Option<std::sync::Arc<crate::element::LabAtlas>>>,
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
        Ok(LauncherUi {
            #[cfg(feature = "custom-fighters")]
            portraits: Vec::new(),
            hand: false,
            painter,
            fonts: Fonts::new()?,
            stars: sky::stars(),
            page: PageState::default(),
        })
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

    /// Show or close the Mod Library and clear transient row interactions.
    pub fn open_mods(&mut self, open: bool) {
        self.page.mod_cursor = library::Cursor::default();
        self.page.mods = open;
        self.page.mods_scroll = 0.0;
        self.page.drag = None;
        if self.page.mods {
            self.page.settings = false;
            self.page.menu = false;
            self.page.note = None;
        }
    }

    pub fn mod_tab(&self) -> ModTab {
        self.page.mod_tab
    }

    pub fn set_mod_tab(&mut self, tab: ModTab) {
        self.page.select_mod_tab(tab);
    }

    #[cfg(feature = "custom-fighters")]
    fn upload_portraits(&mut self, gpu: &Gpu, rows: &[FighterRow]) {
        let count = rows.len().min(FIGHTER_PICTURES);
        for i in count..self.portraits.len() {
            self.painter.set_picture(8 + i as u32, None);
        }
        self.portraits.resize(count, None);
        for (i, (old, row)) in self.portraits.iter_mut().zip(rows).enumerate() {
            match (&old, &row.portrait) {
                (Some(a), Some(b)) if std::sync::Arc::ptr_eq(a, b) => continue,
                (None, None) => continue,
                _ => {}
            }
            let texture = row
                .portrait
                .as_ref()
                .and_then(|p| paint::picture_texture(gpu, p.size[0], p.size[1], &p.pixels).ok().map(Into::into));
            self.painter.set_picture(8 + i as u32, texture);
            old.clone_from(&row.portrait);
        }
    }

    /// Whether the Mods page is open.
    pub fn mods_open(&self) -> bool {
        self.page.mods
    }

    /// Whether the settings' Online page is open.
    pub fn online_open(&self) -> bool {
        self.page.settings && self.page.tab == screens::ONLINE_TAB
    }

    /// The Online page's box for a server's address open with `text` in it, or closed (a tool's pictures).
    pub fn show_add_server(&mut self, text: Option<&str>) {
        self.page.add_server = text.is_some();
        self.page.server_box = text.unwrap_or_default().to_owned();
        self.page.server_tried.clone_from(&self.page.server_box);
    }

    /// The Online page's test lines shown (a tool's pictures).
    pub fn show_test_details(&mut self, on: bool) {
        self.page.test_details = on;
    }

    /// The Online tab scrolled `px` down as the wheel would (a tool's pictures; its draw clamps it to the foot).
    pub fn scroll_online(&mut self, px: f32) {
        self.page.online_scroll = px;
    }

    /// The space check declined the full rebuild. Keep the confirmation open for a retry or Cancel.
    pub fn rebuild_space_short(&mut self, message: String) {
        self.page.settings = true;
        self.page.confirm_rebuild = true;
        self.page.rebuild_space = Some(message);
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
        let mut pointer = Pointer { at: pointer.at.map(|p| [p[0] / s, p[1] / s]), ..pointer };
        let mut out = Vec::new();
        if !self.page.mods {
            self.page.mod_cursor = library::Cursor::default();
            self.page.mod_review = None;
        }
        if self.page.mods && m.screen == Screen::Home {
            if self.page.review_changed(m) {
                // A click intended for the previous frame must not accept a replacement.
                pointer.click = false;
            } else {
                self.page.mod_keys(m, keys, pointer, &mut out);
            }
        } else if keys.contains(&"Escape") {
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
                self.page.drag = None;
            }
            if m.screen != Screen::Beta {
                self.page.guide = false;
            }
            self.page.scroll = [0.0; 3];
            self.page.screen = m.screen;
        }
        #[cfg(feature = "custom-fighters")]
        if self.page.mods {
            self.upload_portraits(gpu, &m.fighters.rows);
        } else if !self.portraits.is_empty() {
            self.upload_portraits(gpu, &[]);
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
        self.page.type_into(m, keys, typed, t, &mut out);
        screens::page(&mut c, m, &mut self.page, &self.stars, &mut out);
        if self.page.mods {
            self.page.mods_scroll = (self.page.mods_scroll + self.page.mod_cursor.adjust).max(0.);
            self.page.mod_cursor.adjust = 0.;
        }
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
    use super::{Focus, Gpu, HomeState, LauncherUi, Model, PageState, Pointer, Screen, Texture, tree_fort_enabled};

    fn launcher() -> Option<(Gpu, Texture, LauncherUi)> {
        if !tree_fort_enabled() {
            return None;
        }
        launcher_for_current_layout()
    }

    fn launcher_for_current_layout() -> Option<(Gpu, Texture, LauncherUi)> {
        use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
        use mvs_render::gpu::{TexDesc, TexKind, TexViews};

        let Ok(gpu) = Gpu::new(None, false) else {
            eprintln!("No GPU for the launcher navigation check");
            return None;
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
        let ui = LauncherUi::new(&gpu).unwrap();
        Some((gpu, target, ui))
    }

    #[test]
    fn setup_offers_a_separate_destination_and_a_report_on_failure() {
        use super::{Action, words as w};
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Beta, ..Model::default() };
        m.beta.chosen = Some("D:/Beta".into());
        m.beta.sources = Some(Vec::new());
        m.beta.overlap = true;
        let mut click = |m: &Model, x, y| {
            let at = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, m, at, &[], &[], 1.).unwrap()
        };
        assert_eq!(click(&m, 960., 570.), [Action::UseRecommended]);
        m.beta.default_inside_beta = true;
        assert_eq!(click(&m, 960., 570.), [Action::UseRecommended]);
        m.beta.overlap = false;
        assert_eq!(click(&m, 960., 570.), [Action::StartBuild]);
        m.screen = Screen::Build;
        m.build.recovering = true;
        assert_eq!(click(&m, 980., 570.), [Action::CancelBuild]);
        m.build.recovering = false;
        m.build.stopped = Some(w::BUILD_CRASH.into());
        assert!(click(&m, 650., 570.).is_empty());
        m.build.diagnostics = true;
        assert_eq!(click(&m, 650., 570.), [Action::CopyDiagnostics]);
        assert_eq!(click(&m, 850., 570.), [Action::BackToSetup]);
        assert_eq!(click(&m, 980., 570.), [Action::Retry]);
        m.screen = Screen::Home;
        m.home.play_problem = Some(super::PlayProblem::Rebuild("Test".into()));
        assert_eq!(click(&m, 100., 325.), [Action::CopyDiagnostics]);
        m.home.can_rebuild = true;
        m.settings.can_rebuild = true;
        assert_eq!(click(&m, 230., 350.), [Action::CopyDiagnostics]);
        assert_eq!(click(&m, 100., 350.), [Action::SettingsOpened]);
        assert!(ui.page.settings && ui.page.tab == 1 && ui.page.confirm_rebuild);
        let confirm = Pointer { at: Some([990., 550.]), click: true, ..Pointer::default() };
        assert_eq!(ui.frame(&gpu, &target, &m, confirm, &[], &[], 2.).unwrap(), [Action::Rebuild]);
    }

    #[test]
    fn a_play_problem_can_be_retried_or_dismissed_even_with_an_update() {
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.home.play_problem = Some(super::PlayProblem::Play(super::words::rebuild_space_short("60 MB", "147 MB")));
        let mut click = |m: &Model, x, y| {
            let at = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, m, at, &[], &[], 1.).unwrap()
        };
        assert_eq!(click(&m, 150., 560.), [super::Action::Play]);
        assert_eq!(click(&m, 350., 239.), [super::Action::DismissPlayProblem]);

        m.home.state = HomeState::Update;
        m.home.play_problem = Some(super::PlayProblem::Play(super::words::game_not_started("test")));
        assert_eq!(click(&m, 350., 239.), [super::Action::DismissPlayProblem]);
        assert_eq!(click(&m, 90., 460.), [super::Action::PlayNow]);

        m.home.update_problem = Some("offline".to_owned());
        m.home.check_failed = true;
        m.home.check_updates = Some(true);
        assert_eq!(click(&m, 90., 460.), [super::Action::PlayNow]);
        assert_eq!(click(&m, 350., 239.), [super::Action::DismissPlayProblem]);
        m.home.play_problem = None;
        assert_eq!(click(&m, 90., 460.), [super::Action::CheckUpdates]);
        assert_eq!(click(&m, 350., 239.), [super::Action::DismissUpdateProblem]);

        // a failed copy: its download in reach however long the reason, also before the feed offers the release
        m.home.check_failed = false;
        m.home.update_by_hand = true;
        m.home.update_problem = Some(super::words::update_not_installed("0.1.1", &"long/".repeat(200)));
        for state in [HomeState::Update, HomeState::Ready] {
            m.home.state = state;
            assert_eq!(click(&m, 90., 460.), [super::Action::OpenUpdatePage]);
            assert_eq!(click(&m, 350., 239.), [super::Action::DismissUpdateProblem]);
        }
    }

    #[test]
    fn a_full_rebuild_short_on_space_keeps_the_confirmation_and_play_stays_available() {
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.home.can_rebuild = true;
        m.settings.can_rebuild = true;
        ui.open(false, Some(1), false, false);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let click = |ui: &mut LauncherUi, x, y, t| {
            let at = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, &m, at, &[], &[], t).unwrap()
        };
        assert!(click(&mut ui, 410., 550., 1.).is_empty());
        assert_eq!(click(&mut ui, 990., 550., 2.), [super::Action::Rebuild]);
        ui.rebuild_space_short(super::words::rebuild_space_short("1.2 GB", "8.0 GB"));
        assert!(ui.page.settings && ui.page.confirm_rebuild && ui.page.rebuild_space.is_some());
        assert_eq!(click(&mut ui, 990., 550., 3.), [super::Action::Rebuild]);
        ui.rebuild_space_short(super::words::rebuild_space_short("1.2 GB", "8.0 GB"));
        assert!(click(&mut ui, 410., 550., 4.).is_empty());
        assert!(!ui.page.confirm_rebuild);
        assert!(click(&mut ui, 80., 70., 5.).is_empty());
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 5.1).unwrap();
        assert_eq!(click(&mut ui, 150., 560., 6.), [super::Action::Play]);
    }

    #[test]
    fn online_switches_accept_the_left_edge_but_lock_the_last_connection() {
        use super::{Action, ServerRow};
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.settings.online.servers.push(ServerRow { address: "example.org".into(), on: true, ..Default::default() });
        ui.open(false, Some(2), false, false);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let mut click = |m: &Model, y| {
            let at = Pointer { at: Some([988., y]), click: true, ..Default::default() };
            let actions = ui.frame(&gpu, &target, m, at, &[], &[], 1.).unwrap();
            assert_eq!(ui.hand_cursor(), !actions.is_empty());
            actions
        };
        assert!(click(&m, 346.).is_empty());
        assert_eq!(click(&m, 406.), [Action::ToggleEos]);
        m.settings.online.eos = true;
        assert_eq!(click(&m, 346.), [Action::ToggleServer("example.org".into())]);
        m.settings.online.servers[0].on = false;
        assert!(click(&m, 406.).is_empty());
    }

    #[test]
    fn play_hand_follows_the_live_part_of_the_split_button() {
        let Some((gpu, target, mut ui)) = launcher() else { return };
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

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn fighter_controls_wait_for_the_check_and_keep_paused_rows_locked() {
        use super::{Action::Fighters, FighterAction as A, FighterRow};

        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        ui.open_mods(true);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let mut click = |m: &Model, x, y| {
            let at = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, m, at, &[], &[], 1.).unwrap()
        };
        assert!(click(&m, 1030., 213.).is_empty());
        assert!(click(&m, 1000., 618.).is_empty());
        assert_eq!(click(&m, 1000., 96.), [super::Action::OpenModsFolder]);
        assert!(click(&m, 800., 96.).is_empty());
        m.fighters.checking = true;
        assert_eq!(click(&m, 1000., 96.), [super::Action::OpenModsFolder]);
        m.fighters.checking = false;
        m.fighters.on = true;
        let id = String::from("mod.test.launcher");
        m.fighters.rows.push(FighterRow {
            managed: true,
            id: id.clone(),
            portrait: None,
            name: "Example".into(),
            creator: String::new(),
            page: String::new(),
            version: 1,
            on: true,
        });
        let row = 220.;
        m.fighters.on = false;
        assert!(click(&m, 1030., row).is_empty());
        assert_eq!(click(&m, 1000., 618.), [Fighters(A::Master)]);
        m.fighters.on = true;
        assert_eq!(click(&m, 1030., row), [Fighters(A::Toggle(id))]);
        assert!(click(&m, 945., row).is_empty());
        assert_eq!(click(&m, 1000., 618.), [Fighters(A::Master)]);
        m.fighters.checking = true;
        assert!(click(&m, 1000., 618.).is_empty());
        assert!(click(&m, 1030., row + 30.).is_empty());
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn paused_cosmetics_keep_their_selection_and_only_failures_offer_a_fallback() {
        use super::{
            Action,
            mods::{Applied, ModRow},
        };
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.mods.rows.push(ModRow { file: "a.pak".into(), on: true, ..Default::default() });
        m.mods.applied = Applied::Pending;
        ui.open_mods(true);
        ui.set_mod_tab(super::ModTab::Cosmetics);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let mut click = |m: &Model, x, y| {
            let p = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, m, p, &[], &[], 1.).unwrap()
        };
        assert!(click(&m, 1030., 220.).is_empty());
        assert!(click(&m, 1000., 560.).is_empty());
        assert_eq!(click(&m, 440., 618.), [Action::ModdingGuide]);
        assert_eq!(click(&m, 1000., 618.), [Action::ToggleUseMods]);
        m.mods.use_mods = true;
        assert_eq!(click(&m, 1030., 220.), [Action::ToggleMod("a.pak".into())]);
        assert!(click(&m, 880., 618.).is_empty());
        m.mods.applied = Applied::Failed("test".into());
        assert_eq!(click(&m, 1000., 560.), [Action::PlayWithoutMods]);
        assert_eq!(click(&m, 440., 618.), [Action::ModdingGuide]);
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn cosmetic_replacement_handles_one_answer_per_frame() {
        use super::{Action, FighterName, FighterSwap};
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        ui.open_mods(true);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let name = |n| FighterName { name: super::words::cosmetic_copy("Voice.pak", n), ..Default::default() };
        m.mods.replace = Some(FighterSwap { old: name(5000000), new: name(6500000) });
        let mut click = |x, keys: &[&str]| {
            let p = Pointer { at: Some([x, 269.]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, &m, p, keys, &[], 1.).unwrap()
        };
        assert!(click(400., &[]).is_empty());
        assert_eq!(click(400., &["Escape"]), [Action::ReplaceCosmetic(false)]);
        assert_eq!(click(400., &[]), [Action::ReplaceCosmetic(true)]);
        assert_eq!(click(495., &[]), [Action::ReplaceCosmetic(false)]);
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn cosmetic_clicks_stay_in_the_list_and_drag_reorders() {
        use super::{Action, mods::ModRow};
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.mods.use_mods = true;
        m.mods.rows = ["a.pak", "b.pak"]
            .into_iter()
            .map(|name| ModRow { file: name.into(), name: name.into(), on: true, ..Default::default() })
            .collect();
        // Two long words force a wrapped warning. The second switch and the drop point move with it.
        m.mods.rows[0].clashes.push(format!("{0} {0}", "X".repeat(48)));
        ui.open_mods(true);
        ui.set_mod_tab(super::ModTab::Cosmetics);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let click = |ui: &mut LauncherUi, x, y| {
            let p = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, &m, p, &[], &[], 1.).unwrap()
        };
        assert_eq!(click(&mut ui, 1030., 275.), [Action::ToggleMod("a.pak".into())]);
        assert!(click(&mut ui, 945., 275.).is_empty());
        assert!(click(&mut ui, 1030., 355.).is_empty());
        assert!(ui.mods_open() && ui.mod_tab() == super::ModTab::Cosmetics);
        assert_eq!(click(&mut ui, 1030., 437.), [Action::ToggleMod("b.pak".into())]);
        assert_eq!(click(&mut ui, 1000., 618.), [Action::ToggleUseMods]);
        for active in [true, false] {
            m.mods.use_mods = active;
            for (down, y) in [(true, 275.), (true, 450.), (false, 450.)] {
                let p = Pointer { at: Some([380., y]), down, click: !down, ..Pointer::default() };
                let actions = ui.frame(&gpu, &target, &m, p, &[], &[], 1.).unwrap();
                if active && !down {
                    assert_eq!(actions, [Action::MoveMod("a.pak".into(), 1)]);
                } else {
                    assert!(actions.is_empty());
                }
            }
        }
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn library_tabs_share_one_folder_and_reset_scroll() {
        use super::{Action, ModTab};
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let m = Model { screen: Screen::Home, ..Model::default() };
        ui.open_mods(true);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let click = |ui: &mut LauncherUi, x, y| {
            let p = Pointer { at: Some([x, y]), click: true, ..Pointer::default() };
            ui.frame(&gpu, &target, &m, p, &[], &[], 1.).unwrap()
        };
        assert_eq!(click(&mut ui, 1000., 96.), [Action::OpenModsFolder]);
        ui.page.mods_scroll = 140.;
        assert!(click(&mut ui, 600., 152.).is_empty());
        assert_eq!(ui.mod_tab(), ModTab::Cosmetics);
        assert_eq!(ui.page.mods_scroll, 0.);
        assert_eq!(click(&mut ui, 1000., 96.), [Action::OpenModsFolder]);
        assert_eq!(click(&mut ui, 800., 96.), [Action::BrowseMods]);
        assert!(click(&mut ui, 80., 295.).is_empty());
        assert_eq!(click(&mut ui, 80., 255.), [Action::CopyText(m.mods.folder.clone())]);
        ui.open_mods(false);
        ui.open_mods(true);
        assert_eq!(ui.mod_tab(), ModTab::Cosmetics);
        for (x, tab) in [(810., ModTab::Stages), (970., ModTab::Rules)] {
            assert!(click(&mut ui, x, 152.).is_empty());
            assert_eq!(ui.mod_tab(), tab);
            assert_eq!(click(&mut ui, 1000., 96.), [Action::OpenModsFolder]);
        }
        assert!(click(&mut ui, 510., 152.).is_empty());
        assert_eq!(ui.mod_tab(), ModTab::Fighters);
        assert!(click(&mut ui, 800., 96.).is_empty());
        assert_eq!(click(&mut ui, 1000., 96.), [Action::OpenModsFolder]);
    }

    #[test]
    fn every_mod_tab_has_one_guide_link_in_the_footer() {
        use super::{Action, library::TABS};
        let Some((gpu, target, mut ui)) = launcher_for_current_layout() else { return };
        let m = Model { screen: Screen::Home, archive: Some("example.zip".into()), ..Model::default() };
        ui.open_mods(true);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let (left, y) = if tree_fort_enabled() { (371., 619.) } else { (130., 569.) };
        for &tab in TABS {
            ui.set_mod_tab(tab);
            let hover = Pointer { at: Some([left + 70., y]), ..Pointer::default() };
            ui.frame(&gpu, &target, &m, hover, &["Home"], &[], 1.).unwrap();
            assert!(ui.hand_cursor());
            // The book, text and external arrow form a single click target.
            for dx in [132., 70., 8.] {
                let p = Pointer { at: Some([left + dx, y]), click: true, ..Pointer::default() };
                assert_eq!(ui.frame(&gpu, &target, &m, p, &[], &[], 1.).unwrap(), [Action::ModdingGuide]);
                assert_eq!(ui.mod_tab(), tab);
                assert!(ui.mods_open());
            }
        }
    }

    #[test]
    fn keyboard_switches_one_mod_or_the_current_tab_and_ignores_delete() {
        use super::{
            Action::{Rules, Stages},
            LibraryAction as A, LibraryRow, ModTab,
        };
        let Some((gpu, target, mut ui)) = launcher() else { return };
        let mut m = Model { screen: Screen::Home, ..Model::default() };
        m.stages.on = true;
        m.stages.rows.push(LibraryRow { included: true, managed: true, id: "bridge".into(), ..Default::default() });
        m.rules.on = true;
        m.rules.rows.push(LibraryRow { id: "rain".into(), managed: true, on: true, ..Default::default() });
        ui.set_mod_tab(ModTab::Stages);
        ui.open_mods(true);
        ui.frame(&gpu, &target, &m, Pointer::default(), &[], &[], 0.).unwrap();
        let click = Pointer { at: Some([945., 220.]), click: true, ..Pointer::default() };
        assert!(ui.frame(&gpu, &target, &m, click, &[], &[], 1.).unwrap().is_empty());
        let mut press = |keys: &[&str]| ui.frame(&gpu, &target, &m, Pointer::default(), keys, &[], 1.).unwrap();
        assert!(press(&["Down"]).is_empty());
        assert!(press(&["C"]).is_empty());
        assert!(press(&["Delete"]).is_empty());
        assert!(press(&["LeftShift", "Enter"]).is_empty());
        assert_eq!(press(&["Enter"]), [Stages(A::Toggle("bridge".into()))]);
        assert!(press(&["Right"]).is_empty());
        assert!(press(&["Delete"]).is_empty());
        assert!(press(&["LeftShift", "Enter"]).is_empty());
        assert_eq!(press(&["Enter"]), [Rules(A::Toggle("rain".into()))]);
        assert!(press(&["Down"]).is_empty());
        assert_eq!(press(&["Enter"]), [Rules(A::Master)]);
        assert!(press(&["Left"]).is_empty());
        assert!(press(&["Down"]).is_empty());
        assert_eq!(press(&["SpaceBar"]), [Stages(A::Master)]);
    }

    #[test]
    fn escape_cancels_the_prompt_before_leaving_settings() {
        let mut st = PageState { settings: true, confirm_rebuild: true, ..Default::default() };
        st.escape(true);
        assert!(st.settings && !st.confirm_rebuild);
        st.add_server = true;
        st.focus = Focus::Server;
        st.escape(true);
        assert!(st.settings && !st.add_server && st.focus == Focus::None);
        st.escape(true);
        assert!(!st.settings);
    }

    #[test]
    fn escape_closes_the_mod_list() {
        let mut st = PageState { mods: true, ..Default::default() };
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
