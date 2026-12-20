//! Moonbridge. The air follows the drawn camera and never feeds the simulation.
use super::{Calls, Index, Pov, STAGE_AMBIENCE, V3, weather::Att};
use mvs_sim::World;

pub(super) const MUSIC: &str = "mus_map_lionwatch";
const AIR: &str = "amb_map_trophyroom_bed_main";
const FOREST: &str = "amb_map_treehouse_bed_main";
const WIND: &str = "amb_map_m011_bed_wind";
const BANNER: &str = "amb_map_treehouse_emit_treehouse_flag";
const GLASS: &str = "sfx_cha_steven_emote_wipegem_sparkle";
pub(super) const BEDS: [&str; 4] = [AIR, FOREST, WIND, BANNER];
pub(super) const EVENTS: [&str; 5] = [AIR, FOREST, WIND, BANNER, GLASS];
const FIRST_OWNER: i32 = 5020;
const GLASS_OWNER: i32 = 5024;

pub(super) fn selected(world: &World) -> bool {
    world.data.stage.name == "Custom_moonbridge"
}

/// The camera looks along -X. Project a source onto its stereo field, retaining
/// the attenuation radius even at a hard pan. UE positions are centimetres.
fn place(pov: &Pov, side: f64, distance: f64) -> V3 {
    let d = distance / (1.0 + side * side).sqrt();
    std::array::from_fn(|i| pov.pos[i] + d * (pov.front[i] + side * pov.right[i]))
}

#[derive(Debug)]
pub(super) struct Valley {
    started: bool,
    next: u32,
    plume: usize,
}

impl Valley {
    pub(super) fn new(kept: bool) -> Self {
        Self { started: kept, next: if kept { 1510 } else { 124 }, plume: 0 }
    }

    pub(super) fn frame(&mut self, pov: &Pov, known: &Index, quiet: bool, c: &mut Calls) {
        let t = f64::from(c.tick) / 60.0;
        let pan = (pov.pos[1] / 2600.0).clamp(-1.0, 1.0);
        let height = ((pov.pos[2] - 400.0) / 1500.0).clamp(-1.0, 1.0);
        let breeze = (t * 0.39).sin();
        let front = pov.front.map(|v| -v);
        // Forest to the west, open air over the valley, pennants on the east pier.
        let layers = [
            (AIR, Att::Wide, -8.0, 0.12 + 0.14 * pan),
            (FOREST, Att::Wide, -13.0 + 2.5 * pan - 2.0 * height, -0.46 + 0.25 * pan),
            (WIND, Att::Near, -5.0 + 2.0 * height + 1.6 * breeze, 0.15 * breeze),
            (BANNER, Att::Near, -2.0 - 2.0 * pan, 0.53 + 0.24 * pan),
        ];
        for (owner, (ev, att, db, side)) in (FIRST_OWNER..).zip(layers) {
            if known.has(ev) {
                c.emitter(owner, place(pov, side, att.at(db)), front);
                if !self.started {
                    c.post(ev, Some(owner), Some(STAGE_AMBIENCE.into()), None, None);
                }
            }
        }
        self.started = true;
        // Three lantern plumes. Advance past a missed cue without replaying it
        // after a seek or a rollback. Let the score own match point.
        if c.tick >= self.next {
            let (side, gap) = [(-0.41, 1435), (0.25, 1970), (0.57, 1622)][self.plume];
            self.plume = (self.plume + 1) % 3;
            let due = c.tick - self.next < 12;
            self.next = c.tick.saturating_add(gap);
            if due && quiet && known.has(GLASS) {
                c.rtpc("cha_locally_controlled", 1.0, GLASS_OWNER, 0.0);
                let at = place(pov, side + pan * 0.18, Att::Near.at(-19.0));
                c.post(GLASS, Some(GLASS_OWNER), Some(STAGE_AMBIENCE.into()), None, Some(at));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_audio::tape::post::Call;

    fn posts(valley: &mut Valley, events: &[&str], tick: u32, quiet: bool) -> Vec<String> {
        let known = Index::new(events.iter().map(|s| (*s).to_owned()));
        let mut lines = Vec::new();
        let pov = Pov { pos: [9000., 0., 800.], right: [0., -1., 0.], up: [0., 0., 1.], front: [-1., 0., 0.] };
        valley.frame(&pov, &known, quiet, &mut Calls { tick, out: &mut lines });
        lines
            .into_iter()
            .filter_map(|line| match line.call {
                Call::Post { ev, key, .. } => {
                    assert_eq!(key.as_deref(), Some(STAGE_AMBIENCE));
                    Some(ev)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn beds_start_once_and_survive_a_lab_reset() {
        let mut v = Valley::new(false);
        assert_eq!(posts(&mut v, &EVENTS, 0, true), BEDS);
        assert!(posts(&mut v, &EVENTS, 1, true).is_empty());
        assert!(posts(&mut Valley::new(true), &EVENTS, 0, true).is_empty());
        assert_eq!(posts(&mut Valley::new(false), &[WIND], 0, true), [WIND]);
    }

    #[test]
    fn chimes_skip_busy_or_missed_cues_and_never_repeat_on_rewind() {
        let mut v = Valley::new(false);
        posts(&mut v, &EVENTS, 0, true);
        assert_eq!(posts(&mut v, &EVENTS, 124, true), [GLASS]);
        for (tick, quiet) in [(118, true), (124, true), (1559, false), (1560, true), (4000, true)] {
            assert!(posts(&mut v, &EVENTS, tick, quiet).is_empty());
        }
    }
}
