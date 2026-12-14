//! (the port's own, dev) `--film <file>`: a match filmed along a camera path, a picture an output frame.
//!
//! The file is JSON. `start` is the match tick the first output frame shows, `frames` how many are written (as
//! `<out>/film-<n>.png`, 60 a second). `rate` is the match's ticks an output frame, as `[frame, rate]` keys with
//! straight lines between them (1 where there are none; under 1 is slow motion, drawn between two ticks; 0 holds the
//! match while the camera moves on). `cam` is the camera's keys, each `at` an output frame:
//!
//! - `yaw`, `pitch` (degrees) and `zoom` (a factor of the distance) are the free camera's orbit about its pivot
//!   (`mvs_view::free_cam`); zoom moves between keys by its ratio, so a pull-out looks even;
//! - `dist` is the distance from the pivot before `zoom`, cm, in place of the game's (0: the game's again), so a
//!   shot keeps its framing while the game's camera pulls in and out;
//! - `lens` is the lens's length as a factor of the game's (2: half as wide a field, a long lens; 0.5: a wide one);
//!   `roll` turns the picture about the lens, degrees;
//! - `right` and `up` move the pivot, cm on the stage;
//! - `hold` is how far the pivot is from the game's (0) to the one the game had at the first frame that asked for a
//!   hold (1): the camera stays on a place while the game's moves on;
//! - `follow` puts the pivot on a fighter: a player's number (0 the first), `"all"` (the middle of every player) or
//!   `"game"` (the game's pivot again). `track` is how far the pivot is from the game's (0) to that fighter (1), and
//!   `smooth` the seconds the pivot takes to catch up with it (0: none), so the camera trails a fast move. The
//!   fighter's place is its feet: `up` raises the pivot to its chest;
//! - `shake` is the degrees the view wanders by and `shake_hz` how often (a hand-held 0.3 at 1.2; a hit's 1 at 14,
//!   keyed down to 0 over a few frames);
//! - `aperture` is the depth of field: the degrees the lens swings about the pivot between a blurred frame's
//!   pictures (`blur` below; nothing without it), so what is at the pivot's depth stays sharp and the rest softens
//!   with its distance from it (0.15 a soft background, 0.5 a strong one; `blur` 16 or more keeps it smooth);
//! - `vignette` is how far the picture darkens to its corners (the game's 0.4; 0 not at all), `bloom` the glow of
//!   bright things as a factor of the stage's, `exposure` the scene's brightness before the tone curve (2 a stop
//!   brighter: a flash keyed up and down over a few frames) and `fade` the fade to black (0 none, 1 black);
//! - `hud` shows or hides the HUD from that key on (a run with the UI loaded);
//! - `ease` is how the move reaches this key: `linear`, `in`, `out`, `inout` (the default) or `smooth` (one curve
//!   through this key and its neighbours, with no stop at the key).
//!
//! A value a key leaves out is the key's before it (the game's view at the first). The run steps one tick a frame
//! to `start`, films, and ends.
//!
//! `--film-preview <file>` (a replay's run, `--play-replay`; `--foreground --sound` to see and hear it) plays the
//! film in the window at 60 frames a second instead of writing it, over and over: at its end the file is read again
//! and the replay goes back to its start, so a change saved to the file shows on the next pass. A preview draws no
//! blur and no depth of field (one picture a frame).
//!
//! `blur` is motion blur: each picture is the average of that many drawn a part of a frame apart (8 is smooth, 16
//! for a fast move; the film takes that many times as long to shoot), over the `shutter`'s share of the frame (0.5
//! without it: a film camera's half-open shutter; 1 smears most). The match and the camera both move between them,
//! so a fast fighter and a fast pan both blur, and slow motion blurs less, as it would. Each of the pictures also
//! sits a part of a pixel off the others, so their average has smooth edges where nothing moves.
//!
//! `studio` (red, green and blue, 0 to 1) films the fighters without the stage: the stage, its fog and its weather
//! are not drawn and that colour stands in their place (the scene's own colour, before the tone curve and the bloom,
//! so the picture's is near it, not it; `[0, 0.6, 0]` for a green screen, `[0, 0, 0]` for black). The match is the
//! same one: its floor and platforms are there, unseen, and the stage's lights still light the fighters.
//!
//! `lights` relights the clip: `stage` and `sky` are factors of the stage's own lights and of its sky light (1
//! without them; 0 turns them off), and `add` lists lamps of the film's own, each a light from far away with no
//! shadow, placed from the camera so it keeps its side as the camera moves: `yaw` degrees to the camera's right (0
//! the lamp at the lens, 90 from the right, 180 from behind the subject: a rim light) and `pitch` degrees up, its
//! `color` (red, green, blue, 0 to 1; white without it) and its `power` (1 without it; a stage's sun is 3 to 10).
//!
//! `stage_fx` false leaves out the stage's own effects (its mist, leaves and the like) where the stage is drawn: a
//! title standing in the stage is drawn under them, and a drift of mist would cross it.
//!
//! `cards_over` true draws the cards over the stage's translucent scenery (a sky's painted clouds, glass), which
//! otherwise crosses them whatever its distance; the effects are still drawn over the cards.
//!
//! `hide` lists the players not drawn (their numbers, 0 the first): a fighter alone in its shot, its opponent still
//! there to be hit. A hidden fighter's effects are drawn.
//!
//! `cards` are pictures standing in the stage (`mvs_render::card`: a title behind the fighters). Each has an
//! `image` (a PNG, its path from the film file's folder), its centre `at` (world cm: x toward the camera, y to the
//! picture's left, z up) and its `width` (cm; its height follows the picture's), a `gain` (its brightness, 1 the
//! picture's own; over 1 it blooms) and two lists of `[frame, value]` keys with straight lines between them:
//! `show` is how much of it shows (0..1; 0 before the first key's frame) and `wipe` how far it is uncovered from
//! its left edge (0..1; 1 with no keys), `soft` the wipe's edge as a share of the width. A card moves by more keys of
//! that kind: `scale` (a factor of its size: a title that grows a little as it stands), `slide` (`[frame, x, y, z]`,
//! cm added to `at`), `turn` and `tilt` (degrees about its upright and about its width: a title that swings in).
//! `face` true keeps it square to the lens however the camera stands. `follow` (a player's number) makes `at` a
//! place from that fighter's feet, so the card travels with it, and `level` then holds it at one height (cm) while
//! the fighter jumps: with `tilt` 90 a soft dark disc is its shadow on a studio's floor, a wide pale one the floor. `screen` true fixes it to the picture
//! instead of the stage, under the same bloom, grade and blur as the match: `at` is then its centre on the picture
//! (`[x, y]`, 0 the middle, -1 and 1 the left and right or bottom and top edges), `width` its share of the picture's
//! width and `slide` in those units.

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
    Smooth,
}

impl Ease {
    fn at(self, t: f64) -> f64 {
        match self {
            Ease::Linear | Ease::Smooth => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// What the pivot is put on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Follow {
    /// The game's pivot.
    #[default]
    Game,
    /// A player, by its place among the match's players.
    Player(usize),
    /// The middle of every player.
    All,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FollowFile {
    Player(usize),
    Name(String),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFile {
    at: f64,
    yaw: Option<f64>,
    pitch: Option<f64>,
    zoom: Option<f64>,
    dist: Option<f64>,
    lens: Option<f64>,
    roll: Option<f64>,
    right: Option<f64>,
    up: Option<f64>,
    hold: Option<f64>,
    follow: Option<FollowFile>,
    track: Option<f64>,
    smooth: Option<f64>,
    shake: Option<f64>,
    shake_hz: Option<f64>,
    vignette: Option<f64>,
    bloom: Option<f64>,
    exposure: Option<f64>,
    fade: Option<f64>,
    aperture: Option<f64>,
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
    studio: Option<[f32; 3]>,
    lights: Option<LightsFile>,
    stage_fx: Option<bool>,
    #[serde(default)]
    cards_over: bool,
    #[serde(default)]
    hide: Vec<usize>,
    blur: Option<u32>,
    shutter: Option<f64>,
}

fn one() -> f32 {
    1.0
}

/// A film's lights.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LightsFile {
    #[serde(default = "one")]
    stage: f32,
    #[serde(default = "one")]
    sky: f32,
    #[serde(default)]
    add: Vec<LampFile>,
}

/// A lamp of a film's own.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct LampFile {
    #[serde(default)]
    yaw: f64,
    #[serde(default)]
    pitch: f64,
    color: Option<[f32; 3]>,
    #[serde(default = "one")]
    power: f32,
}

impl LightsFile {
    /// The lights as the renderer takes them, the lamps placed from `lens`.
    pub fn rig(&self, lens: &Lens) -> mvs_render::scene::Rig {
        let lamps = self
            .add
            .iter()
            .map(|l| {
                let (y, p) = (l.yaw.to_radians(), l.pitch.to_radians());
                let toward = [0, 1, 2].map(|i| {
                    (-lens.front[i] * p.cos() * y.cos() + lens.right[i] * p.cos() * y.sin() + lens.up[i] * p.sin())
                        as f32
                });
                (toward, l.color.unwrap_or([1.0; 3]).map(|c| c * l.power))
            })
            .collect();
        mvs_render::scene::Rig { stage: self.stage, sky: self.sky, lamps }
    }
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
    #[serde(default)]
    pub scale: Vec<[f64; 2]>,
    #[serde(default)]
    pub slide: Vec<[f64; 4]>,
    #[serde(default)]
    pub turn: Vec<[f64; 2]>,
    #[serde(default)]
    pub tilt: Vec<[f64; 2]>,
    #[serde(default)]
    pub face: bool,
    #[serde(default)]
    pub screen: bool,
    pub follow: Option<usize>,
    pub level: Option<f64>,
}

/// The lens a card is placed for: where it is, its axes (UE world) and the tangents of half its field, across and
/// up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub origin: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub front: [f64; 3],
    pub tan: [f64; 2],
}

/// How far in front of the lens a card fixed to the picture stands, cm.
const SCREEN_AT: f64 = 200.0;

/// `a` turned about the unit axis `k` by `deg` degrees.
fn turned(a: [f64; 3], k: [f64; 3], deg: f64) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let cross = [k[1] * a[2] - k[2] * a[1], k[2] * a[0] - k[0] * a[2], k[0] * a[1] - k[1] * a[0]];
    let dot = k[0] * a[0] + k[1] * a[1] + k[2] * a[2];
    [0, 1, 2].map(|i| a[i] * c + cross[i] * s + k[i] * dot * (1.0 - c))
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
    /// The card at output frame `n` for `lens`: its centre, and from it the vectors to the middle of its right
    /// edge and of its top edge. `aspect` is its picture's height over its width, `feet` where the fighter it
    /// follows stands.
    pub fn placed(&self, n: f64, aspect: f64, lens: &Lens, feet: Option<[f64; 3]>) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let slide = match (self.slide.first(), self.slide.last()) {
            (Some(first), Some(last)) => {
                let w = self.slide.windows(2).find(|w| n >= w[0][0] && n <= w[1][0]);
                let k = if n <= first[0] { *first } else { *last };
                match w {
                    Some(w) => {
                        let t = (n - w[0][0]) / (w[1][0] - w[0][0]).max(1e-9);
                        [1, 2, 3].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t)
                    }
                    None => [k[1], k[2], k[3]],
                }
            }
            _ => [0.0; 3],
        };
        let mut at = [0, 1, 2].map(|i| self.at[i] + slide[i]);
        if let Some(feet) = feet.filter(|_| !self.screen) {
            at = [at[0] + feet[0], at[1] + feet[1], at[2] + self.level.unwrap_or(feet[2])];
        }
        let half = self.width * 0.5 * keyed(&self.scale, n, 1.0);
        // (its width's and its height's directions and where it stands)
        let (mut u, mut v, center, half) = if self.screen {
            let d = SCREEN_AT;
            let c = [0, 1, 2].map(|i| {
                lens.origin[i]
                    + lens.front[i] * d
                    + lens.right[i] * at[0] * lens.tan[0] * d
                    + lens.up[i] * at[1] * lens.tan[1] * d
            });
            (lens.right, lens.up, c, half * 2.0 * lens.tan[0] * d)
        } else if self.face {
            (lens.right, lens.up, at, half)
        } else {
            ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], at, half)
        };
        let (turn, tilt) = (keyed(&self.turn, n, 0.0), keyed(&self.tilt, n, 0.0));
        if turn != 0.0 {
            u = turned(u, v, turn);
        }
        if tilt != 0.0 {
            v = turned(v, u, tilt);
        }
        (center, u.map(|x| x * half), v.map(|x| x * half * aspect))
    }

    /// How much of the card shows at output frame `n` and how far its wipe has come.
    pub fn at_frame(&self, n: f64) -> (f32, f32) {
        let before = self.show.first().is_some_and(|k| n < k[0]);
        let show = if before { 0.0 } else { keyed(&self.show, n, 1.0) };
        (show.clamp(0.0, 1.0) as f32, keyed(&self.wipe, n, 1.0).clamp(0.0, 1.0) as f32)
    }
}

/// The values a move takes between keys: the yaw, the pitch, the logarithms of the zoom and the lens, the distance
/// (0: the game's), the roll, the pivot's right and up, the hold, the track, the smoothing, the shake and its rate,
/// then the grade: the vignette, the bloom, the exposure and the fade; then the aperture.
const MOVED: usize = 18;
const ZOOM: usize = 2;
const LENS: usize = 3;
const TRACK: usize = 9;
const SHAKE_HZ: usize = 12;

/// The game's view: no turn, zoom and lens 1, the game's distance; a follow tracks whole, a shake is a hand's.
fn game_view() -> [f64; MOVED] {
    let mut v = [0.0; MOVED];
    v[TRACK] = 1.0;
    v[SHAKE_HZ] = 1.2;
    let g = mvs_render::Grade::default();
    v[13..17].copy_from_slice(&[g.vignette, g.bloom, g.exposure, g.fade].map(f64::from));
    v
}

/// A camera key with every value set.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    at: f64,
    v: [f64; MOVED],
    follow: Follow,
    hud: bool,
    ease: Ease,
}

/// The camera of one output frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub yaw: f64,
    pub pitch: f64,
    pub zoom: f64,
    pub lens: f64,
    /// The distance from the pivot before the zoom, cm; None: the game's.
    pub dist: Option<f64>,
    /// The share of the game's distance in it (a move between a key with a distance and one with the game's).
    pub dist_game: f64,
    pub roll: f64,
    pub right: f64,
    pub up: f64,
    pub hold: f64,
    pub follow: Follow,
    pub track: f64,
    pub smooth: f64,
    pub shake: f64,
    pub shake_hz: f64,
    pub grade: mvs_render::Grade,
    pub aperture: f64,
    pub hud: bool,
}

fn shot_of(v: &[f64; MOVED], follow: Follow, hud: bool) -> Shot {
    Shot {
        yaw: v[0],
        pitch: v[1],
        zoom: v[ZOOM].exp(),
        lens: v[LENS].exp(),
        dist: (v[4] > 0.0).then_some(v[4]),
        dist_game: 0.0,
        roll: v[5],
        right: v[6],
        up: v[7],
        hold: v[8].clamp(0.0, 1.0),
        follow,
        track: v[TRACK].clamp(0.0, 1.0),
        smooth: v[10].max(0.0),
        shake: v[11].max(0.0),
        shake_hz: v[SHAKE_HZ].max(0.0),
        grade: mvs_render::Grade {
            vignette: v[13].max(0.0) as f32,
            bloom: v[14].max(0.0) as f32,
            exposure: v[15].max(0.0) as f32,
            fade: v[16].clamp(0.0, 1.0) as f32,
        },
        aperture: v[17].max(0.0),
        hud,
    }
}

/// A curve through `p1` (t 0) and `p2` (t 1) that heads from `p0` and on to `p3` (Catmull-Rom).
fn curve(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

/// Smooth noise of `t` between -1 and 1, the same for the same `t` and `seed`.
fn noise(t: f64, seed: u64) -> f64 {
    let hash = |i: f64| {
        let mut x = (i as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (seed << 32 | 0x5bd1_e995);
        x ^= x >> 29;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 32;
        (x & 0xffff) as f64 / 32767.5 - 1.0
    };
    let i = t.floor();
    let f = t - i;
    let u = f * f * (3.0 - 2.0 * f);
    hash(i) * (1.0 - u) + hash(i + 1.0) * u
}

/// A film: its path and how far the run has come along it.
#[derive(Clone, Debug)]
pub struct Film {
    start: u32,
    frames: u32,
    rate: Vec<[f64; 2]>,
    keys: Vec<Key>,
    /// The file it was read from, and whether it is played in the window in a loop instead of written.
    path: PathBuf,
    pub preview: bool,
    /// A preview gone back to its start: the tick the replay is sought to, until the match is seen there.
    rewound: Option<u32>,
    /// When a preview's last frame was shown.
    paced: Option<std::time::Instant>,
    /// The output frame drawn next.
    frame: u32,
    /// The pictures an output frame is the average of, the share of a frame they are spread over, the one drawn
    /// next and the sum of those drawn (linear light, red, green and blue a pixel).
    blur: u32,
    shutter: f64,
    sub: u32,
    sum: Vec<f32>,
    /// The match time the last output frame showed, ticks.
    time: f64,
    /// The pivot and distance the game's view had at the first frame that asked for a hold.
    held: Option<([f64; 3], f64)>,
    /// The players' feet (UE cm) at the tick before the latest, at the latest, and that tick.
    feet: (Vec<[f64; 3]>, Vec<[f64; 3]>, i32),
    /// Where the followed pivot was at the last picture drawn (the smoothing's state) and that picture's time.
    trailed: Option<([f64; 3], f64)>,
    /// The studio's backdrop (linear red, green, blue), where the film is shot without the stage.
    pub studio: Option<[f32; 3]>,
    /// Its lights, where it does not take the stage's as they are.
    pub lights: Option<LightsFile>,
    /// Whether the stage's own effects are drawn.
    pub stage_fx: bool,
    /// Whether the cards are drawn over the stage's translucent scenery.
    pub cards_over: bool,
    /// The players not drawn, by their place among the match's players.
    pub hide: Vec<usize>,
    /// The size of the picture drawn, pixels (the run's, given before `camera`).
    pub picture: [u32; 2],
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
        film.path = path.to_path_buf();
        Ok(film)
    }

    /// The film of the file at `path` as a preview: played in the window, a picture a frame.
    pub fn read_preview(path: &Path) -> Result<Film, String> {
        let mut film = Film::read(path)?;
        film.preview = true;
        film.blur = 1;
        Ok(film)
    }

    /// A preview at its end: the file read again (the film as it was where the file no longer reads), and the tick
    /// the replay is to go back to. The film begins anew once the match is seen there.
    pub fn again(&mut self) -> u32 {
        let loaded = std::mem::take(&mut self.loaded);
        let cards = self.cards.iter().map(|c| c.image.clone()).collect::<Vec<_>>();
        match Film::read_preview(&self.path) {
            Ok(f) => *self = f,
            Err(e) => {
                eprintln!("mvs: film: {e}");
                (self.frame, self.sub, self.time) = (0, 0, f64::from(self.start));
                (self.held, self.trailed) = (None, None);
            }
        }
        // (the cards' pictures stay loaded while the file lists the same ones)
        if self.cards.iter().map(|c| &c.image).eq(cards.iter()) {
            self.loaded = loaded;
        }
        let to = self.start.saturating_sub(2);
        self.rewound = Some(to);
        to
    }

    /// A preview's frame is shown: waits out what is left of a sixtieth of a second since the last.
    pub fn pace(&mut self) {
        let frame = std::time::Duration::from_secs_f64(1.0 / 60.0);
        if let Some(left) = self.paced.and_then(|t| frame.checked_sub(t.elapsed())) {
            std::thread::sleep(left);
        }
        self.paced = Some(std::time::Instant::now());
    }

    fn parse(text: &str) -> Result<Film, String> {
        let file: FilmFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.frames == 0 {
            return Err("frames is 0".to_owned());
        }
        if file.blur == Some(0) || file.shutter.is_some_and(|s| !(0.0..=1.0).contains(&s)) {
            return Err("blur 0, or a shutter outside 0 to 1".to_owned());
        }
        if file.rate.iter().any(|r| r[1] < 0.0) {
            return Err("a rate under 0".to_owned());
        }
        let mut rate = file.rate;
        rate.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut cam = file.cam;
        cam.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut last = Key { at: 0.0, v: game_view(), follow: Follow::Game, hud: true, ease: Ease::InOut };
        let mut keys = Vec::with_capacity(cam.len());
        for k in cam {
            for (what, x) in [("zoom", k.zoom), ("lens", k.lens)] {
                if let Some(x) = x.filter(|x| *x <= 0.0) {
                    return Err(format!("the key at {}: {what} {x}", k.at));
                }
            }
            let follow = match k.follow {
                None => last.follow,
                Some(FollowFile::Player(p)) => Follow::Player(p),
                Some(FollowFile::Name(n)) => match n.as_str() {
                    "all" => Follow::All,
                    "game" => Follow::Game,
                    _ => return Err(format!("the key at {}: follow {n:?}", k.at)),
                },
            };
            let l = last.v;
            let v = [
                k.yaw.unwrap_or(l[0]),
                k.pitch.unwrap_or(l[1]),
                k.zoom.map_or(l[ZOOM], f64::ln),
                k.lens.map_or(l[LENS], f64::ln),
                k.dist.unwrap_or(l[4]),
                k.roll.unwrap_or(l[5]),
                k.right.unwrap_or(l[6]),
                k.up.unwrap_or(l[7]),
                k.hold.unwrap_or(l[8]),
                k.track.unwrap_or(l[TRACK]),
                k.smooth.unwrap_or(l[10]),
                k.shake.unwrap_or(l[11]),
                k.shake_hz.unwrap_or(l[SHAKE_HZ]),
                k.vignette.unwrap_or(l[13]),
                k.bloom.unwrap_or(l[14]),
                k.exposure.unwrap_or(l[15]),
                k.fade.unwrap_or(l[16]),
                k.aperture.unwrap_or(l[17]),
            ];
            last = Key { at: k.at, v, follow, hud: k.hud.unwrap_or(last.hud), ease: k.ease.unwrap_or_default() };
            keys.push(last);
        }
        Ok(Film {
            start: file.start,
            frames: file.frames,
            rate,
            keys,
            path: PathBuf::new(),
            preview: false,
            rewound: None,
            paced: None,
            frame: 0,
            blur: file.blur.unwrap_or(1),
            shutter: file.shutter.unwrap_or(0.5),
            sub: 0,
            sum: Vec::new(),
            time: f64::from(file.start),
            held: None,
            feet: (Vec::new(), Vec::new(), i32::MIN),
            trailed: None,
            studio: file.studio,
            lights: file.lights,
            stage_fx: file.stage_fx.unwrap_or(true),
            cards_over: file.cards_over,
            hide: file.hide,
            picture: [0; 2],
            cards: file.cards,
            loaded: Vec::new(),
        })
    }

    /// The output frame the run draws now, where `tick` (the match's) has reached the film and it is not over.
    pub fn frame(&self, tick: i32) -> Option<u32> {
        let reached = !self.first() || i64::from(tick) >= i64::from(self.start);
        (reached && self.frame < self.frames && self.rewound.is_none()).then_some(self.frame)
    }

    /// How many frames the film has.
    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Every frame is written.
    pub fn done(&self) -> bool {
        self.frame >= self.frames
    }

    /// No picture of the film is drawn yet.
    pub fn first(&self) -> bool {
        self.frame == 0 && self.sub == 0
    }

    /// The time of the picture drawn next, in output frames: its frame, and under a blur how far into the frame's
    /// open shutter it is.
    pub fn at(&self) -> f64 {
        f64::from(self.frame) + self.shutter * f64::from(self.sub) / f64::from(self.blur)
    }

    /// The match time the next picture shows (ticks) and the ticks it moves on by: called once a drawn frame from
    /// the film's second picture on (the first shows `start`).
    pub fn advance(&mut self) -> (f64, f64) {
        let rate = keyed(&self.rate, f64::from(self.frame), 1.0);
        // (a blur's pictures are the shutter's share of a frame apart; the first of a frame is the rest of the last
        // frame on from its last)
        let part = self.shutter / f64::from(self.blur);
        let step = rate * if self.sub == 0 { 1.0 - part * f64::from(self.blur - 1) } else { part };
        self.time += step;
        (self.time, step)
    }

    /// The camera of output frame `n` (a blur's pictures fall between two).
    pub fn shot(&self, n: f64) -> Shot {
        let Some(first) = self.keys.first() else { return shot_of(&game_view(), Follow::Game, true) };
        if n <= first.at {
            return shot_of(&first.v, first.follow, first.hud);
        }
        for (i, w) in self.keys.windows(2).enumerate() {
            let (a, b) = (&w[0], &w[1]);
            if n < b.at {
                let t = b.ease.at((n - a.at) / (b.at - a.at).max(1e-9));
                let before = if i > 0 { &self.keys[i - 1] } else { a };
                let after = self.keys.get(i + 2).unwrap_or(b);
                let mut v = [0.0; MOVED];
                for (k, x) in v.iter_mut().enumerate() {
                    *x = match b.ease {
                        Ease::Smooth => curve(before.v[k], a.v[k], b.v[k], after.v[k], t),
                        _ => a.v[k] + (b.v[k] - a.v[k]) * t,
                    };
                }
                // (a distance of 0 is the game's, which only the frame knows: the move is its share)
                let game = |k: &Key| if k.v[4] > 0.0 { 0.0 } else { 1.0 };
                if game(a) != game(b) {
                    v[4] = a.v[4].max(b.v[4]);
                }
                let mut shot = shot_of(&v, a.follow, a.hud);
                shot.dist_game = game(a) + (game(b) - game(a)) * t;
                return shot;
            }
        }
        let last = self.keys.last().unwrap_or(first);
        shot_of(&last.v, last.follow, last.hud)
    }

    /// The players' feet at the match's `tick` (UE cm), given every frame: a followed fighter is drawn where it is
    /// between the last two ticks.
    pub fn players_at(&mut self, tick: i32, feet: &[[f64; 3]]) {
        // (the match is back before the film's start: a frame after the seek lands it has stepped a tick on)
        if self.rewound.is_some_and(|to| i64::from(tick) < i64::from(self.start).max(i64::from(to) + 2)) {
            self.rewound = None;
        }
        if tick != self.feet.2 {
            let before = if self.feet.2 == i32::MIN { feet.to_vec() } else { std::mem::take(&mut self.feet.1) };
            self.feet = (before, feet.to_vec(), tick);
        }
    }

    /// Where the fighter `card` follows stands at `alpha` between the last two ticks; None for a card that follows
    /// none.
    pub fn card_feet(&self, card: &CardFile, alpha: f64) -> Option<[f64; 3]> {
        self.followed(Follow::Player(card.follow?), alpha)
    }

    /// The place `follow` names at `alpha` between the last two ticks.
    fn followed(&self, follow: Follow, alpha: f64) -> Option<[f64; 3]> {
        let (before, now, _) = &self.feet;
        let at = |p: usize| {
            let (a, b) = (before.get(p).or(now.get(p))?, now.get(p)?);
            Some([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * alpha))
        };
        match follow {
            Follow::Game => None,
            Follow::Player(p) => at(p),
            Follow::All => {
                let all: Vec<[f64; 3]> = (0..now.len()).filter_map(at).collect();
                (!all.is_empty()).then(|| [0, 1, 2].map(|k| all.iter().map(|p| p[k]).sum::<f64>() / all.len() as f64))
            }
        }
    }

    /// The free camera of the picture drawn next over the game's `pov` (the rig's of the last frame), the match
    /// drawn at `alpha` between its last two ticks.
    pub fn camera(&mut self, pov: &Pov, alpha: f64) -> FreeCam {
        let n = self.at();
        let s = self.shot(n);
        if s.hold > 0.0 && self.held.is_none() {
            self.held = Some(pivot_of(pov));
        }
        let target = self.followed(s.follow, alpha).map(|t| {
            // (the pivot trails its fighter: it closes the share of the gap a frame of the smoothing's time closes)
            let trailed = match self.trailed {
                Some((p, was)) if s.smooth > 0.0 && n > was && n - was < 1.5 => {
                    let share = 1.0 - (-(n - was) / (60.0 * s.smooth)).exp();
                    [0, 1, 2].map(|k| p[k] + (t[k] - p[k]) * share)
                }
                _ => t,
            };
            self.trailed = Some((trailed, n));
            trailed
        });
        let mut cam = match (target, self.held) {
            (Some(t), _) => FreeCam::held_toward(t, pivot_of(pov).1, s.track, s.yaw, s.pitch, s.zoom),
            (None, Some((pivot, dist))) if s.hold > 0.0 => {
                FreeCam::held_toward(pivot, dist, s.hold, s.yaw, s.pitch, s.zoom)
            }
            _ => FreeCam::new(s.yaw, s.pitch, s.zoom),
        };
        cam.dist = s.dist.map(|d| d + (pivot_of(pov).1 - d) * s.dist_game);
        cam.lens = s.lens;
        cam.roll = s.roll;
        cam.pan = [0, 1, 2].map(|k| pov.right[k] * s.right + if k == 2 { s.up } else { 0.0 });
        if self.blur > 1 && self.picture[0] > 0 && self.picture[1] > 0 {
            // (a blurred frame's pictures each sit a part of a pixel off, spread evenly over the pixel: their
            // average has smooth edges)
            let k = self.sub + 1;
            let radical = |mut i: u32, base: u32| {
                let (mut f, mut r) = (1.0, 0.0);
                while i > 0 {
                    f /= f64::from(base);
                    r += f * f64::from(i % base);
                    i /= base;
                }
                r
            };
            cam.shift = [
                (radical(k, 2) - 0.5) * 2.0 / f64::from(self.picture[0]),
                (radical(k, 3) - 0.5) * 2.0 / f64::from(self.picture[1]),
            ];
        }
        if s.aperture > 0.0 && self.blur > 1 {
            // (the lens at a point of its disc, the points an even spiral over a frame's pictures: an orbit about
            // the pivot leaves the pivot's depth where it is on the picture)
            let k = f64::from(self.sub);
            let r = ((k + 0.5) / f64::from(self.blur)).sqrt() * s.aperture;
            let turn = k * 2.399_963_229_728_653;
            cam.yaw += r * turn.cos();
            cam.pitch += r * turn.sin();
        }
        if s.shake > 0.0 {
            let t = n / 60.0 * s.shake_hz;
            cam.yaw += noise(t, 1) * s.shake;
            cam.pitch += noise(t, 2) * s.shake;
            cam.roll += noise(t, 3) * s.shake * 0.5;
        }
        cam
    }

    /// The picture just drawn (`px`: RGBA8, sRGB): the output frame it ends and that frame's picture, or None
    /// under a blur while the frame has pictures to come.
    pub fn drawn(&mut self, px: Vec<u8>) -> Option<(u32, Vec<u8>)> {
        if self.blur == 1 {
            self.frame += 1;
            return Some((self.frame - 1, px));
        }
        // (the average is of the light, not of the stored values: a bright streak stays bright)
        let lut: [f32; 256] = std::array::from_fn(|v| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        if self.sub == 0 {
            self.sum.clear();
            self.sum.resize(px.len() / 4 * 3, 0.0);
        }
        for (sum, p) in self.sum.as_chunks_mut::<3>().0.iter_mut().zip(px.as_chunks::<4>().0) {
            for k in 0..3 {
                sum[k] += lut[usize::from(p[k])];
            }
        }
        self.sub += 1;
        if self.sub < self.blur {
            return None;
        }
        self.sub = 0;
        self.frame += 1;
        let share = 1.0 / self.blur as f32;
        let mut out = px;
        for (sum, p) in self.sum.as_chunks::<3>().0.iter().zip(out.as_chunks_mut::<4>().0) {
            for k in 0..3 {
                let c = sum[k] * share;
                let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
                p[k] = (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
        Some((self.frame - 1, out))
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

    fn pov() -> Pov {
        Pov { pos: [9000.0, 0.0, 800.0], right: [0.0, -1.0, 0.0], up: [0.0, 0.0, 1.0], front: [-1.0, 0.0, 0.0] }
    }

    #[test]
    fn the_film_starts_at_its_tick_and_ends_after_its_frames() {
        let mut f = Film::parse(FILM).unwrap();
        assert_eq!(f.frame(99), None);
        assert_eq!(f.frame(100), Some(0));
        for n in 0..40 {
            assert_eq!(f.drawn(vec![0; 4]).map(|d| d.0), Some(n));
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
        assert_eq!(c.at_frame(1.0), (0.0, 0.1));
        assert_eq!(c.at_frame(3.0), (0.5, 0.3));
        assert_eq!(c.at_frame(9.0).0, 1.0);
        assert_eq!(c.gain, 1.0);
    }

    #[test]
    fn a_card_stands_in_the_stage_or_on_the_picture_and_moves_by_its_keys() {
        let text = r#"{"start": 0, "frames": 10, "cards": [
            {"image": "a.png", "at": [-500, 0, 700], "width": 1000, "scale": [[0, 1], [10, 2]],
             "slide": [[0, 0, 0, 0], [10, 0, 0, 100]], "turn": [[0, 90], [10, 90]]},
            {"image": "b.png", "at": [0.5, 0, 0], "width": 0.5, "screen": true}
        ]}"#;
        let f = Film::parse(text).unwrap();
        let lens = Lens {
            origin: [3000.0, 0.0, 500.0],
            right: [0.0, -1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            front: [-1.0, 0.0, 0.0],
            tan: [0.5, 0.25],
        };
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
        // (half way: half as large again, 50 cm up, its width turned a quarter about its upright)
        let (c, u, v) = f.cards[0].placed(5.0, 0.25, &lens, None);
        assert!(near(c, [-500.0, 0.0, 750.0]) && near(v, [0.0, 0.0, 187.5]), "{c:?} {v:?}");
        assert!(near(u, [-750.0, 0.0, 0.0]) || near(u, [750.0, 0.0, 0.0]), "{u:?}");
        // (on the picture: half the picture wide, its centre half way to the right edge, 200 cm before the lens)
        let (c, u, v) = f.cards[1].placed(0.0, 0.5, &lens, None);
        assert!(near(c, [2800.0, -50.0, 500.0]) && near(u, [0.0, -50.0, 0.0]) && near(v, [0.0, 0.0, 25.0]));
    }

    #[test]
    fn a_card_that_follows_a_fighter_stands_from_its_feet_at_its_level() {
        let text = r#"{"start": 0, "frames": 1, "cards": [
            {"image": "s.png", "at": [0, 0, 2], "width": 200, "follow": 1, "level": 300, "tilt": [[0, 90]]}
        ]}"#;
        let mut f = Film::parse(text).unwrap();
        f.players_at(1, &[[0.0; 3], [0.0, -400.0, 650.0]]);
        let lens = Lens { origin: [0.0; 3], right: [0.0; 3], up: [0.0; 3], front: [0.0; 3], tan: [1.0; 2] };
        let feet = f.card_feet(&f.cards[0], 1.0);
        let (c, u, v) = f.cards[0].placed(0.0, 1.0, &lens, feet);
        // (under the fighter, on the floor's height, lying flat)
        assert!((c[1] + 400.0).abs() < 1e-9 && (c[2] - 302.0).abs() < 1e-9 && v[2].abs() < 1e-9, "{c:?} {v:?}");
        assert!((u[1] + 100.0).abs() < 1e-9 && (v[0].abs() - 100.0).abs() < 1e-9, "{u:?} {v:?}");
    }

    #[test]
    fn slow_motion_moves_the_match_by_its_rate() {
        let mut f = Film::parse(FILM).unwrap();
        f.drawn(vec![0; 4]);
        let (time, rate) = f.advance();
        assert!((rate - 0.25).abs() < 1e-12 && (time - 100.25).abs() < 1e-12);
    }

    #[test]
    fn zoom_moves_by_its_ratio_and_a_left_out_value_is_the_last_keys() {
        let f = Film::parse(FILM).unwrap();
        let s = f.shot(10.0);
        assert!((s.zoom - 0.1f64.sqrt()).abs() < 1e-9, "{}", s.zoom);
        assert!(!s.hud && !f.shot(39.0).hud);
        assert!((f.shot(39.0).zoom - 1.0).abs() < 1e-12);
        assert_eq!((s.lens, s.dist, s.roll), (1.0, None, 0.0));
        assert_eq!(s.grade, mvs_render::Grade::default());
    }

    #[test]
    fn a_smooth_key_is_passed_without_a_stop() {
        let text = r#"{"start": 0, "frames": 30, "cam": [
            {"at": 0, "yaw": 0}, {"at": 10, "yaw": 10, "ease": "smooth"}, {"at": 20, "yaw": 20, "ease": "smooth"}
        ]}"#;
        let f = Film::parse(text).unwrap();
        // (it moves as fast just before the middle key as just after it)
        let step = |n: u32| f.shot(f64::from(n + 1)).yaw - f.shot(f64::from(n)).yaw;
        assert!((f.shot(10.0).yaw - 10.0).abs() < 1e-9);
        assert!((step(9) - step(10)).abs() < 0.2, "{} {}", step(9), step(10));
        assert!(step(9) > 0.8);
    }

    #[test]
    fn a_followed_fighter_is_the_pivot_between_its_last_two_ticks() {
        let text = r#"{"start": 0, "frames": 10, "cam": [{"at": 0, "follow": 1, "dist": 2000}]}"#;
        let mut f = Film::parse(text).unwrap();
        f.players_at(5, &[[0.0, 0.0, 0.0], [0.0, 100.0, 50.0]]);
        f.players_at(6, &[[0.0, 0.0, 0.0], [0.0, 300.0, 50.0]]);
        let p = f.camera(&pov(), 0.5).view(&pov());
        // (2000 cm out from the fighter's place half way between the ticks, along the game's heading)
        assert!((p.pos[0] - 2000.0).abs() < 1e-6 && (p.pos[1] - 200.0).abs() < 1e-6 && (p.pos[2] - 50.0).abs() < 1e-6);
    }

    #[test]
    fn a_move_from_a_fixed_distance_to_the_games_ends_at_the_games() {
        let text = r#"{"start": 0, "frames": 10, "cam": [
            {"at": 0, "dist": 1000, "ease": "linear"}, {"at": 10, "dist": 0, "ease": "linear"}
        ]}"#;
        let mut f = Film::parse(text).unwrap();
        // (the game's lens is 9000 from its pivot)
        let mut d = |n: u32| {
            while f.frame < n {
                f.drawn(vec![0; 4]);
            }
            f.camera(&pov(), 1.0).view(&pov()).pos[0]
        };
        assert!((d(0) - 1000.0).abs() < 1e-6);
        assert!((d(5) - 5000.0).abs() < 1e-6);
        assert!((d(10) - 9000.0).abs() < 1e-6);
    }

    #[test]
    fn a_smoothed_follow_trails_its_fighter() {
        let text = r#"{"start": 0, "frames": 10, "cam": [{"at": 0, "follow": 0, "smooth": 0.5}]}"#;
        let mut f = Film::parse(text).unwrap();
        f.players_at(1, &[[0.0, 0.0, 0.0]]);
        let at = f.camera(&pov(), 1.0).view(&pov()).pos[1];
        f.drawn(vec![0; 4]);
        f.players_at(2, &[[0.0, 600.0, 0.0]]);
        let next = f.camera(&pov(), 1.0).view(&pov()).pos[1];
        assert!(at.abs() < 1e-6 && next > 1.0 && next < 100.0, "{at} {next}");
    }

    #[test]
    fn a_blurred_frame_is_the_average_of_its_pictures_light_over_the_open_shutter() {
        let mut f = Film::parse(r#"{"start": 10, "frames": 2, "blur": 4, "shutter": 0.5}"#).unwrap();
        let mut times = vec![10.0];
        let mut out = Vec::new();
        for k in 0..8 {
            if k > 0 {
                times.push(f.advance().0);
            }
            // (one white picture among a frame's four)
            let v = if k % 4 == 0 { 255 } else { 0 };
            out.extend(f.drawn(vec![v, v, v, 255]));
        }
        assert!(f.done());
        // (four pictures an eighth of a tick apart, then the next frame a whole tick after the first)
        assert!((times[1] - 10.125).abs() < 1e-9 && (times[3] - 10.375).abs() < 1e-9 && (times[4] - 11.0).abs() < 1e-9);
        // (a quarter of white's light is sRGB 137)
        assert_eq!(out, vec![(0, vec![137, 137, 137, 255]), (1, vec![137, 137, 137, 255])]);
    }

    #[test]
    fn an_open_aperture_moves_the_lens_about_the_pivot_between_a_frames_pictures() {
        let text = r#"{"start": 0, "frames": 1, "blur": 4, "cam": [{"at": 0, "aperture": 1}]}"#;
        let mut f = Film::parse(text).unwrap();
        let (pivot, dist) = pivot_of(&pov());
        let mut lenses = Vec::new();
        for _ in 0..4 {
            let p = f.camera(&pov(), 1.0).view(&pov());
            // (the lens is as far from the pivot as the game's, and looks at it)
            let to = [0, 1, 2].map(|k| pivot[k] - p.pos[k]);
            let far = to.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!((far - dist).abs() < 1e-6);
            assert!((0..3).all(|k| (to[k] / far - p.front[k]).abs() < 1e-9));
            lenses.push(p.pos);
            f.drawn(vec![0; 4]);
        }
        assert!(lenses[0] != lenses[1] && lenses[1] != lenses[2]);
    }

    #[test]
    fn a_preview_gone_back_waits_for_the_match_at_its_start() {
        let mut f = Film::parse(r#"{"start": 100, "frames": 2}"#).unwrap();
        f.preview = true;
        f.drawn(Vec::new());
        f.drawn(Vec::new());
        assert!(f.done());
        // (its file is gone: the film as it was, from its start)
        assert_eq!(f.again(), 98);
        assert!(!f.done() && f.frame(101).is_none());
        f.players_at(99, &[]);
        assert_eq!((f.frame(99), f.frame(100)), (None, Some(0)));
    }

    #[test]
    fn a_wrong_file_is_refused() {
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "blur": 0}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 0}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "cam": [{"at": 0, "zoom": 0}]}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "cam": [{"at": 0, "follow": "nobody"}]}"#).is_err());
        assert!(Film::parse(r#"{"start": 0, "frames": 5, "speed": 2}"#).is_err());
    }
}
