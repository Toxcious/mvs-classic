//! The import as a child process: `mvs-launcher.exe
//! --import-worker <op>` (the exe that starts it: the self-test's is `mvs.exe`) reads its request as one JSON line
//! on stdin and writes `mvs_ui::launcher::import_view::ImportEvent` JSON lines on stdout; the parent reads them on
//! a thread into a channel the launcher drains each frame. The child runs
//! below normal priority in a job object (`job`) that caps its memory and kills it when its parent ends; a stdin line
//! `cancel` sets the import's cancel flag, a kill follows after 5 s, and the next start cleans what a killed run
//! left (the store's dead lock, its temp files: `serve`'s state op and the run).
//!
//! The setup flow over it: `detect` lists the beta's folders found (one
//! `Detected`), a folder the player picks is named by `check` (one `Source`); a usable one (`Beta`, its key opening
//! the paks) goes in the run's request as `paks`. No run starts while the game's program runs (its store's packs are
//! open; the run switches them). `state` says whether setup holds and what is stale.

pub mod cosmetics;
pub mod job;
pub mod serve;
pub mod steam;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mvs_ui::launcher::import_view::{ImportEvent, LogLevel, Say};

use crate::{Error, Result};

pub use crate::launcher::setup_os::store_dir;

/// An op of the worker (the request's fields each op reads are named on them).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportRequest {
    /// The data root: the store (`store_dir`) and setup.json go in it (run, state).
    pub data_root: PathBuf,
    /// The run: the beta folder setup chose (empty: setup.json's). The check: the folder to name.
    pub paks: PathBuf,
    /// The detect op: the folder setup used last (settings' beta_dir), offered first.
    #[serde(default)]
    pub last: Option<PathBuf>,
    /// The run is setup's step 3 (else a rebuild from Home): the launcher's view of it.
    #[serde(default)]
    pub setup: bool,
    /// The game opens once the run ends well.
    #[serde(default)]
    pub then_play: bool,
    /// Every kind rebuilt.
    pub force: bool,
    /// The build threads (0: choose automatically within the job's budget for a run).
    pub threads: usize,
    /// (the port's own) The mod paks on, lowest priority first (`mvs_pak::mods::mod_paks`): the mods op's layer, the
    /// state op's `mods_stale` against them.
    #[serde(default)]
    pub mods: Vec<PathBuf>,
    /// Player profile whose switches and package ownership must still match at apply time.
    #[serde(default)]
    pub mod_data: Option<PathBuf>,
    /// (the port's own) A store given to the launcher (`--store`): the mods op builds its layer there instead of the
    /// data root's.
    #[serde(default)]
    pub store: Option<PathBuf>,
}

/// The worker's operations (`--import-worker <op>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerOp {
    /// The import whole.
    Run,
    /// Whether setup holds, and the store's state against the paks (staleness).
    State,
    /// The beta's folders on this machine (Steam's libraries).
    Detect,
    /// A folder's check (mvs_pak::setup's SourceCheck).
    Check,
    /// (the port's own) The mod layer built over the store from the request's mods (none: taken out).
    Mods,
}

impl WorkerOp {
    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            WorkerOp::Run => "run",
            WorkerOp::State => "state",
            WorkerOp::Detect => "detect",
            WorkerOp::Check => "check",
            WorkerOp::Mods => "mods",
        }
    }

    pub fn parse(s: &str) -> Option<WorkerOp> {
        [WorkerOp::Run, WorkerOp::State, WorkerOp::Detect, WorkerOp::Check, WorkerOp::Mods]
            .into_iter()
            .find(|o| o.name() == s)
    }
}

const GB: u64 = 1 << 30;
/// The least and most memory a worker may commit. The minimum-spec test uses one thread at 2.5 GiB.
const MIN_CAP: u64 = 5 * GB / 2;
const MAX_CAP: u64 = 8 * GB;
/// The time a cancelled worker has to end before it is killed.
// Deviation: the import process is not killed 1 s after its `ended` reply, and only then;
// here a worker that has not ended 5 s after the cancel is killed (a cancel the importer is slow to see, a hung
// worker), and one that answers is let end on its own.
const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// The worker's memory cap on this machine: three quarters of the memory free now, within 2.5 to 8 GB.
// Unverified: the share and the bounds are this port's choice (an import in one process is uncapped).
pub fn default_memory_cap() -> u64 {
    memory_cap(mvs_import::run::memory::free_memory())
}

fn memory_cap(free: u64) -> u64 {
    (free / 4 * 3).clamp(MIN_CAP, MAX_CAP)
}

/// Measurements for the launcher's local failure report. Bytes committed on Windows, peak resident bytes on Linux.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkerStats {
    pub free: u64,
    pub cap: u64,
    /// Planned build threads. The pack writers run separately.
    pub threads: usize,
    /// Zero if the platform could not measure a peak.
    pub peak: u64,
    pub allocation_failed: bool,
}

/// The first builds can overlap enough to exceed a small job's cap even with a small cache
/// (`mvs_import::run::memory::Budget`). Keep Rayon's normal choice on machines with room.
fn run_threads(requested: usize, rayon: Option<usize>, cores: usize, budget: u64) -> usize {
    if requested > 0 {
        return requested;
    }
    if let Some(n) = rayon.filter(|&n| n > 0) {
        return n;
    }
    let limit = if budget <= MIN_CAP {
        1
    } else if budget < 3 * GB {
        2
    } else if budget < 9 * GB / 2 {
        4
    } else if budget < 6 * GB {
        8
    } else {
        cores
    };
    cores.min(limit)
}

fn rayon_threads() -> Option<usize> {
    let count = |key| std::env::var(key).ok()?.parse::<usize>().ok();
    // Rayon's explicit zero selects the machine default even when the older variable is present.
    count("RAYON_NUM_THREADS").or_else(|| count("RAYON_RS_NUM_CPUS"))
}

/// Rust's allocator aborts before the worker can send an event. Drain even long or non-UTF8 lines,
/// keeping only the fact that an allocation failed, never a path or any other text.
fn read_allocation_failure(stderr: impl Read, mut forward: impl Write) -> bool {
    let mut input = BufReader::new(stderr);
    let mut line = Vec::with_capacity(96);
    let mut failed = false;
    let mut continuation = false;
    loop {
        line.clear();
        match input.by_ref().take(96).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return failed,
            _ => {}
        }
        // A terminal or redirected log still receives every byte. Explorer has no stderr.
        let _ = forward.write_all(&line);
        let first = !continuation;
        continuation = line.len() == 96 && !line.ends_with(b"\n");
        if !first || continuation {
            continue;
        }
        failed |= std::str::from_utf8(&line)
            .ok()
            .and_then(|s| s.trim_end().strip_prefix("memory allocation of ")?.strip_suffix(" bytes failed"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    }
}

/// Windows' process creation flags: no console window, below normal priority.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// The command of a process of this program's at `exe` held by `job` (the import worker, the custom maps'
/// picture maker): on Windows below normal priority with no console window; on Linux the job's own (its cap and
/// its parent's death signal set in the child before its exec).
// Deviation: the child runs at normal priority on Linux, where Windows starts it below normal.
pub(crate) fn child_command(job: &job::Job, exe: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = job;
        let mut c = Command::new(exe);
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
        c
    }
    #[cfg(not(windows))]
    {
        job.command(exe)
    }
}

/// A worker process and its event reader.
#[derive(Debug)]
pub struct Worker {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Receiver<ImportEvent>,
    /// Holds the child: closing it (the Worker dropped, the game ended) kills it.
    job: job::Job,
    /// An event that ends the op was seen, or the poll gave the worker's end.
    ended: bool,
    /// When the cancel was asked.
    cancelled: Option<Instant>,
    /// The job was told to end the worker.
    killed: bool,
    stats: WorkerStats,
    allocation_failed: Arc<AtomicBool>,
}

impl Worker {
    /// The worker started on `op` with `req` (below normal priority, in a job object with the memory cap).
    pub fn start(op: WorkerOp, req: &ImportRequest) -> Result<Worker> {
        Self::launch_here(op, req, None)
    }

    /// [`Worker::start`] with the memory cap given (bytes).
    pub fn start_capped(op: WorkerOp, req: &ImportRequest, memory: u64) -> Result<Worker> {
        Self::launch_here(op, req, Some(memory))
    }

    fn launch_here(op: WorkerOp, req: &ImportRequest, cap: Option<u64>) -> Result<Worker> {
        let exe =
            std::env::current_exe().map_err(|e| Error::Match(format!("the import worker: the exe's path: {e}")))?;
        Self::launch(&exe, op, req, cap)
    }

    /// [`Worker::start_capped`] of the game's exe at `exe` (the tests': Cargo's `mvs`).
    pub fn start_exe(exe: &Path, op: WorkerOp, req: &ImportRequest, memory: u64) -> Result<Worker> {
        Self::launch(exe, op, req, Some(memory))
    }

    fn launch(exe: &Path, op: WorkerOp, req: &ImportRequest, cap: Option<u64>) -> Result<Worker> {
        let free = mvs_import::run::memory::free_memory();
        let memory = cap.unwrap_or_else(|| memory_cap(free));
        let mut stats = WorkerStats { free, cap: memory, threads: req.threads, ..Default::default() };
        let mut req = std::borrow::Cow::Borrowed(req);
        if op == WorkerOp::Run {
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            let rayon = rayon_threads();
            stats.threads = run_threads(req.threads, rayon, cores, memory.min(memory_cap(free)));
            if req.threads == 0 && rayon.unwrap_or(0) == 0 && stats.threads < cores {
                req.to_mut().threads = stats.threads;
            }
        }
        let os = |what: &str, e: std::io::Error| Error::Match(format!("the import worker: {what}: {e}"));
        let job = job::Job::new(memory)?;
        let capture = op == WorkerOp::Run;
        let mut child = child_command(&job, exe)
            .args(["--import-worker", op.name()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if capture { Stdio::piped() } else { Stdio::inherit() })
            .spawn()
            .map_err(|e| os("its start", e))?;
        // Unverified: the child runs a moment before it is in the job (std starts no process suspended); it reads
        // its request from stdin first, written below, so nothing of the import runs outside the cap.
        if let Err(e) = job.assign(child.id()) {
            let _ = child.kill();
            return Err(e);
        }
        let mut stdin = child.stdin.take();
        let line = serde_json::to_string(req.as_ref()).map_err(|e| Error::Match(format!("the import request: {e}")))?;
        if let Some(s) = stdin.as_mut() {
            writeln!(s, "{line}").and_then(|()| s.flush()).map_err(|e| os("its request", e))?;
        }
        let stdout = child.stdout.take().ok_or_else(|| Error::Match("the import worker: no stdout".into()))?;
        let (tx, events) = mpsc::channel();
        let allocation_failed = Arc::new(AtomicBool::new(false));
        if let Some(stderr) = child.stderr.take() {
            // Keep the channel open until both streams drained, so the final poll sees the allocator's verdict.
            let keep = tx.clone();
            let failed = allocation_failed.clone();
            std::thread::Builder::new()
                .name("import stderr".into())
                .spawn(move || {
                    failed.store(read_allocation_failure(stderr, std::io::stderr()), Ordering::Release);
                    drop(keep);
                })
                .map_err(|e| os("its stderr reader", e))?;
        }
        std::thread::Builder::new()
            .name("import events".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if line.trim().is_empty() {
                        continue;
                    }
                    // (a line that is no event: a note of the worker's, kept in the log)
                    let e = serde_json::from_str(&line).unwrap_or_else(|_| ImportEvent::Log {
                        level: LogLevel::Info,
                        say: Say::Error { detail: line.clone() },
                    });
                    if tx.send(e).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| os("its reader thread", e))?;
        Ok(Worker { child, stdin, events, job, ended: false, cancelled: None, killed: false, stats, allocation_failed })
    }

    /// The events come since the last poll; never blocks. A worker that ended without its answer (a crash, a kill,
    /// the memory cap) gives one `Failed` naming its exit code, or `Cancelled`
    /// once the cancel was asked; a cancelled worker still there after 5 s is killed.
    pub fn poll(&mut self) -> Vec<ImportEvent> {
        let mut out = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(e) => {
                    self.ended |= e.ends();
                    out.push(e);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // the worker's stdout closed without its answer: its end, once the process is gone (asked,
                    // never waited on: the launcher's frame must not block)
                    if !self.ended {
                        let waited = self.child.try_wait();
                        if matches!(waited, Ok(Some(_))) {
                            self.job.reaped();
                        }
                        match waited {
                            Ok(None) => {}
                            #[cfg(windows)]
                            Ok(Some(status)) => self.gone(status.code(), &mut out),
                            // Deviation: a worker killed by a signal is named by 128 + the signal (the shell's
                            // convention: SIGKILL 137), where the job's TerminateJobObject gives 1.
                            #[cfg(not(windows))]
                            Ok(Some(status)) => {
                                use std::os::unix::process::ExitStatusExt;
                                self.gone(status.code().or_else(|| status.signal().map(|s| 128 + s)), &mut out);
                            }
                            Err(_) => self.gone(None, &mut out),
                        }
                    }
                    break;
                }
            }
        }
        if let Some(at) = self.cancelled
            && !self.ended
            && !self.killed
            && at.elapsed() >= CANCEL_GRACE
        {
            self.kill();
        }
        out
    }

    /// The end of a worker that ended without its answer: `Cancelled` when the cancel was asked (it was killed after
    /// its grace, or ended before it could answer), else `Failed` naming its exit code.
    fn gone(&mut self, code: Option<i32>, out: &mut Vec<ImportEvent>) {
        self.ended = true;
        if self.cancelled.is_some() {
            out.push(ImportEvent::Log { level: LogLevel::Info, say: Say::Cancelled });
            out.push(ImportEvent::Cancelled);
            return;
        }
        // STATUS_NO_MEMORY and STATUS_COMMITMENT_LIMIT. A generic fast fail alone cannot identify the cause.
        #[cfg(windows)]
        {
            self.stats.allocation_failed = matches!(code.map(i32::cast_unsigned), Some(0xC000_0017 | 0xC000_012D));
        }
        let say = Say::WorkerStopped { code };
        out.push(ImportEvent::Log { level: LogLevel::Error, say: say.clone() });
        out.push(ImportEvent::Failed { say });
    }

    /// The worker's process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The most memory the worker has committed so far (bytes).
    pub fn peak_memory(&self) -> u64 {
        self.job.peak_memory()
    }

    pub fn stats(&self) -> WorkerStats {
        WorkerStats {
            allocation_failed: self.stats.allocation_failed || self.allocation_failed.load(Ordering::Acquire),
            peak: self.peak_memory(),
            ..self.stats
        }
    }

    /// Whether the op has ended (its answer or its end polled).
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// The cancel asked (a stdin line); the kill follows after 5 s if the worker is still there (`poll`).
    pub fn cancel(&mut self) {
        if self.cancelled.is_some() {
            return;
        }
        self.cancelled = Some(Instant::now());
        if let Some(s) = self.stdin.as_mut() {
            let _ = writeln!(s, "cancel").and_then(|()| s.flush());
        }
    }

    /// The worker killed now (the program quits). Its partial files are the next start's to clean.
    pub fn kill(&mut self) {
        // (asynchronous: the poll gives its end once the process is gone)
        self.killed = true;
        self.job.kill();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // (the job's handle closes after: its kill-on-close ends a worker still there)
        self.stdin = None;
    }
}

/// The worker's main (`mvs.exe --import-worker <op>`): the request read from stdin, the events written to stdout;
/// the process's exit code (0: a run done or an op answered).
pub fn worker_main(op: &str) -> i32 {
    let out = serve::Out::default();
    let Some(op) = WorkerOp::parse(op) else {
        out.send(&ImportEvent::Failed { say: Say::Error { detail: format!("the import worker: no op {op}") } });
        return 2;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    // stdin: the request's line, then `cancel`; its end (the game gone) is no cancel: the job ends the worker
    let (tx, rx) = mpsc::channel::<String>();
    {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            let mut lines = std::io::stdin().lines();
            match lines.next() {
                Some(Ok(l)) => {
                    let _ = tx.send(l);
                }
                _ => return,
            }
            for l in lines {
                match l {
                    Ok(l) if l.trim() == "cancel" => cancel.store(true, Ordering::Relaxed),
                    Ok(_) => {}
                    Err(_) => return,
                }
            }
        });
    }
    let req: ImportRequest = match rx
        .recv()
        .map_err(|e| e.to_string())
        .and_then(|l| serde_json::from_str(&l).map_err(|e| format!("the import request does not read: {e}")))
    {
        Ok(r) => r,
        Err(e) => {
            out.send(&ImportEvent::Failed { say: Say::Error { detail: e } });
            return 2;
        }
    };
    serve::serve(op, &req, &out, &cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_limits_follow_the_job_and_preserve_explicit_threads() {
        let n = |free: u64, cap: u64| run_threads(0, None, 16, cap.min(memory_cap(free)));
        assert_eq!(n(2 * GB, MAX_CAP), 1);
        assert_eq!(n(3 * GB, MAX_CAP), 1);
        assert_eq!(n(4 * GB - 1, MAX_CAP), 2);
        assert_eq!(n(4 * GB, MAX_CAP), 4);
        assert_eq!(n(6 * GB, MAX_CAP), 8);
        assert_eq!(n(8 * GB, MAX_CAP), 16);
        assert_eq!(n(32 * GB, MIN_CAP), 1);
        assert_eq!(run_threads(0, None, 2, 4 * GB), 2);
        assert_eq!(run_threads(0, Some(0), 16, MIN_CAP), 1);
        assert_eq!(run_threads(0, Some(3), 16, MIN_CAP), 3);
        assert_eq!(run_threads(1, Some(16), 16, MAX_CAP), 1);
    }

    #[test]
    fn only_a_rust_allocation_failure_is_recognized_in_stderr() {
        let mut log = vec![0xff; 4096];
        log.extend_from_slice(b"\nmemory allocation of unknown bytes failed\nexit code -1073740791\n");
        let mut copy = Vec::new();
        assert!(!read_allocation_failure(log.as_slice(), &mut copy));
        assert_eq!(copy, log);
        log.extend_from_slice(b"memory allocation of 1048576 bytes failed\r\n");
        assert!(read_allocation_failure(log.as_slice(), std::io::sink()));
    }
}
