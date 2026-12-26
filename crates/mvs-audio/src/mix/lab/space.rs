//! Stereo filter history and sends to the level's reverb volumes. All state
//! fits in a voice slot, so a post or a channel change cannot allocate.
use super::{Buses, Ctl, Id, MAX_DEPTH, Play, RATE, db_lin};
use crate::{
    ctl::{
        curves::FRAME_SECS,
        pan::{att_curve, att_lin},
        voice::in_reverb,
    },
    fx::biquad::{voice_hpf, voice_lpf},
    mix::auto::Auto,
    package::Level,
    spec::Ramp,
};

#[derive(Default)]
pub(super) struct Space {
    pan: Option<([Auto; 2], [f32; 2])>,
    history: [[[f64; 4]; 2]; 4],
    distance: [f64; 2],
    pub(super) sends: [Option<(Id, f32)>; 4],
}

impl Space {
    // Match place_voice's one-frame movement between speaker gains. A
    // further move starts where the previous ramp had reached.
    pub(super) fn pan(&mut self, now: u64, gains: [f32; 2], signal: &mut [[f32; crate::QUANTUM]; 2]) {
        let (pan, target) = self.pan.get_or_insert_with(|| (gains.map(|g| Auto::new(f64::from(g))), gains));
        for (i, ch) in signal.iter_mut().enumerate() {
            if target[i] != gains[i] {
                pan[i].change(now, f64::from(gains[i]), Ramp::Linear(FRAME_SECS));
            }
            if pan[i].moving(now) {
                for (j, x) in ch.iter_mut().enumerate() {
                    *x *= pan[i].value(now + j as u64) as f32;
                }
            } else {
                for x in ch {
                    *x *= gains[i];
                }
            }
        }
        *target = gains;
    }

    pub(super) fn reset_pan(&mut self) {
        self.pan = None;
    }

    pub(super) fn place(&mut self, play: &Play, ctl: &Ctl) {
        self.distance = [0.; 2];
        self.sends.fill(None);
        let point = play.at.or_else(|| ctl.emitters.get(&play.emitter).map(|em| em.pos));
        let Some(p) = point else { return };
        let mut attenuation = 1.;
        if let Some(lis) = ctl.listener
            && let Some(att) = play.settings.spatial.attenuation().and_then(|id| ctl.init.atts.get(&id))
        {
            let [x, y, z] = std::array::from_fn(|i| p[i] - lis.pos[i]);
            let d = mvs_math::hypot::hypot3(x, y, z);
            self.distance = [3, 4].map(|i| att_curve(Some(att), i, d).unwrap_or(0.));
            attenuation = att_lin(Some(att), 1, d);
        }
        let Some(db) = play.level.reverb_db else { return };
        let base = db_lin(f64::from(db)).min(4.) * attenuation;
        let fade = ctl.reverb_fade.get(&play.emitter);
        for (i, (slot, r)) in self.sends.iter_mut().zip(&ctl.reverb).enumerate() {
            let amount = if play.at.is_some() {
                if in_reverb(r, &p) { r.level } else { 0. }
            } else {
                fade.and_then(|f| f.v.get(i)).copied().unwrap_or(0.)
            };
            if amount > 0. {
                *slot = Some((r.bus, (amount * base) as f32));
            }
        }
    }

    pub(super) fn filter(
        &mut self,
        level: &Level,
        now: u64,
        buses: &Buses,
        bus: usize,
        signal: &mut [[f32; crate::QUANTUM]; 2],
    ) {
        let mut chain = [0; MAX_DEPTH];
        let count = buses.chain(Some(bus), &mut chain);
        let mut lp = f64::from(level.lpf);
        for &idx in &chain[..count] {
            lp += buses.list[usize::from(idx)].lpf.value(now);
        }
        let values = [lp, f64::from(level.hpf), self.distance[0], self.distance[1]];
        for (idx, (value, state)) in values.into_iter().zip(&mut self.history).enumerate() {
            if value <= 0. {
                *state = [[0.; 4]; 2];
                continue;
            }
            let coeffs = if idx % 2 == 0 { voice_lpf(value, RATE) } else { voice_hpf(value, RATE) };
            for (ch, z) in signal.iter_mut().zip(state) {
                coeffs.process(z, ch);
            }
        }
    }
}

#[test]
fn a_new_move_picks_up_the_current_speaker_gains() {
    use crate::{FRAME, QUANTUM};
    let mut space = Space::default();
    let mut start = |now, gains| {
        let mut scales = [[1.; QUANTUM]; 2];
        space.pan(now, gains, &mut scales);
        scales.map(|ch| ch[0])
    };
    let left = [1., 0.];
    let right = [0., 1.];
    assert_eq!(start(0, left), left);
    let at = QUANTUM as u64;
    assert_eq!(start(at, right), left);
    let halfway = at + FRAME as u64 / 2;
    assert_eq!(start(halfway, left), [0.5; 2]);
    assert_eq!(start(halfway + FRAME as u64, left), left);
}
