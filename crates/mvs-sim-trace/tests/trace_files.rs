//! The trace format (`mvs-trace`) on recorded matches, the baseline's: a frame read and written again gives the same
//! bytes, one value changed is found at its tick and field, and every field the stage-B class reads as an integer
//! holds one. Without a baseline the tests say so and pass.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mvs_sim_trace::run;
use mvs_trace::stable::{self, Rule};
use mvs_trace::{Field, Outcome, Trace, TraceWriter, compare, diff_frames};

fn baseline_traces() -> Vec<PathBuf> {
    let dir = run::baseline().dir;
    let out: Vec<PathBuf> = run::traces(&dir, &[]).unwrap_or_default().into_iter().map(|(_, p)| p).collect();
    if out.is_empty() {
        eprintln!("note: no traces in {}; nothing checked", dir.display());
    }
    out
}

/// `check` on every baseline trace, a few at a time (they are read whole).
fn on_each_trace(check: impl Fn(&Path) + Sync) {
    let (mut all, next) = (baseline_traces(), AtomicUsize::new(0));
    all.sort_by_cached_key(|p| std::cmp::Reverse(std::fs::metadata(p).map_or(0, |m| m.len())));
    std::thread::scope(|s| {
        for _ in 0..crate::workers().min(4).min(all.len()) {
            s.spawn(|| {
                while let Some(p) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    check(p);
                }
            });
        }
    });
}

/// Rewriting a trace preserves every frame's bytes. Flip one bit in one frame and check that the comparison
/// finds just that change at the right tick and field.
#[test]
fn finds_a_change_in_a_recorded_trace() {
    on_each_trace(|p| {
        let t = Trace::read(p).unwrap();
        let at = t.len() * 2 / 3;
        let mut frame = t.frame(at).unwrap();

        // TraceWriter::push writes each frame with Field::put. Check this one before changing it.
        let mut buf = Vec::new();
        frame.put(&mut buf);
        assert!(buf == t.frame_bytes(at), "{}: frame {at} written again differs", p.display());
        // The second fighter, or the first in a tutorial with just one player.
        let k = frame.world.fighters.len().min(2) - 1;
        let x = &mut frame.world.fighters[k].x;
        *x = f64::from_bits(x.to_bits() ^ 1);

        let mut w = TraceWriter::new();
        for i in 0..t.len() {
            if i == at {
                w.push(&frame);
            } else {
                w.push(&t.frame(i).unwrap());
            }
        }
        let changed = Trace::from_bytes(w.finish(t.header.clone())).unwrap();
        assert_eq!(changed.len(), t.len(), "{}: frame count changed", p.display());
        // compare stops at the first difference. Check both sides of the changed frame.
        for i in 0..t.len() {
            if i != at {
                assert!(changed.frame_bytes(i) == t.frame_bytes(i), "{}: frame {i} written again differs", p.display());
            }
        }
        match compare(&t, &changed).unwrap() {
            Outcome::Differs { tick, fields } => {
                assert_eq!((tick, fields.len()), (at, 1), "{}", p.display());
                assert_eq!(fields[0].path, format!("world.fighters[{k}].x"));
            }
            _ => panic!("{}: the change at frame {at} was not found", p.display()),
        }
        eprintln!("{}: {} frames the same bytes", p.display(), t.len());
    });
}

/// Each field the class reads as an integer holds one (or an infinity: a tick that never comes) in the
/// baseline, every 97th frame of each trace: a name pattern that catches a float is found here.
#[test]
fn the_integer_fields_hold_integers_in_the_baseline_traces() {
    let bad: Mutex<Vec<String>> = Mutex::default();
    on_each_trace(|p| {
        let t = Trace::read(p).unwrap();
        let mut text = String::new();
        for i in (0..t.len()).step_by(97) {
            text.clear();
            t.frame(i).unwrap().show_tree(&mut String::new(), &mut text);
            for line in text.lines() {
                let Some((path, value)) = line.split_once(" = ") else { continue };
                let Some(v) = mvs_trace::field::parse_shown_f64(value) else { continue };
                if stable::rule_of(path) == Rule::Int && v.is_finite() && v.fract() != 0.0 {
                    let g = mvs_trace::field::general_path(path);
                    let mut bad = bad.lock().unwrap();
                    if !bad.iter().any(|b| b.starts_with(&g)) {
                        bad.push(format!("{g} = {v} ({} frame {i})", p.display()));
                    }
                }
            }
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "integer fields holding fractions:\n{}", bad.join("\n"));
}

/// A recorded frame: a bit of a fighter's position flipped is not counted, its movement state changed is.
#[test]
fn a_recorded_frame_changed() {
    let Some(p) = baseline_traces().into_iter().next() else { return };
    let t = Trace::read(&p).unwrap();
    let f = t.frame(t.len() / 2).unwrap();
    let mut g = f.clone();
    g.world.fighters[0].x = f64::from_bits(g.world.fighters[0].x.to_bits() ^ 1);
    g.world.fighters[0].vy += 1.0;
    let d = diff_frames(&f, &g);
    assert_eq!(d.len(), 2);
    assert!(!d.iter().any(stable::keeps));
    g.world.fighters[0].ground_state += "x";
    let d: Vec<_> = diff_frames(&f, &g).into_iter().filter(stable::keeps).collect();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].path, "world.fighters[0].ground_state");
}
