//! What one piece of the import read: the files of the paks (by package base) and the store entries a build touched,
//! logged on the thread that does the work. The import records each entry's build ([`record`]); the paks log every
//! lookup of a file ([`crate::PakSet::entry`], `read`, `read_range`), the package cache every package it hands out
//! (a cache hit, a resolved import), the importer's store reads their entries. A value made once and shared (the
//! import's `Shared` / `Memo`) keeps what its making read and passes it on to each taker ([`add`]). Nothing is
//! logged on a thread that records nothing.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

thread_local! {
    /// The recordings open on this thread, innermost last.
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct Frame {
    keys: HashSet<Box<str>>,
    /// The last key noted as given (a run of reads of one package costs one compare each).
    last: String,
    /// The earlier recordings passed on ([`add`]), each once (by pointer; held, so a pointer is not reused), merged
    /// into the keys when the frame closes: a cached object taken a thousand times costs one compare each.
    taken: Vec<Reads>,
    taken_at: HashSet<usize>,
}

impl Frame {
    fn close(mut self) -> Reads {
        for r in &self.taken {
            self.keys.extend(r.0.iter().cloned());
        }
        Reads::from_keys(self.keys)
    }
}

/// What a recorded call read, each once, sorted: package bases (a pak path lower-cased without its extension:
/// `multiversus/content/a/b`, for its `.uasset`, `.uexp`, `.ubulk` alike) and keys of other things (a store entry:
/// `@<kind>:<path>`, see [`store_key`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reads(Arc<[Box<str>]>);

impl Reads {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|k| &**k)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Its heap allocations' bytes (a cache that keeps it counts it in its budget).
    pub fn heap_bytes(&self) -> usize {
        if self.0.is_empty() {
            return 0;
        }
        16 + self.0.len() * size_of::<Box<str>>() + self.0.iter().map(|k| k.len()).sum::<usize>()
    }

    /// Reads of the keys given (sorted and each once).
    pub fn from_keys<S: Into<Box<str>>>(keys: impl IntoIterator<Item = S>) -> Reads {
        let mut v: Vec<Box<str>> = keys.into_iter().map(Into::into).collect();
        v.sort_unstable();
        v.dedup();
        Reads(v.into())
    }
}

/// Pops its frame, also when the recorded call panics.
struct Pop;

impl Drop for Pop {
    fn drop(&mut self) {
        FRAMES.with(|f| f.borrow_mut().pop());
    }
}

/// Runs `f` with a recording of its own open on this thread: what it reads, and what the values it takes passed on.
/// The recording is not added to an outer one (a caller that passes it on calls [`add`]).
pub fn record<T>(f: impl FnOnce() -> T) -> (T, Reads) {
    FRAMES.with(|fr| fr.borrow_mut().push(Frame::default()));
    let pop = Pop;
    let v = f();
    let frame = FRAMES.with(|fr| fr.borrow_mut().last_mut().map(std::mem::take).unwrap_or_default());
    drop(pop);
    (v, frame.close())
}

/// Whether this thread records now.
pub fn recording() -> bool {
    FRAMES.with(|f| !f.borrow().is_empty())
}

/// Adds what an earlier recording read to the one open on this thread (a shared value's reads to its taker's).
pub fn add(reads: &Reads) {
    if reads.is_empty() {
        return;
    }
    FRAMES.with(|fr| {
        if let Some(f) = fr.borrow_mut().last_mut()
            && f.taken_at.insert(Arc::as_ptr(&reads.0).cast::<()>() as usize)
        {
            f.taken.push(reads.clone());
        }
    });
}

/// A read of the file at a pak path (`MultiVersus/Content/A/B.uexp`): its package base is noted.
pub fn note_file(path: &str) {
    note_with(path, file_base);
}

/// A read of the package at a pak path without extension (`MultiVersus/Content/A/B`).
pub fn note_base(base: &str) {
    note_with(base, str::to_lowercase);
}

/// A key of another kind of read, noted as it is (a store entry: [`store_key`]).
pub fn note_key(key: &str) {
    note_with(key, str::to_owned);
}

fn note_with(given: &str, key: impl FnOnce(&str) -> String) {
    FRAMES.with(|fr| {
        let mut fr = fr.borrow_mut();
        let Some(f) = fr.last_mut() else { return };
        if f.last == given {
            return;
        }
        f.last.clear();
        f.last.push_str(given);
        f.keys.insert(key(given).into());
    });
}

/// The package base of a pak path: lower-cased, its extension (after the last `.` of the file name) dropped.
pub fn file_base(path: &str) -> String {
    let name_at = path.rfind('/').map_or(0, |s| s + 1);
    let end = path[name_at..].rfind('.').map_or(path.len(), |d| name_at + d);
    path[..end].to_lowercase()
}

/// The key of a store entry read: `@<kind>:<path>`; `*` for a kind's list of paths.
pub fn store_key(kind: &str, path: &str) -> String {
    format!("@{kind}:{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_nest_and_pass_on() {
        note_file("A/Not.uasset"); // no recording: nothing
        let (inner, outer) = record(|| {
            note_file("MultiVersus/Content/A/B.uasset");
            note_file("MultiVersus/Content/A/B.uexp");
            note_key(&store_key("fighter", "/F/x.x"));
            let ((), inner) = record(|| note_base("MultiVersus/Content/C/D"));
            assert!(recording());
            add(&inner);
            inner
        });
        assert!(!recording());
        assert_eq!(inner.iter().collect::<Vec<_>>(), ["multiversus/content/c/d"]);
        assert_eq!(
            outer.iter().collect::<Vec<_>>(),
            ["@fighter:/F/x.x", "multiversus/content/a/b", "multiversus/content/c/d"]
        );
        assert_eq!(file_base("A.b/C.D.uexp"), "a.b/c.d");
        assert_eq!(file_base("A.b/C"), "a.b/c");
    }

    #[test]
    fn a_recording_taken_again_gives_the_same_reads() {
        // a cache keeps what its first read recorded and passes it on to every later taker
        let ((), held) = record(|| note_base("Game/Class"));
        let first = record(|| {
            note_base("Game/A");
            add(&held);
        })
        .1;
        let again = record(|| {
            note_base("Game/A");
            add(&held);
            add(&held);
        })
        .1;
        assert_eq!(first, again);
        assert_eq!(again.iter().collect::<Vec<_>>(), ["game/a", "game/class"]);
    }

    #[test]
    fn a_panic_pops_its_frame() {
        let r = std::panic::catch_unwind(|| record(|| panic!("x")));
        assert!(r.is_err() && !recording());
    }
}
