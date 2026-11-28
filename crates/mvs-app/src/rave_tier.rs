//! (the port's own) Rave's tier in a match: High at the start, Low for the rest of the match once the GPU's frames
//! average over [`LIMIT_MS`] across [`WINDOW_S`] seconds of match frames (`FrameTimes::gpu`, `docs/perf.md`). A picture
//! only, like the weather it belongs to: the sim never sees it. `--rave-tier high|low` forces one and no frame moves it.

use mvs_render::weather::RaveTier;

/// The GPU frame time (ms) above which the rig drops to Low: a frame of the 60 Hz tick is 16.7 ms, and the rest of
/// the frame (the fighters, the HUD) needs the balance.
// Unverified: set by eye, not measured on a weak GPU: 13 ms of 16.7 leaves the rave itself under a quarter of a frame
// on a GPU whose stage and fighters already take most of it.
pub const LIMIT_MS: f64 = 13.0;
/// The span of match frames one average covers, s.
pub const WINDOW_S: f64 = 2.0;

/// Whether `frames` GPU frames totalling `sum_ms` average over the limit.
pub fn over_limit(sum_ms: f64, frames: u32) -> bool {
    frames > 0 && sum_ms / f64::from(frames) > LIMIT_MS
}

/// A match's Rave tier and the watch that lowers it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierWatch {
    tier: RaveTier,
    /// `--rave-tier`: the tier is fixed.
    forced: bool,
    /// The window so far: the match frames' time (s), the GPU frames read and their total (ms).
    span: f64,
    frames: u32,
    sum_ms: f64,
}

impl TierWatch {
    /// A new match's: High, or the forced tier.
    pub fn new(forced: Option<RaveTier>) -> TierWatch {
        TierWatch {
            tier: forced.unwrap_or(RaveTier::High),
            forced: forced.is_some(),
            span: 0.0,
            frames: 0,
            sum_ms: 0.0,
        }
    }

    pub fn tier(&self) -> RaveTier {
        self.tier
    }

    /// A drawn match frame of `dt` s whose GPU time was `gpu` ms (None: none read yet). Some(the window's average, ms)
    /// on the frame that lowers the tier (once: Low stays for the match).
    pub fn frame(&mut self, dt: f64, gpu: Option<f64>) -> Option<f64> {
        if self.forced || self.tier == RaveTier::Low {
            return None;
        }
        self.span += dt;
        if let Some(g) = gpu {
            self.frames += 1;
            self.sum_ms += g;
        }
        if self.span < WINDOW_S {
            return None;
        }
        let over = over_limit(self.sum_ms, self.frames);
        let average = self.sum_ms / f64::from(self.frames.max(1));
        self.span = 0.0;
        self.frames = 0;
        self.sum_ms = 0.0;
        if over {
            self.tier = RaveTier::Low;
            return Some(average);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `secs` of frames at 60 Hz of `gpu` ms each; the frame the tier dropped on.
    fn run(w: &mut TierWatch, secs: f64, gpu: f64) -> Option<usize> {
        let n = (secs * 60.0) as usize;
        (0..n).find(|_| w.frame(1.0 / 60.0, Some(gpu)).is_some())
    }

    #[test]
    fn the_limit_is_on_the_average() {
        assert!(!over_limit(0.0, 0));
        assert!(!over_limit(13.0 * 10.0, 10));
        assert!(over_limit(13.1 * 10.0, 10));
        // (one slow frame in a good window does not count)
        assert!(!over_limit(12.0 * 119.0 + 40.0, 120));
    }

    #[test]
    fn a_slow_window_drops_it_once_and_a_fast_one_does_not() {
        let mut w = TierWatch::new(None);
        assert_eq!(w.tier(), RaveTier::High);
        assert_eq!(run(&mut w, 10.0, 12.0), None);
        assert_eq!(w.tier(), RaveTier::High);
        let at = run(&mut w, 10.0, 14.0).expect("a drop");
        // (the first window that ends over the limit: one that began inside the good run may mix, so two windows at most)
        assert!(at < 245, "{at}");
        assert_eq!(w.tier(), RaveTier::Low);
        // (never back up, never a second drop)
        assert_eq!(run(&mut w, 10.0, 1.0), None);
        assert_eq!(w.tier(), RaveTier::Low);
    }

    #[test]
    fn a_window_waits_for_its_two_seconds() {
        let mut w = TierWatch::new(None);
        assert_eq!(run(&mut w, 1.9, 30.0), None);
        assert_eq!(w.tier(), RaveTier::High);
        assert!(run(&mut w, 0.2, 30.0).is_some());
    }

    #[test]
    fn no_read_gpu_time_drops_nothing() {
        let mut w = TierWatch::new(None);
        for _ in 0..600 {
            assert_eq!(w.frame(1.0 / 60.0, None), None);
        }
        assert_eq!(w.tier(), RaveTier::High);
    }

    #[test]
    fn a_forced_tier_stays() {
        let mut w = TierWatch::new(Some(RaveTier::High));
        assert_eq!(run(&mut w, 10.0, 40.0), None);
        assert_eq!(w.tier(), RaveTier::High);
        let mut w = TierWatch::new(Some(RaveTier::Low));
        assert_eq!(w.tier(), RaveTier::Low);
        assert_eq!(run(&mut w, 10.0, 1.0), None);
    }
}
