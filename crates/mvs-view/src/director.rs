//! (the port's own) The KO cam's director: a `FreeCam` driven along the path a dry run of the match's last seconds
//! found, laid over the match camera's rig (the rig keeps running underneath, so the build's shake and ring-out
//! anchor hold apply).
//!
//! The path's points are UE cm on the stage, its ticks the match's. The KO cam's H1 camera track fills `frame`;
//! the prep commit settles the shapes only.

use crate::free_cam::FreeCam;

/// One sampled tick of the dry run.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorKey {
    /// The match tick (fractional ticks interpolate between keys).
    pub tick: f64,
    /// The hitter's position, None where the ring-out had no recent attacker.
    pub hitter: Option<[f64; 3]>,
    /// The fighter rung out.
    pub victim: [f64; 3],
}

/// What the dry run found, in tick order.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorPath {
    pub keys: Vec<DirectorKey>,
    /// The tick of the match-winning ring-out.
    pub ko_tick: f64,
    /// Where the victim crossed the blast zone, UE cm.
    pub blast: [f64; 3],
    /// The game camera's distance from the stage's plane at the start of the path, cm.
    pub game_dist: f64,
}

/// The zoom the lead-in ends at, as a factor of the game's distance.
const END_ZOOM: f64 = 0.5;
/// The most the lens turns toward the flight, degrees.
const MAX_YAW: f64 = 18.0;
/// The most the lens tilts with the flight's rise, degrees.
const MAX_PITCH: f64 = 5.0;
/// Ticks before the ring-out over which the pivot eases from the pair onto the victim.
const VICTIM_LEAD: f64 = 90.0;
/// Ticks before the ring-out over which the pivot settles onto the blast point.
const BLAST_LEAD: f64 = 20.0;
/// Ticks after the ring-out over which the yaw eases back.
const YAW_BACK: f64 = 90.0;
/// Ticks before the ring-out the flight direction is read over.
const FLIGHT_SPAN: f64 = 30.0;

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// The KO cam's camera over one path.
#[derive(Clone, Debug)]
pub struct Director {
    path: DirectorPath,
    /// Degrees of yaw / pitch at full strength, from the victim's flight over the last ticks.
    yaw: f64,
    pitch: f64,
}

impl Director {
    pub fn new(path: DirectorPath) -> Director {
        let mut d = Director { path, yaw: 0.0, pitch: 0.0 };
        let ko = d.path.ko_tick;
        let (_, a) = d.sample(ko - FLIGHT_SPAN);
        let (_, b) = d.sample(ko);
        let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len > 1e-6 {
            // The game's lens looks down UE -X, so a turn toward +Y is a negative yaw.
            d.yaw = -MAX_YAW * v[1] / len;
            d.pitch = -MAX_PITCH * v[2] / len;
        }
        d
    }

    pub fn path(&self) -> &DirectorPath {
        &self.path
    }

    /// The (hitter, victim) positions at `tick`, interpolated and clamped to the keys; the hitter is None unless
    /// every key around the tick has one. Without keys both are the blast point.
    fn sample(&self, tick: f64) -> (Option<[f64; 3]>, [f64; 3]) {
        let keys = &self.path.keys;
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return (None, self.path.blast);
        };
        if tick <= first.tick {
            return (first.hitter, first.victim);
        }
        if tick >= last.tick {
            return (last.hitter, last.victim);
        }
        let i = keys.partition_point(|k| k.tick <= tick).clamp(1, keys.len() - 1);
        let (a, b) = (&keys[i - 1], &keys[i]);
        let span = b.tick - a.tick;
        let t = if span > 0.0 { (tick - a.tick) / span } else { 1.0 };
        let hitter = match (a.hitter, b.hitter) {
            (Some(x), Some(y)) => Some(lerp(x, y, t)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        };
        (hitter, lerp(a.victim, b.victim, t))
    }

    /// The free camera at `tick` (fractional: the frame's alpha between two ticks): a pure function of `tick`.
    ///
    /// The pivot eases from the hitter-victim midpoint onto the victim, then onto the blast point and stays there
    /// from the ring-out on. The distance eases to `END_ZOOM` of the game's over the lead-in (first key to the
    /// ring-out); the yaw rises with it and eases back after the ring-out.
    pub fn frame(&self, tick: f64) -> FreeCam {
        let p = &self.path;
        let ko = p.ko_tick;
        let start = p.keys.first().map_or(ko - 1.0, |k| k.tick).min(ko - 1.0);
        let lead = smooth((tick - start) / (ko - start));
        let (hitter, victim) = self.sample(tick);
        let pair = hitter.map_or(victim, |h| lerp(h, victim, 0.5));
        let onto_victim = lerp(pair, victim, smooth((tick - (ko - VICTIM_LEAD)) / VICTIM_LEAD));
        let pivot = lerp(onto_victim, p.blast, smooth((tick - (ko - BLAST_LEAD)) / BLAST_LEAD));
        let back = 1.0 - smooth((tick - ko) / YAW_BACK);
        let strength = lead * back;
        let zoom = 1.0 + (END_ZOOM - 1.0) * lead;
        FreeCam::held_at(pivot, p.game_dist, self.yaw * strength, self.pitch * strength, zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tick: f64, hitter: Option<[f64; 3]>, x: f64) -> DirectorKey {
        DirectorKey { tick, hitter, victim: [0.0, 100.0 + x * 20.0, 300.0 + x * 5.0] }
    }

    fn path(with_hitter: bool) -> DirectorPath {
        let keys = (0..=200)
            .map(|i| {
                let t = i as f64 * 2.0;
                key(t, with_hitter.then_some([0.0, t * 15.0, 280.0]), t)
            })
            .collect();
        DirectorPath { keys, ko_tick: 400.0, blast: [0.0, 8300.0, 2400.0], game_dist: 9000.0 }
    }

    fn pivot(c: &FreeCam) -> [f64; 3] {
        c.held_pivot().unwrap().0
    }

    fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
    }

    #[test]
    fn frames_are_continuous() {
        for hitter in [true, false] {
            let d = Director::new(path(hitter));
            let mut t = -20.0;
            while t < 600.0 {
                let (a, b) = (d.frame(t), d.frame(t + 0.01));
                assert!(gap(pivot(&a), pivot(&b)) < 5.0, "pivot jumps at {t}");
                assert!((a.zoom - b.zoom).abs() < 1e-3 && (a.yaw - b.yaw).abs() < 0.05, "orbit jumps at {t}");
                t += 0.01;
            }
        }
    }

    #[test]
    fn holds_the_blast_pivot_after_the_ring_out() {
        let d = Director::new(path(true));
        for t in [400.0, 401.5, 450.0, 1000.0] {
            assert_eq!(pivot(&d.frame(t)), d.path().blast);
        }
    }

    #[test]
    fn zoom_and_yaw_stay_in_bounds() {
        let d = Director::new(path(true));
        assert!((d.frame(-50.0).zoom - 1.0).abs() < 1e-12);
        let mut t = -50.0;
        while t < 700.0 {
            let c = d.frame(t);
            assert!((END_ZOOM - 1e-9..=1.0 + 1e-9).contains(&c.zoom));
            assert!(c.yaw.abs() <= MAX_YAW && c.pitch.abs() <= MAX_PITCH);
            t += 0.5;
        }
        assert!((d.frame(400.0).zoom - END_ZOOM).abs() < 1e-9);
        // The victim flies toward +Y: the lens turns that way.
        assert!(d.frame(400.0).yaw < -1.0);
    }

    #[test]
    fn one_key_and_no_key_paths_work() {
        let blast = [0.0, 500.0, 0.0];
        let one = DirectorPath {
            keys: vec![DirectorKey { tick: 10.0, hitter: None, victim: [0.0, 400.0, 0.0] }],
            ko_tick: 20.0,
            blast,
            game_dist: 5000.0,
        };
        let d = Director::new(one);
        assert_eq!(pivot(&d.frame(-50.0)), [0.0, 400.0, 0.0]);
        assert_eq!(pivot(&d.frame(25.0)), blast);
        let none = Director::new(DirectorPath { keys: vec![], ko_tick: 20.0, blast, game_dist: 5000.0 });
        assert_eq!(pivot(&none.frame(0.0)), blast);
    }

    #[test]
    fn the_pair_midpoint_leads_in_and_the_same_tick_gives_the_same_frame() {
        let d = Director::new(path(true));
        let c = d.frame(0.0);
        let k = &d.path().keys[0];
        assert_eq!(pivot(&c), lerp(k.hitter.unwrap(), k.victim, 0.5));
        assert_eq!(d.frame(123.4), d.frame(123.4));
        assert_eq!(d.frame(123.4), d.clone().frame(123.4));
    }
}
