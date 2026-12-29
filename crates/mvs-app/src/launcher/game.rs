//! The game's program as the launcher sees it (app/src/window.ts openGame, the `started` / `ended` game events): PLAY
//! starts the game (`MVS Classic.exe`, `mvs.exe` in a build) with `--play --store <the store>` beside the launcher's exe, Home shows it running until it ends, and
//! PLAY while it runs brings its window forward. The game keeps running when the launcher closes.
//!
//! Each start hands the game a fresh run log as its stderr (`crate::crash::game_log`, the last run's renamed to
//! `game_log_prev`): a file, not a pipe, since the game outlives the launcher and a write to a pipe nobody reads
//! fails. The game puts a pipe of its own in front of the file (`crate::crash::stderr`), so a write the file does not
//! take (a full drive) drops the line instead of closing the game. A launcher with a stderr of its own (a terminal it
//! was started from) follows the file there. How the game ended (`end`) decides whether its crash report is
//! completed, written, or there is none.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::crash::{self, Ended};

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SW_RESTORE, SetForegroundWindow, ShowWindow,
};
#[cfg(windows)]
use windows::core::BOOL;

/// What the game is started with besides its store.
#[derive(Clone, Debug, Default)]
pub struct GameArgs {
    /// The game's program (beside the launcher's, mvs_release::game_exe).
    pub exe: PathBuf,
    /// `--data`: the data folder the launcher was given (None: the default, which the game finds the same way).
    pub data: Option<PathBuf>,
    /// `--online-defaults`: the release's online.json the launcher reads.
    pub online_defaults: PathBuf,
    /// `--adapter`: the GPU the launcher was told to use.
    pub adapter: Option<String>,
    /// The launcher's arguments it does not know itself, passed on to the game as they came (`--no-audio`,
    /// `--size 1920x1080`).
    pub pass_on: Vec<String>,
}

impl GameArgs {
    /// The game's program for this launcher: in the release's game folder, else (a dev build) beside it.
    pub fn beside_this_exe() -> PathBuf {
        let exe = std::env::current_exe().unwrap_or_default();
        exe.parent().map_or_else(|| PathBuf::from(mvs_release::PLATFORM_GAME_EXE), mvs_release::game_exe)
    }

    /// The data folder the game writes to (its run log, its crash reports): `--data`'s, else the default, which the
    /// game finds from its own program the same way (`mvs_release::app_root`).
    pub fn data_folder(&self) -> PathBuf {
        self.data.clone().unwrap_or_else(|| mvs_settings::data_dir(None))
    }

    /// The command line for a run on `store`: the menus from the title (`--play`), the store opened at once.
    pub fn line(&self, store: &Path) -> Vec<OsString> {
        let mut a: Vec<OsString> = vec!["--play".into(), "--store".into(), store.into()];
        a.extend(["--online-defaults".into(), self.online_defaults.clone().into()]);
        if let Some(d) = &self.data {
            a.extend(["--data".into(), d.into()]);
        }
        if let Some(g) = &self.adapter {
            a.extend(["--adapter".into(), g.into()]);
        }
        a.extend(self.pass_on.iter().map(OsString::from));
        a
    }

    fn start_with<T>(
        &self,
        store: &Path,
        join: &mut Option<String>,
        start: impl FnOnce(Vec<OsString>) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        let line = match join.as_deref() {
            Some(code) => self.join_line(store, code),
            None => self.line(store),
        };
        let game = start(line)?;
        *join = None;
        Ok(game)
    }

    /// The command line for a run on `store` that joins the lobby of `code` once online play lets it (a join link,
    /// launcher::link): `line`'s, then `--online-open join:<code>`.
    pub fn join_line(&self, store: &Path, code: &str) -> Vec<OsString> {
        let mut a = self.line(store);
        a.extend(["--online-open".into(), format!("join:{code}").into()]);
        a
    }
}

/// The game's process, started from PLAY.
#[derive(Debug)]
pub struct Game {
    child: Child,
    started: Instant,
    /// The run log handed to it; None when it could not be made (the game then has the launcher's stderr).
    log: Option<PathBuf>,
    /// How it ended, once `ended` saw it.
    status: Option<ExitStatus>,
    /// Set to end the thread that follows the log (`follow`).
    stop: Option<Arc<AtomicBool>>,
}

impl Game {
    /// Play, optionally joining a lobby. A failed spawn leaves the invitation for the next Play.
    pub(super) fn start(
        args: &GameArgs,
        store: &Path,
        join: &mut Option<String>,
        base_only: bool,
    ) -> std::io::Result<Game> {
        args.start_with(store, join, |line| Game::spawn(args, line, base_only))
    }

    fn spawn(args: &GameArgs, line: Vec<OsString>, base_only: bool) -> std::io::Result<Game> {
        let dir = args.exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut cmd = Command::new(&args.exe);
        cmd.args(line).current_dir(dir);
        if base_only {
            cmd.env(crate::import::cosmetics::BASE_ONLY, "1");
        }
        // (no log made, a full disk or a read-only folder: the game starts all the same, its lines where they went
        // before)
        let data = args.data_folder();
        let log = fresh_log(&data).ok();
        let path = log.is_some().then(|| crash::game_log(&data));
        if let Some(f) = log {
            cmd.stderr(Stdio::from(f));
        }
        let child = cmd.spawn()?;
        let stop = path.as_ref().filter(|_| has_stderr()).map(|p| follow(p.clone()));
        Ok(Game { child, started: Instant::now(), log: path, status: None, stop })
    }

    /// Whether the process ended (polled each frame); its status is kept (`status`).
    pub fn ended(&mut self) -> bool {
        if self.status.is_some() {
            return true;
        }
        match self.child.try_wait() {
            Ok(None) => false,
            Ok(Some(s)) => {
                self.status = Some(s);
                self.stop_following();
                true
            }
            // (its process cannot be asked: taken as ended, with no status)
            Err(_) => {
                self.stop_following();
                true
            }
        }
    }

    /// How it ended, once `ended` said it did; None while it runs or when its status could not be read.
    pub fn status(&self) -> Option<ExitStatus> {
        self.status
    }

    /// Its run log; None when it had none of the launcher's.
    pub fn log(&self) -> Option<&Path> {
        self.log.as_deref()
    }

    fn stop_following(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// The seconds since it started.
    pub fn seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// When it started, on the wall clock (a file it wrote is as new or newer).
    pub fn started_at(&self) -> std::time::SystemTime {
        std::time::SystemTime::now() - self.started.elapsed()
    }

    /// Its window brought forward, restored when minimised (window.ts openGame on a game window that is open).
    pub fn bring_forward(&self) {
        raise(self.child.id());
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        // (a join link's game is dropped once started: its log is not followed after)
        self.stop_following();
    }
}

/// A fresh run log in data folder `data`, open to be written: the last run's renamed to `game_log_prev` first (its
/// folder made when missing).
pub fn fresh_log(data: &Path) -> std::io::Result<File> {
    let log = crash::game_log(data);
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if log.exists() {
        // (a failed rename leaves the last run's to be written over: the new run's log matters more)
        let _ = std::fs::rename(&log, crash::game_log_prev(data));
    }
    File::create(log)
}

/// How often the log is looked at for new lines.
const FOLLOW_EVERY: Duration = Duration::from_millis(100);

/// The log at `path` followed on a thread of its own: what the game adds to it is printed on the launcher's stderr,
/// until the flag answered is set (the game ended); what it wrote up to then is printed first.
fn follow(path: PathBuf) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let _ = std::thread::Builder::new().name("game log".into()).spawn(move || {
        let Ok(mut f) = File::open(&path) else { return };
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let last = flag.load(Ordering::Relaxed);
            loop {
                match f.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = std::io::stderr().write_all(&buf[..n]);
                    }
                }
            }
            if last {
                return;
            }
            std::thread::sleep(FOLLOW_EVERY);
        }
    });
    stop
}

/// The launcher has a stderr to follow the log on: one it was handed or the console it attached
/// (`crate::console::attach_parent`); not when started from Explorer or a shortcut.
#[cfg(windows)]
fn has_stderr() -> bool {
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
    // SAFETY: reads this process's standard handle.
    unsafe { GetStdHandle(STD_ERROR_HANDLE) }.is_ok_and(|h| !h.is_invalid() && !h.0.is_null())
}

/// The launcher has a stderr to follow the log on: a Linux program always has one (a terminal, the session's log).
#[cfg(not(windows))]
fn has_stderr() -> bool {
    true
}

/// The last `n` lines of the log at `path` (a line's `\r` dropped, a last line with no line end kept); none when it
/// cannot be read. Only its last part is read, the tail of a long run.
pub fn log_tail(path: &Path, n: usize) -> Vec<String> {
    /// The most of the log read, from its end.
    const MOST: u64 = 1 << 20;
    let Ok(mut f) = File::open(path) else { return Vec::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    let from = len.saturating_sub(MOST);
    let mut bytes = Vec::new();
    if f.seek(SeekFrom::Start(from)).is_err() || f.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.split('\n').collect();
    // (a log read from its middle starts with a part of a line; a last line end leaves an empty part)
    if from > 0 {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let skip = lines.len().saturating_sub(n);
    lines[skip..].iter().map(|l| l.trim_end_matches('\r').to_owned()).collect()
}

/// What the game's end comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It closed, or ended in a way that is no crash with no report (a kill from Task Manager): "Game closed".
    Closed,
    /// It wrote a report in this run (the path): the launcher adds how it ended and the log's tail, and tells the
    /// player.
    Complete(PathBuf, Ended),
    /// A crash with no report (an abort, a stack overflow): the launcher writes one and tells the player.
    Write(Ended),
}

/// The end of a game whose status was `ended` (`Ended::from_status`; None a clean exit) and whose run left the report
/// `report` (one that reads, written since it started).
pub fn end(ended: Option<Ended>, report: Option<PathBuf>) -> End {
    match (ended, report) {
        (None, _) => End::Closed,
        (Some(e), Some(path)) => End::Complete(path, e),
        (Some(e), None) if e.is_crash() => End::Write(e),
        (Some(_), None) => End::Closed,
    }
}

/// The top-level window of process `pid` brought forward, restored when minimised (the game's, by its pid: Play, a
/// join link).
#[cfg(windows)]
pub fn raise(pid: u32) {
    let mut found = (pid, HWND::default());
    extern "system" fn each(hwnd: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `found` pair EnumWindows was handed, alive through the call.
        let found = unsafe { &mut *(l.0 as *mut (u32, HWND)) };
        let mut pid = 0;
        // SAFETY: plain reads of a top-level window EnumWindows handed over.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == found.0 && IsWindowVisible(hwnd).as_bool() && GetWindow(hwnd, GW_OWNER).is_err() {
                found.1 = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    // SAFETY: the callback reads `found` only during the call; the window found is the game's own.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut (u32, HWND) as isize));
        if found.1.is_invalid() {
            return;
        }
        let _ = AllowSetForegroundWindow(found.0);
        if IsIconic(found.1).as_bool() {
            let _ = ShowWindow(found.1, SW_RESTORE);
        }
        let _ = SetForegroundWindow(found.1);
    }
}

/// The top-level window of process `pid` brought forward: nothing on Linux.
// Deviation: Wayland lets no program raise another's window, so the launcher leaves the game's where it is (the
// game can raise its own).
#[cfg(not(windows))]
pub fn raise(_pid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder of its own for test `name`, empty.
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mvs-launcher-game-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn each_end_comes_to_its_outcome() {
        let report = || Some(PathBuf::from("D:/data/crashes/2026-12-19 14-03-22.txt"));
        // a clean exit: closed, a report of this run or not
        assert_eq!(end(None, None), End::Closed);
        assert_eq!(end(None, report()), End::Closed);
        // a report of this run: completed, whatever the code (a run error's 1 included)
        let panic = Ended::Code(101);
        assert_eq!(end(Some(panic), report()), End::Complete(report().unwrap(), panic));
        assert_eq!(end(Some(Ended::Code(1)), report()), End::Complete(report().unwrap(), Ended::Code(1)));
        // a crash code and no report: written
        for e in [Ended::Code(0xC000_00FD), Ended::Code(0xC000_0409), Ended::Code(3), panic, Ended::Signal(11)] {
            assert_eq!(end(Some(e), None), End::Write(e));
        }
        // a kill (Task Manager's 1, a Linux SIGKILL) and no report: closed
        assert_eq!(end(Some(Ended::Code(1)), None), End::Closed);
        assert_eq!(end(Some(Ended::Signal(9)), None), End::Closed);
    }

    #[test]
    fn a_log_tail_is_its_last_lines() {
        let d = scratch("tail");
        let log = d.join("game.log");
        // fewer lines than the tail, Windows line ends
        std::fs::write(&log, "mvs: one\r\nmvs: two\r\n").unwrap();
        assert_eq!(log_tail(&log, 200), ["mvs: one", "mvs: two"]);
        // more: the last ones; an empty line kept
        let many: String = (0..250).map(|k| format!("line {k}\n")).collect();
        std::fs::write(&log, format!("{many}\nend\n")).unwrap();
        let tail = log_tail(&log, 200);
        assert_eq!((tail.len(), tail[0].as_str(), tail[198].as_str(), tail[199].as_str()), (200, "line 52", "", "end"));
        // a last line with no line end (a crash mid-write)
        std::fs::write(&log, "first\nthread 'main' has overflowed its stack").unwrap();
        assert_eq!(log_tail(&log, 1), ["thread 'main' has overflowed its stack"]);
        // no log
        assert!(log_tail(&d.join("none.log"), 200).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_new_run_log_keeps_the_last_one() {
        let d = scratch("rename");
        // the first run: the folder made
        drop(fresh_log(&d).unwrap());
        assert!(crash::game_log(&d).is_file() && !crash::game_log_prev(&d).exists());
        std::fs::write(crash::game_log(&d), "run 1\n").unwrap();
        // the next: the last renamed, a fresh one made; a run before that written over
        let mut f = fresh_log(&d).unwrap();
        f.write_all(b"run 2\n").unwrap();
        drop(f);
        assert_eq!(std::fs::read_to_string(crash::game_log_prev(&d)).unwrap(), "run 1\n");
        drop(fresh_log(&d).unwrap());
        assert_eq!(std::fs::read_to_string(crash::game_log_prev(&d)).unwrap(), "run 2\n");
        assert_eq!(std::fs::read_to_string(crash::game_log(&d)).unwrap(), "");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_game_is_started_on_the_store_with_the_launchers_folders() {
        let a = GameArgs {
            exe: PathBuf::from("C:/MVS/mvs.exe"),
            data: Some(PathBuf::from("D:/data")),
            online_defaults: PathBuf::from("C:/MVS/online.json"),
            adapter: None,
            pass_on: Vec::new(),
        };
        let line: Vec<String> =
            a.line(Path::new("D:/data/store")).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(
            line,
            ["--play", "--store", "D:/data/store", "--online-defaults", "C:/MVS/online.json", "--data", "D:/data"]
        );
    }

    #[test]
    fn a_failed_start_keeps_the_join_for_one_successful_retry() {
        let args = GameArgs::default();
        let store = Path::new("D:/store");
        let mut join = Some(String::from("ABCD"));
        let failed = args.start_with(store, &mut join, |line| {
            assert_eq!(line, args.join_line(store, "ABCD"));
            Err::<(), _>(std::io::Error::other("not started"))
        });
        assert!(failed.is_err());
        assert_eq!(join.as_deref(), Some("ABCD"));
        assert_eq!(args.start_with(store, &mut join, Ok).unwrap(), args.join_line(store, "ABCD"));
        assert!(join.is_none());
        assert_eq!(args.start_with(store, &mut join, Ok).unwrap(), args.line(store));
    }

    #[test]
    fn the_launchers_unknown_arguments_go_to_the_game_last() {
        let a = GameArgs {
            exe: PathBuf::from("C:/MVS/mvs.exe"),
            data: None,
            online_defaults: PathBuf::from("C:/MVS/online.json"),
            adapter: None,
            pass_on: vec!["--size".into(), "1920x1080".into(), "--no-audio".into()],
        };
        let line: Vec<String> =
            a.join_line(Path::new("D:/store"), "ABCD").iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(
            line,
            [
                "--play",
                "--store",
                "D:/store",
                "--online-defaults",
                "C:/MVS/online.json",
                "--size",
                "1920x1080",
                "--no-audio",
                "--online-open",
                "join:ABCD"
            ]
        );
    }
}
