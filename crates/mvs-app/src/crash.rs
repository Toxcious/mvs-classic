//! Crash reports: one text file per crash in the data folder's `crashes/`, the newest [`KEPT`] kept, and the run's
//! log in `logs/`. The game writes what only it knows (the panic, the exception, what it was doing); the launcher,
//! which outlives the game, adds how the process ended and the log's last lines, and shows the notice. Reports stay
//! on the player's PC.

pub mod context;
pub mod reason;
pub mod report;
pub mod stderr;
pub mod test;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};

pub use reason::Reason;
pub use report::{Ended, Kind, Report};

/// The reports' folder in the data folder.
pub const FOLDER: &str = "crashes";
/// The reports kept: the writer deletes the older ones.
pub const KEPT: usize = 10;
/// The run logs' folder in the data folder.
pub const LOG_FOLDER: &str = "logs";
/// The log of the game's current or last run: its stderr, handed to it by the launcher.
pub const GAME_LOG: &str = "game.log";
/// The run before it, renamed from [`GAME_LOG`] when a new run starts.
pub const GAME_LOG_PREV: &str = "game-prev.log";
/// The log lines a report keeps, the last ones.
pub const LOG_TAIL: usize = 200;

/// The program a report is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Game,
    Launcher,
}

impl Program {
    /// Its name in a report.
    pub fn name(self) -> &'static str {
        match self {
            Program::Game => "game",
            Program::Launcher => "launcher",
        }
    }

    /// The program a report's name is of.
    pub fn from_name(s: &str) -> Option<Program> {
        match s {
            "game" => Some(Program::Game),
            "launcher" => Some(Program::Launcher),
            _ => None,
        }
    }

    /// Its version line.
    fn version(self) -> String {
        match self {
            Program::Game => mvs_version::version_line(),
            Program::Launcher => mvs_version::launcher_version_line(),
        }
    }
}

/// The reports' folder of data folder `data`.
pub fn folder(data: &Path) -> PathBuf {
    data.join(FOLDER)
}

/// The game's run log in data folder `data`.
pub fn game_log(data: &Path) -> PathBuf {
    data.join(LOG_FOLDER).join(GAME_LOG)
}

/// The run log before it.
pub fn game_log_prev(data: &Path) -> PathBuf {
    data.join(LOG_FOLDER).join(GAME_LOG_PREV)
}

/// What a report written from this process carries of the PC and the run.
struct Context {
    program: Program,
    /// The lines in the order each was first set, by key: `system`, `gpu`, `driver`, `window`, `mods`, `online`,
    /// `screen`, `focus`.
    lines: Vec<(&'static str, String)>,
    mods_on: bool,
}

/// The process's context. Held only to read or change it; what runs under it is `set_line`'s `changed`, which takes
/// the exception filter's own lock (`windows::PARTS`), never this one. The panic hook takes it with `try_lock`, so a
/// panic while it is held does not wait on it.
static CONTEXT: Mutex<Context> = Mutex::new(Context { program: Program::Game, lines: Vec::new(), mods_on: false });

/// The reports this process's panic hook wrote, which [`went_on`] marks when the run ends cleanly.
static WRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The context, unless it is held: a few tries, then None (the thread that holds it may be the one that panicked).
fn try_context() -> Option<MutexGuard<'static, Context>> {
    for _ in 0..100 {
        match CONTEXT.try_lock() {
            Ok(g) => return Some(g),
            // (a panic while it was held: what it holds is whole, each change being one assignment)
            Err(TryLockError::Poisoned(p)) => return Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    }
    None
}

/// The context to change (a lock poisoned by a panic elsewhere is taken as it is).
fn context_mut() -> MutexGuard<'static, Context> {
    CONTEXT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Writes a report for each panic of `program` and, on Windows, for an exception nothing else handles; replaces the
/// default panic message's only home, the console. Called first thing in each program's run.
pub fn install(data: &Path, program: Program) {
    context_mut().program = program;
    if program == Program::Game {
        stderr::take_over();
        eprintln!("mvs: {}", program.version());
        #[cfg(windows)]
        windows::install(data);
        if let Some(line) = context::system_line() {
            set_line("system", line);
        }
    }
    let dir = data.to_path_buf();
    // (the default message first: a terminal start still shows it)
    let printed = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        printed(info);
        // (the lines up to the panic's own reach the log before the process may end)
        stderr::drain();
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let trace = std::backtrace::Backtrace::force_capture();
        let mut r = report_of(Kind::Panic, format!("thread {thread}: {info}"));
        r.backtrace = trace.to_string();
        // (a report that cannot be written is lost: the hook never fails)
        if let Ok(path) = report::write(&dir, &r) {
            // (the list is taken with a few tries, never waited on: a panic in the hook's own lock would hang the run)
            for _ in 0..100 {
                match WRITTEN.try_lock() {
                    Ok(mut w) => {
                        w.push(path);
                        break;
                    }
                    Err(TryLockError::Poisoned(p)) => {
                        p.into_inner().push(path);
                        break;
                    }
                    Err(TryLockError::WouldBlock) => std::thread::yield_now(),
                }
            }
        }
    }));
}

/// The run ended cleanly: each report this process wrote was of a panic it went on after, so each is saved again
/// marked [`Report::went_on`] and the launcher does not tell it as a crash.
pub fn went_on() {
    let paths = std::mem::take(&mut *WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for path in paths {
        if let Some(r) = report::read(&path) {
            let _ = report::save(&path, &Report { went_on: true, ..r });
        }
    }
}

/// A report of `kind` from this process: its version, the time and the latest context.
pub fn report_of(kind: Kind, error: String) -> Report {
    let (program, lines, mods_on) = match try_context() {
        Some(c) => (c.program, c.lines.iter().map(|(k, v)| format!("{k}: {v}")).collect(), c.mods_on),
        None => (Program::Game, Vec::new(), false),
    };
    Report {
        program,
        version: program.version(),
        at: crate::import::serve::iso_utc(std::time::SystemTime::now()),
        kind,
        error,
        backtrace: String::new(),
        context: lines,
        mods_on,
        ended: None,
        went_on: false,
        log_tail: Vec::new(),
    }
}

/// A report written for a run that ended on `e`: a lost device, a store error or another; None when it could not be
/// written.
pub fn write_run_error(data: &Path, e: &crate::Error) -> Option<PathBuf> {
    let kind = if e.is_device_lost() { Kind::DeviceLost } else { Kind::RunError { store: is_store_error(e) } };
    report::write(data, &report_of(kind, e.to_string())).ok()
}

/// `e` is the store's (a pack missing or unreadable), as the app's error or wrapped in a part's.
pub fn is_store_error(e: &crate::Error) -> bool {
    use crate::Error as E;
    fn render(e: &mvs_render::Error) -> bool {
        use mvs_render::Error as R;
        matches!(e, R::Store(_) | R::View(mvs_view::Error::Store(_)) | R::Vfx(mvs_vfx::Error::Store(_)))
    }
    match e {
        E::Store(_)
        | E::Data(mvs_data::DataError::Store(_))
        | E::View(mvs_view::Error::Store(_))
        | E::Ui(mvs_ui::Error::Store(_)) => true,
        E::Render(r) | E::Ui(mvs_ui::Error::Render(r)) => render(r),
        _ => false,
    }
}

/// Context line `key: value` set (in its place when it was set before) and printed to the run's log.
pub fn set_line(key: &'static str, value: String) {
    eprintln!("mvs: {key}: {value}");
    let mut c = context_mut();
    match c.lines.iter_mut().find(|(k, _)| *k == key) {
        Some(l) => l.1 = value,
        None => c.lines.push((key, value)),
    }
    changed(&c);
}

/// The mod paks of the store's layer as a context line; mods on when there are any.
pub fn set_mods(names: &[String]) {
    context_mut().mods_on = !names.is_empty();
    set_line("mods", context::mods_line(names));
}

/// The game's latest context line (its screen and, in a match, its setup), which a report written from the game
/// carries; the log gets the same line.
pub fn set_screen(line: String) {
    set_line("screen", line);
}

/// The context changed: what the exception filter writes made again (it makes nothing once a crash has begun).
fn changed(c: &Context) {
    #[cfg(windows)]
    if c.program == Program::Game {
        let lines: Vec<String> = c.lines.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        windows::prepare(&lines, c.mods_on);
    }
    #[cfg(not(windows))]
    let _ = c;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_error_is_found_where_a_part_wraps_it() {
        let store = || mvs_store::StoreError::NoEntry { kind: "k".into(), path: "p".into() };
        assert!(is_store_error(&crate::Error::Store(store())));
        assert!(is_store_error(&crate::Error::Ui(mvs_ui::Error::Store(store()))));
        assert!(is_store_error(&crate::Error::Render(mvs_render::Error::Store(store()))));
        assert!(!is_store_error(&crate::Error::Match("no".into())));
    }

    #[test]
    fn a_survived_panic_is_marked_and_the_launcher_skips_it() {
        let data = std::env::temp_dir().join(format!("mvs-crash-went-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let before = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
        let mut crash = report_of(Kind::Ended, String::new());
        crash.at = "2026-12-19T13:03:01.000Z".into();
        let crash_path = report::write(&data, &crash).expect("written");
        let mut panic = report_of(Kind::Panic, "thread main: x".into());
        panic.at = "2026-12-19T13:03:02.000Z".into();
        let panic_path = report::write(&data, &panic).expect("written");
        let mut launcher = report_of(Kind::Ended, String::new());
        launcher.program = Program::Launcher;
        launcher.at = "2026-12-19T13:03:03.000Z".into();
        let launcher_path = report::write(&data, &launcher).expect("written");
        // (a launcher's report is the newest file, and the game's is found under it)
        let newest = report::newest_since(&data, before).expect("found");
        assert!(newest == panic_path || newest == crash_path, "{}", newest.display());
        assert_ne!(newest, launcher_path);
        // the panic is marked as one the game went on after: the crash is the one found
        let marked = Report { went_on: true, ..report::read(&panic_path).unwrap() };
        report::save(&panic_path, &marked).expect("saved");
        assert_eq!(report::read(&panic_path).map(|r| r.went_on), Some(true));
        assert_eq!(report::newest_since(&data, before), Some(crash_path));
        // a time after every report: none
        assert_eq!(
            report::newest_since(&data, std::time::SystemTime::now() + std::time::Duration::from_secs(60)),
            None
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_newest_ten_reports_are_kept() {
        let data = std::env::temp_dir().join(format!("mvs-crash-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        for s in 0..12 {
            let mut r = report_of(Kind::Panic, format!("panic {s}"));
            r.at = format!("2026-12-19T13:03:{s:02}.000Z");
            report::write(&data, &r).expect("written");
        }
        // (one more at a time already taken: a name of its own, and the newest. Linux gives files written within a few
        // milliseconds the same time)
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut again = report_of(Kind::Panic, "again".into());
        again.at = "2026-12-19T13:03:11.000Z".into();
        let path = report::write(&data, &again).expect("written");
        assert!(path.to_string_lossy().ends_with(" (2).txt"), "{}", path.display());
        let kept = report::list(&data);
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept.first(), Some(&path));
        assert!(kept.iter().all(|p| report::read(p).is_some()));
        let _ = std::fs::remove_dir_all(&data);
    }
}
