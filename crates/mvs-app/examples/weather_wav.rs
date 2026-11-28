//! (the port's own) A weather's sound as a match plays it, through the offline mixer, written as WAVs to hear it:
//! the bed and Thunder's claps from [`WeatherSound`] with the look's strikes (`mvs_render::weather::strikes`), a
//! fighter walking under it (the shared footstep and a landing, each with the weather's step layer) and one hit,
//! heard from the match camera's place (70 m in front of the fighters, the default camera arm).
//!
//! `<kind>` is a time of day (`day`, `sunset`, `night`), a fall (`rain`, `thunder`, `snow`) or a pair (`night+rain`).
//! `cargo run --profile trace -p mvs-app --example weather_wav -- <out dir> <kind> [--indoor] [--secs s]
//! [--seed n] [--fade-in s] [--stage-bed <event>]`: `<kind>_bed.wav` (the bed and the claps), `<kind>_walk.wav` (the steps and
//! their layer alone) and `<kind>_mix.wav` (everything, under a stage's own bed with `--stage-bed`), each from the
//! weather's start (its fade in over `--fade-in` (2) seconds, the snow's cover building) for `--secs` (30) seconds, each in a sound engine of its
//! own. It prints each file's levels and those of a plain footstep, landing and hit, the match's own sound.

use std::path::Path;
use std::sync::Arc;

use mvs_app::audio::weather::{Frame, Level, SOUNDS, WeatherSound};
use mvs_audio::tape::post::{Call, Line};
use mvs_audio::{Audio, Backend, QUANTUM, RATE};
use mvs_render::weather::{Precip, TimeOfDay, WeatherAt, strikes};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const FIGHTER: i32 = 1;
const STAGE_BED: i32 = 2;
/// The listener: the camera 70 m in front of the fighters' plane (DefaultCameraArmLength), 2.5 m up.
const CAM: [f64; 3] = [7000.0, 0.0, 250.0];
const RIGHT: [f64; 3] = [0.0, -1.0, 0.0];
const UP: [f64; 3] = [0.0, 0.0, 1.0];
const FRONT: [f64; 3] = [-1.0, 0.0, 0.0];
const STEP_EV: &str = "sfx_shared_foley_medium_footstep";
const LAND_EV: &str = "sfx_shared_foley_medium_land_material";
const HIT_EV: &str = "sfx_cha_shaggy_generic_hit";

struct Opts {
    time: Option<TimeOfDay>,
    precip: Option<Precip>,
    indoor: bool,
    secs: f32,
    seed: u32,
    fade_in: f32,
    stage_bed: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Bed,
    Walk,
    Mix,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage =
        "usage: weather_wav <out dir> <kind> [--indoor] [--secs s] [--seed n] [--fade-in s] [--stage-bed <event>]";
    let [dir, kind, rest @ ..] = &args[..] else { return Err(usage.into()) };
    let (mut time, mut precip) = (None, None);
    for part in kind.split('+') {
        match (TimeOfDay::of_name(part), Precip::of_name(part)) {
            (Some(t), _) if time.is_none() => time = Some(t),
            (_, Some(p)) if precip.is_none() => precip = Some(p),
            _ => return Err(format!("{part}: no such weather (or a second time or fall)").into()),
        }
    }
    let mut o = Opts { time, precip, indoor: false, secs: 30.0, seed: 1, fade_in: 2.0, stage_bed: None };
    let mut rest = rest.iter();
    while let Some(a) = rest.next() {
        let mut value = || rest.next().ok_or(format!("{a}: no value"));
        match a.as_str() {
            "--indoor" => o.indoor = true,
            "--secs" => o.secs = value()?.parse()?,
            "--seed" => o.seed = value()?.parse()?,
            "--fade-in" => o.fade_in = value()?.parse()?,
            "--stage-bed" => o.stage_bed = Some(value()?.clone()),
            _ => return Err(format!("{a}: no such flag\n{usage}").into()),
        }
    }
    if o.precip == Some(Precip::Thunder) && (0..300).all(|k| strikes(o.seed, k as f32 * 0.5) == [None, None]) {
        return Err("the strikes' schedule gives no strike (mvs_render::weather::strikes is a stub)".into());
    }
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir)?;
    let store = Arc::new(mvs_store::Store::open(mvs_store::dev_store_dir())?);
    let names: Vec<&str> = o.time.map(TimeOfDay::name).into_iter().chain(o.precip.map(Precip::name)).collect();
    let tag = format!("{}{}", names.join("_"), if o.indoor { "_indoor" } else { "" });
    for (part, name) in [(Part::Bed, "bed"), (Part::Walk, "walk"), (Part::Mix, "mix")] {
        let (buf, claps) = render(&store, &o, part)?;
        let path = dir.join(format!("{tag}_{name}.wav"));
        mvs_audio::out::write_wav(&path, RATE, 2, &buf)?;
        let claps = if claps.is_empty() { String::new() } else { format!(", claps at {}", claps.join(" ")) };
        println!("{}: {}{claps}", path.display(), levels(&buf));
    }
    let steps: Vec<String> =
        walk(o.secs).iter().map(|(t, ev)| format!("{t:.3}{}", if *ev == LAND_EV { "L" } else { "" })).collect();
    println!("the walk's steps (s, L a landing): {}", steps.join(" "));
    for ev in [STEP_EV, LAND_EV, HIT_EV] {
        println!("{ev} alone: {}", levels(&alone(&store, ev)?));
    }
    Ok(())
}

fn call(a: &mut Audio, c: Call) -> Res<()> {
    Ok(a.call(&Line { tick: 0, call: c }).map(|_| ())?)
}

/// A sound engine with the weather's events and the match's own in scope, the listener at the camera.
fn engine(store: &Arc<mvs_store::Store>, extra: Option<&str>) -> Res<Audio> {
    let mut a = Audio::new(store.clone(), Backend::Offline)?;
    call(&mut a, Call::Resume)?;
    let mut keep: Vec<String> = SOUNDS.iter().map(|e| (*e).to_owned()).collect();
    keep.extend([STEP_EV, LAND_EV, HIT_EV].map(String::from));
    keep.extend(extra.map(str::to_owned));
    call(&mut a, Call::Scope { name: "weather_wav".into(), keep, lazy: Vec::new() })?;
    call(&mut a, Call::SetListener { pos: CAM, right: RIGHT, up: UP, front: FRONT })?;
    fighter_at(&mut a, 0.0)?;
    call(&mut a, Call::SetSwitch { group: "physmat".into(), value: "flesh".into(), owner: FIGHTER })?;
    call(&mut a, Call::SetRtpc { name: "cha_locally_controlled".into(), value: 1.0, owner: FIGHTER, interp_ms: 0.0 })?;
    let _ = a.take_output();
    Ok(a)
}

/// The fighter at the sim's `x` (cm across the stage; UE's y is its negative).
fn fighter_at(a: &mut Audio, x: f64) -> Res<()> {
    call(a, Call::SetEmitter { owner: FIGHTER, pos: [0.0, -x, 0.0], front: [1.0, 0.0, 0.0] })
}

/// A hash of `k` as 0..1 (the walk's gaps: no even spacing).
#[allow(clippy::cast_precision_loss)]
fn unit(k: u32) -> f32 {
    let mut h = k.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xff_ffff) as f32 / 16_777_216.0
}

/// The walk: runs of steps 0.27 to 0.4 s apart with pauses between, a jump's landing after some runs.
fn walk(secs: f32) -> Vec<(f32, &'static str)> {
    let (mut out, mut t, mut k) = (Vec::new(), 1.0, 0u32);
    while t < secs - 1.0 {
        let run = 5 + (unit(k) * 7.0) as u32;
        for _ in 0..run {
            k += 1;
            out.push((t, STEP_EV));
            t += 0.27 + unit(k) * 0.13;
        }
        k += 1;
        if unit(k + 101) < 0.6 {
            t += 0.6 + unit(k + 7) * 0.4;
            out.push((t, LAND_EV));
        }
        t += 0.8 + unit(k + 3) * 2.2;
    }
    out.retain(|(at, _)| *at < secs - 0.5);
    out
}

/// One part of the render, and the claps' times.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn render(store: &Arc<mvs_store::Store>, o: &Opts, part: Part) -> Res<(Vec<f32>, Vec<String>)> {
    let stage_bed = o.stage_bed.as_deref().filter(|_| part == Part::Mix);
    let mut a = engine(store, stage_bed)?;
    let known: Vec<&str> = SOUNDS.iter().copied().filter(|e| a.has(e)).collect();
    if let Some(ev) = stage_bed {
        // (a stage's own bed at the camera, as the stage's ambience plays its 2D beds)
        call(&mut a, Call::SetEmitter { owner: STAGE_BED, pos: CAM, front: FRONT })?;
        call(&mut a, Call::Post { ev: ev.to_owned(), owner: Some(STAGE_BED), key: None, stop_key: None, at: None })?;
    }
    let own = stage_bed.map(|e| vec![e.to_lowercase()]).unwrap_or_default();
    let mut w = WeatherSound::new(Level::Match, own);
    let steps = walk(o.secs);
    let (mut next, mut claps, mut buf) = (0, Vec::new(), Vec::new());
    let frames = (o.secs * 60.0) as usize;
    for n in 0..frames {
        let t = n as f32 / 60.0;
        let mut out = Vec::new();
        let at = WeatherAt {
            time: o.time,
            precip: o.precip,
            clock: t,
            seed: o.seed,
            fade: if o.fade_in > 0.0 { (t / o.fade_in).min(1.0) } else { 1.0 },
        };
        let f = Frame { at: Some(at), indoor: o.indoor, effects: true, storm: 0.0 };
        let mut calls = Vec::new();
        w.frame(f, CAM, RIGHT, FRONT, &|e| known.contains(&e), &mut calls);
        for c in calls {
            if let Call::Post { key: None, ev, .. } = &c
                && part != Part::Walk
            {
                claps.push(format!("{t:.2}:{ev}"));
            }
            // (the walk alone: the scope only, no bed nor clap)
            if part != Part::Walk || matches!(c, Call::Scope { .. }) {
                out.push(c);
            }
        }
        // (the fighter walks to and fro across the middle of the stage)
        let x = 600.0 * (f64::from(t) * 0.21).sin();
        if part != Part::Bed {
            fighter_at(&mut a, x)?;
            if next < steps.len() && t >= steps[next].0 {
                let ev = steps[next].1;
                next += 1;
                let v = if ev == LAND_EV { 0.6 } else { 0.0 };
                out.push(Call::SetRtpc {
                    name: "cha_foley_land_intensity".into(),
                    value: v,
                    owner: FIGHTER,
                    interp_ms: 0.0,
                });
                out.push(Call::Post { ev: ev.into(), owner: Some(FIGHTER), key: None, stop_key: None, at: None });
                w.step([0.0, -x, 0.0], &mut out);
            }
            if part == Part::Mix && (t - o.secs * 0.6).abs() < 0.5 / 60.0 {
                out.push(Call::Post { ev: HIT_EV.into(), owner: Some(FIGHTER), key: None, stop_key: None, at: None });
            }
        }
        // (the listener last, each frame, as a match's frame sets it: the mixer places its voices then)
        out.push(Call::SetListener { pos: CAM, right: RIGHT, up: UP, front: FRONT });
        for c in out {
            call(&mut a, c)?;
        }
        pump_to(&mut a, n + 1, &mut buf);
    }
    Ok((buf, claps))
}

/// The mix pumped on to the end of the 60 Hz frame `frames` (whole quanta: the mixer's step).
fn pump_to(a: &mut Audio, frames: usize, buf: &mut Vec<f32>) {
    let end = frames * RATE as usize / 60;
    while buf.len() / 2 < end {
        a.pump(0, QUANTUM);
        buf.extend(a.take_output());
    }
}

/// One event alone on the fighter, for the match's own levels.
fn alone(store: &Arc<mvs_store::Store>, ev: &str) -> Res<Vec<f32>> {
    let mut a = engine(store, None)?;
    let v = if ev == LAND_EV { 0.6 } else { 0.0 };
    call(&mut a, Call::SetRtpc { name: "cha_foley_land_intensity".into(), value: v, owner: FIGHTER, interp_ms: 0.0 })?;
    call(&mut a, Call::Post { ev: ev.into(), owner: Some(FIGHTER), key: None, stop_key: None, at: None })?;
    let mut buf = Vec::new();
    for n in 0..120 {
        pump_to(&mut a, n + 1, &mut buf);
    }
    Ok(buf)
}

/// A mix's levels (dBFS of interleaved stereo): the whole's RMS, the loudest 100 ms and 10th percentile 100 ms
/// windows, and the peak sample.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn levels(buf: &[f32]) -> String {
    let db = |ms: f64| 10.0 * ms.max(1e-14).log10();
    let ms = |s: &[f32]| s.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / s.len().max(1) as f64;
    let win = (RATE / 10 * 2) as usize;
    let mut w: Vec<f64> = buf.chunks(win).filter(|c| c.len() == win).map(|c| db(ms(c))).collect();
    w.sort_by(f64::total_cmp);
    let pct = |p: f64| w.get(((w.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or(-140.0);
    let peak = buf.iter().fold(0f32, |m, s| m.max(s.abs()));
    format!(
        "rms {:.1}, 100 ms max {:.1} p10 {:.1}, peak {:.1} dBFS",
        db(ms(buf)),
        pct(1.0),
        pct(0.1),
        20.0 * f64::from(peak).max(1e-7).log10()
    )
}
