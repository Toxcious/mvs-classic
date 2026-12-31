//! The launcher (app/launcher/launcher.ts), a program of its own (`mvs-launcher.exe`, host.rs): the splash, the
//! setup steps (the install location, the beta's folder, the build), Home with its Play button and its rebuild, the
//! settings overlay; drawn by `mvs_ui::launcher` in its own window. Its asks of the import (`state`, `detect`,
//! `check`) and its runs go to the import worker (`crate::import`), one process each, polled each frame. Play
//! starts the game's program on the store (game.rs) and Home shows it running until it ends (window.ts: the
//! launcher stays open beside the game). The updater (`crate::update`) checks the feed when the launcher opens and
//! the splash waits for it a moment; an update found is offered on Home, downloaded when the player asks and handed
//! over to, and the launcher quits. (the port's own) The mods folder is watched (mods.rs) and the mod layer is
//! built by the worker's `mods` op before Play whenever the mods on are not the layer's. (the port's own) A game
//! that crashed is told on Home with its report (`crate::crash`): the report the game wrote completed with how it
//! ended and its log's tail, or one written from those alone; at the start, a newer report than the last shown.
//!
//! Deviation: no Account tab in the settings (the Online tab: online.rs), no stats export.

pub mod archive;
mod content;
mod diagnostics;
pub(crate) mod folders;
pub(crate) mod managed;
pub use content::activate;
pub(crate) use content::{activate_pictures, apply_rules};
mod fort;
pub mod game;
pub mod host;
pub mod link;
pub mod mods;
pub mod net_test;
pub mod notes;
pub mod online;
pub mod setup_os;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use mvs_ui::launcher::import_view::{
    CountLine, GroupName, ImportEvent, ImportState, ImportView, LogLevel, Say, SourceInfo, SourceKind, Why,
};
use mvs_ui::launcher::notes::PICTURES;
use mvs_ui::launcher::{
    Action, Build, CrashNotice, HomeState, LauncherUi, LogLine, Model, Phase, PhaseState, PlayProblem, Screen, Source,
    Tone, clock_at, clock_now, words as w,
};

use crate::Result;
use crate::crash::{self, Ended, Kind, Program, Report, report};
use crate::import::serve::root_inside_beta;
use crate::import::{ImportRequest, Worker, WorkerOp};
use crate::update::{self, UpdateEvent, Updater};
use game::{End, Game};
use host::Host;
use setup_os::{ShortcutKind, store_dir};

/// The launcher log's lines kept (launcher.ts LOG_KEEP).
const LOG_KEEP: usize = 400;
/// The splash's least time, s (launcher.ts SPLASH_MIN_MS).
const SPLASH_MIN: f64 = 0.7;
/// The splash waits for the update check at most this long, s (launcher.ts UPDATE_WAIT_MS).
const UPDATE_WAIT: f64 = 4.0;
/// Home's picture (launcher.ts HOME_PICTURE): the night Treehouse.
const HOME_PICTURE: &str =
    "/Game/Panda_Main/PreMatch/Maps/MapBG_TreeFort2v2SinglePlatform.MapBG_TreeFort2v2SinglePlatform";
/// The store's kind that holds Home's picture.
// Deviation: the TS read it from a `picture` kind of its own; this store keeps it as an entry of the texture kind
// (GPU-ready), so that kind is the one read and the one whose staleness skips the picture.
const PICTURE_KIND: &str = "texture";

/// What the launcher's frame asks of its program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Stay,
    /// The window's Close, an update handed over to, or `--play`'s game started.
    Quit,
}

/// What a state answer goes on to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// The screen the state asks for (launcher.ts route), once the splash stood its time; with `--play` the game at
    /// once when it is ready.
    Boot,
    Route,
    Home,
    /// A run ended well: Play when it was asked and the store is now current (runEnded).
    Ended {
        then_play: bool,
    },
    /// Setup's step 1 again, on the state of a new install location (launcher.ts stepInstall's refresh).
    Install,
    /// Only the facts refreshed.
    Nothing,
}

/// Setup has its own retry screen. A rebuild leaves Play available, and mods have a separate fallback.
#[derive(Clone, Copy)]
enum FailedRun {
    Build { setup: bool, then_play: bool },
    Mods,
}

impl FailedRun {
    fn show(self, m: &mut Model, message: &str) {
        match self {
            Self::Build { setup: true, .. } => {
                m.build.stopped = Some(message.to_owned());
                m.build.left.clear();
            }
            Self::Build { setup: false, then_play } => {
                m.home.play_problem = Some(if then_play {
                    PlayProblem::Play(message.to_owned())
                } else {
                    PlayProblem::Rebuild(message.to_owned())
                });
            }
            Self::Mods => {}
        }
    }
}

/// Only a native build registers a retry. A stopped worker has already exited when polled.
#[derive(Default)]
struct Recovery {
    retry: Option<ImportRequest>,
    report: String,
}

impl Recovery {
    fn next(&mut self, say: &Say) -> Option<ImportRequest> {
        let mut req = self.retry.take()?;
        if !matches!(say, Say::WorkerStopped { .. }) {
            return None;
        }
        req.threads = 1;
        Some(req)
    }

    fn record(&mut self, view: &ImportView, say: &Say, stats: crate::import::WorkerStats) -> String {
        use diagnostics::Failure;
        if !self.report.is_empty() {
            self.report.push_str("\n\n");
        }
        self.report.push_str(&diagnostics::report(view, say, stats));
        match diagnostics::run_failure(view, say, stats) {
            Failure::Memory => w::BUILD_MEMORY,
            Failure::Crash => w::BUILD_CRASH,
            Failure::Access => w::BUILD_ACCESS,
            Failure::Space => w::BUILD_SPACE,
            Failure::Files => w::BUILD_FILES,
            Failure::Overlap => w::OVERLAP,
            Failure::Other => return w::stopped(&w::say(say)),
        }
        .to_owned()
    }
}

/// Play and a cold invitation both check the store first, then the cosmetic layer built over that store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayStep {
    Setup,
    Rebuild,
    ApplyMods,
    Start,
}

fn play_step(state: Option<&ImportState>, mods_pending: bool) -> PlayStep {
    let Some(s) = state.filter(|s| s.setup) else { return PlayStep::Setup };
    if s.new_build || !s.stale.is_empty() {
        PlayStep::Rebuild
    } else if !s.current {
        PlayStep::Setup
    } else if mods_pending {
        PlayStep::ApplyMods
    } else {
        PlayStep::Start
    }
}

/// An op of the worker waiting for its answer.
#[derive(Debug)]
enum Ask {
    /// The state, asked at the mods' change count (`Mods::changes`).
    State(Then, u64),
    Detect,
    /// A folder the player picked.
    Check,
}

/// Home's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picture {
    None,
    /// Its bytes being read off the frame's thread.
    Loading,
    On,
    /// Asked for again only after a run.
    Failed,
}

/// A note picture's entry read: `PICTURES`' index and its bytes.
type NotePicture = (usize, std::result::Result<Vec<u8>, String>);

/// The launcher running.
pub struct Launcher {
    ui: LauncherUi,
    fort: Option<fort::Worker>,
    showcase: bool,
    m: Model,
    clock: Instant,
    state: Option<ImportState>,
    asks: Vec<(Ask, Worker)>,
    run: Option<(Worker, ImportView)>,
    recovery: Recovery,
    #[cfg(not(windows))]
    next_peak_sample: f64,
    /// The usable paks folder chosen at step 2.
    chosen: Option<PathBuf>,
    /// Step 2's folders, checked.
    found: Vec<SourceInfo>,
    /// The boot's route waits for the splash's least time.
    boot: Option<Then>,
    /// Checked invitation, kept through setup, rebuilds and retries until a game takes it.
    join: Option<String>,
    /// The game started from PLAY, while it runs (launcher.ts `game`).
    game: Option<Game>,
    picture: Picture,
    /// The picture's entry being read.
    picture_load: Option<Receiver<std::result::Result<Vec<u8>, String>>>,
    /// The releases the patch notes show (the latest first), and their list being read from the feed.
    notes: Vec<mvs_release::ReleaseNotes>,
    notes_load: Option<Receiver<std::result::Result<Vec<mvs_release::ReleaseNotes>, String>>>,
    /// The notes' pictures asked of the store (`PICTURES`' indices) and their entries being read.
    note_pictures: Vec<usize>,
    note_picture_loads: Vec<Receiver<NotePicture>>,
    /// The pointer's left button last frame.
    was_down: bool,
    /// The Online page: the servers' pings, and online.json's values.
    online: Box<online::OnlineTab>,
    update: Updater,
    /// The launcher's own view of the update (launcher.ts `update`): the check at the start is not answered yet
    /// (the splash waits for it), a download goes on, the player asked for this check (the menu's).
    checking: bool,
    updating: bool,
    update_asked: bool,
    /// The answer to the menu's check, on Home's detail line while it is ready ("" none): the log is not drawn.
    update_note: String,
    /// (the port's own) The mods folder and its list.
    mods: mods::Mods,
    #[cfg(feature = "custom-fighters")]
    fighters: crate::packages::install::Library,
    drops: mods::Drops,
    /// The paks the last apply that ended well was built from, and the ones of the apply going on (file, size,
    /// time): Play starts the game on a layer built from the paks as they are now even when the state still calls it
    /// stale (a mod whose files all failed), so Play never applies in a loop; any change since applies again.
    mods_built: Option<mods::Stamp>,
    mods_applying: Option<mods::Stamp>,
    /// (the port's own) The game running was started with mods on (a report the launcher writes says so).
    game_mods_on: bool,
}

impl std::fmt::Debug for Launcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launcher").field("screen", &self.m.screen).finish_non_exhaustive()
    }
}

fn tone(l: LogLevel) -> Tone {
    match l {
        LogLevel::Info => Tone::Plain,
        LogLevel::Warn => Tone::Warn,
        LogLevel::Error => Tone::Bad,
    }
}

fn source(s: &SourceInfo) -> Source {
    let path = if s.paks.as_os_str().is_empty() { &s.dir } else { &s.paks };
    Source { note: s.note.clone(), path: path.display().to_string(), paks: s.paks.clone(), usable: usable(s) }
}

/// The open beta with its key: it can be imported (launcher.ts sourceItem's usable).
fn usable(s: &SourceInfo) -> bool {
    s.kind == SourceKind::Beta && s.key_ok
}

/// (the port's own) When the file at `path` was last written, ms since 1970; 0 when it cannot be read.
fn written_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// (the port's own) `t` as ms since 1970.
fn ms(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// (the port's own) A folder path typed or pasted into a setup box: without the spaces and quotes around it
/// (Explorer's "Copy as path" quotes it), a full path to a folder that is there; else why not.
fn typed_folder(text: &str) -> std::result::Result<PathBuf, String> {
    let t = text.trim().trim_matches('"').trim();
    if t.is_empty() {
        return Err(w::PATH_EMPTY.to_owned());
    }
    let p = PathBuf::from(t);
    if !p.is_absolute() {
        return Err(w::PATH_NOT_FULL.to_owned());
    }
    if !p.is_dir() {
        return Err(w::PATH_NO_FOLDER.to_owned());
    }
    Ok(p)
}

/// (the port's own) An install folder typed: one the launcher can write to and that has its drive's space read, as
/// a picked one is checked (`setup_os::space`), refused before it is saved.
fn usable_root(dir: &Path) -> std::result::Result<(), String> {
    match setup_os::space(dir) {
        Ok(p) if p.blocked => Err(w::path_unusable(p.problem.unwrap_or(w::NOT_WRITABLE))),
        Ok(_) => Ok(()),
        Err(e) => Err(w::path_unusable(&e)),
    }
}

impl Launcher {
    /// The launcher at its splash, its state asked, the update feed checked.
    pub fn new(host: &mut Host) -> Result<Launcher> {
        let ui = LauncherUi::new(&host.gpu)?;
        let update = Updater::new(mvs_release::FEED, None);
        let mut l = Launcher {
            ui,
            fort: None,
            showcase: fort::enabled(),
            m: Model::default(),
            clock: Instant::now(),
            state: None,
            asks: Vec::new(),
            run: None,
            recovery: Recovery::default(),
            #[cfg(not(windows))]
            next_peak_sample: 0.,
            chosen: None,
            found: Vec::new(),
            boot: None,
            join: None,
            game: None,
            picture: Picture::None,
            picture_load: None,
            notes: notes::kept(&host.data),
            notes_load: None,
            note_pictures: Vec::new(),
            note_picture_loads: Vec::new(),
            was_down: false,
            online: Box::new(online::OnlineTab::new(&host.online_defaults)),
            updating: false,
            update,
            checking: false,
            update_asked: false,
            update_note: String::new(),
            mods: mods::Mods::new(&host.data),
            #[cfg(feature = "custom-fighters")]
            fighters: crate::packages::install::Library::open(&host.data),
            drops: mods::Drops::default(),
            mods_built: None,
            mods_applying: None,
            game_mods_on: false,
        };
        l.ui.set_mod_tab(host.settings.launcher.mod_tab);
        host.window.accept_drops();
        l.mods.read_report(&Self::store(host));
        l.log(w::LAUNCHER_OPENED, Tone::Plain, w::EM_STARTED);
        // (a game this launcher did not watch: a join link's, or one that ran on after the launcher closed)
        let shown = host.settings.launcher.crash_shown;
        if let Some(p) = report::list(&host.data)
            .into_iter()
            .take_while(|p| written_ms(p) > shown)
            .find(|p| report::read(p).is_some_and(|r| r.program == Program::Game && !r.went_on))
        {
            l.show_crash(host, &p);
        }
        l.m.app_problem = setup_os::app_problem().map(str::to_string);
        if let Some(p) = setup_os::app_problem() {
            l.log(p, Tone::Warn, "");
        }
        if l.update.enabled() {
            l.checking = true;
            l.m.checking = true;
            l.update.check(mvs_version::VERSION);
        }
        if let Some(f) = l.update.failed(mvs_version::VERSION) {
            l.log(&w::update_unfinished(&f.why), Tone::Warn, "");
        }
        l.show_failed_update();
        l.m.notes = notes::model(&l.notes, mvs_version::VERSION);
        l.fetch_notes(host);
        // (join links open this launcher; a developer's or a test's run, `--store`, `--data` or the dev tree's
        // `.dev` data folder, leaves them alone)
        if host.store.is_none()
            && host.game.data.is_none()
            && host.data.file_name().is_none_or(|n| n != ".dev")
            && let Err(e) = link::register()
        {
            l.log(&w::link_not_registered(&e), Tone::Warn, "");
        }
        l.ask_state(host, Then::Boot);
        Ok(l)
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// A line of the launcher log; `em` a word shown in the level's colour before the text (launcher.ts log).
    fn log(&mut self, text: &str, tone: Tone, em: &str) {
        self.m.log.push(LogLine { time: clock_now(), tone, em: em.to_string(), text: text.to_string() });
        if self.m.log.len() > LOG_KEEP {
            let over = self.m.log.len() - LOG_KEEP;
            self.m.log.drain(..over);
        }
    }

    /// The menu's update check said this: Home's detail line shows it, Home drawn again when it is up.
    fn note_update(&mut self, host: &mut Host, note: String) {
        self.show_failed_update();
        self.update_note = note;
        if self.m.screen == Screen::Home {
            self.home(host);
        }
    }

    /// Home's update problem: the last update's failed copy with its download page, until the player closes it or
    /// updates again; else none.
    fn show_failed_update(&mut self) {
        let failed = if fort::enabled() { self.update.failed(mvs_version::VERSION) } else { None };
        let h = &mut self.m.home;
        h.check_failed = false;
        h.update_by_hand = failed.is_some();
        h.update_problem = failed.map(|f| w::update_not_installed(&f.version, &f.why));
    }

    /// The web page of the release offered, else (the feed not read yet, or offline) of the one that failed.
    fn open_update_page(&mut self) {
        let page = self.update.page().or_else(|| {
            let failed = self.update.failed(mvs_version::VERSION)?;
            mvs_release::release_page(mvs_release::FEED?, &failed.version)
        });
        let opened = page.ok_or_else(|| w::NO_PAGE.to_owned()).and_then(|p| setup_os::web_page(&p));
        if let Err(e) = opened {
            self.log(&w::page_unopened(&e), Tone::Warn, "");
            if fort::enabled() {
                self.m.home.check_failed = false;
                self.m.home.update_problem = Some(w::page_unopened(&e));
            }
        }
    }

    fn root(host: &Host) -> PathBuf {
        setup_os::data_root(&host.settings, &host.data)
    }

    /// The store the game plays: `--store`'s, else the data root's.
    fn store(host: &Host) -> PathBuf {
        host.store.clone().unwrap_or_else(|| store_dir(&Self::root(host)))
    }

    fn request(&self, host: &Host) -> ImportRequest {
        ImportRequest { data_root: Self::root(host), mods: self.mods.paks().0, ..Default::default() }
    }

    fn ask(&mut self, op: WorkerOp, req: &ImportRequest, ask: Ask) {
        match Worker::start(op, req) {
            Ok(wk) => self.asks.push((ask, wk)),
            Err(e) => self.answer(None, ask, &ImportEvent::Failed { say: Say::Error { detail: e.to_string() } }),
        }
    }

    fn ask_state(&mut self, host: &mut Host, then: Then) {
        // (a run holds the store: its last answer stands meanwhile and goes on to its own next step, setup.ts
        // importState)
        if self.run.is_some() {
            self.then(Some(host), then);
            return;
        }
        // (`--store`: a store imported already, played as it is: setup holds and every kind is current)
        if let Some(store) = &host.store {
            // (its layer against the mods on, as the state op answers it for the data root's store)
            let mods_stale = !mvs_import::mods::mods_current(store, &self.mods.paks().0);
            self.mods.answered(self.mods.changes());
            self.state = Some(ImportState { setup: true, current: true, mods_stale, ..Default::default() });
            self.facts(host);
            self.then(Some(host), then);
            return;
        }
        // (the answer is the layer's state for the mods on now: a change after this keeps them marked)
        let req = self.request(host);
        self.ask(WorkerOp::State, &req, Ask::State(then, self.mods.changes()));
    }

    /// Whether the game can open now: setup done, the store current, no run (setup.ts storeReady).
    fn ready(&self) -> bool {
        self.run.is_none() && play_step(self.state.as_ref(), false) == PlayStep::Start
    }

    // -----------------------------------------------------------------------------------------------------------
    // The answers

    /// An op's answer (`host` None: the op did not start, nothing more to do than its failure).
    fn answer(&mut self, host: Option<&mut Host>, ask: Ask, e: &ImportEvent) {
        match (ask, e) {
            (Ask::State(then, at), ImportEvent::State { state }) => {
                self.mods.answered(at);
                self.state = Some(state.clone());
                if let Some(h) = &host {
                    self.facts(h);
                }
                self.then(host, then);
            }
            (Ask::State(then, _), ImportEvent::Failed { say }) => {
                self.log(&w::say(say), Tone::Bad, w::EM_ERROR);
                if self.state.is_none() {
                    self.state = Some(ImportState { why: Some(Why::SetupNotDone), ..Default::default() });
                }
                if let Some(h) = &host {
                    self.facts(h);
                }
                self.then(host, then);
            }
            (Ask::Detect, ImportEvent::Detected { found }) => {
                self.found = found.iter().map(|c| c.source.clone()).collect();
                self.m.beta.sources = Some(self.found.iter().map(source).collect());
                // (the first usable folder found is chosen)
                if let Some(first) = self.found.iter().find(|s| usable(s)).cloned()
                    && let Some(h) = host
                {
                    self.choose(h, &first);
                }
            }
            (Ask::Detect, ImportEvent::Failed { say }) => {
                self.m.beta.sources = Some(Vec::new());
                self.log(&w::say(say), Tone::Warn, "");
            }
            (Ask::Check, ImportEvent::Source { source: s }) => {
                self.m.beta.checking_folder = false;
                self.m.beta.problem = None;
                self.found.insert(0, s.clone());
                self.m.beta.sources.get_or_insert_with(Vec::new).insert(0, source(s));
                if usable(s) {
                    if let Some(h) = host {
                        self.choose(h, s);
                    }
                } else {
                    let dir = s.dir.display().to_string();
                    self.log(&dir, Tone::Warn, &s.note.clone());
                }
            }
            (Ask::Check, ImportEvent::Failed { say }) => {
                self.m.beta.checking_folder = false;
                let why = w::say(say);
                self.m.beta.problem = Some(mvs_ui::launcher::Note::new(&why, Tone::Bad));
                self.log(&why, Tone::Warn, "");
            }
            _ => {}
        }
    }

    /// What a state answer goes on to.
    fn then(&mut self, host: Option<&mut Host>, then: Then) {
        let Some(host) = host else {
            // (the op did not start: the next frame routes)
            if then != Then::Nothing {
                self.boot = Some(Then::Route);
            }
            return;
        };
        match then {
            // (the frame routes it once the splash stood its time and the update check answered)
            Then::Boot => self.boot = Some(Then::Boot),
            Then::Route => self.route(host),
            Then::Home => self.home(host),
            Then::Install => self.step_install(host),
            Then::Ended { then_play } => {
                if then_play && self.ready() {
                    self.boot = Some(Then::Ended { then_play });
                } else {
                    self.home(host);
                }
            }
            Then::Nothing => {
                if self.m.screen == Screen::Home {
                    self.home(host);
                }
            }
        }
    }

    /// Setup's build while setup's run goes on, setup when it was never done, Home otherwise (launcher.ts route).
    fn route(&mut self, host: &mut Host) {
        let s = self.state.clone().unwrap_or_default();
        if self.run.is_some() && !s.setup {
            self.m.screen = Screen::Build;
            self.draw_run();
            return;
        }
        if !s.setup && s.why == Some(Why::SetupNotDone) {
            self.step_install(host);
        } else {
            self.home(host);
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Setup

    /// Step 1: the install location (launcher.ts stepInstall, showRoot).
    fn step_install(&mut self, host: &Host) {
        self.m.screen = Screen::Install;
        let root = Self::root(host);
        let i = &mut self.m.install;
        i.root = root.display().to_string();
        i.can_default = host.settings.launcher.data_root.as_ref().is_some_and(|c| *c != host.data);
        i.can_cancel = self.state.as_ref().is_some_and(|s| s.setup);
        i.problem = None;
        i.rejected_path = None;
        match setup_os::space(&root) {
            Ok(p) => {
                let ok = p.free >= p.need && !p.blocked;
                i.problem =
                    p.problem.map(|t| mvs_ui::launcher::Note::new(t, if p.blocked { Tone::Bad } else { Tone::Warn }));
                i.space = Some(if p.free >= p.need && self.showcase {
                    mvs_ui::launcher::Note::new(w::setup_space(&w::gb(p.free), &w::gb(p.need)), Tone::Ok)
                } else if p.free >= p.need {
                    mvs_ui::launcher::Note::new(w::space_ok(&w::gb(p.free)), Tone::Ok)
                } else {
                    mvs_ui::launcher::Note::new(w::space_short(&w::gb(p.free), &w::gb(p.need)), Tone::Bad)
                });
                i.can_continue = ok;
            }
            Err(e) => {
                i.space = Some(mvs_ui::launcher::Note::new(w::folder_unusable(&e), Tone::Bad));
                i.can_continue = false;
            }
        }
    }

    /// Step 2: the beta's folder; the first usable folder found is chosen (launcher.ts stepBeta).
    fn step_beta(&mut self, host: &Host) {
        self.m.screen = Screen::Beta;
        let s = self.state.clone().unwrap_or_default();
        self.m.beta.why = s.why.filter(|why| !s.setup && *why != Why::SetupNotDone).map(|why| w::why(&why));
        self.chosen = None;
        self.m.beta.chosen = None;
        self.m.beta.overlap = false;
        self.m.beta.sources = None;
        self.m.beta.problem = None;
        self.found.clear();
        let last = s.beta_dir.or_else(|| host.settings.launcher.beta_dir.clone());
        let req = ImportRequest { last, ..self.request(host) };
        self.m.beta.checking_folder = false;
        self.asks.retain(|(a, _)| !matches!(a, Ask::Detect | Ask::Check));
        self.ask(WorkerOp::Detect, &req, Ask::Detect);
    }

    // A manual check replaces the search. An older reply must never reselect a different folder.
    fn begin_folder_check(&mut self) {
        self.asks.retain(|(a, _)| !matches!(a, Ask::Detect | Ask::Check));
        self.chosen = None;
        self.found.clear();
        self.m.beta.chosen = None;
        self.m.beta.overlap = false;
        self.m.beta.sources = Some(Vec::new());
        self.m.beta.problem = None;
        self.m.beta.checking_folder = true;
    }

    /// A usable folder chosen (launcher.ts choose).
    fn choose(&mut self, host: &Host, s: &SourceInfo) {
        self.m.beta.overlap = root_inside_beta(&Self::root(host), &s.paks).is_some();
        self.m.beta.default_inside_beta = self.m.beta.overlap && root_inside_beta(&host.data, &s.paks).is_some();
        let paks = s.paks.display().to_string();
        self.log(&paks, Tone::Ok, w::EM_FOUND);
        self.m.beta.problem = None;
        self.chosen = Some(s.paks.clone());
        self.m.beta.chosen = Some(s.paks.clone());
    }

    // -----------------------------------------------------------------------------------------------------------
    // Runs

    /// A run started: setup's step 3, else Home's progress line (launcher.ts startImport). Not while the game runs
    /// (its store's packs are open: window.ts gameRunning), nor on `--store`'s store.
    fn start_run(&mut self, host: &mut Host, setup: bool, then_play: bool, force: bool) {
        // (one run at a time: setup.ts startImport)
        if self.run.is_some() || self.existing_game(host, false) {
            return;
        }
        if host.store.is_some() {
            self.log(w::STORE_GIVEN, Tone::Warn, "");
            return;
        }
        let root = Self::root(host);
        if setup
            && let Some(paks) = &self.chosen
            && root_inside_beta(&root, paks).is_some()
        {
            self.m.beta.overlap = true;
            self.m.beta.default_inside_beta = root_inside_beta(&host.data, paks).is_some();
            self.m.screen = Screen::Beta;
            return;
        }
        // a rebuild writes each new pack before the old one goes: the drive must hold the stale kinds' packs too
        if !setup && let Some(s) = &self.state {
            let all = force || s.new_build;
            if let Some((free, need)) = setup_os::rebuild_short(&root, &s.stale, all) {
                let message = w::rebuild_space_short(&w::size(free), &w::size(need));
                if force && fort::enabled() {
                    // Game files asked for a full rebuild. The current store can still be playable.
                    self.log(&message, Tone::Bad, "");
                    self.ui.rebuild_space_short(message);
                } else {
                    let problem = if then_play { PlayProblem::Play(message) } else { PlayProblem::Rebuild(message) };
                    self.play_failed(host, problem);
                }
                return;
            }
        }
        self.m.home.play_problem = None;
        self.m.build.diagnostics = false;
        self.ui.set_picture(None);
        self.picture = Picture::None;
        self.picture_load = None;
        for k in 0..PICTURES.len() {
            self.ui.set_note_picture(k, None);
        }
        self.note_pictures.clear();
        self.note_picture_loads.clear();
        if setup && let Some(p) = &self.chosen {
            host.settings.launcher.beta_dir = Some(p.clone());
            if let Err(e) = host.save_settings() {
                self.log(&e.to_string(), Tone::Warn, "");
            }
        }
        let view = ImportView::new(setup, then_play, force, self.state.as_ref(), Some(root.clone()), self.now());
        let what = if setup {
            w::FROM_BETA.to_string()
        } else if force {
            w::WHOLE_GAME.to_string()
        } else {
            w::plural(view.kinds.len(), "part")
        };
        self.log(&what, Tone::Plain, if setup { w::EM_BUILDING } else { w::EM_REBUILDING });
        let req = ImportRequest {
            data_root: root,
            paks: if setup { self.chosen.clone().unwrap_or_default() } else { PathBuf::new() },
            last: None,
            setup,
            then_play,
            force,
            threads: 0,
            mods: Vec::new(),
            mod_data: None,
            store: None,
        };
        self.m.build = Build::default();
        self.recovery = Recovery::default();
        match Worker::start(WorkerOp::Run, &req) {
            Ok(wk) => {
                self.recovery.retry = Some(req);
                self.run = Some((wk, view));
                self.draw_run();
                if setup {
                    self.m.screen = Screen::Build;
                } else {
                    self.home(host);
                }
            }
            Err(e) => {
                if setup {
                    self.m.screen = Screen::Build;
                }
                self.stopped(host, FailedRun::Build { setup, then_play }, &w::not_started(&e.to_string()));
            }
        }
    }

    /// The run's model from its view (launcher.ts drawRun).
    fn draw_run(&mut self) {
        let Some((_, r)) = &self.run else { return };
        let now = self.now();
        let f = r.fraction().min(1.0);
        let written = r.written();
        let b = &mut self.m.build;
        b.frac = f;
        b.now = match &r.mods {
            Some(names) => w::applying(names),
            None => w::group(r.now).to_string(),
        };
        b.count = match &r.count {
            CountLine::None => String::new(),
            CountLine::Check { done, total } => w::checked(*done, *total),
            CountLine::Build { kind, done, total } => w::kind_count(kind, *done, *total),
            CountLine::Kind(k) => k.clone(),
        };
        b.left = r.minutes_left(now).map_or_else(|| w::WORKING_OUT.to_string(), w::time_left);
        b.written = if written > 0 { w::written(&w::size(written)) } else { String::new() };
        b.place = r.data_root.as_ref().map_or_else(String::new, |d| w::installing_to(&d.display().to_string()));
        b.phases = r
            .groups()
            .iter()
            .map(|g| Phase {
                name: w::group(g.name).to_string(),
                state: if g.frac >= 1.0 {
                    PhaseState::Done
                } else if g.name == r.now {
                    PhaseState::Now
                } else {
                    PhaseState::Wait
                },
                n: if g.frac >= 1.0 || matches!(g.name, GroupName::Check | GroupName::Read) {
                    String::new()
                } else {
                    format!("{} / {}", g.done, g.kinds)
                },
            })
            .collect();
        b.log = r.log.iter().map(|l| (clock_at(l.at), tone(l.level), l.text.clone())).collect();
    }

    /// The run's events taken in (launcher.ts onImportEvent).
    fn run_events(&mut self, host: &mut Host) {
        let Some((wk, _)) = &mut self.run else { return };
        // Linux can only read the high-water mark while the process is alive.
        #[cfg(not(windows))]
        {
            let now = self.clock.elapsed().as_secs_f64();
            if now >= self.next_peak_sample {
                wk.peak_memory();
                self.next_peak_sample = now + 1.;
            }
        }
        let events = wk.poll();
        for e in events {
            let Some((_, view)) = &mut self.run else { return };
            view.event(&e);
            match &e {
                // (the launcher log keeps the errors only: a build's warnings are per file, its details' business)
                ImportEvent::Log { level: LogLevel::Error, say } => self.log(&w::say(&say.clone()), Tone::Bad, ""),
                ImportEvent::Done { .. } if view.mods.is_some() => {
                    let then_play = view.then_play;
                    self.run = None;
                    self.log(w::MODS_CURRENT, Tone::Ok, w::MODS);
                    self.mods.read_report(&Self::store(host));
                    self.mods.failed = None;
                    self.mods.rescan();
                    let current = mods::stamp(&self.mods.paks().0);
                    self.mods_built = self.mods_applying.take().filter(|started| *started == current);
                    self.ask_state(host, Then::Ended { then_play });
                    return;
                }
                ImportEvent::Failed { say } if view.mods.is_some() => {
                    self.run = None;
                    self.mods_applying = None;
                    let why = w::say(say);
                    self.mods.failed = Some(why.clone());
                    self.stopped(host, FailedRun::Mods, &w::mods_failed(&why));
                    return;
                }
                ImportEvent::Done { kinds } => {
                    self.draw_run();
                    let Some((_, view)) = self.run.take() else { return };
                    let failed: u64 = kinds.iter().map(|k| k.failed).sum();
                    let built = kinds.iter().filter(|k| k.status == "built").count();
                    let min = view.minutes_spent(self.now());
                    self.m.build.recovering = false;
                    self.recovery = Recovery::default();
                    self.log(&w::built(built, u64::from(min), failed), Tone::Ok, w::EM_BUILD_DONE);
                    self.picture = Picture::None;
                    if self.showcase && view.setup {
                        self.m.build.verifying = true;
                        self.m.build.frac = 1.;
                    }
                    self.ask_state(host, Then::Ended { then_play: view.then_play });
                    return;
                }
                ImportEvent::Failed { say } => {
                    let run = FailedRun::Build { setup: view.setup, then_play: view.then_play };
                    self.draw_run();
                    let Some((worker, view)) = self.run.take() else { return };
                    let stats = worker.stats();
                    drop(worker);
                    let message = self.recovery.record(&view, say, stats);
                    if let Some(req) = self.recovery.next(say)
                        && !self.game_running(host)
                        && req.data_root == Self::root(host)
                    {
                        match Worker::start(WorkerOp::Run, &req) {
                            Ok(wk) => {
                                self.log(w::RECOVERING, Tone::Warn, "");
                                self.m.build = Build { recovering: true, ..Build::default() };
                                // Keep completed packs visible. The next worker skips them on normal installs.
                                let mut resumed = view;
                                resumed.resume(self.now(), req.force);
                                self.run = Some((wk, resumed));
                                self.draw_run();
                                return;
                            }
                            Err(e) => {
                                self.log(&w::not_started(&e.to_string()), Tone::Bad, "");
                            }
                        }
                    }
                    let b = &mut self.m.build;
                    b.diagnostics = true;
                    if matches!(say, Say::WorkerStopped { .. }) {
                        b.count.clear();
                        b.now.clear();
                        for phase in &mut b.phases {
                            if phase.state == PhaseState::Now {
                                phase.state = PhaseState::Wait;
                            }
                        }
                    }
                    self.stopped(host, run, &message);
                    return;
                }
                ImportEvent::Cancelled => {
                    let run = FailedRun::Build { setup: view.setup, then_play: view.then_play };
                    self.stopped(host, run, w::CANCELLED);
                    return;
                }
                _ => {}
            }
        }
        self.draw_run();
    }

    /// A run that stopped (launcher.ts runStopped). Refresh the store's state before another Play.
    fn stopped(&mut self, host: &mut Host, run: FailedRun, message: &str) {
        self.log(message, Tone::Warn, "");
        self.run = None;
        if self.picture == Picture::Failed {
            self.picture = Picture::None;
        }
        self.m.build.recovering = false;
        run.show(&mut self.m, message);
        if !matches!(run, FailedRun::Build { setup: true, .. }) {
            self.ask_state(host, Then::Home);
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Home

    /// Play can fail before Home has appeared, for instance on a shortcut's `--play`.
    fn play_failed(&mut self, host: &mut Host, problem: PlayProblem) {
        self.log(problem.message(), Tone::Bad, "");
        self.m.build.diagnostics = false;
        self.m.home.play_problem = Some(problem);
        self.home(host);
    }

    /// Home with its state (launcher.ts home, homeState).
    fn home(&mut self, host: &mut Host) {
        self.m.screen = Screen::Home;
        let s = self.state.clone().unwrap_or_default();
        let rebuild = self.run.as_ref().is_some_and(|(_, v)| !v.setup);
        let applying = self.run.as_ref().and_then(|(_, v)| v.mods.clone());
        let mods_pending = self.mods_pending(host);
        let available = self.update.available().map(str::to_owned);
        let running = self.game.is_some();
        let h = &mut self.m.home;
        h.state = if running {
            HomeState::Running
        } else if rebuild {
            HomeState::Rebuild
        } else if self.updating {
            HomeState::Updating
        } else if !s.setup {
            HomeState::Problem
        } else if available.is_some() {
            HomeState::Update
        } else {
            HomeState::Ready
        };
        h.can_rebuild = s.setup && self.run.is_none() && !self.updating && !running && host.store.is_none();
        h.checking_update = self.update_asked;
        h.check_updates = self.update.enabled().then_some(!self.updating && !self.update_asked && !self.checking);
        h.offered_version.clone_from(&available);
        let version = available.unwrap_or_default();
        h.progress_label = w::downloading(&version);
        let stale = !s.stale.is_empty() || s.new_build;
        h.status = match h.state {
            HomeState::Ready if matches!(h.play_problem, Some(PlayProblem::Play(_))) => {
                (Tone::Bad, w::TRY_AGAIN.into(), String::new())
            }
            HomeState::Ready if stale => (
                Tone::Warn,
                w::READY.into(),
                if s.new_build { w::REBUILT_FIRST.into() } else { w::parts_rebuilt_first(s.stale.len()) },
            ),
            // Deviation: no version after "Ready to play" (launcher.ts's status line).
            HomeState::Ready => {
                let ready = if matches!(h.play_problem, Some(PlayProblem::Rebuild(_))) {
                    w::CURRENT_READY
                } else {
                    w::READY_TO_PLAY
                };
                let detail = if mods_pending && self.update_note.is_empty() { w::MOD_NEXT } else { &self.update_note };
                (Tone::Plain, ready.into(), detail.into())
            }
            HomeState::Rebuild if let Some(names) = &applying => {
                (Tone::Warn, w::APPLYING_STATUS.into(), w::applying(names))
            }
            HomeState::Rebuild => (Tone::Warn, w::BUILDING_STATUS.into(), w::STARTS_AFTER.into()),
            HomeState::Update if !update::INSTALLS => (Tone::Warn, w::is_out(&version), w::OPENS_PAGE.into()),
            HomeState::Update => (Tone::Warn, w::is_out(&version), w::INSTALLS_SOON.into()),
            HomeState::Updating => (Tone::Warn, w::UPDATING_STATUS.into(), w::STARTS_AGAIN.into()),
            HomeState::Problem => (Tone::Bad, w::CANT_PLAY.into(), w::UNREADABLE.into()),
            HomeState::Running => {
                (Tone::Plain, w::PLAYING.into(), w::elapsed(self.game.as_ref().map_or(0, Game::seconds)))
            }
        };
        h.problem = w::unreadable(&s.why.as_ref().map(w::why).unwrap_or_default());
        self.home_picture(host);
        self.load_note_pictures(host);
    }

    /// Home's picture, once the store holds it and no run goes on (launcher.ts homePicture): its entry read off the
    /// frame's thread from the store's texture kind alone (no renderer's assets), the upload when it comes
    /// (`poll_picture`).
    fn home_picture(&mut self, host: &Host) {
        let Some(s) = &self.state else { return };
        if self.picture != Picture::None
            || !s.setup
            || self.run.is_some()
            || s.new_build
            || s.stale.iter().any(|k| k == PICTURE_KIND)
        {
            return;
        }
        let dir = Self::store(host);
        let data = host.data.clone();
        let (tx, rx) = mpsc::channel();
        let read = move || {
            let bytes = crate::import::cosmetics::open(&dir, &data)
                .and_then(|st| st.kind(PICTURE_KIND))
                .and_then(|p| p.bytes(HOME_PICTURE))
                .map_err(|e| e.to_string());
            let _ = tx.send(bytes);
        };
        match std::thread::Builder::new().name("home picture".into()).spawn(read) {
            Ok(_) => {
                self.picture = Picture::Loading;
                self.picture_load = Some(rx);
            }
            Err(e) => self.picture_failed(&e.to_string()),
        }
    }

    /// The picture's entry taken in once read: uploaded and shown.
    fn poll_picture(&mut self, host: &Host) {
        let Some(rx) = &self.picture_load else { return };
        let got = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("its reader ended".into()),
        };
        self.picture_load = None;
        match got
            .and_then(|b| mvs_render::assets::upload_texture(&host.gpu, &b, HOME_PICTURE).map_err(|e| e.to_string()))
        {
            Ok(t) => {
                self.ui.set_picture(Some(std::sync::Arc::new(t)));
                self.picture = Picture::On;
            }
            Err(e) => self.picture_failed(&e),
        }
    }

    fn picture_failed(&mut self, e: &str) {
        eprintln!("mvs-launcher: home's picture: {e}");
        self.picture = Picture::Failed;
    }

    // Patch notes (the port's own)

    /// The releases' list asked of the feed, unless it is being read or this build has none.
    fn fetch_notes(&mut self, host: &Host) {
        if self.notes_load.is_none()
            && let Some(url) = notes::feed()
        {
            self.notes_load = notes::fetch(url, host.data.clone());
        }
    }

    /// The list taken in once read: the notes shown are its releases, their pictures asked for.
    fn poll_notes(&mut self, host: &Host) {
        let Some(rx) = &self.notes_load else { return };
        let got = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("its reader ended".into()),
        };
        self.notes_load = None;
        match got {
            Ok(list) if list != self.notes => {
                self.notes = list;
                self.m.notes = notes::model(&self.notes, mvs_version::VERSION);
                self.load_note_pictures(host);
            }
            Ok(_) => {}
            Err(e) => self.log(&w::notes_unread(&e), Tone::Warn, ""),
        }
    }

    /// The pictures of the notes shown that were not asked for yet, under Home's picture's own conditions: their
    /// entries read off the frame's thread, the first note's first, each uploaded when it comes
    /// (`poll_note_pictures`). A note whose picture the store does not hold shows its plain card.
    fn load_note_pictures(&mut self, host: &Host) {
        let Some(s) = &self.state else { return };
        if !s.setup || self.run.is_some() || s.new_build || s.stale.iter().any(|k| k == PICTURE_KIND) {
            return;
        }
        let mut want: Vec<usize> = Vec::new();
        for n in &self.m.notes {
            if n.picture < PICTURES.len() && !self.note_pictures.contains(&n.picture) && !want.contains(&n.picture) {
                want.push(n.picture);
            }
        }
        if want.is_empty() {
            return;
        }
        let dir = Self::store(host);
        let data = host.data.clone();
        let asked = want.clone();
        let (tx, rx) = mpsc::channel();
        let read = move || {
            let kind = crate::import::cosmetics::open(&dir, &data)
                .and_then(|st| st.kind(PICTURE_KIND))
                .map_err(|e| e.to_string());
            for k in want {
                let bytes = kind.clone().and_then(|p| p.bytes(PICTURES[k]).map_err(|e| e.to_string()));
                if tx.send((k, bytes)).is_err() {
                    return;
                }
            }
        };
        match std::thread::Builder::new().name("note pictures".into()).spawn(read) {
            Ok(_) => {
                self.note_pictures.extend(asked);
                self.note_picture_loads.push(rx);
            }
            Err(e) => eprintln!("mvs-launcher: the patch notes' pictures: {e}"),
        }
    }

    /// A note picture's entry taken in once read: uploaded and shown. One a call, so a frame uploads one picture.
    fn poll_note_pictures(&mut self, host: &Host) {
        let mut k = 0;
        while k < self.note_picture_loads.len() {
            match self.note_picture_loads[k].try_recv() {
                Ok((i, got)) => {
                    match got.and_then(|b| {
                        mvs_render::assets::upload_texture(&host.gpu, &b, PICTURES[i]).map_err(|e| e.to_string())
                    }) {
                        Ok(t) => self.ui.set_note_picture(i, Some(std::sync::Arc::new(t))),
                        Err(e) => eprintln!("mvs-launcher: a patch note's picture: {e}"),
                    }
                    return;
                }
                Err(TryRecvError::Empty) => k += 1,
                Err(TryRecvError::Disconnected) => {
                    self.note_picture_loads.remove(k);
                }
            }
        }
    }

    /// Check again at the start of each worker. Another game can open between Play and the rebuild or mod apply.
    fn existing_game(&mut self, host: &mut Host, raise: bool) -> bool {
        if let Some(game) = &self.game {
            if raise {
                game.bring_forward();
            } else {
                self.log(w::GAME_RUNNING, Tone::Warn, "");
            }
            return true;
        }
        if self.join.is_some() && link::import_running(&Self::store(host)) {
            self.play_failed(host, PlayProblem::Play(w::LINK_NOT_READY.to_owned()));
            return true;
        }
        let Some(pid) = crate::online::link::running_game(&host.data) else { return false };
        if let Some(code) = &self.join {
            if self.online.testing() {
                self.boot = Some(Then::Ended { then_play: true });
                self.home(host);
            } else {
                match link::hand_over(&mut link::RealOs, &host.data, code) {
                    Ok(_) => self.join = None,
                    Err(why) => self.play_failed(host, PlayProblem::Play(why)),
                }
            }
        } else if raise && let Some(pid) = pid {
            game::raise(pid);
        } else {
            self.log(w::GAME_RUNNING, Tone::Warn, "");
        }
        true
    }

    /// Play (launcher.ts play, window.ts openGame): the game's program started on the store and Home showing it
    /// running; while it runs, its window brought forward. Not ready: the screen the state asks. True when the game
    /// started.
    fn play(&mut self, host: &mut Host) -> bool {
        if self.run.is_some() || self.existing_game(host, true) {
            return false;
        }
        let changing = self.drops.busy() || self.drops.content.changing() || self.mods.adding();
        #[cfg(feature = "custom-fighters")]
        let changing = changing || self.fighters.view.checking || self.fighters.view.replace.is_some();
        if changing {
            self.play_failed(host, PlayProblem::Play(w::library::BUSY.into()));
            return false;
        }
        if self.join.is_some() && self.online.testing() {
            self.boot = Some(Then::Ended { then_play: true });
            self.home(host);
            return false;
        }
        self.m.home.play_problem = None;
        self.m.build.diagnostics = false;
        self.mods.rescan();
        match play_step(self.state.as_ref(), self.mods_pending(host)) {
            PlayStep::Setup => {
                self.log(w::NOT_READY, Tone::Warn, "");
                self.ask_state(host, Then::Route);
                return false;
            }
            PlayStep::Rebuild => {
                self.start_run(host, false, true, false);
                return false;
            }
            PlayStep::ApplyMods => {
                self.start_mods(host);
                return false;
            }
            PlayStep::Start => {}
        }
        match Game::start(&host.game, &Self::store(host), &mut self.join, !self.mods.list.use_mods) {
            Ok(g) => {
                self.game = Some(g);
                self.game_mods_on = !self.mods.paks().0.is_empty();
                self.m.home.crash = None;
                self.log(w::GAME_OPEN, Tone::Ok, w::EM_STARTED);
                self.home(host);
                true
            }
            Err(e) => {
                let why = format!("{}: {e}", host.game.exe.display());
                self.play_failed(host, PlayProblem::Play(w::game_not_started(&why)));
                false
            }
        }
    }

    /// (the port's own) The mods on differ from the layer's: the list changed since the state was asked, or the
    /// state says so; not when the last apply was built from the paks on as they are now, nor with no mods on and no
    /// layer to take out.
    fn mods_pending(&self, host: &Host) -> bool {
        // A paused or unreadable profile can always start on the base store,
        // even if clearing its old layer would fail.
        if !self.mods.list.use_mods {
            return false;
        }
        let paks = self.mods.cached_paks();
        if paks.is_empty() && !mvs_import::mods::layer_dir(&Self::store(host)).exists() {
            return false;
        }
        if self.mods_built.as_ref().is_some_and(|b| *b == mods::stamp(&paks)) {
            return false;
        }
        self.mods.dirty() || self.state.as_ref().is_some_and(|s| s.mods_stale)
    }

    /// (the port's own) The mod layer built by the worker's `mods` op, of the mods on (none takes the layer out);
    /// Home shows it as a rebuild with the mods' names, and Play continues on success. Not while the
    /// game runs (it holds the store's packs). `--store`'s store takes its layer as the data root's would.
    fn start_mods(&mut self, host: &mut Host) {
        if self.run.is_some() || self.existing_game(host, false) {
            return;
        }
        let (paks, names) = self.mods.paks();
        let root = Self::root(host);
        self.mods.failed = None;
        self.mods_applying = Some(mods::stamp(&paks));
        self.log(&w::applying(&names), Tone::Plain, w::MODS);
        let view = ImportView::mods(names, true, Some(root.clone()), self.now());
        let req = ImportRequest {
            data_root: root,
            then_play: true,
            mods: paks,
            mod_data: Some(host.data.clone()),
            store: host.store.clone(),
            ..Default::default()
        };
        self.m.build = Build::default();
        match Worker::start(WorkerOp::Mods, &req) {
            Ok(wk) => {
                self.run = Some((wk, view));
                self.draw_run();
                self.home(host);
            }
            Err(e) => {
                self.mods.failed = Some(e.to_string());
                self.stopped(host, FailedRun::Mods, &w::not_started(&e.to_string()));
            }
        }
    }

    /// (the port's own) The mods list or files changed: Home's line says again whether Play applies them first.
    fn mods_changed(&mut self, host: &mut Host) {
        if self.m.screen == Screen::Home {
            self.home(host);
        }
    }

    /// The game runs: the one this launcher started, or another holding the data folder (a join link's). It holds the
    /// store's packs and the program's files: no rebuild, update or data move meanwhile.
    fn game_running(&self, host: &Host) -> bool {
        self.game.is_some() || crate::online::link::running_game(&host.data).is_some()
    }

    /// The game's end taken in (launcher.ts's `ended` game event): its line, the state asked again, Home.
    fn game_events(&mut self, host: &mut Host) {
        let Some(g) = &mut self.game else { return };
        if !g.ended() {
            // (the status line's clock: launcher.ts ticks it each second)
            if self.m.screen == Screen::Home {
                self.m.home.status.2 = w::elapsed(g.seconds());
            }
            return;
        }
        let after = w::after(&w::elapsed(g.seconds()));
        let (ended, since) = (g.status().and_then(Ended::from_status), g.started_at());
        let log = g.log().map(Path::to_path_buf);
        self.game = None;
        self.log(&after, Tone::Plain, w::EM_GAME_CLOSED);
        self.game_crashed(host, ended, since, log.as_deref());
        self.ask_state(host, Then::Home);
    }

    /// (the port's own) The game's end read (`game::end`): a report of this run completed with how it ended and the
    /// log's tail, or one written from those for a crash that left none; Home tells the player.
    fn game_crashed(&mut self, host: &mut Host, ended: Option<Ended>, since: SystemTime, log: Option<&Path>) {
        // (file times on FAT32 are 2 s apart)
        let from = since.checked_sub(Duration::from_secs(2)).unwrap_or(since);
        let found = report::newest_since(&host.data, from)
            .and_then(|p| report::read(&p).filter(|r| r.program == Program::Game).map(|r| (p, r)));
        let tail = || log.map_or_else(Vec::new, |l| game::log_tail(l, crash::LOG_TAIL));
        let (path, written) = match (game::end(ended, found.as_ref().map(|(p, _)| p.clone())), found) {
            (End::Closed, _) => {
                // (a clean exit: what this run wrote, a panic it went on after, is not shown later)
                if let Some(p) = report::list(&host.data).into_iter().next().filter(|p| written_ms(p) >= ms(from)) {
                    let at = written_ms(&p);
                    if at > host.settings.launcher.crash_shown {
                        host.settings.launcher.crash_shown = at;
                        self.save(host);
                    }
                }
                return;
            }
            (End::Complete(path, e), Some((_, mut r))) => {
                r.ended = Some(e);
                r.log_tail = tail();
                let saved = report::save(&path, &r);
                (path, saved)
            }
            (End::Write(e), _) => {
                let r = Report {
                    program: Program::Game,
                    version: mvs_version::version_line(),
                    at: crate::import::serve::iso_utc(SystemTime::now()),
                    kind: Kind::Ended,
                    error: String::new(),
                    backtrace: String::new(),
                    context: Vec::new(),
                    mods_on: self.game_mods_on,
                    ended: Some(e),
                    went_on: false,
                    log_tail: tail(),
                };
                match report::write(&host.data, &r) {
                    Ok(path) => (path, Ok(())),
                    Err(err) => {
                        self.log(&err.to_string(), Tone::Warn, "");
                        return;
                    }
                }
            }
            (End::Complete(..), None) => return,
        };
        if let Err(e) = written {
            self.log(&e.to_string(), Tone::Warn, "");
        }
        self.show_crash(host, &path);
    }

    /// (the port's own) The crash report at `path` told on Home, kept in the settings as the newest shown.
    fn show_crash(&mut self, host: &mut Host, path: &Path) {
        let Some(r) = report::read(path) else { return };
        let text = r.reason().text();
        self.log(text, Tone::Bad, w::EM_GAME_CLOSED);
        self.m.home.crash = Some(CrashNotice { text: text.to_owned(), report: path.to_path_buf() });
        let at = written_ms(path);
        if at > host.settings.launcher.crash_shown {
            host.settings.launcher.crash_shown = at;
            self.save(host);
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Updates (launcher.ts onUpdate, startUpdate, updateFailed)

    /// The updater's events (launcher.ts onUpdate); `Next::Quit` once the release downloaded is handed over to.
    fn update_events(&mut self, host: &mut Host) -> Next {
        let events = self.update.poll();
        if events.is_empty() {
            return Next::Stay;
        }
        for e in events {
            match e {
                UpdateEvent::Available(v) => {
                    self.checking = false;
                    self.update_asked = false;
                    self.log(&w::is_out(&v), Tone::Ok, w::EM_UPDATE);
                    // (a release the notes do not hold yet: the list read again)
                    if !self.notes.iter().any(|n| n.version == v) {
                        self.fetch_notes(host);
                    }
                    self.note_update(host, String::new());
                }
                UpdateEvent::None => {
                    self.checking = false;
                    if std::mem::take(&mut self.update_asked) {
                        self.log(w::UP_TO_DATE, Tone::Ok, w::EM_UPDATE);
                        self.note_update(host, w::UP_TO_DATE.to_owned());
                    }
                }
                UpdateEvent::Progress(pc) => self.m.home.percent = f64::from(pc),
                UpdateEvent::Ready(v) => {
                    // (a game started during the download: the hand-over waits for the next start)
                    if self.game_running(host) {
                        self.update_failed(host, w::GAME_RUNNING);
                        continue;
                    }
                    self.log(&w::installing(&v), Tone::Ok, w::EM_UPDATE);
                    match self.update.install() {
                        Ok(()) => return Next::Quit,
                        Err(e) => self.update_failed(host, &e.to_string()),
                    }
                }
                UpdateEvent::CheckError(m) => {
                    self.checking = false;
                    self.log(&w::check_unfinished(&m), Tone::Warn, "");
                    if std::mem::take(&mut self.update_asked) {
                        if fort::enabled() {
                            self.note_update(host, String::new());
                            self.m.home.check_failed = true;
                            self.m.home.update_problem = Some(m);
                        } else {
                            self.note_update(host, w::check_unfinished(&m));
                        }
                    }
                }
                UpdateEvent::DownloadError(m) => self.update_failed(host, &m),
            }
        }
        self.m.checking = self.checking;
        if self.m.screen == Screen::Home {
            self.home(host);
        }
        Next::Stay
    }

    /// The download of the release offered (launcher.ts startUpdate); on Linux its page opened instead. The
    /// new version starts on Home.
    // Deviation: launcher.ts played the game at the new version's first start; here the player presses PLAY.
    fn start_update(&mut self, host: &mut Host) {
        self.m.home.update_problem = None;
        let Some(v) = self.update.available().map(str::to_owned) else { return };
        if self.updating {
            return;
        }
        self.m.home.play_problem = None;
        self.m.build.diagnostics = false;
        if !update::INSTALLS {
            self.open_update_page();
            return;
        }
        // Deviation: refused while the game runs (its exe cannot be copied over while it runs; in launcher.ts the game
        // was a window of the same program, which the hand-over closed).
        if self.game_running(host) {
            self.log(w::GAME_RUNNING, Tone::Warn, "");
            return;
        }
        self.update.clear_failed();
        self.updating = true;
        self.m.home.percent = 0.0;
        self.log(&w::downloading(&v), Tone::Plain, w::EM_UPDATE);
        self.update.download();
        self.home(host);
    }

    /// A download or its hand-over that failed (launcher.ts updateFailed).
    fn update_failed(&mut self, host: &mut Host, message: &str) {
        self.updating = false;
        self.log(&w::update_unfinished(message), Tone::Warn, "");
        if fort::enabled() {
            self.m.home.check_failed = false;
            self.m.home.update_by_hand = false;
            self.m.home.update_problem = Some(message.to_owned());
        }
        if self.m.screen == Screen::Home {
            self.home(host);
        }
    }

    /// The settings' facts from the state (launcher.ts openSettings).
    fn facts(&mut self, host: &Host) {
        let Some(s) = &self.state else { return };
        let v = &mut self.m.settings;
        v.beta = s.beta_dir.as_ref().map(|d| d.display().to_string());
        v.data = if s.new_build {
            (Tone::Warn, w::REBUILD_NEEDED.into())
        } else if !s.stale.is_empty() {
            (Tone::Warn, w::parts_to_rebuild(s.stale.len()))
        } else {
            (Tone::Plain, w::READY.into())
        };
        v.beta_health = if s.setup { (Tone::Plain, w::FOUND.into()) } else { (Tone::Bad, w::NOT_FOUND.into()) };
        v.can_rebuild = s.setup && host.store.is_none();
    }

    // -----------------------------------------------------------------------------------------------------------
    // The player's choices

    fn act(&mut self, host: &mut Host, a: Action) -> Next {
        let hwnd = host.window.hwnd;
        match a {
            Action::PickRoot => {
                if let Some(dir) = setup_os::pick_folder(hwnd, w::PICK_ROOT) {
                    self.log(&dir.display().to_string(), Tone::Plain, w::EM_INSTALL);
                    host.settings.launcher.data_root = Some(dir);
                    self.save(host);
                    self.new_root(host);
                }
            }
            Action::UseRecommended => {
                if self.m.beta.overlap
                    && let Some(paks) = &self.chosen
                {
                    if root_inside_beta(&host.data, paks).is_some() {
                        // Even the launcher was extracted into the beta.
                        return self.act(host, Action::PickRoot);
                    } else {
                        host.settings.launcher.data_root = None;
                        self.save(host);
                        self.step_install(host);
                        if self.m.install.can_continue && self.m.install.problem.is_none() {
                            self.m.beta.overlap = false;
                            self.m.beta.why = None;
                            self.m.screen = Screen::Beta;
                            self.ask_state(host, Then::Nothing);
                        } else {
                            self.ask_state(host, Then::Install);
                        }
                    }
                }
            }
            Action::DefaultRoot => {
                host.settings.launcher.data_root = None;
                self.save(host);
                self.new_root(host);
            }
            Action::CancelSetup => self.ask_state(host, Then::Route),
            Action::ToBeta | Action::Detect | Action::Locate | Action::ChangeBeta => self.step_beta(host),
            Action::BackToInstall | Action::BackToSetup | Action::MoveRoot => self.step_install(host),
            Action::PickBeta => {
                if let Some(dir) = setup_os::pick_folder(hwnd, w::PICK_BETA) {
                    self.begin_folder_check();
                    let req = ImportRequest { paks: dir, ..self.request(host) };
                    self.ask(WorkerOp::Check, &req, Ask::Check);
                }
            }
            // Deviation: a folder of the list is chosen on the detect op's own check (launcher.ts choose checked it
            // again through setup.check); the run checks it once more at its start.
            Action::Choose(paks) => {
                if let Some(s) = self.found.iter().find(|s| s.paks == paks && usable(s)).cloned() {
                    self.choose(host, &s);
                }
            }
            Action::SteamConsole => {
                let result = setup_os::steam_console();
                self.m.beta.steam_open_failed = result.is_err();
                if let Err(e) = result {
                    self.log(&e, Tone::Warn, "");
                }
            }
            Action::CopyDepot => {
                let result = setup_os::copy_text(hwnd, w::DEPOT);
                self.m.beta.depot_copied = Some(result.is_ok());
                if let Err(e) = result {
                    self.log(&e, Tone::Warn, "");
                }
            }
            Action::StartBuild | Action::Retry => self.start_run(host, true, self.join.is_some(), false),
            Action::CancelBuild => {
                if let Some((wk, _)) = &mut self.run {
                    wk.cancel();
                }
            }
            // (a Test connection holds PLAY: its Epic sign-in would take the game's place)
            Action::Play if self.online.testing() && self.m.home.state != HomeState::Running => {}
            Action::Play => match self.m.home.state {
                HomeState::Ready | HomeState::Running => {
                    self.play(host);
                }
                HomeState::Update => self.start_update(host),
                HomeState::Problem => self.step_beta(host),
                HomeState::Rebuild | HomeState::Updating => {}
            },
            Action::PlayNow if self.online.testing() => {}
            Action::PlayNow => {
                self.play(host);
            }
            Action::DismissPlayProblem => {
                self.m.home.play_problem = None;
                self.m.build.diagnostics = false;
                self.home(host);
            }
            Action::DismissUpdateProblem => {
                // (a failed check closed: the failed copy it covered is told again)
                if !self.m.home.check_failed {
                    self.update.clear_failed();
                }
                self.show_failed_update();
            }
            Action::OpenUpdatePage => self.open_update_page(),
            Action::CheckUpdates => {
                if !self.updating && !self.update_asked && !self.checking {
                    self.update_asked = true;
                    self.log(w::CHECKING_UPDATES, Tone::Plain, "");
                    self.note_update(host, format!("{}\u{2026}", w::CHECKING_UPDATES));
                    self.update.check(mvs_version::VERSION);
                }
            }
            Action::Rebuild => {
                if self.m.home.can_rebuild {
                    self.start_run(host, false, false, true);
                }
            }
            Action::OpenRoot => {
                if let Err(e) = setup_os::open_folder(&Self::root(host)) {
                    self.log(&w::open_failed(&e), Tone::Warn, "");
                }
            }
            Action::SettingsOpened => {
                self.m.settings.prebuilt = host.store.is_some();
                self.m.settings.version = mvs_version::VERSION.to_string();
                self.m.settings.shortcut_error = false;
                self.m.settings.copied = None;
                self.m.settings.root = Self::root(host).display().to_string();
                // (launcher.ts openSettings: a run or the game holds the store)
                self.m.settings.busy = self.run.is_some() || self.game_running(host);
                self.m.settings.shortcuts = setup_os::shortcuts();
                *self.m.settings.online = self.online.view(&host.settings.online);
                self.facts(host);
                self.ask_state(host, Then::Nothing);
            }
            Action::AddServer(t) => {
                let said = self.online.add_server(&mut host.settings.online, &t);
                self.online_saved(host, said);
            }
            Action::RemoveServer(a) => {
                let said = self.online.remove_server(&mut host.settings.online, &a);
                self.online_saved(host, said);
            }
            Action::ToggleServer(a) => {
                let said = self.online.toggle_server(&mut host.settings.online, &a);
                self.online_saved(host, said);
            }
            Action::PortTyped(t) | Action::PortEnter(t) => {
                let said = self.online.set_port(&mut host.settings.online, &t);
                self.online_saved(host, said);
            }
            Action::RestoreOnline => {
                self.online.restore(&mut host.settings.online);
                self.online_saved(host, Some(w::ONLINE_RESTORED.into()));
            }
            Action::ToggleEos => {
                let said = self.online.toggle_eos(&mut host.settings.online);
                self.online_saved(host, said);
            }
            Action::ToggleDirect => {
                let said = self.online.toggle_direct(&mut host.settings.online);
                self.online_saved(host, Some(said));
            }
            Action::ToggleLan => {
                let port = self.m.settings.online.lan_port.clone();
                let said = self.online.toggle_lan(&mut host.settings.online, &port);
                self.online_saved(host, Some(said));
            }
            Action::TestConnection => {
                self.online.start_test(&host.game);
                *self.m.settings.online = self.online.view(&host.settings.online);
            }
            Action::CopyDiagnostics => {
                if self.m.build.diagnostics {
                    self.m.build.copied = Some(setup_os::copy_text(hwnd, &self.recovery.report).is_ok());
                }
            }
            Action::CopyTest => {
                if let Some(text) = self.online.copy_test() {
                    let copied = setup_os::copy_text(hwnd, &text);
                    self.m.settings.copied = Some(copied.is_ok());
                    match copied {
                        Ok(()) => self.log(w::TEST_COPIED, Tone::Ok, w::EM_TEST),
                        Err(e) => self.log(&e, Tone::Warn, ""),
                    }
                }
            }
            Action::CopyText(text) => {
                let result = setup_os::copy_text(hwnd, &text);
                self.m.settings.copied = Some(result.is_ok());
                match result {
                    Ok(()) => self.log(w::TEXT_COPIED, Tone::Ok, ""),
                    Err(e) => self.log(&e, Tone::Warn, ""),
                }
            }
            Action::RootTyped(text) => match typed_folder(&text).and_then(|d| usable_root(&d).map(|()| d)) {
                Ok(dir) => {
                    self.log(&dir.display().to_string(), Tone::Plain, w::EM_INSTALL);
                    host.settings.launcher.data_root = Some(dir);
                    self.save(host);
                    self.new_root(host);
                }
                Err(why) => {
                    let problem = Some(mvs_ui::launcher::Note::new(why.clone(), Tone::Bad));
                    if self.showcase && text != self.m.install.root {
                        self.m.install.rejected_path = problem;
                    } else {
                        self.m.install.problem = problem;
                    }
                    self.log(&why, Tone::Warn, w::EM_INSTALL);
                }
            },
            Action::BetaTyped(text) => {
                self.begin_folder_check();
                match typed_folder(&text) {
                    Ok(dir) => {
                        let req = ImportRequest { paks: dir, ..self.request(host) };
                        self.ask(WorkerOp::Check, &req, Ask::Check);
                    }
                    Err(why) => {
                        self.m.beta.checking_folder = false;
                        self.m.beta.problem = Some(mvs_ui::launcher::Note::new(why.clone(), Tone::Bad));
                        self.log(&why, Tone::Warn, "");
                    }
                }
            }
            Action::ShortcutDesktop | Action::ShortcutStartMenu => {
                let (kind, done) = if a == Action::ShortcutDesktop {
                    (ShortcutKind::Desktop, w::ON_DESKTOP)
                } else {
                    (ShortcutKind::StartMenu, w::IN_START_MENU)
                };
                let created = setup_os::create_shortcut(kind);
                self.m.settings.shortcut_error = created.is_err();
                match created {
                    Ok(()) => self.log(done, Tone::Ok, w::EM_SHORTCUT),
                    Err(e) => self.log(&w::shortcut_failed(&e), Tone::Warn, ""),
                }
                self.m.settings.shortcuts = setup_os::shortcuts();
            }
            #[cfg(feature = "custom-fighters")]
            Action::Fighters(a) => self.fighters.change(&host.data, a),
            Action::Stages(a) => self.drops.content.change(mvs_settings::ModTab::Stages, a),
            Action::Rules(a) => self.drops.content.change(mvs_settings::ModTab::Rules, a),
            Action::InstallArchive(yes) => self.drops.content.archive(yes),
            Action::ReplaceCosmetic(yes) => self.mods.replace(yes),
            Action::ModsOpened => {
                self.drops.content.refresh();
                #[cfg(feature = "custom-fighters")]
                self.fighters.refresh(&host.data);
                self.mods.rescan();
                self.mods_changed(host);
            }
            Action::ToggleUseMods => {
                self.mods.toggle_use();
                self.mods_changed(host);
            }
            Action::ToggleMod(file) => {
                self.mods.toggle(&file);
                self.mods_changed(host);
            }
            Action::MoveMod(file, to) => {
                self.mods.move_to(&file, to);
                self.mods_changed(host);
            }
            Action::DismissCrash => self.m.home.crash = None,
            Action::OpenCrashFolder => {
                let dir = crash::folder(&host.data);
                let opened =
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| setup_os::open_folder(&dir));
                if let Err(e) = opened {
                    self.log(&w::open_failed(&e), Tone::Warn, "");
                }
            }
            Action::BrowseMods => {
                if let Err(e) = setup_os::web_page("https://gamebanana.com/mods/games/14946") {
                    self.log(&w::open_failed(&e), Tone::Warn, "");
                }
            }
            Action::ModdingGuide => {
                let url = "https://github.com/Toxcious/mvs-classic/blob/main/docs/mods.md";
                if let Err(e) = setup_os::web_page(url) {
                    self.log(&w::open_failed(&e), Tone::Warn, "");
                }
            }
            Action::OpenModsFolder => {
                let dir = self.mods.dir().to_path_buf();
                let opened =
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| setup_os::open_folder(&dir));
                if let Err(e) = opened {
                    self.log(&w::open_failed(&e), Tone::Warn, "");
                }
            }
            // Bypass both the failed import and the game's own refresh on this launch.
            Action::PlayWithoutMods => {
                self.mods.failed = None;
                self.mods.set_use(false);
                self.mods_changed(host);
                self.play(host);
            }
            Action::Minimize => host.window.minimize(),
            // (the game keeps running when the launcher closes: window.ts launcherClose)
            Action::Close => return Next::Quit,
        }
        Next::Stay
    }

    /// Step 1 on a new install location: shown at once, its Cancel (setup done there) once that root's state is in.
    fn new_root(&mut self, host: &mut Host) {
        self.step_install(host);
        self.m.install.can_cancel = false;
        self.ask_state(host, Then::Install);
    }

    /// An online setting changed (`said`: its log line): saved, shown again.
    fn online_saved(&mut self, host: &mut Host, said: Option<String>) {
        if let Some(said) = said {
            self.online.settings_changed();
            match host.save_settings() {
                Ok(()) => self.log(&said, Tone::Ok, w::EM_ONLINE),
                Err(e) => self.log(&w::not_saved(&e.to_string()), Tone::Warn, ""),
            }
        }
        *self.m.settings.online = self.online.view(&host.settings.online);
    }

    fn save(&mut self, host: &mut Host) {
        if let Err(e) = host.save_settings() {
            self.log(&e.to_string(), Tone::Warn, "");
        }
    }

    /// What goes on with no frame drawn (a minimised window's too): the ops' answers, the run's events, Home's
    /// picture, the patch notes and their pictures, the game's end, the updater, and the boot's route once the
    /// splash has stood its time.
    pub fn poll(&mut self, host: &mut Host) -> Next {
        // The ops' answers.
        let mut k = 0;
        while k < self.asks.len() {
            let events = self.asks[k].1.poll();
            let ended = self.asks[k].1.ended();
            let mut answered = None;
            for e in events {
                if e.ends() {
                    answered = Some(e);
                }
            }
            if ended || answered.is_some() {
                let (ask, _) = self.asks.remove(k);
                let e = answered.unwrap_or(ImportEvent::Failed { say: Say::NoAnswer });
                self.answer(Some(host), ask, &e);
            } else {
                k += 1;
            }
        }
        self.run_events(host);
        self.drops.poll(
            &host.data,
            &mut self.ui,
            #[cfg(feature = "custom-fighters")]
            &mut self.fighters,
            &mut self.mods,
        );
        if self.mods.poll() {
            self.mods_changed(host);
        }
        self.poll_picture(host);
        self.poll_notes(host);
        self.poll_note_pictures(host);
        self.game_events(host);
        if self.update_events(host) == Next::Quit {
            return Next::Quit;
        }
        if self.checking && self.now() >= UPDATE_WAIT {
            self.checking = false;
            self.m.checking = false;
        }
        // A test started during a rebuild must finish before automatic Play. Keep polling it when minimised.
        if self.boot.is_some() && self.online.testing() {
            self.online.poll_test();
        }
        // The boot's route once the splash has stood its time and the update check answered; Play after a run that
        // asked for it.
        if self.now() >= SPLASH_MIN
            && !self.checking
            && !self.online.testing()
            && let Some(then) = self.boot.take()
        {
            // (an update offered keeps `--play` on Home: launcher.ts plays from `ready`)
            let offer = self.update.available().is_some();
            // A link asks for Play, including any rebuild. Missing files still need the player's setup.
            let invited = self.join.is_some() && self.state.as_ref().is_some_and(|s| s.setup);
            match then {
                // window.ts openWindow: `--play` opens the game alone when the store is ready
                Then::Boot if invited || (host.play && !offer && self.ready()) => {
                    if self.play(host) {
                        return Next::Quit;
                    }
                }
                Then::Ended { .. } => {
                    self.play(host);
                }
                _ => self.route(host),
            }
        }
        Next::Stay
    }

    /// One frame: `poll`, then the window's pointer and keys, the draw and the present.
    pub fn frame(&mut self, host: &mut Host) -> Result<Next> {
        if self.poll(host) == Next::Quit {
            return Ok(Next::Quit);
        }
        // The page.
        let mut keys = host.window.take_menu_keys();
        for key in ["LeftShift", "RightShift", "LeftControl", "RightControl"] {
            if host.window.held(key) && !keys.contains(&key) {
                keys.push(key);
            }
        }
        let pointer = self.pointer(host);
        let typed = std::mem::take(&mut self.online.typed);
        let t = self.now();
        self.online.read_state(&host.data, self.game.as_ref().map(Game::started_at));
        if self.ui.online_open() {
            self.online.check_servers(&host.settings.online);
        }
        self.online.poll_servers();
        self.online.poll_test();
        self.m.home.testing = self.online.testing();
        let view = self.online.view(&host.settings.online);
        if *self.m.settings.online != view {
            *self.m.settings.online = view;
        }
        // (the port's own) files dropped on the window: added to the mods folder, the Mods page opened on Home
        let dropped = host.window.take_dropped();
        if !dropped.is_empty() {
            self.drops.queue(dropped);
            if self.m.screen == Screen::Home {
                #[cfg(feature = "custom-fighters")]
                self.fighters.refresh(&host.data);
                self.ui.open_mods(true);
            }
        }
        let stale = self.state.as_ref().is_some_and(|s| s.mods_stale);
        let applying = self.run.as_ref().is_some_and(|(_, v)| v.mods.is_some());
        self.m.mods = self.mods.view(stale, applying);
        self.m.adding_mod = self.mods.adding() || self.drops.busy();
        self.drops.content.show(&mut self.m);
        #[cfg(feature = "custom-fighters")]
        {
            self.fighters.poll(&host.data);
            if self.ui.mods_open() && self.ui.mod_tab() == mvs_settings::ModTab::Fighters {
                self.fighters.watch(&host.data);
            }
            self.m.fighters.clone_from(&self.fighters.view);
        }
        let show_fort = self.showcase && self.m.screen == Screen::Home;
        if show_fort {
            if self.fort.is_none()
                && self.run.is_none()
                && self.game.is_none()
                && matches!(self.m.home.state, HomeState::Ready | HomeState::Update | HomeState::Updating)
            {
                self.fort = fort::Worker::start(Self::store(host), host.data.clone()).ok();
            }
            if !self.fort.as_mut().is_none_or(|f| f.poll(&host.gpu, &mut self.ui)) {
                self.showcase = false;
            }
        }
        if (!self.showcase || !show_fort) && self.fort.take().is_some() {
            self.ui.set_tree_fort(None);
            self.ui.set_feature_art(None);
        }
        let actions = self.ui.frame(&host.gpu, host.swap.back_buffer(), &self.m, pointer, &keys, &typed, t)?;
        if host.settings.launcher.mod_tab != self.ui.mod_tab() {
            host.settings.launcher.mod_tab = self.ui.mod_tab();
            if let Err(e) = host.save_settings() {
                self.log(&w::not_saved(&e.to_string()), Tone::Warn, "");
            }
        }
        host.window.set_hand_cursor(self.ui.hand_cursor());
        let mut next = Next::Stay;
        for a in actions {
            if self.act(host, a) == Next::Quit {
                next = Next::Quit;
            }
        }
        host.swap.present(true)?;
        Ok(next)
    }

    /// The pointer in the client area's pixels (the window's WM_MOUSEMOVE), the wheel's notches since the last frame,
    /// the left button and its click (on the button's release where the pointer is).
    // Unverified: the button is polled (GetAsyncKeyState while the window has the focus): the window hands its
    // buttons only to the bound devices' actions, which the launcher has none of. A press and release inside one
    // frame (8 ms) is missed.
    fn pointer(&mut self, host: &mut Host) -> mvs_ui::launcher::draw::Pointer {
        #[cfg(windows)]
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        #[cfg(windows)]
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let wheel = host.devices.take_wheel();
        // (the port's own) Ctrl+V (U+0016): the clipboard's first line typed into the focused box
        for ch in host.devices.take_chars() {
            if ch == '\u{16}' {
                let text = setup_os::paste_text(host.window.hwnd).unwrap_or_default();
                self.online.typed.extend(mvs_ui::menu::MenuView::pasted(&text));
            } else {
                self.online.typed.push(ch);
            }
        }
        let at = host.devices.pointer.map(|(x, y)| [x, y]);
        // SAFETY: plain reads of the foreground window and the button's state.
        #[cfg(windows)]
        let down = unsafe {
            GetForegroundWindow() == host.window.hwnd
                && (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0
        };
        #[cfg(not(windows))]
        let down = host.window.left_down();
        let click = self.was_down && !down && at.is_some();
        self.was_down = down;
        mvs_ui::launcher::draw::Pointer { at, down, click, wheel }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cold_invite_waits_for_the_store_then_the_selected_mods() {
        assert_eq!(play_step(None, false), PlayStep::Setup);
        let mut s = ImportState { current: true, ..Default::default() };
        assert_eq!(play_step(Some(&s), false), PlayStep::Setup);
        s.setup = true;
        s.stale.push("texture".into());
        assert_eq!(play_step(Some(&s), true), PlayStep::Rebuild);
        s.stale.clear();
        s.new_build = true;
        assert_eq!(play_step(Some(&s), false), PlayStep::Rebuild);
        s.new_build = false;
        s.current = false;
        assert_eq!(play_step(Some(&s), false), PlayStep::Setup);
        s.current = true;
        assert_eq!(play_step(Some(&s), true), PlayStep::ApplyMods);
        assert_eq!(play_step(Some(&s), false), PlayStep::Start);
    }

    #[test]
    fn only_a_crash_retries_once_on_one_thread() {
        let req = ImportRequest {
            data_root: "Classic".into(),
            paks: "Beta".into(),
            setup: true,
            then_play: true,
            ..Default::default()
        };
        let attempt = || Recovery { retry: Some(req.clone()), ..Default::default() };
        let crash = Say::WorkerStopped { code: Some(-1073740791) };
        let mut r = attempt();
        assert_eq!(r.next(&crash), Some(ImportRequest { threads: 1, ..req.clone() }));
        assert_eq!(r.next(&crash), None);
        let view = ImportView::new(true, true, false, None, None, 0.);
        let stats = crate::import::WorkerStats { threads: 16, allocation_failed: true, ..Default::default() };
        assert_eq!(r.record(&view, &crash, stats), w::BUILD_MEMORY);
        assert_eq!(
            r.record(&view, &crash, crate::import::WorkerStats { threads: 1, ..Default::default() }),
            w::BUILD_CRASH
        );
        assert_eq!(r.report.matches("0xC0000409").count(), 2);
        for cause in [Say::Cancelled, Say::NoBetaChosen, Say::Error { detail: "disk".into() }] {
            assert_eq!(attempt().next(&cause), None);
        }
        assert_eq!(Recovery::default().next(&crash), None);
    }

    #[test]
    fn only_a_rebuild_requested_by_play_offers_a_play_retry() {
        let mut m = Model::default();
        FailedRun::Mods.show(&mut m, "mods");
        assert!(m.home.play_problem.is_none());
        assert!(m.build.stopped.is_none());

        FailedRun::Build { setup: true, then_play: false }.show(&mut m, "setup");
        assert_eq!(m.build.stopped.as_deref(), Some("setup"));
        assert!(m.home.play_problem.is_none());

        let mut m = Model::default();
        FailedRun::Build { setup: false, then_play: true }.show(&mut m, "rebuild");
        assert_eq!(m.home.play_problem, Some(PlayProblem::Play("rebuild".into())));
        assert!(m.build.stopped.is_none());

        FailedRun::Build { setup: false, then_play: false }.show(&mut m, "manual");
        assert_eq!(m.home.play_problem, Some(PlayProblem::Rebuild("manual".into())));
        assert!(m.build.stopped.is_none());
    }

    /// A typed folder: quotes and spaces around it dropped; empty, not a full path, or no folder there refused.
    #[test]
    fn a_typed_folder_is_checked() {
        let here = std::env::temp_dir();
        let quoted = format!("  \"{}\" ", here.display());
        assert_eq!(typed_folder(&quoted), Ok(here.clone()));
        assert_eq!(typed_folder("  "), Err(w::PATH_EMPTY.to_owned()));
        assert_eq!(typed_folder("Games/MVS"), Err(w::PATH_NOT_FULL.to_owned()));
        let missing = here.join("mvs-no-such-folder-for-a-test");
        assert_eq!(typed_folder(&missing.display().to_string()), Err(w::PATH_NO_FOLDER.to_owned()));
        let file = std::env::current_exe().expect("the test's exe");
        assert_eq!(typed_folder(&file.display().to_string()), Err(w::PATH_NO_FOLDER.to_owned()));
    }
}
