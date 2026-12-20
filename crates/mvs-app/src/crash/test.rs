//! (dev) `--crash-test`: the game crashes one way once the title screen has drawn its first frame, so each kind of
//! crash's report (or its lack) can be checked.

use std::hint::black_box;
use std::sync::atomic::{AtomicU8, Ordering};

/// A way to crash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashTest {
    /// A panic on the frame thread.
    Panic,
    /// A panic on a thread of its own; the game goes on.
    Worker,
    /// A write through a null pointer (an access violation).
    Native,
    /// `std::process::abort`.
    Abort,
    /// Recursion with no end (a stack overflow).
    Stack,
    /// An allocation the PC cannot give (Rust ends it in an abort).
    Oom,
}

impl CrashTest {
    /// Each kind and its name on the command line.
    const ALL: [(CrashTest, &'static str); 6] = [
        (CrashTest::Panic, "panic"),
        (CrashTest::Worker, "worker"),
        (CrashTest::Native, "native"),
        (CrashTest::Abort, "abort"),
        (CrashTest::Stack, "stack"),
        (CrashTest::Oom, "oom"),
    ];

    /// The kind named `s`.
    pub fn parse(s: &str) -> Option<CrashTest> {
        CrashTest::ALL.iter().find(|(_, n)| *n == s).map(|(t, _)| *t)
    }
}

/// The armed test, its index in [`CrashTest::ALL`] plus one (0: none, or fired).
static ARMED: AtomicU8 = AtomicU8::new(0);

/// `t` fires at the title's first drawn frame.
pub fn arm(t: CrashTest) {
    let i = CrashTest::ALL.iter().position(|(k, _)| *k == t).unwrap_or(0);
    ARMED.store(u8::try_from(i + 1).unwrap_or(0), Ordering::Relaxed);
}

/// The title screen drew a frame: the armed test fires, once.
pub fn title_drawn() {
    let i = ARMED.swap(0, Ordering::Relaxed);
    if let Some((t, name)) = usize::from(i).checked_sub(1).and_then(|i| CrashTest::ALL.get(i)) {
        eprintln!("mvs: --crash-test {name}");
        crash(*t);
    }
}

fn crash(t: CrashTest) {
    match t {
        CrashTest::Panic => panic!("--crash-test panic"),
        CrashTest::Worker => {
            let _ = std::thread::Builder::new().name("crash-test".into()).spawn(|| panic!("--crash-test worker"));
        }
        CrashTest::Native => {
            // (the null page: a pointer the optimiser cannot see is null, past the null check of a debug build)
            let p = black_box(16usize) as *mut u32;
            // SAFETY: none: the write faults on purpose, which is the test.
            unsafe { p.write_volatile(1) };
        }
        CrashTest::Abort => std::process::abort(),
        CrashTest::Stack => {
            black_box(recurse(black_box(1)));
        }
        CrashTest::Oom => {
            let v: Vec<u8> = Vec::with_capacity(black_box(isize::MAX as usize - 4096));
            black_box(&v);
        }
    }
}

/// Recursion with no end the optimiser can see: each call keeps a frame of its own and adds to the next's result.
#[inline(never)]
fn recurse(n: u64) -> u64 {
    let frame = black_box([n; 32]);
    if black_box(true) { recurse(frame[1] + 1) + frame[0] } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_reads_by_its_name() {
        for (t, name) in CrashTest::ALL {
            assert_eq!(CrashTest::parse(name), Some(t));
        }
        assert_eq!(CrashTest::parse("segfault"), None);
    }
}
