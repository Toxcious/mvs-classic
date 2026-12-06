//! (the port's own) The KO cam's director: a `FreeCam` driven along the path a dry run of the match's last seconds
//! found, laid over the match camera's rig (the rig keeps running underneath, so the build's shake applies).
//!
//! The path's points are UE cm on the stage, its ticks the match's. The director aims at the hitter and the
//! victim, then the victim, and zooms in; its frame is kept inside the game camera's frame of the same tick as the
//! match drew it (a little past its edge at most), so the ring-out's burst, which the build draws at the edge of the
//! game's view, stays in sight and the lens never looks into the sky past the blast line. Up to the burst the victim
//! comes first: the game camera lags a fighter launched hard, so where the victim leaves the game's frame the
//! director's moves past it to keep the victim in.
//!
//! The play of the match's moment (`Director::moment`) takes a gentler path over the same keys: its `ko_tick` is
//! the moment's last hit, which may lead to no ring-out; the aim stays on the pair, the zoom comes in less, the lens
//! does not turn.

use crate::free_cam::FreeCam;

/// The game camera's view of one tick as the match drew it: the point of the stage's plane it looked at and its
/// distance from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameView {
    pub pivot: [f64; 3],
    pub dist: f64,
}

/// One sampled tick of the dry run.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorKey {
    /// The match tick (fractional ticks interpolate between keys).
    pub tick: f64,
    /// The hitter's position, None where the ring-out had no recent attacker.
    pub hitter: Option<[f64; 3]>,
    /// The fighter rung out.
    pub victim: [f64; 3],
    /// The game camera's view of that tick, None where the match's draw of it is not known.
    pub view: Option<GameView>,
}

/// What the dry run found, in tick order.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectorPath {
    pub keys: Vec<DirectorKey>,
    /// The tick of the match-winning ring-out.
    pub ko_tick: f64,
    /// Where the victim crossed the blast zone, UE cm.
    pub blast: [f64; 3],
    /// The game camera's distance from the stage's plane at the start of the path, cm: the distance where a key has
    /// no view.
    pub game_dist: f64,
    /// The tangents of the game lens's half fields of view (horizontal, vertical); 0: not known (no frame limit).
    pub tan_half: [f64; 2],
}

/// The zoom the lead-in ends at, as a factor of the game's distance.
const END_ZOOM: f64 = 0.5;
/// How far the director's frame may reach past the game's frame, as a part of its own half size.
const MARGIN: f64 = 0.3;
/// The part of the director's half frame the victim is kept within, up to the burst.
const KEEP: f64 = 0.8;
/// The most the lens turns toward the flight, degrees.
const MAX_YAW: f64 = 18.0;
/// The most the lens tilts with the flight's rise, degrees.
const MAX_PITCH: f64 = 5.0;
/// Ticks before the ring-out over which the aim eases from the pair onto the victim.
const VICTIM_LEAD: f64 = 90.0;
/// Ticks after the ring-out the close-up holds on the burst, then the ticks it takes to pull back.
const PULL_AFTER: f64 = 30.0;
const PULL: f64 = 40.0;
/// The zoom the pull back ends at.
const PULL_ZOOM: f64 = 0.8;
/// Ticks after the ring-out over which the yaw eases back.
const YAW_BACK: f64 = 90.0;
/// Ticks before the ring-out the flight direction is read over.
const FLIGHT_SPAN: f64 = 30.0;
/// The play of the match's zoom at its last hit, as a factor of the game's distance; the ticks after the last hit it
/// holds, then the ticks it eases back to the game's over, and how far back.
// Deviation: the director's paths (both) are the port's own design: the beta has no replay of a match.
const MOMENT_ZOOM: f64 = 0.7;
const MOMENT_HOLD: f64 = 20.0;
const MOMENT_PULL: f64 = 40.0;
const MOMENT_PULL_ZOOM: f64 = 0.85;

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn lerp_view(a: Option<GameView>, b: Option<GameView>, t: f64) -> Option<GameView> {
    match (a, b) {
        (Some(x), Some(y)) => Some(GameView { pivot: lerp(x.pivot, y.pivot, t), dist: x.dist + (y.dist - x.dist) * t }),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

/// One tick's sample of the path.
struct Sample {
    hitter: Option<[f64; 3]>,
    victim: [f64; 3],
    view: Option<GameView>,
}

/// The KO cam's camera over one path.
#[derive(Clone, Debug)]
pub struct Director {
    path: DirectorPath,
    /// The play of the match's gentler path (`Director::moment`).
    moment: bool,
    /// Degrees of yaw / pitch at full strength, from the victim's flight over the last ticks.
    yaw: f64,
    pitch: f64,
}

impl Director {
    pub fn new(path: DirectorPath) -> Director {
        let mut d = Director { path, moment: false, yaw: 0.0, pitch: 0.0 };
        let ko = d.path.ko_tick;
        let a = d.sample(ko - FLIGHT_SPAN).victim;
        let b = d.sample(ko).victim;
        let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len > 1e-6 {
            // The game's lens looks down UE -X, so a turn toward +Y is a negative yaw.
            d.yaw = -MAX_YAW * v[1] / len;
            d.pitch = -MAX_PITCH * v[2] / len;
        }
        d
    }

    /// The play of the match's camera over a moment's path (`ko_tick` its last hit): the aim on the hitter-victim
    /// midpoint throughout, the zoom eased in to MOMENT_ZOOM by the last hit, held, then eased back out to
    /// MOMENT_PULL_ZOOM with the aim onto the hitter; no yaw or pitch. Kept within the game's frame as `frame` is.
    pub fn moment(path: DirectorPath) -> Director {
        Director { path, moment: true, yaw: 0.0, pitch: 0.0 }
    }

    pub fn path(&self) -> &DirectorPath {
        &self.path
    }

    /// The path at `tick`, interpolated and clamped to the keys; the hitter is None unless a key around the tick has
    /// one. Without keys the victim is the blast point.
    fn sample(&self, tick: f64) -> Sample {
        let keys = &self.path.keys;
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return Sample { hitter: None, victim: self.path.blast, view: None };
        };
        let one = |k: &DirectorKey| Sample { hitter: k.hitter, victim: k.victim, view: k.view };
        if tick <= first.tick {
            return one(first);
        }
        if tick >= last.tick {
            return one(last);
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
        Sample { hitter, victim: lerp(a.victim, b.victim, t), view: lerp_view(a.view, b.view, t) }
    }

    /// The free camera at `tick` (fractional: the frame's alpha between two ticks): a pure function of `tick`.
    ///
    /// The aim eases from the hitter-victim midpoint onto the victim up to the ring-out and holds there while the
    /// burst plays, then pulls back to the hitter (else the game's view); the distance eases to `END_ZOOM` of the
    /// game's over the lead-in (first key to the ring-out) and back out to `PULL_ZOOM` with the pull. The pivot is the
    /// aim moved, where it has to be, so the frame stays within the game's frame of the tick (MARGIN past it at
    /// most). The yaw rises with the zoom and eases back after the ring-out.
    pub fn frame(&self, tick: f64) -> FreeCam {
        if self.moment {
            return self.moment_frame(tick);
        }
        let p = &self.path;
        let ko = p.ko_tick;
        let start = p.keys.first().map_or(ko - 1.0, |k| k.tick).min(ko - 1.0);
        let lead = smooth((tick - start) / (ko - start));
        let aimed = self.sample(tick.min(ko));
        let pair = aimed.hitter.map_or(aimed.victim, |h| lerp(h, aimed.victim, 0.5));
        let aim = lerp(pair, aimed.victim, smooth((tick.min(ko) - (ko - VICTIM_LEAD)) / VICTIM_LEAD));
        // (once the burst has played, the lens pulls back to the hitter, else the game's view)
        let now = self.sample(tick);
        let view = now.view;
        let pull = smooth((tick - ko - PULL_AFTER) / PULL);
        let aim = match now.hitter.or(view.map(|v| v.pivot)) {
            Some(to) => lerp(aim, to, pull),
            None => aim,
        };
        let zoom = 1.0 + (END_ZOOM - 1.0) * lead;
        let zoom = zoom + (PULL_ZOOM - zoom) * pull;
        let dist = view.map_or(p.game_dist, |v| v.dist);
        // (the victim in the frame up to the burst, whatever the game's frame; let go with the pull back)
        let held = self.within(aim, view, zoom);
        let kept = self.keep_in(held, self.sample(tick.min(ko)).victim, dist, zoom);
        let pivot = lerp(kept, held, pull);
        let back = 1.0 - smooth((tick - ko) / YAW_BACK);
        let strength = lead * back;
        FreeCam::held_at(pivot, dist, self.yaw * strength, self.pitch * strength, zoom)
    }

    /// `aim` moved, where it has to be, so a frame of `zoom` stays within the game's frame `view` (MARGIN past it at
    /// most).
    fn within(&self, aim: [f64; 3], view: Option<GameView>, zoom: f64) -> [f64; 3] {
        let p = &self.path;
        match view {
            Some(v) if p.tan_half[0] > 0.0 && p.tan_half[1] > 0.0 => {
                // (the director's frame is `zoom` of the game's: its centre may move (1 - zoom) of the game's half
                // size from the game's, and MARGIN of its own past that)
                let reach = 1.0 - zoom + MARGIN * zoom;
                let mut q = aim;
                q[0] = v.pivot[0];
                for (k, tan) in [(1, p.tan_half[0]), (2, p.tan_half[1])] {
                    let r = v.dist * tan * reach;
                    q[k] = aim[k].clamp(v.pivot[k] - r, v.pivot[k] + r);
                }
                q
            }
            _ => aim,
        }
    }

    /// `pivot` moved, where it has to be, so `victim` is inside KEEP of a frame of `zoom` at `dist` about it; as it
    /// is when the lens is not known.
    // Unverified: the frame is taken as square to the stage's plane (the yaw and pitch, at most MAX_YAW / MAX_PITCH,
    // shift it a little).
    fn keep_in(&self, pivot: [f64; 3], victim: [f64; 3], dist: f64, zoom: f64) -> [f64; 3] {
        let tan = self.path.tan_half;
        if tan[0] <= 0.0 || tan[1] <= 0.0 {
            return pivot;
        }
        let mut q = pivot;
        for (k, t) in [(1, tan[0]), (2, tan[1])] {
            let r = dist * zoom * t * KEEP;
            q[k] = q[k].clamp(victim[k] - r, victim[k] + r);
        }
        q
    }

    /// `frame` on the moment's path (`Director::moment`).
    fn moment_frame(&self, tick: f64) -> FreeCam {
        let p = &self.path;
        let key = p.ko_tick;
        let start = p.keys.first().map_or(key - 1.0, |k| k.tick).min(key - 1.0);
        let lead = smooth((tick - start) / (key - start));
        let now = self.sample(tick);
        let pair = now.hitter.map_or(now.victim, |h| lerp(h, now.victim, 0.5));
        let pull = smooth((tick - key - MOMENT_HOLD) / MOMENT_PULL);
        let aim = match now.hitter {
            Some(h) => lerp(pair, h, pull),
            None => pair,
        };
        let zoom = 1.0 + (MOMENT_ZOOM - 1.0) * lead;
        let zoom = zoom + (MOMENT_PULL_ZOOM - zoom) * pull;
        let dist = now.view.map_or(p.game_dist, |v| v.dist);
        FreeCam::held_at(self.within(aim, now.view, zoom), dist, 0.0, 0.0, zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's lens: 9000 cm out, about 0.23 / 0.13 of its distance to its frame's side / top.
    const TAN: [f64; 2] = [0.23, 0.13];

    fn key(tick: f64, hitter: Option<[f64; 3]>, x: f64, view: bool) -> DirectorKey {
        // (the game's view drifts after the victim, slower)
        let v = GameView { pivot: [0.0, x * 4.0, 300.0], dist: 9000.0 };
        DirectorKey { tick, hitter, victim: [0.0, 100.0 + x * 20.0, 300.0 + x * 5.0], view: view.then_some(v) }
    }

    fn path(with_hitter: bool, with_view: bool) -> DirectorPath {
        let keys = (0..=250)
            .map(|i| {
                let t = f64::from(i) * 2.0;
                key(t, with_hitter.then_some([0.0, t * 15.0, 280.0]), t, with_view)
            })
            .collect();
        DirectorPath { keys, ko_tick: 400.0, blast: [0.0, 8100.0, 2300.0], game_dist: 9000.0, tan_half: TAN }
    }

    fn pivot(c: &FreeCam) -> [f64; 3] {
        c.held_pivot().unwrap().0
    }

    fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
    }

    #[test]
    fn frames_are_continuous() {
        for (hitter, view) in [(true, true), (false, true), (true, false)] {
            let d = Director::new(path(hitter, view));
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
    fn the_frame_stays_within_the_game_frame_once_the_burst_is_over() {
        let d = Director::new(path(true, true));
        let mut t = 400.0 + PULL_AFTER + PULL;
        while t < 600.0 {
            let c = d.frame(t);
            let v = d.sample(t).view.unwrap();
            let reach = 1.0 - c.zoom + MARGIN * c.zoom;
            let p = pivot(&c);
            assert!((p[1] - v.pivot[1]).abs() <= v.dist * TAN[0] * reach + 1e-6, "out of the frame at {t}");
            assert!((p[2] - v.pivot[2]).abs() <= v.dist * TAN[1] * reach + 1e-6, "out of the frame at {t}");
            t += 0.5;
        }
    }

    /// The test path's game view lags the victim (it drifts at a fifth of the victim's speed): the victim is still in
    /// the director's frame every tick up to the end of the burst.
    #[test]
    fn the_victim_stays_in_the_frame_when_the_game_camera_lags() {
        let d = Director::new(path(true, true));
        let mut t = -20.0;
        while t <= 400.0 + PULL_AFTER {
            let c = d.frame(t);
            let v = d.sample(t.min(400.0)).victim;
            let p = pivot(&c);
            let dist = d.sample(t).view.unwrap().dist;
            for (k, tan) in [(1, TAN[0]), (2, TAN[1])] {
                assert!((v[k] - p[k]).abs() <= dist * c.zoom * tan * KEEP + 1e-6, "victim out of the frame at {t}");
            }
            t += 0.5;
        }
        // (the game's view at the ring-out is far behind: without the keep the victim would be out)
        let g = d.sample(400.0).view.unwrap();
        assert!((d.sample(400.0).victim[1] - g.pivot[1]).abs() > g.dist * TAN[0]);
    }

    #[test]
    fn without_a_view_the_aim_holds_after_the_ring_out() {
        let d = Director::new(path(true, false));
        let at = pivot(&d.frame(400.0));
        for t in [401.5, 415.0, 430.0] {
            assert_eq!(pivot(&d.frame(t)), at);
        }
        assert_eq!(at, d.path().keys[200].victim);
        // (then the pull back to the hitter, zoomed out to PULL_ZOOM)
        let late = d.frame(480.0);
        assert_eq!(pivot(&late), d.path().keys[240].hitter.unwrap());
        assert!((late.zoom - PULL_ZOOM).abs() < 1e-9);
    }

    #[test]
    fn zoom_and_yaw_stay_in_bounds() {
        let d = Director::new(path(true, true));
        assert!((d.frame(-50.0).zoom - 1.0).abs() < 1e-12);
        let mut t = -50.0;
        while t < 700.0 {
            let c = d.frame(t);
            assert!((END_ZOOM - 1e-9..=1.0 + 1e-9).contains(&c.zoom));
            assert!(t < 430.0 || c.zoom >= END_ZOOM - 1e-9);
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
            keys: vec![DirectorKey { tick: 10.0, hitter: None, victim: [0.0, 400.0, 0.0], view: None }],
            ko_tick: 20.0,
            blast,
            game_dist: 5000.0,
            tan_half: TAN,
        };
        let d = Director::new(one);
        assert_eq!(pivot(&d.frame(-50.0)), [0.0, 400.0, 0.0]);
        assert_eq!(pivot(&d.frame(25.0)), [0.0, 400.0, 0.0]);
        assert_eq!(pivot(&d.frame(200.0)), [0.0, 400.0, 0.0]);
        let none = Director::new(DirectorPath { keys: vec![], ko_tick: 20.0, blast, game_dist: 5000.0, tan_half: TAN });
        assert_eq!(pivot(&none.frame(0.0)), blast);
    }

    #[test]
    fn a_moment_frames_the_pair_gently_within_the_game_frame() {
        for view in [true, false] {
            let d = Director::moment(path(true, view));
            let mut t = -20.0;
            while t < 600.0 {
                let (a, b) = (d.frame(t), d.frame(t + 0.01));
                assert!(gap(pivot(&a), pivot(&b)) < 5.0, "pivot jumps at {t}");
                assert!((a.zoom - b.zoom).abs() < 1e-3, "zoom jumps at {t}");
                assert!((MOMENT_ZOOM - 1e-9..=1.0 + 1e-9).contains(&a.zoom));
                assert_eq!((a.yaw, a.pitch), (0.0, 0.0));
                if view {
                    let v = d.sample(t).view.unwrap();
                    let reach = 1.0 - a.zoom + MARGIN * a.zoom;
                    let q = pivot(&a);
                    assert!((q[1] - v.pivot[1]).abs() <= v.dist * TAN[0] * reach + 1e-6, "out of the frame at {t}");
                }
                t += 0.5;
            }
            assert!((d.frame(400.0).zoom - MOMENT_ZOOM).abs() < 1e-9);
            assert!((d.frame(600.0).zoom - MOMENT_PULL_ZOOM).abs() < 1e-9);
        }
        // (no frame limit: the aim is the pair's midpoint up to the last hit's hold)
        let d = Director::moment(path(true, false));
        let k = &d.path().keys[100];
        assert_eq!(pivot(&d.frame(200.0)), lerp(k.hitter.unwrap(), k.victim, 0.5));
    }

    #[test]
    fn the_pair_midpoint_leads_in_and_the_same_tick_gives_the_same_frame() {
        let d = Director::new(path(true, false));
        let c = d.frame(0.0);
        let k = &d.path().keys[0];
        assert_eq!(pivot(&c), lerp(k.hitter.unwrap(), k.victim, 0.5));
        assert_eq!(d.frame(123.4), d.frame(123.4));
        assert_eq!(d.frame(123.4), d.clone().frame(123.4));
    }
}
