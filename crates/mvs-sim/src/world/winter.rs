//! (the port's own) A stage's winter hazards (`mvs_data::stage::StageWinter`, Frostfall Village's): the pond's ice
//! that cracks, breaks and refreezes, icicles that shake, fall and grow back, the blizzard's gusts, and the sleigh
//! whose present drops an item. The beta has none of them.
//!
//! The views (`*_at`) are what the picture and the sound read, `part` of a tick after this one; the sim's own rules
//! fill them in. Every one is None (or empty) on a stage without its hazard, with the Hazards switch off, and before
//! GO. The match's state of a hazard that is not a function of the tick lives in `StageOwn::Winter`.

use crate::Real;
use crate::world::World;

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
    /// Ticks since the last crack (or the break), for a crack's flash and the break's burst.
    pub crack_age: Real,
    /// Broken: 0 just broken (open water), rising to 1 as it refreezes; None while whole.
    pub refreeze: Option<Real>,
}

/// The pond's ice, None on a stage without breakable ice (or with hazards off).
pub fn pond_ice_at(w: &World, part: Real) -> Option<PondIce> {
    let _ = (w, part);
    None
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
    let _ = (w, part);
    Vec::new()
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

/// The blizzard, None between gusts.
pub fn blizzard_at(w: &World, part: Real) -> Option<Blizzard> {
    let _ = (w, part);
    None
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

/// The sleigh, None while it is not crossing.
pub fn sleigh_at(w: &World, part: Real) -> Option<Sleigh> {
    let _ = (w, part);
    None
}

/// A wrapped present falling or lying unopened (sim x, sim y, ticks since it dropped); None when there is none.
pub fn present_at(w: &World, part: Real) -> Option<(Real, Real, Real)> {
    let _ = (w, part);
    None
}
