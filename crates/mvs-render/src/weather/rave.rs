//! (the port's own) Rave, the hidden time of day: the stage turned into a club (`look/weather_rave.hlsl`). The
//! house lights go down, moving heads throw gobo beams through haze onto the stage and the fighters, front washes
//! key the fighters, laser fans sweep from the back corners and a mirror ball's specks wheel over everything, all on
//! a 124 BPM clock that is the match's ticks' (the same on every game and in a replay).
//!
//! The rig is a function of the weather's seed, its clock, the stage's frame and the tier (`rig`): every place,
//! width, speed and the order of the scenes and palettes is drawn from the seed, and nothing is evenly spaced or
//! repeats on a cycle. Each fixture is one placed shape of the look (a light volume over its screen bounds that
//! lights the G-buffer surface in its cone and adds its beam in the haze); the house is its one screen pass.

use mvs_data::stage::StageData;

use super::{Form, WeatherAt};
use crate::look::{Blend, LookFile, Placed, Shape};

const SHADER: &str = include_str!("../look/weather_rave.hlsl");
const SHADER_NAME: &str = "weather_rave.hlsl";

/// The look's shapes, in its file's order (`LookShape0..3`).
const HEAD: usize = 0;
const WASH: usize = 1;
const LASER: usize = 2;
const BALL: usize = 3;
const SHAPES: [(&str, Blend); 4] =
    [("Head", Blend::Add), ("Wash", Blend::Add), ("Laser", Blend::Add), ("Ball", Blend::Alpha)];

/// How much of the rig a frame draws: High everything; Low fewer fixtures, one sample per beam and half the specks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RaveTier {
    #[default]
    High,
    Low,
}

impl RaveTier {
    pub const ALL: [RaveTier; 2] = [RaveTier::High, RaveTier::Low];

    /// Its name (the preview tool's `--rave-tier`).
    pub fn name(self) -> &'static str {
        match self {
            RaveTier::High => "high",
            RaveTier::Low => "low",
        }
    }

    pub fn of_name(name: &str) -> Option<RaveTier> {
        RaveTier::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The fixtures of each kind it hangs: moving heads, those of them with a gobo, front washes, laser fans; then the
    /// rows of the ball's speck sphere and the steps a beam is sampled at.
    fn counts(self) -> Counts {
        match self {
            RaveTier::High => {
                Counts { heads: 6, gobos: 4, washes: 2, lasers: 2, rays: 7, speck_rows: 24.0, steps: 8.0 }
            }
            RaveTier::Low => Counts { heads: 4, gobos: 2, washes: 1, lasers: 1, rays: 5, speck_rows: 17.0, steps: 1.0 },
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Counts {
    heads: usize,
    gobos: usize,
    washes: usize,
    lasers: usize,
    rays: usize,
    speck_rows: f32,
    steps: f32,
}

/// A stage's frame for the rig (UE world, cm; the camera looks along -X, so the stage's back is -X and screen left
/// is +Y).
#[derive(Clone, Debug, PartialEq)]
pub struct StageFrame {
    /// The floor (the lowest start) and the rig's top: the fixtures hang below it.
    pub floor: f32,
    pub top: f32,
    /// The middle of the play span (UE Y) and its half width.
    pub mid: f32,
    pub half: f32,
    /// Whether a mirror ball hangs, and the places across (UE Y) it may hang clear of the platforms.
    pub ball: bool,
    pub ball_spots: Vec<f32>,
    /// Indoors: what the house's sky is (no sky is painted under a roof).
    pub indoor: bool,
    /// Where the stage's sky starts (cm along the view; past it with no G-buffer is sky).
    pub sky: f32,
}

/// A stage's own row: the rig's top above the floor (cm) where the default reads wrong, and whether a ball hangs.
#[derive(Clone, Copy, Debug)]
struct StageRow {
    top: Option<f32>,
    ball: bool,
}

const ROW: StageRow = StageRow { top: None, ball: true };

// Unverified: the indoor tops set by eye on the previews (no ceiling height is in the data): the rig hangs just under
// what the match's camera shows of the room's top.
/// Each stage's row (`crate::stage::stage_key`); a stage not named takes `ROW`.
const STAGE_ROWS: &[(&[&str], StageRow)] = &[
    // (the concert's sky has its own painted disco ball: the rig's stays away)
    (&["m009", "m009_small"], StageRow { ball: false, ..ROW }),
    (&["batcave"], StageRow { top: Some(1250.0), ..ROW }),
    (&["trainingroomlarge", "trainingroomsmall"], StageRow { top: Some(1300.0), ..ROW }),
    (&["scoobydoo", "m008"], StageRow { top: Some(1250.0), ..ROW }),
];

fn stage_row(key: &str) -> StageRow {
    STAGE_ROWS.iter().find(|(keys, _)| keys.contains(&key)).map_or(ROW, |(_, r)| *r)
}

// (the port's own) The span is the starts' spread (no narrower than the floor) and the top the highest platform plus a
// clearance, between a least and a most height over the floor, so the rig hangs inside the match camera's view.
// Unverified: set by eye on Sky Arena and Tree Fort.
/// The rig's height over the highest platform, and the least and most heights of its top over the floor (cm).
const TOP_OVER_PLATFORM: f32 = 520.0;
const TOP_RANGE: [f32; 2] = [1150.0, 1500.0];
/// The play span is the starts' spread times this, at least `SPAN_LEAST` (cm, half).
const SPAN_SCALE: f32 = 1.0;
const SPAN_LEAST: f32 = 900.0;
/// The span is at least this share of the floor's half width.
const FLOOR_SHARE: f32 = 0.85;
/// The ball's radius (cm) and its height in the frame (share of floor to top).
const BALL_RADIUS: f32 = 65.0;
const BALL_HEIGHT: f32 = 0.8;
/// The ball scene's pin spot's half angle (degrees).
const PIN_CONE: f32 = 2.0;

impl StageFrame {
    /// The frame of the stage `key` of `data` (indoors as its weather row says).
    #[allow(clippy::cast_possible_truncation)]
    pub fn of(key: &str, data: &StageData) -> StageFrame {
        let row = stage_row(key);
        let weather = super::stage(key);
        let starts: Vec<[f32; 2]> =
            data.spawns.iter().filter(|s| s.loc.len() >= 3).map(|s| [s.loc[1] as f32, s.loc[2] as f32]).collect();
        let (tl, br) = (&data.blast_box_corners.top_left, &data.blast_box_corners.bottom_right);
        let blast = (tl.len() >= 2 && br.len() >= 2).then(|| [tl[0] as f32, br[0] as f32, tl[1] as f32, br[1] as f32]);
        // (the starts are in the air above the floor: the floor's top where it lies a little below the lowest)
        let lowest = starts.iter().map(|s| s[1]).fold(f32::INFINITY, f32::min);
        let top = data.floor.top as f32;
        let floor = if !lowest.is_finite() || (lowest - 800.0..=lowest).contains(&top) { top } else { lowest };
        let (lo, hi) =
            starts.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), s| (lo.min(s[0]), hi.max(s[0])));
        let (mut mid, mut half) = if lo.is_finite() {
            ((lo + hi) / 2.0, ((hi - lo) / 2.0 * SPAN_SCALE).max(SPAN_LEAST))
        } else {
            let c = data.floor.center.get(1).copied().unwrap_or(0.0) as f32;
            (c, SPAN_LEAST * 1.5)
        };
        // (no narrower than the floor the fighters stand on, where the starts sit close together)
        if floor == top {
            half = half.max(data.floor.half_extent.get(1).copied().unwrap_or(0.0) as f32 * FLOOR_SHARE);
        }
        let platforms: Vec<[f32; 3]> = data
            .platforms
            .iter()
            .flatten()
            .filter(|p| p.center.len() >= 2 && p.half_extent.len() >= 2)
            .map(|p| {
                let (c, h) = (p.center[1] as f32, p.half_extent[1] as f32);
                [c - h, c + h, p.top as f32]
            })
            .collect();
        let highest = platforms.iter().map(|p| p[2]).fold(floor, f32::max);
        let mut top = match row.top {
            Some(t) => floor + t,
            None => (highest + TOP_OVER_PLATFORM).clamp(floor + TOP_RANGE[0], floor + TOP_RANGE[1]),
        };
        if let Some([left, right, btop, _]) = blast {
            // (inside the blast box, where the match's camera stays)
            top = top.min(btop);
            let (l, r) = (left.max(right), left.min(right));
            half = half.min((l - r) / 2.0 * 0.9);
            mid = mid.clamp(r + half, l - half);
        }
        // The ball hangs where no platform's top lies near its height across its place.
        let ball_z = floor + BALL_HEIGHT * (top - floor);
        let clear = |y: f32| {
            !platforms
                .iter()
                .any(|p| y > p[0] - BALL_RADIUS * 3.0 && y < p[1] + BALL_RADIUS * 3.0 && (p[2] - ball_z).abs() < 300.0)
        };
        let ball_spots: Vec<f32> =
            (0..13).map(|k| mid + half * 0.8 * (k as f32 / 6.0 - 1.0)).filter(|&y| clear(y)).collect();
        let ball = row.ball && !ball_spots.is_empty();
        StageFrame { floor, top, mid, half, ball, ball_spots, indoor: weather.indoor, sky: super::sun::sky_depth(key) }
    }
}

/// A fixture's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureKind {
    /// A moving head: a narrow beam, some with a turning gobo.
    Head,
    /// A front wash: a wide soft cone, the fighters' key light.
    Wash,
    /// A laser fan of thin rays in a plane behind the stage.
    Laser,
    /// The mirror ball.
    Ball,
}

/// A gobo's pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gobo {
    Open,
    /// A ring of dots about a middle one.
    Dots,
    /// A star of petals.
    Star,
    /// A broken leaf pattern.
    Breakup,
}

impl Gobo {
    fn code(self) -> f32 {
        match self {
            Gobo::Open => 0.0,
            Gobo::Dots => 1.0,
            Gobo::Star => 2.0,
            Gobo::Breakup => 3.0,
        }
    }
}

/// One fixture this frame (UE world, cm).
#[derive(Clone, Debug, PartialEq)]
pub struct Fixture {
    pub kind: FixtureKind,
    /// Where it hangs (a ball's middle, a laser fan's source).
    pub at: [f32; 3],
    /// Its beam's way (unit); a laser's plane is X = `at[0]`.
    pub aim: [f32; 3],
    /// The beam's half angle (radians); the ball's radius (cm); a laser ray's core half width (cm).
    pub cone: f32,
    pub color: [f32; 3],
    /// 0 off .. about 1 (a beat's pulse lifts it).
    pub level: f32,
    pub gobo: Gobo,
    /// The gobo's turn (radians); the ball's spin.
    pub turn: f32,
    /// How far its light reaches (cm).
    pub reach: f32,
    /// A laser fan's rays: each one's angle in its plane (radians from straight down, toward +Y).
    pub rays: Vec<f32>,
}

/// The house: what the screen pass does to the room this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct House {
    /// The palette's two colours (linear).
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// 0 the stage's own light .. 1 the house down (the opener's fade).
    pub dark: f32,
    /// The strobe's flash (0..1).
    pub strobe: f32,
    /// The beat's pulse (0..1).
    pub pulse: f32,
    /// The ball's specks (0 none .. 1) and its spin (radians).
    pub specks: f32,
    pub spin: f32,
    /// The haze's density (about 1).
    pub haze: f32,
    pub scene: Scene,
}

/// A rig's frame: the fixtures and the house.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub fixtures: Vec<Fixture>,
    pub house: House,
    tier: RaveTier,
}

/// A scene of the show, each `SCENE_BARS` long, in a shuffled order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// The heads sweep together as a fan.
    Fan,
    /// The two sides' heads cross each other.
    Crossfire,
    /// The heads jump to new marks each bar and one flashes on each beat.
    Chase,
    /// The house for the ball: a pin spot on it, its specks full, the heads low.
    Ball,
    /// The lasers' scene: fans sweeping in the haze, the heads low.
    Lasers,
    /// A bar of strobe, then everything at once.
    Drop,
}

const SCENES: [Scene; 6] = [Scene::Fan, Scene::Crossfire, Scene::Chase, Scene::Ball, Scene::Lasers, Scene::Drop];

// (the port's own) The rig, its timing and its palettes: the build has no rave.
// Unverified: set by eye on the previews.
/// The tempo (beats a minute), and the bars of a scene, a palette and a hue turn (4 beats a bar).
pub const BPM: f32 = 124.0;
const SCENE_BARS: u32 = 8;
const PALETTE_BARS: u32 = 16;
const HUE_BARS: u32 = 4;
/// The opener: the house lights go down over this long (s), and the rig snaps on at the first beat after.
const OPEN: f32 = 2.0;
/// The beat's pulse: its rise and its fall (s).
const PULSE: [f32; 2] = [0.03, 0.085];
/// A strobe flash: held, then its fall (s). One a beat at most (2.07 a second at 124 BPM), within the drop's first bar.
const FLASH: [f32; 2] = [0.045, 0.03];
/// The palettes (linear), each a pair.
const PALETTES: [[[f32; 3]; 2]; 4] = [
    [[1.0, 0.04, 0.72], [0.0, 0.8, 1.0]],
    [[0.5, 0.08, 1.0], [0.5, 1.0, 0.04]],
    [[1.0, 0.45, 0.03], [1.0, 0.03, 0.06]],
    [[0.16, 0.12, 1.0], [0.85, 0.9, 1.0]],
];
/// The hue turn every `HUE_BARS` (most, degrees each way).
const HUE_TURN: f32 = 22.0;
/// The heads: how far behind the fighters' plane they hang (cm, -X), its spread, their height (share of floor to
/// top), its spread, their beam's full angles (degrees), and where on the floor's depth they aim (UE X).
const HEAD_BACK: f32 = 350.0;
const HEAD_BACK_SPREAD: f32 = 160.0;
const HEAD_HEIGHT: f32 = 0.86;
const HEAD_HEIGHT_SPREAD: f32 = 0.09;
const HEAD_CONE: [f32; 2] = [5.0, 11.0];
const AIM_X: f32 = -40.0;
/// The washes: how far in front of the plane (cm, +X), their height, their full angle (degrees).
const WASH_FRONT: f32 = 800.0;
const WASH_HEIGHT: [f32; 2] = [0.42, 0.62];
const WASH_CONE: f32 = 50.0;
/// The lasers: behind the plane (cm), their height, the fan's spread (degrees, least and most), its sweep (degrees
/// each way), the rays' core half width (cm) and the fan's lean inward (degrees, least and most).
const LASER_BACK: f32 = 700.0;
const LASER_HEIGHT: f32 = 0.93;
const LASER_SPREAD: [f32; 2] = [30.0, 56.0];
const LASER_SWEEP: f32 = 25.0;
const LASER_CORE: f32 = 1.6;
/// The most rays a fan has: the laser shape's rows hold eight ways.
const MAX_RAYS: usize = 8;
const LASER_LEAN: [f32; 2] = [32.0, 52.0];
/// The colours of the two lasers (linear).
const LASER_COLORS: [[f32; 3]; 2] = [[0.08, 1.0, 0.12], [1.0, 0.04, 0.03]];
/// The ball: behind the plane (cm) and its spin (turns a second).
const BALL_BACK: f32 = 520.0;
const BALL_SPIN: f32 = 0.1;

/// Seconds a beat.
fn beat_len() -> f32 {
    60.0 / BPM
}

/// The beat the rig snaps on at: the first after the opener.
fn first_beat() -> f32 {
    (OPEN / beat_len()).ceil()
}

/// A number in 0..1 drawn of the seed, a subject and an index.
#[allow(clippy::cast_precision_loss)]
fn unit(seed: u32, what: u32, k: u32) -> f32 {
    let h = super::mix((u64::from(seed) << 32) ^ (u64::from(what) << 20) ^ u64::from(k));
    (h >> 40) as f32 / 16_777_216.0
}

/// `n` places between `lo` and `hi` with uneven gaps drawn of the seed: no two gaps alike, the least at most 0.7 of
/// the most.
#[allow(clippy::cast_possible_truncation)]
fn uneven(seed: u32, what: u32, n: usize, lo: f32, hi: f32) -> Vec<f32> {
    let mut gaps: Vec<f32> = (0..=n).map(|k| 0.45 + unit(seed, what, k as u32)).collect();
    gaps[0] *= 0.5;
    gaps[n] *= 0.5;
    let least = (1..n).min_by(|&a, &b| gaps[a].total_cmp(&gaps[b]));
    if let Some(k) = least {
        gaps[k] *= 0.7;
    }
    let total: f32 = gaps.iter().sum();
    let mut at = 0.0;
    (0..n)
        .map(|k| {
            at += gaps[k];
            lo + (hi - lo) * at / total
        })
        .collect()
}

/// The order of `n` things in round `round`, shuffled of the seed (Fisher-Yates).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn shuffled(seed: u32, what: u32, round: u32, n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = ((unit(seed, what, round * 64 + i as u32) * (i + 1) as f32) as usize).min(i);
        order.swap(i, j);
    }
    order
}

/// The `index`th of `n` things in a show that shuffles them each round of `n`, never the same twice running.
fn nth_of(seed: u32, what: u32, index: u32, n: usize) -> usize {
    #[allow(clippy::cast_possible_truncation)]
    let n32 = n as u32;
    let (round, at) = (index / n32, (index % n32) as usize);
    let mut order = shuffled(seed, what, round, n);
    if round > 0 && order[0] == shuffled(seed, what, round - 1, n)[n - 1] {
        order.swap(0, 1);
    }
    order[at]
}

/// The beat's pulse `dt` seconds after a beat.
fn pulse(dt: f32) -> f32 {
    if dt < 0.0 {
        0.0
    } else if dt < PULSE[0] {
        dt / PULSE[0]
    } else {
        (-(dt - PULSE[0]) / PULSE[1]).exp()
    }
}

/// `c` with its hue turned by `deg` degrees (about the grey axis).
fn hue_turn(c: [f32; 3], deg: f32) -> [f32; 3] {
    let (s, k) = deg.to_radians().sin_cos();
    let (a, b) = ((1.0 - k) / 3.0, s * (1.0f32 / 3.0).sqrt());
    let m = [[k + a, a - b, a + b], [a + b, k + a, a - b], [a - b, a + b, k + a]];
    [0, 1, 2].map(|i| (m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2]).max(0.0))
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    v.map(|x| x / l)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The show's time at `clock` (s): the beat counted from the rig's first, its bar and scene.
#[derive(Clone, Copy, Debug)]
struct Beat {
    /// Beats since the rig snapped on (below 0 during the opener).
    beat: f32,
    bar: u32,
    /// Beats into the bar's scene.
    in_scene: f32,
    /// Seconds since the last beat.
    dt: f32,
    /// The beat's index (from the rig's first).
    index: u32,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn beat_at(clock: f32) -> Beat {
    let clock = if clock.is_finite() { clock.clamp(0.0, 1.0e6) } else { 0.0 };
    let beat = clock / beat_len() - first_beat();
    let whole = beat.max(0.0).floor();
    let bar = (whole / 4.0) as u32;
    let in_scene = beat.max(0.0) - (bar - bar % SCENE_BARS) as f32 * 4.0;
    Beat { beat, bar, in_scene, dt: (beat.max(0.0) - whole) * beat_len(), index: whole as u32 }
}

/// The scene of the bar `bar` for `seed`.
pub fn scene_of(seed: u32, bar: u32) -> Scene {
    SCENES[nth_of(seed, 1, bar / SCENE_BARS, SCENES.len())]
}

/// The strobe's flash at `clock` for `seed` (0..1): a flash on each beat of a drop's first bar, none elsewhere.
pub fn strobe_at(seed: u32, clock: f32) -> f32 {
    let b = beat_at(clock);
    if b.beat < 0.0 || scene_of(seed, b.bar) != Scene::Drop || !b.bar.is_multiple_of(SCENE_BARS) {
        return 0.0;
    }
    if b.dt < FLASH[0] { 1.0 } else { (-(b.dt - FLASH[0]) / FLASH[1]).exp() }
}

/// The rig of `at` (its seed and clock) on the stage `frame`, at the tier `tier`.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::too_many_lines)]
pub fn rig(at: &WeatherAt, frame: &StageFrame, tier: RaveTier) -> Rig {
    let seed = at.seed;
    let c = tier.counts();
    let b = beat_at(at.clock);
    let on = b.beat >= 0.0;
    let scene = scene_of(seed, b.bar);
    let bar_in = b.bar % SCENE_BARS;
    let drop_strobe = scene == Scene::Drop && bar_in == 0;
    let palette = PALETTES[nth_of(seed, 2, b.bar / PALETTE_BARS, PALETTES.len())];
    let turn = (unit(seed, 3, b.bar / HUE_BARS) * 2.0 - 1.0) * HUE_TURN;
    let (pa, pb) = (hue_turn(palette[0], turn), hue_turn(palette[1], turn));
    let beat_pulse = if on { pulse(b.dt) } else { 0.0 };
    let span = frame.top - frame.floor;
    let tau = b.in_scene;
    let secs = at.clock;
    let mut fixtures = Vec::new();

    // The moving heads.
    let ys = uneven(seed, 10, c.heads, frame.mid - frame.half * 0.92, frame.mid + frame.half * 0.92);
    let cones = uneven(seed, 11, c.heads, HEAD_CONE[0], HEAD_CONE[1]);
    let cone_order = shuffled(seed, 12, 0, c.heads);
    let gobo_order = shuffled(seed, 13, 0, c.heads);
    // (the chase's order of heads, shuffled each bar, and the ball scene's pin spot)
    let chase = shuffled(seed, 14, b.bar, c.heads);
    let pin = nth_of(seed, 15, b.bar / SCENE_BARS, c.heads);
    for (k, &y) in ys.iter().enumerate() {
        let k32 = k as u32;
        let u = |what: u32| unit(seed, 20 + what, k32);
        let at = [
            -HEAD_BACK + (u(0) - 0.5) * HEAD_BACK_SPREAD,
            y,
            frame.floor + span * (HEAD_HEIGHT + (u(1) - 0.5) * HEAD_HEIGHT_SPREAD),
        ];
        let rate = 0.75 + 0.55 * u(2);
        let phase = u(3) * std::f32::consts::TAU;
        let group = u(4) < 0.5;
        let side = y - frame.mid;
        let mut cone = cones[cone_order[k]].to_radians() / 2.0;
        let gobo = if gobo_order[k] < c.gobos {
            [Gobo::Dots, Gobo::Star, Gobo::Breakup][(u(5) * 3.0) as usize % 3]
        } else {
            Gobo::Open
        };
        let spin = (0.2 + 0.4 * u(6)) * if u(7) < 0.5 { -1.0 } else { 1.0 };
        let tilt = |t: f32, per: f32, ph: f32| (std::f32::consts::TAU * t / per + ph).sin();
        let mut color = if unit(seed, 30, (b.bar / SCENE_BARS) * 16 + k32) < 0.5 { pa } else { pb };
        let (mut ty, mut tz, mut level) = (frame.mid, frame.floor, 0.0);
        match scene {
            Scene::Fan | Scene::Lasers => {
                let per = if scene == Scene::Fan { 8.0 } else { 16.0 } * rate;
                ty = frame.mid + frame.half * 0.8 * tilt(tau, per, phase * 0.25) + side * 0.5;
                level = if scene == Scene::Fan { 0.95 } else { 0.3 };
            }
            Scene::Crossfire => {
                ty = frame.mid - side * 1.15 + frame.half * 0.35 * tilt(tau, 6.0 * rate, phase);
                color = if side > 0.0 { pa } else { pb };
                level = 1.0;
            }
            Scene::Chase => {
                // A new mark each bar, eased to over half a beat; some point up into the haze.
                let mark = |bar: u32| {
                    let v = |w: u32| unit(seed, 40 + w, bar * 16 + k32);
                    let up = v(2) < 0.3;
                    (
                        frame.mid + frame.half * 0.9 * (v(0) * 2.0 - 1.0),
                        if up { frame.top + span * 1.5 } else { frame.floor },
                    )
                };
                let (from, to) = (mark(b.bar.saturating_sub(1)), mark(b.bar));
                let e = smooth((b.beat - (b.bar * 4) as f32) * 2.0);
                ty = from.0 + (to.0 - from.0) * e;
                tz = from.1 + (to.1 - from.1) * e;
                let lead = chase[b.index as usize % c.heads] == k;
                level = 0.22 + if lead { 1.1 * beat_pulse } else { 0.0 };
            }
            Scene::Ball => {
                ty = frame.mid + frame.half * 0.6 * tilt(tau, 16.0 * rate, phase);
                level = 0.18;
            }
            Scene::Drop => {
                if bar_in > 0 {
                    ty = frame.mid + frame.half * 0.85 * tilt(tau, 4.0 * rate, phase * 0.4) + side * 0.4;
                    level = 1.0;
                }
            }
        }
        let mut aim = norm([AIM_X - at[0], ty - at[1], tz - at[2]]);
        let mut gobo = gobo;
        if scene == Scene::Ball && pin == k && frame.ball {
            let ball = ball_at(seed, frame);
            aim = norm([ball[0] - at[0], ball[1] - at[1], ball[2] - at[2]]);
            cone = PIN_CONE.to_radians();
            color = [1.0, 0.97, 0.92];
            level = 1.3;
            gobo = Gobo::Open;
        }
        if matches!(scene, Scene::Fan | Scene::Crossfire | Scene::Drop) {
            let mine = b.index.is_multiple_of(2) == group;
            level *= 0.6 + 0.55 * if mine { beat_pulse } else { 0.0 };
        }
        let reach = if aim[2] < -0.2 { ((at[2] - frame.floor + 300.0) / -aim[2]).clamp(600.0, 6000.0) } else { 4000.0 };
        fixtures.push(Fixture {
            kind: FixtureKind::Head,
            at,
            aim,
            cone,
            color,
            level: if on { level } else { 0.0 },
            gobo,
            turn: secs * spin * std::f32::consts::TAU + phase,
            reach,
            rays: Vec::new(),
        });
    }

    // The front washes: the fighters' key light, a slow sweep between the palette's two colours.
    let wash_ys = uneven(seed, 50, c.washes, frame.mid - frame.half * 0.75, frame.mid + frame.half * 0.75);
    for (k, &y) in wash_ys.iter().enumerate() {
        let u = |what: u32| unit(seed, 51 + what, k as u32);
        let h = WASH_HEIGHT[0] + (WASH_HEIGHT[1] - WASH_HEIGHT[0]) * u(0);
        let at = [WASH_FRONT + (u(1) - 0.5) * 200.0, y, frame.floor + span * h];
        let target = [0.0, frame.mid - (y - frame.mid) * 0.6, frame.floor + 140.0];
        let sweep = 0.5 + 0.3 * (secs / (19.0 + 9.0 * u(2)) + u(3) * 6.0).sin() + 0.2 * (secs / 7.3 + u(4) * 6.0).sin();
        let level = match scene {
            Scene::Ball => 0.3,
            Scene::Lasers => 0.4,
            Scene::Drop if bar_in == 0 => 0.0,
            Scene::Drop => 0.85,
            _ => 0.65,
        };
        fixtures.push(Fixture {
            kind: FixtureKind::Wash,
            at,
            aim: norm([target[0] - at[0], target[1] - at[1], target[2] - at[2]]),
            cone: (WASH_CONE / 2.0).to_radians(),
            color: mix3(pa, pb, sweep.clamp(0.0, 1.0)),
            level: if on { level * (0.85 + 0.15 * beat_pulse) } else { 0.0 },
            gobo: Gobo::Open,
            turn: 0.0,
            reach: 3200.0,
            rays: Vec::new(),
        });
    }

    // The laser fans from the back corners, each ray's place in its fan uneven.
    let laser_level = if on {
        match scene {
            Scene::Lasers => 1.0,
            Scene::Drop if bar_in > 0 => 0.8,
            Scene::Crossfire => 0.3,
            _ => 0.0,
        }
    } else {
        0.0
    };
    let first_side = unit(seed, 60, 0) < 0.5;
    for k in 0..c.lasers {
        let left = (k == 0) == first_side;
        let sign = if left { 1.0 } else { -1.0 };
        let k32 = k as u32;
        let u = |what: u32| unit(seed, 61 + what, k32);
        let at = [-LASER_BACK - u(0) * 150.0, frame.mid + sign * frame.half * 1.05, frame.floor + span * LASER_HEIGHT];
        let lean = (LASER_LEAN[0] + (LASER_LEAN[1] - LASER_LEAN[0]) * u(1)).to_radians();
        let spread = (LASER_SPREAD[0] + (LASER_SPREAD[1] - LASER_SPREAD[0]) * u(2)).to_radians();
        let sweep = LASER_SWEEP.to_radians() * (std::f32::consts::TAU * tau / (10.0 + 6.0 * u(3)) + u(4) * 6.0).sin();
        // (the rays lean inward, away from their side: toward -Y from the left)
        let centre = -sign * lean + sweep;
        let rays = uneven(seed, 70 + k32, c.rays.min(MAX_RAYS), -spread / 2.0, spread / 2.0)
            .into_iter()
            .map(|r| centre + r)
            .collect();
        fixtures.push(Fixture {
            kind: FixtureKind::Laser,
            at,
            aim: [0.0, 0.0, -1.0],
            cone: LASER_CORE,
            color: LASER_COLORS[usize::from(!left)],
            level: laser_level * (0.8 + 0.25 * beat_pulse),
            gobo: Gobo::Open,
            turn: 0.0,
            reach: (span * LASER_HEIGHT + 200.0) * 2.2,
            rays,
        });
    }

    // The mirror ball.
    let spin = secs * BALL_SPIN * std::f32::consts::TAU;
    if frame.ball {
        fixtures.push(Fixture {
            kind: FixtureKind::Ball,
            at: ball_at(seed, frame),
            aim: [0.0, 0.0, -1.0],
            cone: BALL_RADIUS,
            color: [1.0; 3],
            level: if on && scene == Scene::Ball { 1.0 } else { 0.45 },
            gobo: Gobo::Open,
            turn: spin,
            reach: 0.0,
            rays: Vec::new(),
        });
    }
    let specks = if !on || !frame.ball {
        0.0
    } else {
        match scene {
            Scene::Ball => 1.0,
            Scene::Drop if bar_in > 0 => 0.6,
            Scene::Fan | Scene::Chase => 0.45,
            Scene::Lasers => 0.25,
            _ => 0.2,
        }
    };
    let haze = match scene {
        Scene::Lasers | Scene::Drop => 1.0,
        _ => 0.82,
    } * if frame.indoor { 1.1 } else { 1.0 };
    let house = House {
        a: pa,
        b: pb,
        dark: smooth(at.clock / OPEN),
        strobe: if drop_strobe { strobe_at(seed, at.clock) } else { 0.0 },
        pulse: beat_pulse,
        specks,
        spin,
        haze,
        scene,
    };
    Rig { fixtures, house, tier }
}

/// Where the ball hangs for `seed`: one of the frame's clear places, behind the plane.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn ball_at(seed: u32, frame: &StageFrame) -> [f32; 3] {
    let n = frame.ball_spots.len().max(1);
    // (the middle places first: a ball at the span's edge reads as off to one side)
    let mut spots = frame.ball_spots.clone();
    spots.sort_by(|a, b| (a - frame.mid).abs().total_cmp(&(b - frame.mid).abs()));
    let pick = ((unit(seed, 80, 0).powi(2) * n as f32) as usize).min(n - 1);
    let y = spots.get(pick).copied().unwrap_or(frame.mid);
    [-BALL_BACK, y, frame.floor + BALL_HEIGHT * (frame.top - frame.floor)]
}

/// The look's form: the house's screen pass and the four fixtures' shapes (placed each frame).
pub(super) fn form() -> Form {
    let shapes = SHAPES
        .iter()
        .map(|&(entry, blend)| Shape {
            entry: entry.to_owned(),
            center: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
            blend,
            velocity: [0.0; 3],
            params: Vec::new(),
        })
        .collect();
    Form {
        file: LookFile { params: vec![[0.0; 4]; 8], screen: vec!["House".to_owned()], shapes, ..LookFile::default() },
        shader: (SHADER_NAME, SHADER),
    }
}

/// The Params rows of the house and every shape (Params[5..8]: the haze, the pulse, the tier and the beam steps; the
/// frame; the fade, the seed, the indoor flag and the sky's depth).
pub(super) fn rows(rig: &Rig, at: &WeatherAt, frame: &StageFrame) -> [[f32; 4]; 8] {
    let h = &rig.house;
    let c = rig.tier.counts();
    let ball = rig.fixtures.iter().find(|f| f.kind == FixtureKind::Ball);
    let mut rows = [[0.0f32; 4]; 8];
    rows[0] = [h.a[0], h.a[1], h.a[2], h.dark];
    rows[1] = [h.b[0], h.b[1], h.b[2], h.strobe];
    rows[2] = ball.map_or([0.0; 4], |b| [b.at[0], b.at[1], b.at[2], b.cone]);
    rows[3] = [h.spin, h.specks, c.speck_rows, if ball.is_some() { 1.0 } else { 0.0 }];
    rows[5] = [h.haze, h.pulse, if rig.tier == RaveTier::Low { 1.0 } else { 0.0 }, c.steps];
    rows[6] = [frame.floor, frame.top, frame.mid, frame.half];
    rows[7] = [at.fade, super::seed_unit(at.seed), if frame.indoor { 1.0 } else { 0.0 }, frame.sky];
    rows
}

/// The rig's fixtures placed as the look's shapes through the camera `cam`: a head's or a wash's light volume over its
/// cone's screen bounds, a laser fan in its plane, the ball facing the camera. A fixture that is off, or wholly off
/// the picture, is left out.
pub(super) fn place(rig: &Rig, frame: &StageFrame, cam: &mvs_view::Camera, out: &mut Vec<Placed>) {
    out.clear();
    let m = crate::lighting::translated_world_to_clip(cam);
    let o = cam.origin;
    let col = |k: usize| norm([0, 1, 2].map(|i| cam.translated_world_to_view[i][k] as f32));
    let (right, up, forward) = (col(0), col(1), col(2));
    let world = |p: [f32; 3]| p.map(f64::from);
    for f in &rig.fixtures {
        if f.level <= 0.0 {
            continue;
        }
        match f.kind {
            FixtureKind::Head | FixtureKind::Wash => {
                let tan = f.cone.tan();
                let side = norm(cross(f.aim, if f.aim[2].abs() > 0.95 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }));
                let other = cross(f.aim, side);
                let mut pts = vec![f.at];
                for a in 0..12 {
                    #[allow(clippy::cast_precision_loss)]
                    let (s, c) = (a as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
                    pts.push(
                        [0, 1, 2].map(|i| f.at[i] + f.reach * (f.aim[i] + tan * 1.15 * (c * side[i] + s * other[i]))),
                    );
                }
                let Some((center, u, v)) = screen_quad(&m, o, forward, &pts) else { continue };
                let shape = if f.kind == FixtureKind::Head { HEAD } else { WASH };
                let surface = if f.kind == FixtureKind::Head { 1.0 } else { 0.0 };
                out.push(Placed {
                    shape,
                    center,
                    u,
                    v,
                    params: vec![
                        [f.at[0], f.at[1], f.at[2], f.cone.cos()],
                        [f.aim[0], f.aim[1], f.aim[2], f.level],
                        [f.color[0], f.color[1], f.color[2], f.gobo.code()],
                        [f.turn, if f.kind == FixtureKind::Head { 1.0 } else { 0.03 }, surface, tan],
                        [f.reach, 0.0, 0.0, 0.0],
                    ],
                });
            }
            FixtureKind::Laser => {
                let (mut lo, mut hi) = ([f.at[1], f.at[2]], [f.at[1], f.at[2]]);
                for &r in &f.rays {
                    let end = [f.at[1] + r.sin() * f.reach, f.at[2] - r.cos() * f.reach];
                    lo = [lo[0].min(end[0]), lo[1].min(end[1])];
                    hi = [hi[0].max(end[0]), hi[1].max(end[1])];
                }
                let pad = 80.0;
                let (cy, cz) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
                // (each ray's way in the plane, across and up: the shader takes them as they are)
                let mut ways = [[0.0f32; 2]; MAX_RAYS];
                for (d, r) in ways.iter_mut().zip(&f.rays) {
                    *d = [r.sin(), -r.cos()];
                }
                #[allow(clippy::cast_precision_loss)]
                let count = f.rays.len().min(MAX_RAYS) as f32;
                out.push(Placed {
                    shape: LASER,
                    center: world([f.at[0], cy, cz]),
                    u: [0.0, -f64::from((hi[0] - lo[0]) / 2.0 + pad), 0.0],
                    v: [0.0, 0.0, f64::from((hi[1] - lo[1]) / 2.0 + pad)],
                    params: vec![
                        [f.at[0], f.at[1], f.at[2], count],
                        [frame.floor, f.cone, f.reach, f.level],
                        [f.color[0], f.color[1], f.color[2], 1.0],
                        [ways[0][0], ways[0][1], ways[1][0], ways[1][1]],
                        [ways[2][0], ways[2][1], ways[3][0], ways[3][1]],
                        [ways[4][0], ways[4][1], ways[5][0], ways[5][1]],
                        [ways[6][0], ways[6][1], ways[7][0], ways[7][1]],
                    ],
                });
            }
            FixtureKind::Ball => {
                // (a tall quad: the ball in its lower part and its cable above, in units of its radius)
                let r = f.cone;
                let (below, above) = (1.2, 7.0);
                let mid = (above - below) / 2.0;
                let center = [0, 1, 2].map(|i| f.at[i] + up[i] * r * mid);
                out.push(Placed {
                    shape: BALL,
                    center: world(center),
                    u: world(right.map(|x| x * r * 1.2)),
                    v: world(up.map(|x| x * r * (above + below) / 2.0)),
                    params: vec![
                        [f.at[0], f.at[1], f.at[2], r],
                        [f.turn, f.level, mid, (above + below) / 2.0],
                        [rig.house.a[0], rig.house.a[1], rig.house.a[2], 0.0],
                        [rig.house.b[0], rig.house.b[1], rig.house.b[2], 0.0],
                        [right[0], right[1], right[2], 0.0],
                    ],
                });
            }
        }
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The view depth (cm) a light volume's quad is drawn at: nearer than any scene, so the depth test keeps it whole.
const QUAD_DEPTH: f64 = 60.0;

/// A quad at `QUAD_DEPTH` in front of the camera covering the screen bounds of the world points `pts` (the whole
/// picture when one lies behind the camera); None when they are wholly off the picture. Returns its world centre and
/// half axes.
#[allow(clippy::type_complexity)]
fn screen_quad(
    m: &mvs_view::M4,
    origin: [f64; 3],
    forward: [f32; 3],
    pts: &[[f32; 3]],
) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut behind = false;
    for p in pts {
        let t = [0, 1, 2].map(|i| f64::from(p[i]) - origin[i]);
        let c = super::row_mul([t[0], t[1], t[2], 1.0], m);
        if c[3] <= 1.0 {
            behind = true;
            break;
        }
        for k in 0..2 {
            lo[k] = lo[k].min(c[k] / c[3]);
            hi[k] = hi[k].max(c[k] / c[3]);
        }
    }
    if behind {
        (lo, hi) = ([-1.0; 2], [1.0; 2]);
    }
    let (lo, hi) = (lo.map(|x| x.max(-1.0) - 0.01), hi.map(|x| x.min(1.0) + 0.01));
    if lo[0] >= hi[0] || lo[1] >= hi[1] {
        return None;
    }
    let inv = crate::view::inverse(m);
    let fwd = forward.map(f64::from);
    let corner = |x: f64, y: f64| {
        let p = super::row_mul([x, y, 0.5, 1.0], &inv);
        let d = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
        let along = (d[0] * fwd[0] + d[1] * fwd[1] + d[2] * fwd[2]).max(1e-9);
        [0, 1, 2].map(|i| origin[i] + d[i] / along * QUAD_DEPTH)
    };
    let (a, b, c) = (corner(lo[0], lo[1]), corner(hi[0], lo[1]), corner(lo[0], hi[1]));
    let u = [0, 1, 2].map(|i| (b[i] - a[i]) / 2.0);
    let v = [0, 1, 2].map(|i| (c[i] - a[i]) / 2.0);
    let center = [0, 1, 2].map(|i| a[i] + u[i] + v[i]);
    Some((center, u, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> StageFrame {
        StageFrame {
            floor: 16.0,
            top: 1500.0,
            mid: -400.0,
            half: 2200.0,
            ball: true,
            ball_spots: vec![-900.0, -400.0, 300.0],
            indoor: false,
            sky: 15_000.0,
        }
    }

    fn at(seed: u32, clock: f32) -> WeatherAt {
        WeatherAt { time: Some(super::super::TimeOfDay::Rave), precip: None, clock, seed, fade: 1.0 }
    }

    #[test]
    fn every_fixture_hangs_inside_the_frame() {
        let f = frame();
        for tier in RaveTier::ALL {
            for seed in [1, 7, 0xDEAD_BEEF, 123_456] {
                for k in 0..400 {
                    #[allow(clippy::cast_precision_loss)]
                    let r = rig(&at(seed, k as f32 * 0.77), &f, tier);
                    for x in &r.fixtures {
                        let [_, y, z] = x.at;
                        assert!((f.mid - f.half * 1.1..=f.mid + f.half * 1.1).contains(&y), "{x:?}");
                        assert!((f.floor..=f.top).contains(&z), "{x:?}");
                        assert!(x.level.is_finite() && x.level >= 0.0 && x.level < 2.0, "{x:?}");
                        let l = x.aim.iter().map(|a| a * a).sum::<f32>();
                        assert!((l - 1.0).abs() < 1e-3, "{x:?}");
                    }
                    let n = |k| r.fixtures.iter().filter(|x| x.kind == k).count();
                    let want = tier.counts();
                    assert_eq!((n(FixtureKind::Head), n(FixtureKind::Wash)), (want.heads, want.washes));
                    assert_eq!((n(FixtureKind::Laser), n(FixtureKind::Ball)), (want.lasers, 1));
                }
            }
        }
    }

    #[test]
    fn the_same_seed_and_clock_give_the_same_rig() {
        let f = frame();
        for clock in [0.0, 2.5, 17.3, 95.1, 611.0] {
            assert_eq!(rig(&at(42, clock), &f, RaveTier::High), rig(&at(42, clock), &f, RaveTier::High));
        }
        let heads = |seed| {
            rig(&at(seed, 30.0), &f, RaveTier::High)
                .fixtures
                .iter()
                .filter(|x| x.kind == FixtureKind::Head)
                .map(|x| x.at)
                .collect::<Vec<_>>()
        };
        assert_ne!(heads(42), heads(43), "another seed, another rig");
    }

    /// The gaps between neighbours of a kind (across), each kind's widths and a fan's rays are uneven.
    #[test]
    fn no_two_fixtures_of_a_kind_are_evenly_spaced() {
        let f = frame();
        let uneven = |xs: &mut Vec<f32>, what: &str| {
            xs.sort_by(f32::total_cmp);
            let gaps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
            let (lo, hi) = gaps.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &g| (lo.min(g), hi.max(g)));
            assert!(lo > 0.0 && hi / lo > 1.3, "{what}: gaps {gaps:?}");
        };
        for seed in 0..200u32 {
            let seed = seed.wrapping_mul(2_654_435_761);
            for tier in RaveTier::ALL {
                let r = rig(&at(seed, 40.0), &f, tier);
                let heads: Vec<&Fixture> = r.fixtures.iter().filter(|x| x.kind == FixtureKind::Head).collect();
                uneven(&mut heads.iter().map(|x| x.at[1]).collect(), "heads across");
                // (the ball scene's pin spot is narrowed to the ball, not drawn from the widths)
                let mut cones: Vec<f32> =
                    heads.iter().map(|x| x.cone).filter(|&c| c != PIN_CONE.to_radians()).collect();
                cones.dedup();
                if cones.len() == heads.len() {
                    uneven(&mut cones, "head cones");
                }
                for l in r.fixtures.iter().filter(|x| x.kind == FixtureKind::Laser) {
                    uneven(&mut l.rays.clone(), "laser rays");
                }
            }
        }
    }

    /// The strobe flashes at most 3 times in any second, only within one bar of a scene.
    #[test]
    fn the_strobe_stays_under_three_flashes_a_second() {
        let f = frame();
        let step = 1.0 / 240.0;
        for seed in [3u32, 99, 0xC0FF_EE00] {
            let mut onsets: Vec<f32> = Vec::new();
            let mut was = false;
            let mut bars = std::collections::BTreeSet::new();
            let mut t = 0.0f32;
            while t < 900.0 {
                let s = rig(&at(seed, t), &f, RaveTier::Low).house.strobe;
                let lit = s > 0.5;
                if lit && !was {
                    onsets.push(t);
                }
                if s > 0.0 {
                    let b = beat_at(t);
                    bars.insert(b.bar);
                    assert_eq!(b.bar % SCENE_BARS, 0, "only a scene's first bar");
                    assert_eq!(scene_of(seed, b.bar), Scene::Drop);
                }
                was = lit;
                t += step;
            }
            assert!(!onsets.is_empty(), "a drop comes within 15 minutes");
            for (i, &o) in onsets.iter().enumerate() {
                let in_second = onsets[i..].iter().take_while(|&&x| x < o + 1.0).count();
                assert!(in_second <= 3, "{in_second} flashes from {o} s");
            }
            assert!(onsets.len() <= bars.len() * 4, "a bar's four beats at most");
        }
    }

    #[test]
    fn the_scenes_and_palettes_shuffle_and_never_repeat_running() {
        for seed in [5u32, 6, 77] {
            let scenes: Vec<Scene> = (0..60).map(|k| scene_of(seed, k * SCENE_BARS)).collect();
            assert!(scenes.windows(2).all(|w| w[0] != w[1]), "{scenes:?}");
            for s in SCENES {
                assert!(scenes.contains(&s), "{s:?}");
            }
            let first: Vec<Scene> = scenes[..6].to_vec();
            assert_ne!(first, scenes[6..12].to_vec(), "rounds differ");
        }
        assert_ne!(
            (0..6).map(|k| scene_of(5, k * SCENE_BARS)).collect::<Vec<_>>(),
            (0..6).map(|k| scene_of(6, k * SCENE_BARS)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_house_goes_down_then_the_rig_snaps_on_at_a_beat() {
        let f = frame();
        let r = rig(&at(9, 0.0), &f, RaveTier::High);
        assert_eq!(r.house.dark, 0.0);
        assert!(r.fixtures.iter().all(|x| x.kind == FixtureKind::Ball || x.level == 0.0));
        let r = rig(&at(9, OPEN), &f, RaveTier::High);
        assert_eq!(r.house.dark, 1.0);
        let on = first_beat() * beat_len();
        assert!(
            rig(&at(9, on - 0.01), &f, RaveTier::High)
                .fixtures
                .iter()
                .all(|x| x.kind == FixtureKind::Ball || x.level == 0.0)
        );
        assert!(
            rig(&at(9, on + 0.01), &f, RaveTier::High)
                .fixtures
                .iter()
                .any(|x| x.level > 0.0 && x.kind != FixtureKind::Ball)
        );
    }

    /// A stage data with the fields it needs: the floor's top at `floor_top` (half width 2000), starts at Y -600 and
    /// 600 at Z 200, a platform at 610 and the blast box `blast` (top left, bottom right).
    fn stage(floor_top: f64, blast: [[f64; 2]; 2]) -> StageData {
        serde_json::from_value(serde_json::json!({
            "name": "Map_Test", "units": "cm", "meshes": [], "materials": {},
            "spawns": [
                { "tag": "Player1", "tags": [], "loc": [0, -600, 200], "yaw": 90 },
                { "tag": "Player2", "tags": [], "loc": [0, 600, 200], "yaw": -90 }
            ],
            "respawns": [], "waypoints": [], "lights": [],
            "floor": { "center": [0, 0, floor_top - 500.0], "halfExtent": [500, 2000, 500], "top": floor_top,
                "tags": [] },
            "platforms": [{ "name": "P", "center": [0, 0, 600], "halfExtent": [300, 400, 10], "top": 610,
                "y": [-400, 400], "z": [590, 610] }],
            "postProcess": [],
            "skyLight": { "cubemap": "", "intensity": 1, "color": [1, 1, 1], "lowerHemisphere": [0, 0, 0] },
            "blastBoxes": {}, "camera": {}, "cameraCenter": [9000, 0, 1000],
            "blastBoxCorners": { "topLeft": blast[0], "bottomRight": blast[1] }
        }))
        .expect("a stage data")
    }

    const WIDE: [[f64; 2]; 2] = [[4970.0, 3030.0], [-4970.0, -1520.0]];

    #[test]
    fn the_frame_stands_on_the_floor_and_hangs_over_the_platforms() {
        let f = StageFrame::of("test", &stage(0.0, WIDE));
        assert_eq!(f.floor, 0.0, "the floor's top, a little under the starts");
        // (the starts are 600 apart from the middle: the floor's 2000 half width at its share is wider)
        assert_eq!(f.mid, 0.0);
        assert!((f.half - 2000.0 * FLOOR_SHARE).abs() < 1e-3, "{f:?}");
        // (the platform's 610 plus the clearance is under the least height)
        assert_eq!(f.top, TOP_RANGE[0]);
        assert!(f.ball && !f.ball_spots.is_empty());
        assert!(f.ball_spots.iter().all(|y| (f.mid - f.half..=f.mid + f.half).contains(y)));
    }

    #[test]
    fn a_floor_far_under_the_starts_gives_way_to_the_lowest_start() {
        let f = StageFrame::of("test", &stage(-2000.0, WIDE));
        assert_eq!(f.floor, 200.0);
        // (not the floor's box: the starts' least span)
        assert_eq!(f.half, SPAN_LEAST);
        assert_eq!(f.top, 200.0 + TOP_RANGE[0]);
    }

    #[test]
    fn the_blast_box_holds_the_frame() {
        let f = StageFrame::of("test", &stage(0.0, [[1000.0, 900.0], [-600.0, -100.0]]));
        assert_eq!(f.top, 900.0);
        assert!((f.half - 800.0 * 0.9).abs() < 1e-3, "{f:?}");
        assert!(f.mid - f.half >= -600.0 - 1e-3 && f.mid + f.half <= 1000.0 + 1e-3, "{f:?}");
    }

    /// A camera at `loc` looking down -X as the match's does: view right is world -Y, up world Z.
    fn camera(loc: [f64; 3]) -> mvs_view::Camera {
        let mut v = [[0.0; 4]; 4];
        v[1][0] = -1.0;
        v[2][1] = 1.0;
        v[0][2] = -1.0;
        v[3][3] = 1.0;
        let x = 1.0 / (13.0f64.to_radians()).tan();
        let mut p = [[0.0; 4]; 4];
        p[0][0] = x;
        p[1][1] = x * 16.0 / 9.0;
        p[2][3] = 1.0;
        p[3][2] = 10.0;
        mvs_view::Camera { origin: loc, translated_world_to_view: v, view_to_clip: p }
    }

    #[test]
    fn a_light_volume_quad_covers_its_points_just_before_the_camera() {
        let cam = camera([8330.0, 0.0, 900.0]);
        let m = crate::lighting::translated_world_to_clip(&cam);
        let fwd = [-1.0, 0.0, 0.0];
        let (c, u, v) = screen_quad(&m, cam.origin, fwd, &[[-300.0, -500.0, 0.0], [-300.0, 400.0, 1200.0]]).unwrap();
        assert!((c[0] - (8330.0 - QUAD_DEPTH)).abs() < 1e-6, "{c:?}");
        // (across is world Y, up world Z; the half axes reach past the points' place at that depth)
        assert!(u[1].abs() > 0.0 && u[2].abs() < 1e-9 && v[2].abs() > 0.0 && v[1].abs() < 1e-9, "{u:?} {v:?}");
        // a point behind the camera: the whole picture
        let whole = screen_quad(&m, cam.origin, fwd, &[[9000.0, 0.0, 900.0], [0.0, 0.0, 0.0]]).unwrap();
        assert!(whole.1[1].abs() > u[1].abs() && whole.2[2].abs() > v[2].abs());
        // wholly off to one side: none
        assert!(screen_quad(&m, cam.origin, fwd, &[[0.0, 90_000.0, 0.0], [0.0, 95_000.0, 500.0]]).is_none());
    }

    #[test]
    fn every_lit_fixture_is_placed_with_its_rows() {
        let f = frame();
        let cam = camera([8330.0, f64::from(f.mid), 900.0]);
        let mut out = Vec::new();
        for tier in RaveTier::ALL {
            for k in 0..120 {
                #[allow(clippy::cast_precision_loss)]
                let r = rig(&at(11, 3.0 + k as f32 * 1.3), &f, tier);
                place(&r, &f, &cam, &mut out);
                let lit = r.fixtures.iter().filter(|x| x.level > 0.0).count();
                assert!(out.len() <= lit, "no shape for an unlit fixture");
                for p in &out {
                    assert!(p.params.len() <= 7 && p.params.iter().flatten().all(|x| x.is_finite()), "{p:?}");
                    assert!(p.center.iter().chain(&p.u).chain(&p.v).all(|x| x.is_finite()));
                    if p.shape == LASER {
                        let n = p.params[0][3];
                        assert!((1.0..=8.0).contains(&n));
                        assert_eq!(p.params[1][0], f.floor);
                        // (each way is a unit vector)
                        for w in p.params[3..7].iter().flat_map(|r| [[r[0], r[1]], [r[2], r[3]]]).take(n as usize) {
                            assert!((w[0].hypot(w[1]) - 1.0).abs() < 1e-4, "{w:?}");
                        }
                    }
                }
            }
        }
        // the ball always hangs, lit, in the picture
        assert!(out.iter().any(|p| p.shape == BALL));
    }

    #[test]
    fn odd_clocks_do_not_panic() {
        let f = frame();
        for c in [f32::NAN, f32::INFINITY, -5.0, 1.0e9, f32::MAX] {
            let _ = rig(&at(1, c), &f, RaveTier::Low);
            let _ = strobe_at(1, c);
        }
    }
}
