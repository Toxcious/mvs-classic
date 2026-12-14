//! (the port's own, dev) `--film <file>`: a match filmed along a camera path, a picture an output frame.
//!
//! The file is JSON. `start` is the match tick the first output frame shows, `frames` how many are written (as
//! `<out>/film-<n>.png`, 60 a second). `rate` is the match's ticks an output frame, as `[frame, rate]` keys with
//! straight lines between them (1 where there are none; under 1 is slow motion, drawn between two ticks; 0 holds the
//! match while the camera moves on). `cam` is the camera's keys, each `at` an output frame:
//!
//! - `yaw`, `pitch` (degrees) and `zoom` (a factor of the distance) are the free camera's orbit about its pivot
//!   (`mvs_view::free_cam`); zoom moves between keys by its ratio, so a pull-out looks even;
//! - `right` and `up` move the pivot, cm on the stage;
//! - `hold` is how far the pivot is from the game's (0) to the one the game had at the first frame that asked for a
//!   hold (1): the camera stays on a place while the game's moves on;
//! - `hud` shows or hides the HUD from that key on (a run with the UI loaded);
//! - `ease` is how the move reaches this key: `linear`, `in`, `out` or `inout` (the default).
//!
//! A value a key leaves out is the key's before it (the game's view at the first). The run steps one tick a frame
//! to `start`, films, and ends.
//!
//! `cards` are pictures standing in the stage (`mvs_render::card`: a title behind the fighters). Each has an
//! `image` (a PNG, its path from the film file's folder), its centre `at` (world cm: x toward the camera, y to the
//! picture's left, z up) and its `width` (cm; its height follows the picture's), a `gain` (its brightness, 1 the
//! picture's own; over 1 it blooms) and two lists of `[frame, value]` keys with straight lines between them:
//! `show` is how much of it shows (0..1; 0 before the first key's frame) and `wipe` how far it is uncovered from
//! its left edge (0..1; 1 with no keys), `soft` the wipe's edge as a share of the width.

use mvs_view::camera::Pov;
use mvs_view::free_cam::{FreeCam, pivot_of};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// How a move reaches its key.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Ease {
    Linear,
    In,
    Out,
    #[default]
    InOut,
}

impl Ease {
    fn at(self, t: f64) -> f64 {
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFile {
    at: f64,
    yaw: Option<f64>,
    pitch: Option<f64>,
    zoom: Option<f64>,
    right: Option<f64>,
    up: Option<f64>,
    hold: Option<f64>,
    hud: Option<bool>,
    ease: Option<Ease>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilmFile {
    start: u32,
    frames: u32,
    #[serde(default)]
    rate: Vec<[f64; 2]>,
    #[serde(default)]
    cam: Vec<KeyFile>,
    #[serde(default)]
    cards: Vec<CardFile>,
}

fn one() -> f32 {
    1.0
}

/// A picture standing in the stage.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CardFile {
    pub image: PathBuf,
    pub at: [f64; 3],
    pub width: f64,
    #[serde(default = "one")]
    pub gain: f32,
    #[serde(default)]
    pub show: Vec<[f64; 2]>,
    #[serde(default)]
    pub wipe: Vec<[f64; 2]>,
    #[serde(default)]
    pub soft: f32,
}

/// The value of the `[frame, value]` keys at output frame `n`, straight lines between them; `none` with no keys.
fn keyed(keys: &[[f64; 2]], n: f64, none: f64) -> f64 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return none };
    if n <= first[0] {
        return first[1];
    }
    for w in keys.windows(2) {
        if n <= w[1][0] {
            let t = (n - w[0][0]) / (w[1][0] - w[0][0]).max(1e-9);
            return w[0][1] + (w[1][1] - w[0][1]) * t;
        }
    }
    last[1]
}

impl CardFile {
    /// How much of the card shows at output frame `n` and how far its wipe has come.
    pub fn at_frame(&self, n: u32) -> (f32, f32) {
        let n = f64::from(n);
        let before = self.show.first().is_some_and(|k| n < k[0]);
        let show = if before { 0.0 } else { keyed(&self.show, n, 1.0) };
        (show.clamp(0.0, 1.0) as f32, keyed(&self.wipe, n, 1.0).clamp(0.0, 1.0) as f32)
    }
}

/// A camera key with every value set.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    at: f64,
    yaw: f64,
    pitch: f64,
    zoom: f64,
    right: f64,
    up: f64,
    hold: f64,
    hud: bool,
    ease: Ease,
}

/// The camera of one output frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub yaw: f64,
    pub pitch: f64,
    pub zoom: f64,
    pub right: f64,
    pub up: f64,
    pub hold: f64,
    pub hud: bool,
}

/// A film: its path and how far the run has come along it.
#[derive(Clone, Debug)]
pub struct Film {
    start: u32,
    frames: u32,
    rate: Vec<[f64; 2]>,
    keys: Vec<Key>,
    /// The output frame drawn next.
    frame: u32,
    /// The match time the last output frame showed, ticks.
    time: f64,
    /// The pivot and distance the game's view had at the first frame that asked for a hold.
    held: Option<([f64; 3], f64)>,
    /// The pictures standing in the stage, their images' paths whole.
    pub cards: Vec<CardFile>,
    /// Each card's picture in the renderer and its size, once loaded.
    pub loaded: Vec<(usize, [u32; 2])>,
}

impl Film {
    /// The film of the file at `path`.
    pub fn read(path: &Path) -> Result<Film, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut film = Film::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = path.parent().unwrap_or(Path::new("."));
        for c in &mut film.cards {
            c.image = dir.join(&c.image);
        }
        Ok(film)
    }

    fn parse(text: &str) -> Result<Film, String> {
        let file: FilmFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.frames == 0 {
            return Err("frames is 0".to_owned());
        }
        if file.rate.iter().any(|r| r[1] < 0.0) {
            return Err("a rate under 0".to_owned());
        }
        let mut rate = file.rate;
        rate.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut cam = file.cam;
        cam.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut last = Key {
            at: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            zoom: 1.0,
            right: 0.0,
            up: 0.0,
            hold: 0.0,
            hud: true,
            ease: Ease::InOut,
        };
        let mut keys = Vec::with_capacity(cam.len());
        for k in cam {
            let zoom = k.zoom.unwrap_or(last.zoom);
            if zoom <= 0.0 {
                return Err(format!("the key at {}: zoom {zoom}", k.at));
            }
            last = Key {
                at: k.at,
                yaw: k.yaw.unwrap_or(last.yaw),
                pitch: k.pitch.unwrap_or(last.pitch),
                zoom,
                right: k.right.unwrap_or(last.right),
                up: k.up.unwrap_or(last.up),
                hold: k.hold.unwrap_or(last.hold).clamp(0.0, 1.0),
                hud: k.hud.unwrap_or(last.hud),
                ease: k.ease.unwrap_or_default(),
            };
            keys.push(last);
        }
        Ok(Film {
            start: file.start,
            frames: file.frames,
            rate,
            keys,
            frame: 0,
            time: f64::from(file.start),
            held: None,
            cards: file.cards,
            loaded: Vec::new(),
        })
    }

    /// The output frame the run draws now, where `tick` (the match's) has reached the film and it is not over.
    pub fn frame(&self, tick: i32) -> Option<u32> {
        let reached = self.frame > 0 || i64::from(tick) >= i64::from(self.start);
        (reached && self.frame < self.frames).then_some(self.frame)
    }

    /// Every frame is written.
    pub fn done(&self) -> bool {
        self.frame >= self.frames
    }

    /// The match's ticks output frame `n` moves on from the one before it.
    fn rate(&self, n: f64) -> f64 {
        let Some(first) = self.rate.first() else { return 1.0 };
        if n <= first[0] {
            return first[1];
        }
        for w in self.rate.windows(2) {
            if n <= w[1][0] {
                let t = (n - w[0][0]) / (w[1][0] - w[0][0]).max(1e-9);
                return w[0][1] + (w[1][1] - w[0][1]) * t;
            }
        }
        self.rate.last().map_or(1.0, |r| r[1])
    }

    /// The match time the next output frame shows (ticks) and the ticks it moves on by: called once a frame from
    /// the second output frame on (the first shows `start`).
    pub fn advance(&mut self) -> (f64, f64) {
        let rate = self.rate(f64::from(self.frame));
        self.time += rate;
        (self.time, rate)
    }

    /// The camera of output frame `n`.
    pub fn shot(&self, n: u32) -> Shot {
        let n = f64::from(n);
        let of = |k: &Key| Shot {
            yaw: k.yaw,
            pitch: k.pitch,
            zoom: k.zoom,
            right: k.right,
            up: k.up,
            hold: k.hold,
            hud: k.hud,
        };
        let Some(first) = self.keys.first() else {
            return Shot { yaw: 0.0, pitch: 0.0, zoom: 1.0, right: 0.0, up: 0.0, hold: 0.0, hud: true };
        };
        if n <= first.at {
            return of(first);
        }
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if n < b.at {
                let t = b.ease.at((n - a.at) / (b.at - a.at).max(1e-9));
                let mix = |x: f64, y: f64| x + (y - x) * t;
                return Shot {
                    yaw: mix(a.yaw, b.yaw),
                    pitch: mix(a.pitch, b.pitch),
                    zoom: a.zoom * (b.zoom / a.zoom).powf(t),
                    right: mix(a.right, b.right),
                    up: mix(a.up, b.up),
                    hold: mix(a.hold, b.hold),
                    hud: a.hud,
                };
            }
        }
        self.keys.last().map_or_else(|| of(first), of)
    }

    /// The free camera of output frame `n` over the game's `pov` (the rig's of the last frame).
    pub fn camera(&mut self, n: u32, pov: &Pov) -> FreeCam {
        let s = self.shot(n);
        if s.hold > 0.0 && self.held.is_none() {
            self.held = Some(pivot_of(pov));
        }
        let mut cam = match self.held {
            Some((pivot, dist)) if s.hold > 0.0 => FreeCam::held_toward(pivot, dist, s.hold, s.yaw, s.pitch, s.zoom),
            _ => FreeCam::new(s.yaw, s.pitch, s.zoom),
        };
        cam.pan = [0, 1, 2].map(|k| pov.right[k] * s.right + if k == 2 { s.up } else { 0.0 });
        cam
    }

    /// The picture of the frame just drawn is written: the next output frame is the film's.
    pub fn wrote(&mut self) -> u32 {
        self.frame += 1;
        self.frame - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &str = r#"{
        "start": 100, "frames": 40,
        "rate": [[0, 0.25], [20, 0.25], [30, 1]],
        "cam": [{"at": 0, "zoom": 0.1, "hud": false, "ease": "linear"}, {"at": 20, "zoom": 1, "ease": "linear"}]
    }"#;

    #[test]
    fn the_film_starts_at_its_tick_and_ends_after_its_frames() {
        let mut f = Film::parse(FILM).unwrap();
        assert_eq!(f.frame(99), None);
        assert_eq!(f.frame(100), Some(0));
        for n in 0..40 {
            assert_eq!(f.wrote(), n);
        }
        assert!(f.done());
        assert_eq!(f.frame(200), None);
    }

    #[test]
    fn a_card_is_hidden_before_its_first_key_and_moves_between_keys() {
        let text = r#"{"start": 0, "frames": 10, "cards": [
            {"image": "a.png", "at": [0, 0, 0], "width": 100, "show": [[2, 0], [4, 1]], "wipe": [[0, 0], [10, 1]]}
        ]}"#;
        let f = Film::parse(text).unwrap();
        let c = &f.cards[0];
        assert_eq!(c.at_frame(1), (0.0, 0.1));
        assert_eq!(c.at_frame(3), (0.5, 0.3));
        assert_eq!(c.at_frame(9).0, 1.0);
        assert_eq!(c.gain, 1.0);
    }

    #[test]
    fn slow_motion_moves_the_match_by_its_rate() {
        let mut f = Film::parse(FILM).unwrap();
        f.wrote();
        let (time, rate) = f.advance();
        assert!((rate - 0.25).abs() < 1e-12 && (time - 100.25).abs() < 1e-12);
    }

    #[test]
    fn zoom_moves_by_its_ratio_and_a_left_out_value_is_the_last_keys() {
        let f = Film::parse(FILM).unwrap();
        let s = f.shot(10);
        assert!((s.zoom - 0.1f64.sqrt()).abs() < 1e-9, "{}", s.zoom);
        assert!(!s.hud && !f.shot(39).hud);
        assert!((f.shot(39).zoom - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_wrong_file_is_refused() {
        assert!(Film::parse(r#"{"start": 0, "frames": 0}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "cam": [{"at": 0, "zoom": 0}]}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "speed": 2}"#).is_err());
    }
}
