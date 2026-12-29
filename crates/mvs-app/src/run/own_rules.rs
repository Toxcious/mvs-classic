//! The port's own rules as drawn this frame: lava, flood, wind and the like, read from the World.

#[allow(clippy::wildcard_imports)]
use super::*;

/// Leave the splash at the hit. Interpolate the fighter separately so the shield and healing travel with them.
pub(super) fn wheel_pulses(w: &World, alpha: f32, pulses: &mut Vec<mvs_render::wheel_fx::Pulse>) {
    let Some(wheel) = &w.wheel else { return };
    use mvs_sim::world::wheel_combat::{OVERLOAD, TRICK};
    for c in &wheel.combat.cues {
        let slot = usize::try_from(c.slot).expect("a player slot");
        let f = w.fighter(w.players[slot]);
        if f.life.dead > 0.0 {
            continue;
        }
        let b = &f.body;
        let x = b.prev_x + (b.x - b.prev_x) * alpha;
        let y = b.prev_y + (b.y - b.prev_y) * alpha;
        let age = (mvs_sim::real(w.flow.tick - c.tick) + alpha - 1.0).max(0.0);
        pulses.push(mvs_render::wheel_fx::Pulse {
            kind: if c.kind == TRICK { OVERLOAD } else { c.kind },
            origin: [-c.x, c.y],
            fighter: [-x, y],
            age: age * mvs_sim::consts::DT,
        });
    }
}

/// The port's own Rising Lava as drawn this frame: its surface between the last two ticks, None while it is off or
/// at rest on the blast box's bottom.
pub(super) fn lava_at(w: &World, alpha: f32, time: f32) -> Option<mvs_render::lava::LavaAt> {
    let level = mvs_sim::world::own_rules::lava_level_at(w, alpha - 1.0)?;
    let b = &w.stage.blast;
    (level > b.bottom + 1.0).then(|| mvs_render::lava::LavaAt {
        level: f64::from(level),
        // (sim x is UE -Y)
        middle: -f64::from(b.left + b.right) / 2.0,
        time,
    })
}

/// The port's own Wind as drawn this frame: its gust between the last two ticks, None between gusts.
pub(super) fn wind_at(w: &World, alpha: f32, time: f32) -> Option<mvs_render::wind::WindAt> {
    use mvs_sim::world::own_rules::{WIND_WARN, gust_at};
    let g = gust_at(w, alpha - 1.0)?;
    let s = mvs_sim::consts::DT;
    #[allow(clippy::cast_precision_loss)]
    Some(mvs_render::wind::WindAt { age: g.age * s, blow: g.blow, dir: g.dir, warn: WIND_WARN as f32 * s, time })
}

/// The port's own Black Hole as drawn this frame: between the last two ticks, None while it is off.
pub(super) fn hole_at(w: &World, alpha: f32, time: f32) -> Option<mvs_render::hole::HoleAt> {
    use mvs_sim::world::own_rules::{HOLE_CORE, hole_at};
    let h = hole_at(w, alpha - 1.0).filter(|h| h.open > 0.0)?;
    // (sim x is UE -Y; the fighters' plane is UE X 0)
    Some(mvs_render::hole::HoleAt { at: [0.0, -f64::from(h.x), f64::from(h.y)], core: HOLE_CORE, open: h.open, time })
}

/// The port's own Flood or Storm Flood as drawn this frame: the water between the last two ticks and the fighters
/// whose middle crossed its surface in the last tick (their splashes), None while no flood is on or it is down at
/// the blast box's bottom. A stage's own sea is the same water, always risen, with its tide's turn and wet line and
/// its geyser.
pub(super) fn flood_at(w: &World, alpha: f32, time: f32) -> Option<mvs_render::flood::FloodAt> {
    use mvs_render::flood::{Crossing, FloodAt, FloodStyle};
    use mvs_sim::world::own_rules::{WATER_RISE_TICKS, WaterStyle, geyser_at, water_at};
    let wa = water_at(w, alpha - 1.0).filter(|wa| wa.risen > 0.0)?;
    let s = mvs_sim::consts::DT;
    let b = &w.stage.blast;
    let mut crossings = [None; 8];
    if let (Some(now), Some(was)) = (water_at(w, 0.0), water_at(w, -1.0)) {
        let mut k = 0;
        for (i, &f) in w.players.iter().enumerate() {
            let fi = w.fighter(f);
            let (y, py) = (fi.body.y, fi.body.prev_y);
            // (a fighter the water rose past, standing, makes no splash)
            let crossed = (py - was.level) * (y - now.level) < 0.0 && (y - py).abs() > 4.0;
            // (only where the water is: a stage's sea with banks has none past them)
            if fi.life.dead != 0.0 || !crossed || !now.covers(fi.body.x) || k == crossings.len() {
                continue;
            }
            crossings[k] = Some(Crossing {
                key: u32::try_from(i).unwrap_or(u32::MAX),
                tick: w.flow.tick,
                // (sim x is UE -Y)
                y: -fi.body.x,
                speed: (y - py).abs() / s,
            });
            k += 1;
        }
    }
    let ice = mvs_sim::world::winter::pond_ice_at(w, alpha - 1.0);
    // (the pond's ice breaking: a splash out of each crack it broke at, the tick it broke, read at the tick's own
    // time so the key holds from frame to frame; kept apart from the fighters' keys)
    if let Some(p) = ice.filter(|p| p.refreeze.is_some() && p.crack_age * s < BREAK_SPLASH_S) {
        #[allow(clippy::cast_possible_truncation)]
        let tick =
            w.flow.tick - mvs_sim::world::winter::pond_ice_at(w, 0.0).map_or(0.0, |q| q.crack_age).round() as i32;
        let free = crossings.iter_mut().filter(|c| c.is_none());
        for (n, (c, &x)) in free.zip(&p.crack_x).enumerate() {
            *c = Some(Crossing { key: BREAK_KEY + u32::try_from(n).unwrap_or(0), tick, y: -x, speed: BREAK_SPEED });
        }
    }
    #[allow(clippy::cast_precision_loss)]
    Some(FloodAt {
        style: match wa.style {
            WaterStyle::Tropical => FloodStyle::Tropical,
            WaterStyle::Storm => FloodStyle::Storm,
            WaterStyle::Ice => FloodStyle::Ice,
        },
        level: f64::from(wa.level),
        middle: -f64::from(b.left + b.right) / 2.0,
        risen: wa.risen,
        age: wa.age * s,
        rise: WATER_RISE_TICKS as f32 * s,
        time,
        crossings,
        sea: w.data.stage.sea.as_ref().map(|sea| sea_at(w, sea, alpha, wa.age)),
        // (sim x is UE -Y)
        geyser: geyser_at(w, alpha - 1.0).map(|g| mvs_render::flood::GeyserAt { y: -g.x, age: g.age * s }),
        across: across(wa.left, wa.right),
        ice_break: ice.map(|p| ice_break(&p)),
        top: ice_top(&w.data.stage).or(ice.map(|p| f64::from(p.top))),
    })
}

/// (the port's own) The pond's ice breaking's splashes: their keys (past any fighter's), how long after the break
/// they are made (s) and the crossing speed each is drawn as (cm/s).
pub(super) const BREAK_KEY: u32 = 100;
pub(super) const BREAK_SPLASH_S: f32 = 0.25;
pub(super) const BREAK_SPEED: f32 = 1100.0;

/// The pond's ice as the look takes it (sim x = -UE Y; ticks to seconds): open water across the pond once it
/// broke, closing as it refreezes, and its cracks.
pub(super) fn ice_break(p: &mvs_sim::world::winter::PondIce) -> mvs_render::flood::IceBreak {
    let crack = |k: usize| (k < usize::from(p.cracks)).then(|| -p.crack_x[k]);
    mvs_render::flood::IceBreak {
        share: p.refreeze.map_or(0.0, |r| 1.0 - r.clamp(0.0, 1.0)),
        middle: -(p.left + p.right) / 2.0,
        width: p.right - p.left,
        cracks: [crack(0), crack(1)],
        age: p.crack_age * mvs_sim::consts::DT,
        broken: p.refreeze.is_some(),
    }
}

/// The top (UE Z, cm) of a stage's pond's ice, its `winter.ice` solid's: the sheet the fighters stand on.
pub(crate) fn ice_top(data: &mvs_data::stage::StageData) -> Option<f64> {
    let name = data.winter.as_ref()?.ice.as_ref()?;
    let s = data.solids.iter().flatten().find(|s| &s.name == name)?;
    Some(s.center.get(2)? + s.half_extent.get(2)?)
}

/// (the port's own) A stage's winter hazards as drawn this frame (`mvs_sim::world::winter`'s views between the
/// last two ticks; sim x = -UE Y, sim y = UE Z, ticks to seconds); None on a stage without them.
pub(super) fn winter_at(w: &World, alpha: f32, time: f32) -> Option<mvs_render::winter::WinterAt> {
    use mvs_render::winter::{BlizzardAt, IcicleAt, IcicleLook, PresentAt, SleighAt, WinterAt};
    use mvs_sim::world::winter::{IcicleState, blizzard_at, icicles_at, present_at, sleigh_at};
    w.data.stage.winter.as_ref()?;
    let s = mvs_sim::consts::DT;
    let part = alpha - 1.0;
    let icicles = icicles_at(w, part)
        .into_iter()
        .map(|ic| IcicleAt {
            y: -ic.x,
            root: ic.root,
            look: match ic.state {
                IcicleState::Hanging { grown } => IcicleLook::Hanging { grown },
                IcicleState::Shaking { age } => IcicleLook::Shaking { age: age * s },
                IcicleState::Falling { tip } => IcicleLook::Falling { tip },
                IcicleState::Shattered { y, age } => IcicleLook::Shattered { z: y, age: age * s },
            },
        })
        .collect();
    Some(WinterAt {
        time,
        icicles,
        blizzard: blizzard_at(w, part).map(|b| BlizzardAt {
            dir: -b.dir,
            strength: b.strength,
            age: b.age * s,
            tell: b.tell,
        }),
        // (its bells ring before it comes in sight)
        sleigh: sleigh_at(w, part).filter(|sl| sl.age >= 0.0).map(|sl| SleighAt {
            y: -sl.x,
            z: sl.y,
            dir: -sl.dir,
            age: sl.age * s,
        }),
        present: present_at(w, part).map(|(x, y, age)| PresentAt { y: -x, z: y, age: age * s }),
    })
}

/// The water's extent across as the look takes it (UE Y, the lower, then the upper) from the sim's `Water` `left`
/// and `right` (sim x = -UE Y); None when it spans everything (a Flood's water, a sea with no `across`).
pub(super) fn across(left: mvs_sim::Real, right: mvs_sim::Real) -> Option<[f32; 2]> {
    let far = mvs_sim::Real::MAX / 2.0;
    (left > -far && right < far).then_some([-right, -left])
}

/// How long before and after a turn of the tide its foam line shimmers (s), and how far back the faces it left stay
/// wet: WET_SAMPLES looks back, WET_STEP ticks apart (4 s).
pub(super) const TURN_S: f64 = 1.6;
pub(super) const WET_SAMPLES: u16 = 12;
pub(super) const WET_STEP: u16 = 20;

/// (the port's own) A stage's sea's tide as drawn: how near a turn it is (its high and its low, from the sim's
/// `own_rules::water_at` tide: `sea.period` seconds from low back to low, from the match's start), none at the
/// match's first low or with no tide; and the highest its surface was over the last few seconds.
pub(super) fn sea_at(w: &World, sea: &mvs_data::stage::StageSea, alpha: f32, age: f32) -> mvs_render::flood::SeaAt {
    use mvs_sim::consts::{DT, TICK_HZ};
    use mvs_sim::world::own_rules::water_at;
    // (the sim's whole ticks of a period)
    let half = (sea.period * f64::from(TICK_HZ) + 0.5).trunc() / 2.0;
    let age = f64::from(age);
    let turn = if !w.setup.allow_hazards || half < 1.0 || age < half / 2.0 {
        0.0
    } else {
        let x = age.rem_euclid(half);
        let d = x.min(half - x) * f64::from(DT);
        let k = (1.0 - d / TURN_S).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    };
    // (the wet line keeps the tide's highest of the last seconds, sampled every WET_STEP ticks)
    let wet = (0..=WET_SAMPLES)
        .filter_map(|k| water_at(w, alpha - 1.0 - f32::from(k * WET_STEP)))
        .map(|wa| f64::from(wa.level))
        .fold(f64::MIN, f64::max);
    #[allow(clippy::cast_possible_truncation)]
    mvs_render::flood::SeaAt { turn: turn as f32, wet }
}

/// Whether the rule `r` can be on in the match `w`: in the set-up's mutators or the wheel's pool.
pub(super) fn may_have(w: &World, r: mvs_sim::world::own_rules::Rule) -> bool {
    let key = r.key();
    w.setup.mutators.iter().any(|m| m == key) || w.setup.wheel.as_ref().is_some_and(|x| x.pool.iter().any(|m| m == key))
}
