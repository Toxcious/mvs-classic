//! The loader: a few worker threads below normal priority that build what a load needs while the frame thread goes
//! on drawing. A load started with [`spawn`] gives a [`Ticket`] the frame thread polls each frame
//! ([`Ticket::try_take`]) and installs when it is ready (a job that panicked gives [`Panicked`], which the caller
//! handles); the parts of a load that split ([`map`]: a decode per medium) run on every worker at once, the
//! caller's thread among them when it is one.
//!
//! What a job builds is plain owned data (`Send`); the shared results (the store's cache, the decoded sound) are
//! kept by their own caches, so a job asked twice costs a lookup the second time.

use std::sync::OnceLock;
use std::sync::mpsc;

/// The loader's pool, made on first use: one thread per core but two (the frame thread and the sound's mixer keep
/// theirs), at least two and at most eight, each below normal priority.
fn pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        rayon::ThreadPoolBuilder::new()
            .num_threads(cores.saturating_sub(2).clamp(2, 8))
            .thread_name(|i| format!("mvs-load-{i}"))
            .start_handler(|_| below_normal())
            .build()
            .expect("the loader's threads")
    })
}

/// The loader's thread count.
pub fn threads() -> usize {
    pool().current_num_threads()
}

#[cfg(windows)]
fn below_normal() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: the calling thread's own pseudo-handle and a valid priority; a failure leaves it at normal priority.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

#[cfg(not(windows))]
fn below_normal() {}

/// A load whose job panicked, with the panic's text. The game's panic hook has already reported the panic; the
/// caller goes on without the value (a job asked again would meet the same panic).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panicked(pub String);

impl Panicked {
    /// The text of a caught panic's payload.
    fn of(payload: &(dyn std::any::Any + Send)) -> Panicked {
        let text = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic with no text".to_owned());
        Panicked(text)
    }
}

impl std::fmt::Display for Panicked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the load panicked: {}", self.0)
    }
}

impl std::error::Error for Panicked {}

/// A load running on the loader: its value once built, or why there is none.
#[derive(Debug)]
pub struct Ticket<T> {
    /// The job's end to come (None: received).
    rx: Option<mpsc::Receiver<std::thread::Result<T>>>,
    done: Option<Result<T, Panicked>>,
}

impl<T> Ticket<T> {
    /// The job's end if it has come, kept.
    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let got = match rx.try_recv() {
            Ok(r) => r.map_err(|p| Panicked::of(p.as_ref())),
            Err(mpsc::TryRecvError::Empty) => return,
            // (never: the job's catch sends its end, a panic's too)
            Err(mpsc::TryRecvError::Disconnected) => Err(Panicked("the load ended with no value".to_owned())),
        };
        self.rx = None;
        self.done = Some(got);
    }

    /// The value if the load is done (taken: a second call gives None); `Err` if its job panicked.
    pub fn try_take(&mut self) -> Option<Result<T, Panicked>> {
        self.poll();
        self.done.take()
    }

    /// Whether [`Ticket::try_take`] would give the load's end now (its value or its panic).
    pub fn is_ready(&mut self) -> bool {
        self.poll();
        self.done.is_some()
    }

    /// Waits for the value (a load the caller cannot go on without); `Err` if its job panicked.
    pub fn wait(mut self) -> Result<T, Panicked> {
        if let Some(v) = self.done.take() {
            return v;
        }
        let Some(rx) = self.rx.take() else { return Err(Panicked("the load's end taken twice".to_owned())) };
        match rx.recv() {
            Ok(r) => r.map_err(|p| Panicked::of(p.as_ref())),
            Err(mpsc::RecvError) => Err(Panicked("the load ended with no value".to_owned())),
        }
    }
}

/// Starts `job` on the loader. A ticket dropped before the job ends lets its value go when it ends (what it put in
/// the caches stays). A panic in `job` is caught and given to the ticket's holder as [`Panicked`].
pub fn spawn<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Ticket<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    pool().spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        let _ = tx.send(r);
    });
    Ticket { rx: Some(rx), done: None }
}

/// `f` over `items` on every loader thread, the results in the items' order. Called from a loader thread it joins
/// the work; from any other thread it waits for it.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    use rayon::prelude::*;
    if items.len() < 2 {
        return items.iter().map(f).collect();
    }
    pool().install(|| items.par_iter().map(f).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_gives_its_value_once() {
        let mut t = spawn(|| 6 * 7);
        let v = loop {
            if let Some(v) = t.try_take() {
                break v;
            }
            std::thread::yield_now();
        };
        assert_eq!(v, Ok(42));
        assert_eq!(spawn(|| "x").wait(), Ok("x"));
        let mut t = spawn(|| 1);
        while !t.is_ready() {
            std::thread::yield_now();
        }
        assert_eq!(t.try_take(), Some(Ok(1)));
        assert_eq!(t.try_take(), None);
    }

    #[test]
    fn map_keeps_the_order() {
        let v: Vec<u32> = (0..1000).collect();
        assert_eq!(map(&v, |x| x * 2), v.iter().map(|x| x * 2).collect::<Vec<_>>());
        // (from a loader thread: the nested map joins the work)
        let nested = spawn(move || map(&[1u32, 2, 3], |x| x + 1)).wait().expect("no panic");
        assert_eq!(nested, [2, 3, 4]);
    }

    #[test]
    fn a_panic_reaches_the_asker_as_an_error() {
        let boom = || Err(Panicked("boom".to_owned()));
        assert_eq!(spawn(|| -> u8 { panic!("boom") }).wait(), boom());
        let mut t = spawn(|| -> u8 { panic!("{}", "boom") });
        let got = loop {
            if let Some(r) = t.try_take() {
                break r;
            }
            std::thread::yield_now();
        };
        assert_eq!(got, boom());
        assert_eq!(t.try_take(), None);
        let mut t = spawn(|| -> u8 { panic!("boom") });
        while !t.is_ready() {
            std::thread::yield_now();
        }
        assert_eq!(t.wait(), boom());
    }
}
