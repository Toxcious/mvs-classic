//! Long, sparse timelines and one-step cancel windows.
use super::*;

fn sparse(count: u16) -> Timeline {
    let mut t = one();
    let m = &mut t.montages["Palm"];
    m.length = 100.;
    m.notifies = (0..count)
        .map(|i| {
            let mut n = state("AnimNotify_BlockFastFall_C");
            n.t = f64::from(i) * 0.02;
            n
        })
        .collect();
    t
}

#[test]
fn sparse_events_use_one_stride_but_cannot_alias_a_hit() {
    for count in [2048, 4095] {
        sparse(count).install(&mut body()).unwrap();
    }
    assert!(sparse(4096).install(&mut body()).unwrap_err().contains("key space"));
    let mut t = sparse(2050);
    for i in [1, 2049] {
        let event = &mut t.montages["Palm"].notifies[i];
        let time = event.t;
        *event = hit(&["Hand"]);
        event.t = time;
    }
    assert!(t.install(&mut with_hit_shape(&["Hand"])).unwrap_err().contains("contact key"));
}

#[test]
fn extended_timelines_do_not_admit_fast_or_dense_dispatch() {
    let mut t = sparse(2048);
    t.montages["Palm"].rate_scale = 3.;
    assert!(t.install(&mut body()).unwrap_err().contains("rateScale"));
    let mut t = sparse(2048);
    t.montages["Palm"].notifies[0].tick = NotifyTick::BranchingPoint;
    assert!(t.install(&mut body()).unwrap_err().contains("queued"));
    let mut t = sparse(2048);
    for n in &mut t.montages["Palm"].notifies {
        n.dur = 10.;
    }
    assert!(t.install(&mut body()).unwrap_err().contains("128 events"));
}

#[test]
fn ordinary_lists_account_for_equal_times_long_windows_and_fast_clocks() {
    let mut t = one();
    let mut n = state("AnimNotify_BlockFastFall_C");
    n.tick = NotifyTick::BranchingPoint;
    t.montages["Palm"].notifies = vec![n; 256];
    t.install(&mut body()).unwrap();

    let mut t = sparse(257);
    for n in &mut t.montages["Palm"].notifies {
        n.dur = 10.;
    }
    assert!(t.install(&mut body()).unwrap_err().contains("256 events"));
    let mut t = sparse(2047);
    t.montages["Palm"].rate_scale = 600.;
    assert!(t.install(&mut body()).unwrap_err().contains("256 events"));

    let mut t = sparse(257);
    t.montages["Palm"].notifies[0].tick = NotifyTick::BranchingPoint;
    t.install(&mut body()).unwrap();
}

#[test]
fn a_zero_duration_cancel_must_use_the_montage_queue() {
    let mut n = state("AnimNotify_BranchWindow_C");
    n.dur = 0.;
    let mut t = one();
    t.montages["Palm"].notifies.push(n.clone());
    t.install(&mut body()).unwrap();
    n.tick = NotifyTick::BranchingPoint;
    let mut t = one();
    t.montages["Palm"].notifies.push(n);
    assert!(t.install(&mut body()).unwrap_err().contains("invalid dur"));
}
