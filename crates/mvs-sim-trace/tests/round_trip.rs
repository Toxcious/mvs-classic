//! Every frame of every baseline trace loaded into a World and written back. A frame that does not come back byte
//! for byte fails the test only through a path outside `run::GAPS` (the fields whose Rust form cannot hold the
//! record's value yet, each naming the Rust field it waits on); a miss outside `run::GAP_MISSES` and an unwritten
//! value outside `run::GAP_UNMAPPED` fail it too. With no traces or no store the test passes with a note. A trace whose
//! header names another store runs all the same with a note (the baselines carry an older fighter kind than the
//! stores, as every `sim-trace` run's `--ignore-header`).

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mvs_sim_trace::run;
use mvs_store::Store;

#[test]
fn round_trip_of_the_baselines() {
    let dir = run::baseline().dir;
    let mut list = match run::traces(&dir, &[]) {
        Ok(l) if !l.is_empty() => l,
        _ => {
            eprintln!("note: no traces in {} (`sim-trace --all` writes them); nothing checked", dir.display());
            return;
        }
    };
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return;
    };
    // Start the largest matches first so one late long match cannot hold up the pool.
    list.sort_by_cached_key(|(_, path)| std::cmp::Reverse(std::fs::metadata(path).map_or(0, |m| m.len())));
    let threads = std::env::var("RUST_TEST_THREADS").ok().and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let workers = mvs_sim_trace::machine::default_jobs().min(threads.max(1)).min(list.len());
    eprintln!("round trip: {} matches, {workers} workers", list.len());
    let (unknown, next) = (Mutex::new(Vec::new()), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some((name, path)) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = outside_the_gaps(name, path, &store);
                    unknown.lock().expect("no check panicked").extend(found);
                }
            });
        }
    });
    let unknown = unknown.into_inner().expect("no check panicked");
    assert!(unknown.is_empty(), "outside the known gaps:\n{}", unknown.join("\n"));
}

/// The match's paths, misses and unwritten values that no known gap names.
fn outside_the_gaps(name: &str, path: &Path, store: &Store) -> Vec<String> {
    let t = mvs_trace::Trace::read(path).expect("a trace that reads");
    let header = mvs_sim_trace::store_differences(&t.header, store);
    if !header.is_empty() {
        eprintln!("note: {name} names another store ({}); run all the same", header.join("; "));
    }
    let rt = run::round_trip(&t, store, None).expect("the World of the header");
    eprintln!("{name}: {} of {} frames byte-equal", rt.equal, rt.frames);
    let mut unknown = Vec::new();
    for p in rt.paths.keys().filter(|p| !run::is_gap(p)) {
        unknown.push(format!("{name}: differs {p}"));
    }
    for m in rt.misses.keys().filter(|m| !run::is_gap_miss(m)) {
        unknown.push(format!("{name}: not loaded {m}"));
    }
    for u in rt.unmapped.keys().filter(|u| !run::GAP_UNMAPPED.contains(&u.as_str())) {
        unknown.push(format!("{name}: not written {u}"));
    }
    unknown
}
