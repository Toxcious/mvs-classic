//! The net service's thread's wait: it sleeps until one of its senders has something for it or its next timer is
//! due. One signal for all of them, raised after what it tells of is in its channel: the thread takes everything that
//! is there and then waits, and a signal raised between the two ends the wait at once (it stays raised until a wait
//! takes it), so nothing that comes waits for a timer.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError, Sender};
use std::time::Duration;

#[cfg(not(windows))]
use condvar::Signal;
#[cfg(windows)]
use event::Signal;

/// Wakes the thread of its [`Sleeper`], from any thread. The default wakes nothing: a service with no thread of its
/// own is pumped by its owner.
#[derive(Clone, Default)]
pub struct Waker(Option<Arc<Signal>>);

impl Waker {
    /// Call it after what it tells of can be seen by the thread.
    pub fn wake(&self) {
        if let Some(s) = &self.0 {
            s.raise();
        }
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Waker" } else { "Waker(none)" })
    }
}

/// The waiting end, the thread's own.
pub struct Sleeper(Arc<Signal>);

impl Sleeper {
    pub fn new() -> std::io::Result<Sleeper> {
        Ok(Sleeper(Arc::new(Signal::new()?)))
    }

    pub fn waker(&self) -> Waker {
        Waker(Some(self.0.clone()))
    }

    /// Returns once the signal is raised, which it takes (at once when it was raised since the last wait), or `most`
    /// is over (None: no limit).
    pub fn wait(&mut self, most: Option<Duration>) {
        self.0.wait(most);
    }
}

/// A channel's sender that wakes the receiver's thread at each send, and at its drop, which the receiver may learn
/// the channel's end from.
pub struct WakeSender<T> {
    /// None in the drop alone.
    tx: Option<Sender<T>>,
    wake: Waker,
}

impl<T> WakeSender<T> {
    pub fn send(&self, t: T) -> Result<(), SendError<T>> {
        let Some(tx) = &self.tx else { return Err(SendError(t)) };
        let sent = tx.send(t);
        self.wake.wake();
        sent
    }
}

impl<T> Clone for WakeSender<T> {
    fn clone(&self) -> Self {
        WakeSender { tx: self.tx.clone(), wake: self.wake.clone() }
    }
}

impl<T> Drop for WakeSender<T> {
    fn drop(&mut self) {
        // (gone before the wake: the woken thread finds the channel ended)
        drop(self.tx.take());
        self.wake.wake();
    }
}

/// A channel whose sends wake `wake`'s thread.
pub fn channel<T>(wake: Waker) -> (WakeSender<T>, Receiver<T>) {
    let (tx, rx) = mpsc::channel();
    (WakeSender { tx: Some(tx), wake }, rx)
}

/// Windows: an auto-reset event, and a high-resolution timer beside it. A wait's own timeout is as coarse as the
/// system's timer (15.6 ms unless a program asks for less), which would hold up the timers due sooner: Epic's 1 ms
/// ticks, the referee's pump.
#[cfg(windows)]
mod event {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::time::Duration;

    use windows::Win32::Foundation::{HANDLE, WAIT_FAILED};
    use windows::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, INFINITE, SetEvent,
        SetWaitableTimer, TIMER_ALL_ACCESS, WaitForMultipleObjects,
    };
    use windows::core::PCWSTR;

    pub struct Signal {
        event: OwnedHandle,
        /// None: this Windows has none (before 10, version 1803), the wait's own timeout is used.
        timer: Option<OwnedHandle>,
    }

    fn handle(h: &OwnedHandle) -> HANDLE {
        HANDLE(h.as_raw_handle())
    }

    impl Signal {
        pub fn new() -> std::io::Result<Signal> {
            // SAFETY: no security attributes and no name; the handle it gives is owned here alone.
            let event = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, false, false, PCWSTR::null())?.0) };
            // SAFETY: as above.
            let timer = unsafe {
                CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
                    .ok()
                    .map(|t| OwnedHandle::from_raw_handle(t.0))
            };
            Ok(Signal { event, timer })
        }

        pub fn raise(&self) {
            // SAFETY: the event is open as long as `self`. It fails for a handle that is no event alone.
            let _ = unsafe { SetEvent(handle(&self.event)) };
        }

        /// One thread at a time (the timer is set by it; [`super::Sleeper`] is its only caller).
        pub fn wait(&self, most: Option<Duration>) {
            let event = handle(&self.event);
            let timer = most.and_then(|d| self.set_timer(d));
            let timeout = match (most, timer) {
                (Some(d), None) => u32::try_from(d.as_nanos().div_ceil(1_000_000)).unwrap_or(INFINITE - 1),
                _ => INFINITE,
            };
            let both = [event, timer.unwrap_or(event)];
            let on = if timer.is_some() { &both[..] } else { &both[..1] };
            // SAFETY: the handles in `on` are open as long as `self`, each in it once.
            if unsafe { WaitForMultipleObjects(on, false, timeout) } == WAIT_FAILED {
                // (never seen; a wait that fails at once would have its thread spin)
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// The timer, set to go off `d` from now; None when it cannot be.
        fn set_timer(&self, d: Duration) -> Option<HANDLE> {
            let t = handle(self.timer.as_ref()?);
            // (in 100 ns, below zero: from now; a set timer is no more signalled of the time before)
            let due = -i64::try_from(d.as_nanos().div_ceil(100)).ok()?;
            // SAFETY: the timer is open as long as `self`, `due` is read in the call, and there is no routine to call.
            unsafe { SetWaitableTimer(t, &raw const due, 0, None, None, false) }.ok()?;
            Some(t)
        }
    }
}

/// Elsewhere: a flag under a lock, whose condition variable's waits are as fine as the system's sleep. (Built under
/// the tests on Windows too.)
#[cfg(any(not(windows), test))]
mod condvar {
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::time::Duration;

    #[derive(Default)]
    pub struct Signal {
        raised: Mutex<bool>,
        changed: Condvar,
    }

    impl Signal {
        #[allow(clippy::unnecessary_wraps, reason = "Windows's can fail")]
        pub fn new() -> std::io::Result<Signal> {
            Ok(Signal::default())
        }

        pub fn raise(&self) {
            *self.raised.lock().unwrap_or_else(PoisonError::into_inner) = true;
            self.changed.notify_one();
        }

        pub fn wait(&self, most: Option<Duration>) {
            let raised = self.raised.lock().unwrap_or_else(PoisonError::into_inner);
            let mut raised = match most {
                Some(d) => {
                    self.changed.wait_timeout_while(raised, d, |r| !*r).unwrap_or_else(PoisonError::into_inner).0
                }
                None => self.changed.wait_while(raised, |r| !*r).unwrap_or_else(PoisonError::into_inner),
            };
            *raised = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;
    use std::time::{Duration, Instant};

    use super::{Sleeper, Waker, channel};

    /// Long past any wait these tests expect to end at once.
    const LONG: Duration = Duration::from_secs(30);

    /// The checks of one way to wait: `$signal` a `Signal`.
    macro_rules! signal_checks {
        ($name:ident, $signal:ty) => {
            #[test]
            fn $name() {
                let s = std::sync::Arc::new(<$signal>::new().expect("a signal"));
                let start = Instant::now();
                // raised before the wait, twice: the wait ends at once and takes both
                s.raise();
                s.raise();
                s.wait(None);
                s.raise();
                s.wait(Some(LONG));
                assert!(start.elapsed() < LONG / 2, "a signal raised before the wait is not lost");
                // taken: the next wait lasts its time, a timer that went off before leaves nothing behind
                for _ in 0..3 {
                    let start = Instant::now();
                    s.wait(Some(Duration::from_millis(30)));
                    let took = start.elapsed();
                    assert!(took >= Duration::from_millis(25) && took < LONG, "the wait's time: {took:?}");
                }
                // raised while it waits, and with a timer set that has not gone off
                for most in [None, Some(LONG)] {
                    let (start, t) = (Instant::now(), s.clone());
                    let other = std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(20));
                        t.raise();
                    });
                    s.wait(most);
                    assert!(start.elapsed() < LONG / 2, "a raise ends a wait under way");
                    other.join().expect("the other thread");
                }
            }
        };
    }

    #[cfg(windows)]
    signal_checks!(the_windows_signal, super::event::Signal);
    signal_checks!(the_condition_variables_signal, super::condvar::Signal);

    /// Two threads that hand a number back and forth: each send meets the other's check or its wait, at every point
    /// of both. One lost wake would leave both waiting.
    #[test]
    fn no_wake_is_lost_between_the_check_and_the_wait() {
        const TURNS: u32 = 20_000;
        let (mut a, mut b) = (Sleeper::new().expect("a sleeper"), Sleeper::new().expect("a sleeper"));
        let (to_a, from_b) = channel::<u32>(a.waker());
        let (to_b, from_a) = channel::<u32>(b.waker());
        let next = |s: &mut Sleeper, rx: &std::sync::mpsc::Receiver<u32>| {
            loop {
                match rx.try_recv() {
                    Ok(n) => return Some(n),
                    Err(TryRecvError::Disconnected) => return None,
                    Err(TryRecvError::Empty) => {
                        let start = Instant::now();
                        s.wait(Some(LONG));
                        assert!(start.elapsed() < LONG, "a wake was lost");
                    }
                }
            }
        };
        let other = std::thread::spawn(move || {
            let mut n = 0;
            while let Some(x) = next(&mut b, &from_a) {
                n = x;
                if to_a.send(x).is_err() {
                    break;
                }
            }
            n
        });
        for n in 1..=TURNS {
            to_b.send(n).expect("the other thread takes it");
            assert_eq!(next(&mut a, &from_b), Some(n));
        }
        // the dropped sender wakes its receiver, which finds the channel ended
        drop(to_b);
        assert_eq!(other.join().expect("the other thread"), TURNS);
        assert_eq!(next(&mut a, &from_b), None);
    }

    #[test]
    fn a_waker_of_no_thread_does_nothing() {
        Waker::default().wake();
        let (tx, rx) = channel(Waker::default());
        assert!(tx.clone().send(1).is_ok() && rx.recv() == Ok(1));
        drop(rx);
        assert!(tx.send(2).is_err());
    }
}
