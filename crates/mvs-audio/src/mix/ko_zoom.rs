//! The port's final-hit sound. Render one fixed variation through the player's
//! own soundbank on the loading thread, independent of the match's audio RNG.
use crate::{Audio, AudioError, Backend, Cmd, Listener, Post, QUANTUM, RATE, ctl::Rng, out::Run};
use std::sync::Arc;

const EVENT: &str = "sfx_cha_arya_sweetspot_hit";
const FRAMES: usize = RATE as usize * 3 / 2;

impl Audio {
    /// Decode once per output. The live mixer only copies the prepared stereo samples.
    pub fn prepare_ko_zoom(&mut self) -> Result<(), AudioError> {
        if !self.zoom_ready {
            let samples = render(self.store.clone())?;
            self.send(0, Cmd::PrepareKoZoom(samples));
            self.zoom_ready = true;
        }
        Ok(())
    }
}

fn render(store: Arc<mvs_store::Store>) -> Result<Box<[[f32; 2]]>, AudioError> {
    let mut a = Audio::new(store, Backend::Offline)?;
    if let Run::Offline { mixer, .. } = &mut a.run {
        // Select the approved variation without advancing any live event.
        mixer.ctl.rng = Rng::Seeded(0);
    }
    a.scope(0, "base", &[EVENT], &[])?;
    a.send(0, Cmd::Resume);
    // Fixed listening position of the audition. The accent stays centred even on a long throw.
    a.send(
        0,
        Cmd::SetListener(Listener {
            pos: [8991.284425725235, 0.0, 1099.6194698091745],
            right: [0.0, -1.0, 0.0],
            up: [-0.08715574274765817, 0.0, 0.9961946980917455],
            front: [-0.9961946980917455, 0.0, -0.08715574274765817],
        }),
    );
    a.pump(0, 75 * QUANTUM);
    a.take_output();
    a.post(
        1,
        Post {
            id: Default::default(),
            event: mvs_data::sound::short_id(EVENT),
            obj: Some(crate::GameObj(-1)),
            key: None,
            stop_key: None,
            at: Some([0.0, 0.0, 160.0]),
            sure: false,
        },
    );
    a.pump(1, FRAMES.div_ceil(QUANTUM) * QUANTUM);
    let raw = a.take_output();
    let start =
        raw.as_chunks::<2>().0.iter().position(|v| v[0].abs().max(v[1].abs()) > 0.002).unwrap_or(0).saturating_sub(140);
    let mut take = vec![[0.0; 2]; FRAMES];
    for (i, frame) in take.iter_mut().enumerate() {
        let u = i as f64 * 0.87;
        let k = 2 * (start + u as usize);
        let Some(pair) = raw.get(k..k + 4) else { break };
        let fade = (i as f32 / 100.0).min(1.0) * ((FRAMES - 1 - i) as f32 / 4200.0).min(1.0);
        for c in 0..2 {
            frame[c] = (pair[c] + (pair[c + 2] - pair[c]) * u.fract() as f32) * fade;
        }
    }
    bold(&mut take);
    Ok(take.into_boxed_slice())
}

// The selected Bold mix. A symmetric low-pass blended with the dry signal
// shelves the top end down by 3.2 dB without shifting the transient. Keep
// the stereo image intact by rounding the two channels' peaks together.
fn bold(take: &mut [[f32; 2]]) {
    let mut low = take.to_vec();
    let pole = (-std::f32::consts::TAU * 2500.0 / RATE as f32).exp();
    for reverse in [false, true] {
        let mut last = [0.0; 2];
        for i in 0..low.len() {
            let k = if reverse { low.len() - 1 - i } else { i };
            for (x, y) in low[k].iter_mut().zip(&mut last) {
                *y += (1.0 - pole) * (*x - *y);
                *x = *y;
            }
        }
    }
    for (frame, filtered) in take.iter_mut().zip(low) {
        for (x, y) in frame.iter_mut().zip(filtered) {
            *x = (0.692 * *x + 0.308 * y) * 0.16395 * 5.188;
        }
        let peak = frame[0].abs().max(frame[1].abs());
        if peak > 0.21 {
            let scale = (0.21 + 0.09 * ((peak - 0.21) / 0.09).tanh()) / peak;
            for x in frame {
                *x *= scale;
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Cue {
    pub(super) samples: Box<[[f32; 2]]>,
    pub(super) pos: usize,
    pub(super) gain: f32,
}

impl Cue {
    pub(super) fn start(&mut self, gain: f32) {
        self.pos = 0;
        self.gain = gain.clamp(0.0, 1.0);
    }
    pub(super) fn mix(&mut self, channels: &mut [impl AsMut<[f32]>]) {
        if self.pos >= self.samples.len() || self.gain == 0.0 {
            return;
        }
        let (left, right) = channels.split_at_mut(1);
        for ((l, r), v) in left[0].as_mut().iter_mut().zip(right[0].as_mut()).zip(&self.samples[self.pos..]) {
            *l += self.gain * v[0];
            *r += self.gain * v[1];
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_respects_gain_and_ends() {
        let mut cue = Cue { samples: vec![[0.25, -0.25]; 3].into_boxed_slice(), ..Cue::default() };
        let mut out = [[0.0; 4]; 2];
        cue.mix(&mut out);
        assert_eq!(out, [[0.0; 4]; 2]);
        cue.start(0.5);
        cue.mix(&mut out);
        assert_eq!(out[0], [0.125, 0.125, 0.125, 0.0]);
        assert_eq!(out[1], [-0.125, -0.125, -0.125, 0.0]);
        cue.mix(&mut out);
        assert_eq!(out[0][0], 0.125);
        cue.start(0.0);
        cue.mix(&mut out);
        assert_eq!(out[0][0], 0.125);
    }

    #[test]
    fn accent_is_repeatable_and_peak_limited() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store, skipping KO audio");
            return;
        };
        let store = Arc::new(store);
        let take = render(store.clone()).unwrap();
        assert_eq!(take, render(store).unwrap());
        assert_eq!(take.len(), FRAMES);
        assert!(take.iter().flatten().all(|v| v.abs() <= 0.301));
        assert!(take.iter().flatten().any(|v| v.abs() > 0.21));
    }
}
