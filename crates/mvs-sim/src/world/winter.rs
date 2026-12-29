//! (the port's own) A stage's winter hazards (`mvs_data::stage::StageWinter`, Frostfall Village's): the pond's ice
//! that cracks, breaks and refreezes, icicles that shake, fall and grow back, the blizzard's gusts, and the sleigh
//! whose present drops an item. The beta has none of them.
//!
//! The views (`*_at`) are what the picture and the sound read, `part` of a tick after this one; the sim's own rules
//! fill them in (`tick`, behind the stage sea's in `own_rules::own_rules_latent`). The blizzard, the sleigh and the
//! present are None on a stage without them, with the Hazards switch off, and before GO; the pond's ice is None
//! without breakable ice or with hazards off, and whole before GO; the icicles hang full grown with hazards off and
//! before GO (none falls). The match's state of the hazards lives in `StageOwn::Winter` (`WinterOwn`), made by the
//! custom stage's create (`own_rules::sea_create`); every draw is a hash of the match's seed, the hazard and its
//! count, so no two icicles keep step and no gap repeats.
// Deviation: the beta has no winter hazards; every one here is the port's own (a custom map's).

use crate::Real;
use crate::State;
use crate::fighter::FighterId;
use crate::math::{max, min, narrow};
use crate::world::World;
use crate::world::own_rules::SeaOwn;
use crate::world::stage::StageOwn;

/// The pond's ice: a fast fall's landing on it cracks it (at `ICE_HARD_FALL` or more: a fast fall's impulse gives
/// at once the fast fall speed, 2900 on the roster), and a knocked-down fighter's (in hitstun) at `ICE_KNOCK_FALL`
/// or more. A plain jump lands at 2680 to 2900 (Taz, Shaggy, Bugs, Superman: the fall's terminal speed), as fast as a
/// fast fall, so speed alone would crack it at nearly every landing: a plain landing never cracks it, and a launch's
/// fall back in hitstun (capped at the terminal speed) is under the knocked-down landing's least speed, which only a
/// spike reaches.
// Unverified: the beta has no breakable ice; the thresholds are the port's own.
pub const ICE_HARD_FALL: Real = 2000.0;
pub const ICE_KNOCK_FALL: Real = 3000.0;
/// The pond's ice: the band over its top (units) in which a fighter's feet touch it, and the ticks from its break to
/// its refreeze (it waits on while a fighter is inside its box).
pub const ICE_TOUCH: Real = 40.0;
pub const ICE_REFREEZE: i32 = 480;

/// An icicle: its full length and half width (units), its tell's ticks, its fall's gravity and top speed (units a
/// second squared, a second), the ticks it lies shattered, its regrowth's ticks (drawn between the two) and its wait
/// full grown before its next tell (drawn between the two); the first wait after GO is drawn between `ICICLE_FIRST`
/// and the wait's longest.
pub const ICICLE_LEN: Real = 70.0;
pub const ICICLE_HALF: Real = 14.0;
pub const ICICLE_SHAKE: i32 = 60;
pub const ICICLE_GRAVITY: Real = 3000.0;
pub const ICICLE_FALL_MAX: Real = 2400.0;
pub const ICICLE_SHATTER: i32 = 30;
pub const ICICLE_REGROW: (i32, i32) = (600, 900);
pub const ICICLE_WAIT: (i32, i32) = (720, 2400);
pub const ICICLE_FIRST: i32 = 180;
/// An icicle's hit: [damage, base knockback, its scaling], the share of its way that is up, and the sound posted
/// on the fighter it hits (the `name!` in `fall`).
// Unverified: the beta has no icicles; the hit is picked small and the sound by its name (Superman's ice break).
pub const ICICLE_HIT: [Real; 3] = [6.0, 700.0, 2.0];
pub const ICICLE_LIFT: Real = 0.5;
pub const ICICLE_HIT_SOUND: &str = "sfx_cha_superman_icebreath_freeze_break";

/// The blizzard: the ticks from GO (or one gust's tell) to the next tell, drawn between the two; its tell, which
/// pushes nothing, and its push.
pub const BLIZZARD_EVERY: (i32, i32) = (1200, 2100);
pub const BLIZZARD_TELL: i32 = 90;
pub const BLIZZARD_PUSH: i32 = 240;
/// The blizzard's push on a free item (units a second squared) up to `BLIZZARD_ITEM_SPEED` its way, and on a
/// projectile flying free.
pub const BLIZZARD_ITEM_PUSH: Real = 900.0;
pub const BLIZZARD_ITEM_SPEED: Real = 700.0;
pub const BLIZZARD_PROJECTILE_PUSH: Real = 400.0;

/// The sleigh: the ticks from GO (or one crossing's start) to the next, drawn between the two; its bells ahead of
/// it, its crossing's ticks, and how far past the stage's sides it comes in and goes out (units).
pub const SLEIGH_EVERY: (i32, i32) = (1500, 2700);
pub const SLEIGH_BELLS: i32 = 120;
pub const SLEIGH_CROSS: i32 = 360;
pub const SLEIGH_PAST: Real = 1200.0;
/// The present: its fall's gravity and top speed, the ticks it lies before it opens, how far over where it lies the
/// item comes out (units), and the shares of the opens that are a Snowball and a Super Snowball (the rest one of
/// Random Items' list).
pub const PRESENT_GRAVITY: Real = 3000.0;
pub const PRESENT_FALL_MAX: Real = 2400.0;
pub const PRESENT_LIE: i32 = 30;
pub const PRESENT_ITEM_UP: Real = 60.0;
pub const PRESENT_SNOWBALL: Real = 0.45;
pub const PRESENT_SUPER: Real = 0.25;

// The draws' salts.
const SALT_ICICLE: u32 = 0x01C1_C1E5;
const SALT_BLIZZARD: u32 = 0xB112_2A7D;
const SALT_SLEIGH: u32 = 0x0051_E16B;
const SALT_PRESENT: u32 = 0x009E_5EA7;

/// The pond's ice in the match.
#[derive(State, Debug, Default)]
pub struct IceRun {
    /// The ice's solid (its index in `StageState::solids`), -1 with none.
    pub solid: i32,
    /// Its box (sim x, y), from its data: it never moves.
    pub left: Real,
    pub right: Real,
    pub bottom: Real,
    pub top: Real,
    pub cracks: u8,
    pub crack_x: [Real; 2],
    /// The tick of the last crack, break or refreeze, -1 for none.
    pub crack_at: i32,
    /// The tick it broke, -1 while whole.
    pub broke_at: i32,
    /// The players whose feet touched it last tick, a bit by their place in `World::players`.
    pub touch: u32,
    /// Each player's vertical speed at the end of last tick, by their place in `World::players`, and those fast
    /// falling then, a bit each.
    pub vy: Vec<Real>,
    pub fast: u32,
}

// An icicle's phase (`IcicleRun::phase`).
const GROW: u8 = 0;
const HANG: u8 = 1;
const SHAKE: u8 = 2;
const FALL: u8 = 3;
const SHATTERED: u8 = 4;

/// An icicle in the match.
#[derive(State, Copy, PartialEq, Debug, Default)]
pub struct IcicleRun {
    /// Its root (sim x, y).
    pub x: Real,
    pub root: Real,
    pub phase: u8,
    /// The tick its phase began, and the phase's length (a growth's or a wait's; ticks).
    pub at: i32,
    pub len: i32,
    /// Falling: its tip and its speed; shattered: where.
    pub tip: Real,
    pub vy: Real,
    /// Its cycles so far (the draws' count).
    pub n: u32,
    /// The player it hit on its last fall (its place in `World::players`), -1 for none; the players who dodged it
    /// on this fall, a bit each.
    pub hit: i32,
    pub dodged: u32,
}

/// The blizzard in the match.
#[derive(State, Copy, PartialEq, Debug, Default)]
pub struct BlizzardRun {
    /// The tick the next (or the current) gust's tell starts, its way and its count.
    pub at: i32,
    pub dir: Real,
    pub n: u32,
}

/// The sleigh in the match.
#[derive(State, Copy, PartialEq, Debug, Default)]
pub struct SleighRun {
    /// The tick it comes in sight on its next (or current) crossing, its way, where it drops its present (sim x; NaN
    /// until it comes in sight), and its count.
    pub at: i32,
    pub dir: Real,
    pub drop_x: Real,
    pub dropped: bool,
    pub n: u32,
}

/// A present falling or lying unopened.
#[derive(State, Copy, PartialEq, Debug, Default)]
pub struct PresentRun {
    pub x: Real,
    pub y: Real,
    pub vy: Real,
    /// The tick it dropped and the tick it landed (-1 while falling).
    pub dropped_at: i32,
    pub landed_at: i32,
}

/// (the port's own) A stage's winter state (`StageOwn::Winter`), with its sea's geysers' (`SeaOwn`) beside it.
#[derive(State, Debug, Default)]
pub struct WinterOwn {
    pub sea: SeaOwn,
    /// The match's own draw seed (off the World's stream's state at the create; nothing is drawn from it).
    pub seed: u32,
    /// Its clocks have started (the first tick after GO).
    pub begun: bool,
    pub ice: IceRun,
    pub icicles: Vec<IcicleRun>,
    pub blizzard: BlizzardRun,
    pub sleigh: SleighRun,
    pub present: Option<PresentRun>,
}

/// The winter state at the World's construction (the custom stage's create) and a reset: the ice whole, every icicle
/// hanging full grown, nothing scheduled. None on a stage without winter hazards.
pub fn winter_own(w: &World, sea: SeaOwn) -> Option<WinterOwn> {
    let wd = w.data.stage.winter.as_ref()?;
    let mut ice = IceRun { solid: -1, crack_at: -1, broke_at: -1, ..IceRun::default() };
    if let Some(name) = wd.ice.as_deref()
        && let Some((i, d)) = w.data.stage.solids.iter().flatten().enumerate().find(|(_, s)| s.name == name)
    {
        let (c, h) = (&d.center, &d.half_extent);
        ice.solid = i32::try_from(i).expect("a solid index");
        (ice.left, ice.right) = (narrow(-(c[1] + h[1])), narrow(-(c[1] - h[1])));
        (ice.bottom, ice.top) = (narrow(c[2] - h[2]), narrow(c[2] + h[2]));
    }
    let icicles = wd
        .icicles
        .iter()
        .map(|r| IcicleRun { x: narrow(-r[0]), root: narrow(r[1]), phase: HANG, hit: -1, ..IcicleRun::default() })
        .collect();
    // (the seed: the World's stream's state as the create finds it, mixed; the stream itself is not drawn)
    let seed = mix(w.rng.s.cast_unsigned() ^ 0x0057_1D7E);
    Some(WinterOwn { sea, seed, ice, icicles, ..WinterOwn::default() })
}

/// A reset (the stage's `reset`): the winter state made again and the ice's solid on.
pub fn winter_reset(w: &mut World) {
    let sea = match w.stage_run.as_mut().map(|r| &mut r.s) {
        Some(StageOwn::Winter(s)) => std::mem::take(&mut s.sea),
        _ => return,
    };
    let Some(s) = winter_own(w, sea) else { return };
    if let Ok(i) = u32::try_from(s.ice.solid) {
        crate::world::stage::stage_solid_enable(w, i, true);
    }
    if let Some(r) = w.stage_run.as_mut() {
        r.s = StageOwn::Winter(s);
    }
}

/// The stage's winter state, None without one.
fn own(w: &World) -> Option<&WinterOwn> {
    match w.stage_run.as_ref().map(|r| &r.s) {
        Some(StageOwn::Winter(s)) => Some(s),
        _ => None,
    }
}

fn own_mut(w: &mut World) -> Option<&mut WinterOwn> {
    match w.stage_run.as_mut().map(|r| &mut r.s) {
        Some(StageOwn::Winter(s)) => Some(s),
        _ => None,
    }
}

fn mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 16)
}

/// A draw of the hazard `salt`'s `n`th time (and its `k`th thing), the same on every machine.
fn draw(seed: u32, salt: u32, k: u32, n: u32) -> u32 {
    mix(seed ^ mix(salt ^ k.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(2_654_435_761)))
}

/// A draw in `lo..=hi`.
fn draw_in(seed: u32, salt: u32, k: u32, n: u32, (lo, hi): (i32, i32)) -> i32 {
    let span = (hi - lo + 1).cast_unsigned();
    lo + (draw(seed, salt, k, n) % span).cast_signed()
}

/// A draw in [0, 1).
fn draw_unit(seed: u32, salt: u32, k: u32, n: u32) -> Real {
    crate::math::real(draw(seed, salt, k, n) >> 8) * (1.0 / 16_777_216.0)
}

/// Ticks as a `Real`.
fn ticks(t: i32) -> Real {
    crate::math::real(t)
}

/// The hazards act: on, and after GO.
fn acting(w: &World) -> bool {
    w.setup.allow_hazards && !(w.setup.flow && !w.flow.match_started)
}

/// The ice's solid is on (whole).
fn ice_whole(w: &World, ice: &IceRun) -> bool {
    let Ok(i) = usize::try_from(ice.solid) else { return false };
    w.stage_run.as_ref().and_then(|r| r.solids.get(i)).is_some_and(|s| s.enabled)
}

/// Whether the whole ice keeps `f` out of the pond's water (`own_rules::submerged` / `immersed`): its middle over the
/// ice's bottom inside its span. A fighter a throw pushes into the slab is not in the water under it.
pub fn ice_keeps_dry(w: &World, f: FighterId) -> bool {
    if w.data.stage.winter.is_none() {
        return false;
    }
    let Some(s) = own(w) else { return false };
    let b = &w.fighter(f).body;
    s.ice.solid >= 0 && b.x >= s.ice.left && b.x <= s.ice.right && b.y >= s.ice.bottom && ice_whole(w, &s.ice)
}

/// The pond's ice as it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PondIce {
    /// Its extent across (sim x) and its top (sim y).
    pub left: Real,
    pub right: Real,
    pub top: Real,
    /// Cracks so far (0, 1; it breaks at the second).
    pub cracks: u8,
    /// Where each crack is (sim x), the first's then the second's; only the first `cracks` mean anything.
    pub crack_x: [Real; 2],
    /// Ticks since the last crack (or the break, or the refreeze; `Real::MAX` before any), for a crack's flash and
    /// the break's burst.
    pub crack_age: Real,
    /// Broken: 0 just broken (open water), rising to 1 as it refreezes; None while whole. It stays at 1 while a
    /// fighter is under its top in its span (the pond's floor included): the ice closes once none is.
    pub refreeze: Option<Real>,
}

/// The pond's ice, None on a stage without breakable ice (or with hazards off).
pub fn pond_ice_at(w: &World, part: Real) -> Option<PondIce> {
    let s = own(w).filter(|s| s.ice.solid >= 0 && w.setup.allow_hazards)?;
    let t = ticks(w.flow.tick) + part;
    let ice = &s.ice;
    let refreeze = (ice.broke_at >= 0).then(|| max(0.0, min((t - ticks(ice.broke_at)) / ticks(ICE_REFREEZE), 1.0)));
    Some(PondIce {
        left: ice.left,
        right: ice.right,
        top: ice.top,
        cracks: ice.cracks,
        crack_x: ice.crack_x,
        crack_age: if ice.crack_at < 0 { Real::MAX } else { max(t - ticks(ice.crack_at), 0.0) },
        refreeze,
    })
}

/// What an icicle is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IcicleState {
    /// Hanging; `grown` 0 (a stub) to 1 (full length).
    Hanging { grown: Real },
    /// Its tell: shaking, ticks since it began.
    Shaking { age: Real },
    /// Falling: its tip's height (sim y).
    Falling { tip: Real },
    /// Shattered where it landed or hit (sim y), ticks since.
    Shattered { y: Real, age: Real },
}

/// An icicle of the stage's `StageWinter.icicles`, in its order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icicle {
    /// Its root (sim x, sim y).
    pub x: Real,
    pub root: Real,
    pub state: IcicleState,
}

/// Every icicle of the stage, in `StageWinter.icicles`' order; empty without them.
pub fn icicles_at(w: &World, part: Real) -> Vec<Icicle> {
    let Some(s) = own(w) else { return Vec::new() };
    let t = ticks(w.flow.tick) + part;
    let still = !acting(w);
    s.icicles
        .iter()
        .map(|i| {
            let age = max(t - ticks(i.at), 0.0);
            let state = match i.phase {
                _ if still => IcicleState::Hanging { grown: 1.0 },
                GROW => IcicleState::Hanging { grown: max(0.0, min(age / ticks(i.len.max(1)), 1.0)) },
                SHAKE => IcicleState::Shaking { age },
                FALL => IcicleState::Falling { tip: i.tip + i.vy * crate::consts::DT * part },
                SHATTERED => IcicleState::Shattered { y: i.tip, age },
                _ => IcicleState::Hanging { grown: 1.0 },
            };
            Icicle { x: i.x, root: i.root, state }
        })
        .collect()
}

/// The blizzard while it blows (its tell included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blizzard {
    /// The way it blows: +1 toward sim +x, -1 toward -x.
    pub dir: Real,
    /// 0 to 1: rising through the tell, 1 while it pushes, falling at its end.
    pub strength: Real,
    /// Ticks since its tell began.
    pub age: Real,
    /// Still the tell: it pushes nothing yet.
    pub tell: bool,
}

/// The blizzard's push `age` ticks after its tell began: 0 through the tell, then ramping in and out as Wind's gust.
fn blizzard_blow(age: Real) -> Real {
    use crate::world::own_rules::{WIND_RAMP_IN, WIND_RAMP_OUT};
    let g = age - ticks(BLIZZARD_TELL);
    if g <= 0.0 { 0.0 } else { max(min(min(g / WIND_RAMP_IN, (ticks(BLIZZARD_PUSH) - g) / WIND_RAMP_OUT), 1.0), 0.0) }
}

/// The blizzard, None between gusts.
pub fn blizzard_at(w: &World, part: Real) -> Option<Blizzard> {
    let s = own(w).filter(|s| s.begun && acting(w) && w.data.stage.winter.as_ref().is_some_and(|d| d.blizzard))?;
    let age = ticks(w.flow.tick - s.blizzard.at) + part;
    if age < 0.0 || age >= ticks(BLIZZARD_TELL + BLIZZARD_PUSH) {
        return None;
    }
    let tell = age < ticks(BLIZZARD_TELL);
    let strength = if tell { age / ticks(BLIZZARD_TELL) } else { blizzard_blow(age) };
    Some(Blizzard { dir: s.blizzard.dir, strength, age, tell })
}

/// The sleigh while it crosses the sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sleigh {
    /// Where it is (sim x, sim y) and the way it flies (+1 / -1 in sim x).
    pub x: Real,
    pub y: Real,
    pub dir: Real,
    /// Ticks since it came in sight (its bells start before, at `-SLEIGH_BELLS`).
    pub age: Real,
    /// Its present has dropped.
    pub dropped: bool,
}

/// The sleigh's crossing, from `l` to `r` (sim x): the stage's floor and solids, `SLEIGH_PAST` wider each side.
fn sleigh_span(w: &World) -> (Real, Real) {
    let fl = &w.data.stage.floor;
    let boxes = std::iter::once((&fl.center, &fl.half_extent))
        .chain(w.data.stage.solids.iter().flatten().map(|s| (&s.center, &s.half_extent)));
    let (mut l, mut r) = (Real::MAX, Real::MIN);
    for (c, h) in boxes {
        l = min(l, narrow(-(c[1] + h[1])));
        r = max(r, narrow(-(c[1] - h[1])));
    }
    (l - SLEIGH_PAST, r + SLEIGH_PAST)
}

/// The sleigh's place `age` ticks after it came in sight (before it while its bells ring).
fn sleigh_x(w: &World, s: &SleighRun, age: Real) -> Real {
    let (l, r) = sleigh_span(w);
    let k = age / ticks(SLEIGH_CROSS);
    if s.dir > 0.0 { l + (r - l) * k } else { r - (r - l) * k }
}

/// The sleigh, None while it is not crossing.
pub fn sleigh_at(w: &World, part: Real) -> Option<Sleigh> {
    let height = w.data.stage.winter.as_ref()?.sleigh?;
    let s = own(w).filter(|s| s.begun && acting(w))?;
    let age = ticks(w.flow.tick - s.sleigh.at) + part;
    if age < -ticks(SLEIGH_BELLS) || age >= ticks(SLEIGH_CROSS) {
        return None;
    }
    let x = sleigh_x(w, &s.sleigh, age);
    Some(Sleigh { x, y: narrow(height), dir: s.sleigh.dir, age, dropped: s.sleigh.dropped })
}

/// A wrapped present falling or lying unopened (sim x, sim y, ticks since it dropped); None when there is none.
pub fn present_at(w: &World, part: Real) -> Option<(Real, Real, Real)> {
    let p = own(w).filter(|_| acting(w))?.present?;
    let y = if p.landed_at < 0 { p.y + p.vy * crate::consts::DT * part } else { p.y };
    Some((p.x, y, max(ticks(w.flow.tick - p.dropped_at) + part, 0.0)))
}

// ---- the tick

/// The winter hazards' tick, in the world's latent pass behind the stage sea's (`own_rules::own_rules_latent`, which
/// skips it before GO and after the match): the ice's landings, cracks, break and refreeze, the icicles, the
/// blizzard's push, and the sleigh with its present. Nothing with the Hazards switch off.
pub(crate) fn tick(w: &mut World) {
    if w.data.stage.winter.is_none() || !w.setup.allow_hazards || own(w).is_none() {
        return;
    }
    begin(w);
    ice(w);
    icicles(w);
    blizzard(w);
    sleigh(w);
    present(w);
}

/// The first tick after GO: every clock starts from it.
fn begin(w: &mut World) {
    let t = w.flow.tick;
    let Some(s) = own_mut(w).filter(|s| !s.begun) else { return };
    s.begun = true;
    let seed = s.seed;
    for (k, i) in s.icicles.iter_mut().enumerate() {
        let k = u32::try_from(k).expect("a short list");
        (i.phase, i.at, i.n) = (HANG, t, 1);
        i.len = draw_in(seed, SALT_ICICLE, k, 0, (ICICLE_FIRST, ICICLE_WAIT.1));
    }
    s.blizzard = blizzard_run(seed, 0, t);
    let mut sl = SleighRun::default();
    next_crossing(seed, &mut sl, t);
    s.sleigh = sl;
}

/// The `n`th gust's schedule: its tell `BLIZZARD_EVERY` after `from`, its way drawn.
fn blizzard_run(seed: u32, n: u32, from: i32) -> BlizzardRun {
    let at = from + draw_in(seed, SALT_BLIZZARD, 0, n, BLIZZARD_EVERY);
    let dir = if draw(seed, SALT_BLIZZARD, 1, n) & 1 == 1 { 1.0 } else { -1.0 };
    BlizzardRun { at, dir, n }
}

/// The sleigh's next crossing, `SLEIGH_EVERY` after `from`, its way drawn (its count up by one).
fn next_crossing(seed: u32, s: &mut SleighRun, from: i32) {
    let n = s.n;
    s.at = from + draw_in(seed, SALT_SLEIGH, 0, n, SLEIGH_EVERY);
    s.dir = if draw(seed, SALT_SLEIGH, 1, n) & 1 == 1 { 1.0 } else { -1.0 };
    s.drop_x = Real::NAN;
    s.dropped = false;
    s.n = n + 1;
}

/// The highest top (sim y) at `x` at or under `y`: the main floor, a floor solid that is on, a pass-through
/// platform; None over none.
pub(crate) fn top_under(w: &World, x: Real, y: Real) -> Option<Real> {
    let mut best: Option<Real> = None;
    let mut take = |l: Real, r: Real, top: Real| {
        if x >= l && x <= r && top <= y && best.is_none_or(|b| top > b) {
            best = Some(top);
        }
    };
    let g = &w.stage.ground;
    take(narrow(g.left), narrow(g.right), narrow(g.top));
    if let Some(run) = w.stage_run.as_ref() {
        for b in &run.boxes {
            let s = &run.solids[b.solid as usize];
            if s.rotation.angle.is_some() && s.enabled && b.flags & crate::world::stage::SOLID_FLOOR != 0 {
                crate::fighter::traces::with_poly(w, b.solid, |p| {
                    let (_, h) = mvs_collision::solids::poly_floor(&p.poly, s.m.dx, s.m.dy, x, 0.);
                    if h.is_finite() {
                        take(x, x, narrow(h));
                    }
                });
                continue;
            }
            if b.dead || b.ignores(run) || b.flags & crate::world::stage::SOLID_FLOOR == 0 {
                continue;
            }
            let g = b.ground(run);
            take(narrow(g.left), narrow(g.right), narrow(g.top));
        }
    }
    for p in &w.stage.stage_platforms {
        take(p.left, p.right, p.top);
    }
    best
}

/// `f`'s feet touch the ice (`ice`'s box): standing on it, or over its span with its feet within `ICE_TOUCH` over
/// its top and not falling (a landing has stopped it, a bounce turned it).
fn touches_ice(w: &World, f: FighterId, ice: &IceRun) -> bool {
    let fr = w.fighter(f);
    let b = &fr.body;
    if b.x < ice.left || b.x > ice.right {
        return false;
    }
    let based = match fr.platforms.base {
        Some(crate::fighter::PlatformRef::Solid(i)) => w
            .stage_run
            .as_ref()
            .and_then(|r| r.boxes.get(i as usize))
            .is_some_and(|x| i32::try_from(x.solid).ok() == Some(ice.solid)),
        _ => false,
    };
    let feet = b.y - crate::fighter::body::cap_half(w, f);
    (b.on_floor && based) || (feet >= ice.top - 8.0 && feet <= ice.top + ICE_TOUCH && b.vy >= 0.0)
}

/// `f`'s capsule is under the ice's top inside its span: in its box or in the water under it down to the pond's
/// floor (a fighter standing on the floor would be shut in by the ice closing over it).
fn under_ice(w: &World, f: FighterId, ice: &IceRun) -> bool {
    let b = &w.fighter(f).body;
    let (half, rad) = (crate::fighter::body::cap_half(w, f), crate::fighter::body::cap_radius(w, f));
    b.x + rad > ice.left && b.x - rad < ice.right && b.y - half < ice.top
}

/// The pond's ice: while whole, a live player's landing on it (its feet come to touch it) from a fast fall at
/// `ICE_HARD_FALL` or more, or in hitstun at `ICE_KNOCK_FALL` or more, cracks it where it lands; the second crack breaks it (its solid off: whoever
/// stood on it drops into the water). Broken, it refreezes `ICE_REFREEZE` ticks later once no live fighter is under
/// its top in its span (it waits for them to swim out rather than lift them, the pond's floor included).
fn ice(w: &mut World) {
    let t = w.flow.tick;
    let Some(s) = own(w) else { return };
    if s.ice.solid < 0 {
        return;
    }
    let mut ice = IceRun { vy: Vec::new(), ..s.ice };
    let vy_last = s.ice.vy.clone();
    let solid = u32::try_from(ice.solid).expect("a solid index");
    if ice.broke_at >= 0 {
        let nobody = w.players.iter().all(|&f| w.fighter(f).life.dead > 0.0 || !under_ice(w, f, &ice));
        if t - ice.broke_at >= ICE_REFREEZE && nobody {
            crate::world::stage::stage_solid_enable(w, solid, true);
            (ice.broke_at, ice.cracks, ice.crack_at, ice.touch) = (-1, 0, t, 0);
        }
    } else {
        let mut touch = 0u32;
        for k in 0..w.players.len().min(32) {
            let f = w.players[k];
            let bit = 1u32 << k;
            if w.fighter(f).life.dead > 0.0 || !touches_ice(w, f, &ice) {
                continue;
            }
            touch |= bit;
            if ice.touch & bit != 0 || ice.broke_at >= 0 {
                continue;
            }
            let fall = -vy_last.get(k).copied().unwrap_or(0.0);
            let hard = if crate::fighter::in_hitstun(w, f) {
                fall >= ICE_KNOCK_FALL
            } else {
                ice.fast & bit != 0 && fall >= ICE_HARD_FALL
            };
            if !hard {
                continue;
            }
            let x = max(ice.left, min(w.fighter(f).body.x, ice.right));
            ice.crack_x[usize::from(ice.cracks.min(1))] = x;
            ice.cracks += 1;
            ice.crack_at = t;
            if ice.cracks >= 2 {
                ice.broke_at = t;
                crate::world::stage::stage_solid_enable(w, solid, false);
            }
        }
        ice.touch = if ice.broke_at >= 0 { 0 } else { touch };
    }
    ice.vy = w.players.iter().map(|&f| w.fighter(f).body.vy).collect();
    ice.fast = 0;
    for (k, &f) in w.players.iter().enumerate().take(32) {
        if w.fighter(f).fast_fall.fast_falling {
            ice.fast |= 1u32 << k;
        }
    }
    if let Some(s) = own_mut(w) {
        s.ice = ice;
    }
}

/// The icicles, each on its own cycle: hanging (`ICICLE_WAIT`), its tell (`ICICLE_SHAKE`), the fall, shattered
/// (`ICICLE_SHATTER`), regrowing (`ICICLE_REGROW`). A falling icicle shatters at the first top under it or under the
/// blast box, or on the first live player it touches, whom it hits once (`ICICLE_HIT`, away from its middle and up
/// by `ICICLE_LIFT`); a fighter with no collision or no hit is passed, an invulnerable one dodges it (once a fall).
fn icicles(w: &mut World) {
    let t = w.flow.tick;
    let Some(s) = own(w) else { return };
    let (seed, n) = (s.seed, s.icicles.len());
    for k in 0..n {
        let Some(mut i) = own(w).and_then(|s| s.icicles.get(k).copied()) else { return };
        let kk = u32::try_from(k).expect("a short list");
        match i.phase {
            GROW if t - i.at >= i.len => {
                (i.phase, i.at) = (HANG, t);
                i.len = draw_in(seed, SALT_ICICLE, kk, i.n * 2 + 1, ICICLE_WAIT);
            }
            HANG if t - i.at >= i.len => (i.phase, i.at) = (SHAKE, t),
            SHAKE if t - i.at >= ICICLE_SHAKE => {
                (i.phase, i.at, i.tip, i.vy, i.hit, i.dodged) = (FALL, t, i.root - ICICLE_LEN, 0.0, -1, 0);
            }
            FALL => fall(w, &mut i, t),
            SHATTERED if t - i.at >= ICICLE_SHATTER => {
                (i.phase, i.at) = (GROW, t);
                i.len = draw_in(seed, SALT_ICICLE, kk, i.n * 2, ICICLE_REGROW);
                i.n += 1;
            }
            _ => {}
        }
        if let Some(s) = own_mut(w) {
            s.icicles[k] = i;
        }
    }
}

/// One tick of a falling icicle.
fn fall(w: &mut World, i: &mut IcicleRun, t: i32) {
    use crate::fighter::moves::V2;
    let dt = crate::consts::DT;
    let was = i.tip;
    i.vy = max(i.vy - ICICLE_GRAVITY * dt, -ICICLE_FALL_MAX);
    i.tip += i.vy * dt;
    // (what it passed this tick: from its top before the move down to its tip now)
    let (l, r, bottom, top) = (i.x - ICICLE_HALF, i.x + ICICLE_HALF, i.tip, was + ICICLE_LEN);
    for k in 0..w.players.len().min(32) {
        let f = w.players[k];
        let bit = 1u32 << k;
        if w.fighter(f).life.dead > 0.0 || i.dodged & bit != 0 {
            continue;
        }
        let b = &w.fighter(f).body;
        let (fx, fy) = (b.x, b.y);
        let (half, rad) = (crate::fighter::body::cap_half(w, f), crate::fighter::body::cap_radius(w, f));
        if fx + rad < l || fx - rad > r || fy + half < bottom || fy - half > top {
            continue;
        }
        if crate::fighter::no_collision(w, f) || crate::fighter::no_hit(w, f) {
            continue;
        }
        if crate::fighter::invulnerable(w, f) {
            dodged(w, f, i.x, i.tip);
            i.dodged |= bit;
            continue;
        }
        let ox = fx - i.x;
        let dir = if ox == 0.0 {
            V2 { x: 0.0, y: 1.0 }
        } else {
            let side = if ox > 0.0 { 1.0 } else { -1.0 };
            let n = (1.0 + ICICLE_LIFT * ICICLE_LIFT).sqrt();
            V2 { x: side / n, y: ICICLE_LIFT / n }
        };
        crate::world::own_rules::rule_hit(
            w,
            f,
            crate::name!("Frost_Icicle"),
            ICICLE_HIT,
            dir,
            crate::name!("sfx_cha_superman_icebreath_freeze_break"),
        );
        i.hit = i32::try_from(k).expect("a player's place");
        (i.phase, i.at, i.vy) = (SHATTERED, t, 0.0);
        i.tip = max(i.tip, fy - half);
        return;
    }
    if let Some(y) = top_under(w, i.x, was).filter(|&y| i.tip <= y) {
        (i.phase, i.at, i.tip, i.vy) = (SHATTERED, t, y, 0.0);
    } else if i.tip < w.stage.blast.bottom {
        (i.phase, i.at, i.tip, i.vy) = (SHATTERED, t, w.stage.blast.bottom, 0.0);
    }
}

/// An invulnerable fighter under a falling icicle: a dodge of it (DODGED, the dodge's count), as of a dealer no
/// list holds (`dealer_dodged`), owned by the fighter itself.
fn dodged(w: &mut World, f: FighterId, x: Real, y: Real) {
    let d = crate::combat::perks::PerkDealer {
        cls: crate::name!("Frost_Icicle"),
        owner: f,
        p: mvs_data::value::Props::default(),
        attack_id: 0,
        hit: crate::combat::HitPacket::default(),
        x,
        y,
        facing: 1.0,
        charge: None,
        buff_actor: false,
        dodge: std::cell::RefCell::new(None),
    };
    let tick = w.flow.tick;
    crate::fighter::control::dealer_dodged(w, &d, f, 0, ICICLE_HIT[1], tick);
}

/// The blizzard: through a gust's push, Wind's push on the live players (`own_rules::push_fighters`) and a push its
/// way on a free item and a free projectile; behind a gust, the next is scheduled.
fn blizzard(w: &mut World) {
    if !w.data.stage.winter.as_ref().is_some_and(|d| d.blizzard) {
        return;
    }
    let t = w.flow.tick;
    let Some(s) = own(w) else { return };
    let (seed, b) = (s.seed, s.blizzard);
    if t - b.at >= BLIZZARD_TELL + BLIZZARD_PUSH {
        let next = blizzard_run(seed, b.n + 1, b.at);
        if let Some(s) = own_mut(w) {
            s.blizzard = next;
        }
        return;
    }
    let age = ticks(t - b.at);
    let blow = if age < 0.0 { 0.0 } else { blizzard_blow(age) };
    if blow <= 0.0 {
        return;
    }
    crate::world::own_rules::push_fighters(w, b.dir, blow);
    let dt = crate::consts::DT;
    let ids: Vec<_> = w.actors.items.ids().collect();
    for id in ids {
        let Some(it) = w.actors.items.get_mut(id) else { continue };
        if it.dead || it.held || it.flying || it.mobility.is_some() || it.no_collision == Some(true) {
            continue;
        }
        if it.vx * b.dir < BLIZZARD_ITEM_SPEED {
            it.vx = b.dir * min(it.vx * b.dir + BLIZZARD_ITEM_PUSH * blow * dt, BLIZZARD_ITEM_SPEED);
        }
    }
    let ids: Vec<_> = w.actors.projectiles.ids().collect();
    for id in ids {
        let Some(p) = w.actors.projectiles.get_mut(id) else { continue };
        if p.dead || p.attached || !p.moving {
            continue;
        }
        p.vx += b.dir * BLIZZARD_PROJECTILE_PUSH * blow * dt;
    }
}

/// The sleigh: its bells wait while a present lies unopened; as it comes in sight its present's place is drawn in
/// the stage's first item area (the stage's middle without one); passing it, it drops its present there (only in a
/// match with items); behind its crossing, the next is scheduled.
fn sleigh(w: &mut World) {
    let Some(height) = w.data.stage.winter.as_ref().and_then(|d| d.sleigh) else { return };
    let t = w.flow.tick;
    let Some(s) = own(w) else { return };
    let (seed, mut sl, waiting) = (s.seed, s.sleigh, s.present.is_some());
    if t - sl.at >= SLEIGH_CROSS {
        let from = sl.at;
        next_crossing(seed, &mut sl, from);
    }
    if waiting && t == sl.at - SLEIGH_BELLS {
        sl.at += 1; // (never while a present is unopened: its bells wait a tick)
    }
    if t >= sl.at && sl.drop_x.is_nan() {
        let (l, r) = sleigh_span(w);
        let (al, ar) = w.data.spawn_areas.first().map_or((l + SLEIGH_PAST, r - SLEIGH_PAST), |a| {
            let (c, e) = (a.origin.get(1).copied().unwrap_or(0.0), a.extent.get(1).copied().unwrap_or(0.0));
            (narrow(-(c + e)), narrow(-(c - e)))
        });
        sl.drop_x = al + (ar - al) * draw_unit(seed, SALT_SLEIGH, 2, sl.n);
    }
    let mut drop = None;
    if t >= sl.at && !sl.dropped && t - sl.at < SLEIGH_CROSS {
        let x = sleigh_x(w, &sl, ticks(t - sl.at));
        if (x - sl.drop_x) * sl.dir >= 0.0 {
            sl.dropped = true;
            if crate::setup::items_on(&w.setup) {
                drop = Some(PresentRun { x: sl.drop_x, y: narrow(height), vy: 0.0, dropped_at: t, landed_at: -1 });
            }
        }
    }
    if let Some(s) = own_mut(w) {
        s.sleigh = sl;
        if drop.is_some() {
            s.present = drop;
        }
    }
}

/// The present: it falls to the first top under it (lost under the blast box), lies `PRESENT_LIE` ticks (falling
/// again should its top go), then opens into an item over where it lies.
fn present(w: &mut World) {
    let t = w.flow.tick;
    let Some(s) = own(w) else { return };
    let Some(mut p) = s.present else { return };
    let (seed, n) = (s.seed, s.sleigh.n);
    let dt = crate::consts::DT;
    if p.landed_at >= 0 && top_under(w, p.x, p.y + 1.0).is_none_or(|y| y < p.y - 1.0) {
        p.landed_at = -1;
    }
    let mut keep = Some(p);
    if p.landed_at < 0 {
        p.vy = max(p.vy - PRESENT_GRAVITY * dt, -PRESENT_FALL_MAX);
        let y = p.y + p.vy * dt;
        match top_under(w, p.x, p.y) {
            Some(top) if y <= top => (p.y, p.vy, p.landed_at) = (top, 0.0, t),
            _ => p.y = y,
        }
        keep = (p.y >= w.stage.blast.bottom).then_some(p);
    } else if t - p.landed_at >= PRESENT_LIE {
        keep = None;
    }
    if let Some(s) = own_mut(w) {
        s.present = keep;
    }
    if keep.is_none() && p.landed_at >= 0 {
        open(w, p.x, p.y + PRESENT_ITEM_UP, seed, n);
    }
}

/// The present's item at (`x`, `y`), drawn off the crossing's count `n`: a Snowball, a Super Snowball, else one of
/// Random Items' list (the item area's, else Projectile Party's thrown items).
fn open(w: &mut World, x: Real, y: Real, seed: u32, n: u32) {
    let u = draw_unit(seed, SALT_PRESENT, 0, n);
    let cls = if u < PRESENT_SNOWBALL {
        Some(crate::name!("Item_Snowball_C"))
    } else if u < PRESENT_SNOWBALL + PRESENT_SUPER {
        Some(crate::name!("Item_SuperSnowball_C"))
    } else {
        let list: Vec<crate::names::Name> = match w.item_area.as_ref().filter(|a| !a.items.is_empty()) {
            Some(a) => a.items.clone(),
            None => crate::world::own_rules::THROWN.iter().filter_map(|c| w.names.get(c)).collect(),
        };
        let len = u32::try_from(list.len()).expect("a short list");
        (len > 0).then(|| list[usize::try_from(draw(seed, SALT_PRESENT, 1, n) % len).expect("an index")])
    };
    let Some(cls) = cls else { return };
    match crate::world::items::area_item_src(w, cls) {
        Some(src) => {
            crate::world::items::spawn_area_item(w, cls, src, x, y);
        }
        None => {
            let c = w.names.str(cls).to_owned();
            crate::fighter::common::warn_text(w, &format!("Frostfall's present: item class {c} not ported (skipped)"));
        }
    }
}
