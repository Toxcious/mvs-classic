//! Offline comparison of a single bank leaf and the same recording on the
//! package route. No device, generated audio, persisted PCM or bundled assets.
//! The caller supplies equivalent event banks with each Play directed to
//! one sample, and the same samples in mono 48 kHz PCM16 canonical WAVs.

use super::super::Mixer;
use crate::{
    Cmd, GameObj, Key, Listener, Post, PostId, QUANTUM, RATE, RtpcMirror,
    ctl::{bank::Banks, scope::ScopeLoad},
    decode::Pcm,
    package::{AuxSend, Level, Mix, Pcm16, Play, Response, Settings, Spatial},
};
use mvs_data::sound::{Curve, EventBank, InitBank};
use std::sync::Arc;

#[derive(serde::Deserialize)]
struct Case {
    bank: EventBank,
    medium: u32,
    path: std::path::PathBuf,
    mix: Mix,
    send: AuxSend,
    spatial: Spatial,
    responses: Vec<Response>,
    gain_db: f64,
    delay_ms: u32,
}

impl Case {
    fn render(&self, init: &Arc<InitBank>, local: bool, package: bool, moving: bool) -> Vec<f32> {
        let bytes = std::fs::read(&self.path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[20..24], &[1, 0, 1, 0]);
        assert_eq!(&bytes[24..28], &RATE.to_le_bytes());
        assert_eq!(&bytes[34..36], &[16, 0]);
        assert_eq!(&bytes[36..40], b"data");
        let pcm: Box<[i16]> = bytes[44..].as_chunks::<2>().0.iter().copied().map(i16::from_le_bytes).collect();
        let frames = self.bank.media[&self.medium].frames;
        assert_eq!(frames as usize, pcm.len());

        let (_tx, commands) = rtrb::RingBuffer::new(1);
        let (notes, _rx) = rtrb::RingBuffer::new(2048);
        let mut m = Mixer::new(init.clone(), commands, notes, Arc::new(RtpcMirror::new(init)), 2);
        m.inline_streams();
        let key = Key::new("leaf");
        let listener = Listener { pos: [0., 0., 0.], right: [1., 0., 0.], up: [0., 1., 0.], front: [0., 0., 1.] };
        m.take(Cmd::SetListener(listener));
        m.take(Cmd::SetEmitter { obj: GameObj(1), pos: [120., 0., 650.], front: [1., 0., 0.] });
        m.take(Cmd::SetRtpc { id: 202_583_649, value: if local { 1. } else { 0. }, obj: GameObj(1), interp_ms: 0. });
        if package {
            let play = Play {
                samples: Arc::new(Pcm16::Mono(pcm)),
                owner: 1,
                emitter: 1,
                event: None,
                rate: 1.,
                key: Some(key),
                delay_frames: self.delay_ms * (RATE / 1000),
                gain: crate::math::db_to_gain(self.gain_db) as f32,
                settings: Settings {
                    mix: Some(self.mix),
                    spatial: self.spatial,
                    responses: std::array::from_fn(|i| self.responses.get(i).copied()),
                    send: self.send,
                },
                level: Level::default(),
                at: None,
                voice: self.mix.voice(),
                looping: false,
                repeat_frames: None,
                distance: 0,
            };
            m.take(Cmd::LabSample(play));
        } else {
            let mut banks = Banks::default();
            banks.hold(1, vec![(self.bank.name.to_lowercase(), Arc::new(self.bank.clone()))]);
            m.take(Cmd::Banks(Arc::new(banks.view())));
            let sample = Pcm {
                id: self.medium,
                rate: RATE,
                channels: 1,
                frames,
                loop_points: None,
                data: pcm.iter().map(|&s| f32::from(s) / 32768.).collect(),
            };
            m.take(Cmd::Scope {
                name: 1,
                load: Box::new(ScopeLoad { media: vec![Arc::new(sample)], ..Default::default() }),
            });
            m.take(Cmd::Post(Post {
                id: PostId(1),
                event: self.bank.id,
                obj: Some(GameObj(1)),
                key: Some(key),
                at: None,
                stop_key: None,
                sure: true,
            }));
        }
        let mut stereo = vec![0.; 2 * QUANTUM * 96];
        let (before, after) = stereo.split_at_mut(2 * QUANTUM * 64);
        let (first, second) = before.split_at_mut(2 * QUANTUM * 36);
        m.render(first);
        if moving {
            m.take(Cmd::SetListener(Listener { pos: [240., 0., 0.], ..listener }));
        }
        m.render(second);
        m.take(Cmd::StopKey { key, fade: 0.1, curve: Some(Curve::Linear) });
        m.render(after);
        stereo
    }
}

#[test]
#[ignore = "requires MVS_STORE and MVS_FIGHTER_MIX with private paired event data"]
fn compare_fighter_output() {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let init = Arc::new(mvs_data::sound::load_init(&store).unwrap());
    let bytes = std::fs::read(std::env::var_os("MVS_FIGHTER_MIX").unwrap()).unwrap();
    let cases: Vec<Case> = serde_json::from_slice(&bytes).unwrap();
    assert!(!cases.is_empty());
    let mut worst = 0f64;
    for case in cases {
        for (local, moving) in [(true, false), (false, false), (true, true), (false, true)] {
            let bank = case.render(&init, local, false, moving);
            let custom = case.render(&init, local, true, moving);
            let energy: f64 = bank.iter().map(|&x| f64::from(x).powi(2)).sum();
            let delta: f64 = bank.iter().zip(custom).map(|(&x, y)| f64::from(x - y).powi(2)).sum();
            let rms = (delta / energy).sqrt();
            eprintln!("{} local={local} move={moving} energy={energy:.7} relative rms error={rms:.7}", case.bank.name);
            assert!(energy > 0. && rms.is_finite());
            worst = worst.max(rms);
        }
    }
    assert!(worst < 0.001, "relative RMS error {worst}");
}
