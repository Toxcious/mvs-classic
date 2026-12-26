//! (the port's own) A stage's own sea's sound: its bed while it is there, from the surface under the listener, and its
//! geysers' tell and burst from their vent (`own_rules::geyser_at`). The Flood rules' water is `water.rs`'.

use mvs_audio::tape::post::Call;
use mvs_sim::World;
use mvs_sim::world::own_rules::{GEYSER_TELL, Geyser, geyser_at, water};

use super::Calls;

/// The sea's and its geysers' game objects.
const AK_SEA: i32 = 5012;
const AK_GEYSER: i32 = 5013;
// Unverified: the beta has no sea and no geyser and so no sound for them; each is a build event picked by its name
// alone (none is named sea, wave, surf, gull or geyser): the shared small water flow (the Flood's stream) as the
// sea's lapping bed, Steven's bubble blast charge as the tell's rising bubbles, Superman's upward whoosh and the
// Batcave's Batmobile splash as the burst. No gull: none of the build's bird emitters (the stages' birds, the Tree
// Fort's hawk) is named for a sea bird.
const BED: &str = "amb_map_shared_emit_water_flow_small";
const TELL: &str = "sfx_cha_steven_bubbleblast_charge";
const WHOOSH: &str = "sfx_cha_superman_whoosh_air_up";
const SPLASH: &str = "sfx_map_batcave_batmobile_splash";
const KEY_BED: &str = "sea";
const KEY_TELL: &str = "geyser tell";
/// The tell's fade as the column bursts (or the eruption is cut short), and the bed's as the sea is gone (s).
const TELL_FADE: f64 = 0.15;
const BED_FADE: f64 = 1.0;

/// The sea's sounds: its bed, then its geysers'.
pub(super) const SOUNDS: [&str; 4] = [BED, TELL, WHOOSH, SPLASH];

/// The events a match on a stage with a sea loads: its bed, and its geysers' with vents and the hazards on.
pub(super) fn scope(world: &World) -> Vec<String> {
    let Some(sea) = &world.data.stage.sea else { return Vec::new() };
    let n = if sea.vents.is_empty() || !world.setup.allow_hazards { 1 } else { SOUNDS.len() };
    SOUNDS[..n].iter().map(|&e| e.to_owned()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Calm,
    Tell,
    Burst,
}

impl Phase {
    #[allow(clippy::cast_precision_loss)]
    fn of(g: Option<Geyser>) -> Phase {
        match g {
            None => Phase::Calm,
            Some(g) if g.age < GEYSER_TELL as f32 => Phase::Tell,
            Some(_) => Phase::Burst,
        }
    }
}

/// The sea as heard: its surface (UE Z) while it is there, the geyser's phase and vent (UE Y).
#[derive(Debug, Default)]
pub(super) struct Sea {
    level: Option<f64>,
    phase: Phase,
    vent: f64,
}

impl Sea {
    /// The tick's sea: the bed as it is first there and stopped as it is gone; the tell as a geyser starts to
    /// bubble, the whoosh and the splash as its column bursts.
    pub(super) fn tick(&mut self, world: &World, c: &mut Calls) {
        if world.data.stage.sea.is_none() {
            return;
        }
        let level = water(world).map(|w| f64::from(w.level));
        match (self.level, level) {
            (None, Some(_)) => c.post(BED, Some(AK_SEA), Some(KEY_BED.to_owned()), None, None),
            (Some(_), None) => c.push(Call::StopKey { key: KEY_BED.to_owned(), fade: BED_FADE, curve: None }),
            _ => {}
        }
        self.level = level;
        let g = geyser_at(world, 0.0);
        let phase = Phase::of(g);
        if let Some(g) = g {
            // (sim x is UE -Y)
            self.vent = -f64::from(g.x);
        }
        let at = [0.0, self.vent, level.unwrap_or(0.0)];
        match (self.phase, phase) {
            (Phase::Calm, Phase::Tell) => {
                c.emitter(AK_GEYSER, at, [1.0, 0.0, 0.0]);
                c.post(TELL, Some(AK_GEYSER), Some(KEY_TELL.to_owned()), None, None);
            }
            (Phase::Calm | Phase::Tell, Phase::Burst) => {
                c.push(Call::StopKey { key: KEY_TELL.to_owned(), fade: TELL_FADE, curve: None });
                c.emitter(AK_GEYSER, at, [1.0, 0.0, 0.0]);
                c.post(WHOOSH, Some(AK_GEYSER), None, None, None);
                c.post(SPLASH, Some(AK_GEYSER), None, None, None);
            }
            // (a rollback or a restart ended the tell before its burst)
            (Phase::Tell, Phase::Calm) => {
                c.push(Call::StopKey { key: KEY_TELL.to_owned(), fade: TELL_FADE, curve: None });
            }
            _ => {}
        }
        self.phase = phase;
    }

    /// The frame's listener `pos`: the bed comes from the surface under (or over) it, as the Flood's loop does.
    pub(super) fn place(&self, pos: [f64; 3], c: &mut Calls) {
        if let Some(l) = self.level {
            c.emitter(AK_SEA, [pos[0], pos[1], l], [1.0, 0.0, 0.0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mvs_sim::world::own_rules::{GEYSER_BURST, GEYSER_FIRST};

    use super::*;

    /// A trace match's World on a stage given a sea with two vents, hazards on, no flow: its first eruption's tell
    /// is `GEYSER_FIRST` plus the first window's drawn time (81 ticks) after the start.
    fn sea_world() -> Option<World> {
        let mut w = mvs_sim_trace::harness::at_baseline("m4-flow", 0)?.w;
        let mut data = (*w.data).clone();
        data.stage.sea = Some(mvs_data::stage::StageSea {
            low: -600.0,
            high: -100.0,
            period: 40.0,
            style: "tropical".to_owned(),
            across: None,
            vents: vec![1950.0, -1950.0],
        });
        w.data = Arc::new(data);
        let setup = Arc::make_mut(&mut w.setup);
        setup.allow_hazards = true;
        setup.flow = false;
        Some(w)
    }

    fn posts(out: &[mvs_audio::tape::post::Line]) -> Vec<String> {
        out.iter()
            .filter_map(|l| match &l.call {
                Call::Post { ev, .. } => Some(ev.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_sea_lays_its_bed_once_and_a_geyser_hisses_then_bursts_once() {
        let Some(mut w) = sea_world() else { return };
        assert_eq!(scope(&w), SOUNDS.map(str::to_owned).to_vec());
        let mut sea = Sea::default();
        let mut heard = Vec::new();
        let tell = GEYSER_FIRST + 81;
        for t in tell - 5..tell + GEYSER_TELL + GEYSER_BURST + 20 {
            w.flow.tick = t;
            let mut out = Vec::new();
            let mut c = Calls { tick: 0, out: &mut out };
            sea.tick(&w, &mut c);
            heard.extend(posts(&out).into_iter().map(|e| (t, e)));
        }
        let at = |ev: &str| heard.iter().filter(|(_, e)| e == ev).map(|(t, _)| *t).collect::<Vec<_>>();
        assert_eq!(at(BED), [tell - 5]);
        assert_eq!(at(TELL), [tell]);
        assert_eq!(at(WHOOSH), [tell + GEYSER_TELL]);
        assert_eq!(at(SPLASH), [tell + GEYSER_TELL]);
        // (hazards off: the bed alone)
        Arc::make_mut(&mut w.setup).allow_hazards = false;
        assert_eq!(scope(&w), [BED.to_owned()]);
    }
}
