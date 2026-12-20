//! The Expert's decisions run beside the frame: a small pool of threads the caller makes ([`Workers`]) and hands to
//! its Expert bots (`BtBot::set_workers`). A decision is a pure function of its start (`job`), so it runs whole on a
//! worker and is taken back at the think the inline path takes it at (`t + REACTION - 1`): never earlier, and that
//! think waits for the worker if it is not done by then. What the bot gives each tick is the same as inline, bit for
//! bit; only the frame's thread is spared the work. The sim makes no thread of its own: without workers it runs inline.

use super::job::Job;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

type Task = Box<dyn FnOnce() + Send>;

/// The threads the Expert bots' decisions run on, shared by every Expert bot of a match (one job per bot at a time).
pub struct Workers {
    send: Mutex<Option<Sender<Task>>>,
    threads: Vec<JoinHandle<()>>,
}

impl std::fmt::Debug for Workers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workers").field("threads", &self.threads.len()).finish()
    }
}

impl Workers {
    /// A pool of `n` threads (at least one).
    pub fn new(n: usize) -> Workers {
        let (send, recv) = channel::<Task>();
        let recv = Arc::new(Mutex::new(recv));
        let threads = (0..n.max(1))
            .map(|i| {
                let recv = recv.clone();
                std::thread::Builder::new()
                    .name(format!("expert-{i}"))
                    .spawn(move || run(&recv))
                    .expect("an Expert worker thread")
            })
            .collect();
        Workers { send: Mutex::new(Some(send)), threads }
    }

    /// The largest pool this PC affords, or inline on a single logical processor.
    pub fn for_this_pc() -> Option<Workers> {
        Self::for_experts(MAX_THREADS)
    }

    /// One shared pool for the roster. A bot can have only one decision in flight.
    pub fn for_experts(experts: usize) -> Option<Workers> {
        if experts == 0 {
            return None;
        }
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let count = worker_count(cores, experts);
        (count != 0).then(|| Workers::new(count))
    }

    /// The pool's thread count.
    pub fn threads(&self) -> usize {
        self.threads.len()
    }

    fn spawn(&self, task: Task) {
        lock(&self.send).as_ref().expect("the pool is open").send(task).expect("the pool's threads are running");
    }
}

/// One worker per seat in the largest custom match.
pub const MAX_THREADS: usize = 8;

fn worker_count(cores: usize, experts: usize) -> usize {
    if cores < 2 {
        return 0;
    }
    // On smaller CPUs keep the old ceiling. Only grow beyond four
    // when at least half the logical processors remain for other work.
    let ceiling = (cores / 2).clamp(4, MAX_THREADS);
    cores.saturating_sub(2).clamp(1, ceiling).min(experts)
}

#[test]
fn the_pool_fits_the_roster_and_leaves_cpu_time_for_the_frame() {
    assert_eq!(worker_count(16, 0), 0);
    assert_eq!(worker_count(1, 8), 0);
    assert_eq!(worker_count(2, 8), 1);
    assert_eq!(worker_count(4, 8), 2);
    assert_eq!(worker_count(6, 8), 4);
    assert_eq!(worker_count(8, 8), 4);
    assert_eq!(worker_count(12, 8), 6);
    assert_eq!(worker_count(16, 2), 2);
    assert_eq!(worker_count(16, 8), 8);
    assert_eq!(worker_count(32, 12), 8);
}

impl Drop for Workers {
    fn drop(&mut self) {
        lock(&self.send).take();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn run(recv: &Mutex<Receiver<Task>>) {
    loop {
        let task = lock(recv).recv();
        match task {
            Ok(task) => task(),
            Err(_) => return,
        }
    }
}

/// A lock whose holder panicked is taken all the same: what it guards is a count and a box handed over whole.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a job on a worker is.
#[derive(Default)]
struct Progress {
    /// The job, back from the worker: finished, or stopped after `dropped`.
    back: Option<Box<Job>>,
    /// The worker's panic, where the job panicked.
    panic: Option<String>,
    /// The decision was given up: the worker stops at its next advance.
    dropped: bool,
}

#[derive(Default)]
struct Shared {
    progress: Mutex<Progress>,
    moved: Condvar,
}

/// What a worker made of its job.
pub(super) enum Outcome {
    Back(Box<Job>),
    /// The job panicked on the worker (the panic hook has reported it): it is lost.
    Panicked,
}

/// A job sent to a worker.
pub(super) struct Ticket(Arc<Shared>);

impl Ticket {
    /// The job sent to `workers`: advanced there to its end, one think's share after the other (the same steps as
    /// inline).
    pub(super) fn send(workers: &Workers, mut job: Box<Job>) -> Ticket {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        workers.spawn(Box::new(move || {
            // (nothing the task runs is outside the catch: the waiting think always gets `back` or `panic`)
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _quiet = crate::ai::log::quiet();
                while !job.done() && !lock(&s.progress).dropped {
                    job.advance();
                }
                job
            }));
            let mut p = lock(&s.progress);
            match run {
                Ok(job) => p.back = Some(job),
                Err(e) => {
                    let text = e
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| e.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "a panic".to_owned());
                    p.panic = Some(text);
                }
            }
            drop(p);
            s.moved.notify_all();
        }));
        Ticket(shared)
    }

    /// The job, back: waits for the worker to finish it, or to stop it if given up; or that it panicked.
    pub(super) fn take(&self) -> Outcome {
        let mut p = self.wait();
        match p.back.take() {
            Some(job) => Outcome::Back(job),
            None => Outcome::Panicked,
        }
    }

    /// A copy of the job once back (left for [`Ticket::take`]), or that it panicked.
    pub(super) fn copy(&self) -> Outcome {
        match self.wait().back.clone() {
            Some(job) => Outcome::Back(job),
            None => Outcome::Panicked,
        }
    }

    /// The decision is given up: the worker stops at its next advance.
    pub(super) fn drop_job(&self) {
        lock(&self.0.progress).dropped = true;
    }

    fn wait(&self) -> MutexGuard<'_, Progress> {
        let mut p = lock(&self.0.progress);
        loop {
            if p.back.is_some() || p.panic.is_some() {
                return p;
            }
            p = self.0.moved.wait(p).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.drop_job();
    }
}
