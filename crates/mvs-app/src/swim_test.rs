//! (the port's own, dev) `--swim-test`: the players' inputs of a Flood match scripted, so the swim pose
//! (`mvs_view::swim`) can be pictured. Once the water is up each player runs off the first player's end of the main
//! floor into the deep water and floats there; once all are in, each floats at rest, swims out and back in, dives,
//! strokes under the water, floats up, strokes at the surface and rests, each next player `LAG` ticks later, so one
//! picture holds two states.

use mvs_sim::World;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::world::own_rules::water;

/// The script's steps, from the tick every player is in deep water (and `LAG` a player): (its first tick, the
/// stick's x (above 0 away from the floor) and y, a jump press on that first tick).
const STEPS: [(i32, mvs_sim::Real, mvs_sim::Real, bool); 10] = [
    (0, 0.0, 0.0, false),
    (120, 1.0, 0.0, false),
    (150, 0.0, 0.0, false),
    (200, -1.0, 0.0, false),
    (240, 0.0, 0.0, false),
    (300, 0.0, -1.0, false),
    (330, 0.0, 0.0, false),
    (345, 0.0, 0.0, true),
    (470, 0.0, 0.0, true),
    (471, 0.0, 0.0, false),
];
/// How much later each next player's script runs (ticks).
const LAG: i32 = 60;
/// How far past the floor's end (cm) a player goes into the deep water; the first player `APART` farther, so the
/// two float apart.
const PAST: f64 = 150.0;
const APART: f64 = 300.0;

/// The script's clocks: the tick the water settled, whether each player is in deep water, the tick all were.
#[derive(Debug, Default)]
pub struct SwimTest {
    from: Option<i32>,
    deep: Vec<bool>,
    all: Option<i32>,
    /// The way off the floor (sim x sign): the first player's end.
    out: f32,
}

impl SwimTest {
    /// Player `slot`'s input of the coming step.
    pub fn input(&mut self, w: &World, slot: usize) -> InputState {
        let tick = w.flow.tick;
        let g = &w.stage.ground;
        if self.from.is_none() && water(w).is_some_and(|wa| wa.risen >= 1.0) {
            self.from = Some(tick);
            let x0 = f64::from(w.fighter(w.players[0]).body.x);
            self.out = if x0 < (g.left + g.right) / 2.0 { -1.0 } else { 1.0 };
            let b = &w.stage.blast;
            eprintln!(
                "mvs: --swim-test: the water settled at tick {tick}; floor {} .. {} top {}, blast {} .. {} bottom {}",
                g.left, g.right, g.top, b.left, b.right, b.bottom
            );
        }
        let Some(from) = self.from else { return NO_INPUT };
        if tick - from < LAG * i32::try_from(slot).unwrap_or(0) {
            return NO_INPUT;
        }
        self.deep.resize(w.players.len(), false);
        let fi = w.fighter(w.players[slot]);
        let past = if self.out < 0.0 { g.left - f64::from(fi.body.x) } else { f64::from(fi.body.x) - g.right };
        if !self.deep[slot] {
            if past > PAST + if slot == 0 { APART } else { 0.0 } {
                self.deep[slot] = true;
                eprintln!("mvs: --swim-test: player {slot} in deep water at tick {tick}");
            }
            return InputState { x: self.out, ..NO_INPUT };
        }
        if self.all.is_none() && self.deep.iter().all(|&d| d) {
            self.all = Some(tick);
            eprintln!("mvs: --swim-test: the script starts at tick {tick}");
        }
        // At rest the stick brakes a sideways drift: a fighter in the water keeps its speed with the stick let go.
        let brake = if fi.body.vx.abs() > 40.0 { (-fi.body.vx / 300.0).clamp(-1.0, 1.0) } else { 0.0 };
        let Some(all) = self.all else { return InputState { x: brake, ..NO_INPUT } };
        let t = tick - all - LAG * i32::try_from(slot).unwrap_or(0);
        let Some(&(start, x, y, jump)) = STEPS.iter().rev().find(|s| s.0 <= t) else {
            return InputState { x: brake, ..NO_INPUT };
        };
        // (a stick at 0 brakes; never -0, which holds the stick left)
        let x = if x == 0.0 { brake } else { x * self.out };
        InputState { x, y, jump: jump && t == start, ..NO_INPUT }
    }
}
