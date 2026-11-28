//! A sound event of the store played through the offline mixer and written as a WAV, to hear an event by name (the
//! sounds of the port's own features are picked from the build's events this way).
//!
//! `cargo run --release -p mvs-app --example sound_wav -- [flags] <out dir> <event>...`: one `<event>.wav` per
//! event, each in a sound engine of its own (a loop of one event does not play on under the next), the mix from the
//! post until a second after the event's length; an event with no length (a loop) plays `--loop-secs` (15 s). The
//! event is posted on a game object 1 m in front of a listener at the origin (a stage's 3D emitter plays as it would
//! near the camera), with the switch `physmat` set to `flesh` on it (the floor's answer: a footstep plays).
//! Flags: `--sure` posts past the Play actions' chance (`Call::PostSure`); `--secs <s>` renders every event `s`
//! seconds; `--loop-secs <s>` the loops' length; `--switch <group>=<value>` another switch on the object (repeatable;
//! `physmat=<value>` replaces the default). `--list <prefix>` prints the events whose name starts with the prefix and
//! their lengths instead.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mvs_audio::tape::post::{Call, Line};
use mvs_audio::{Audio, Backend, QUANTUM, RATE};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The game object the events are posted on.
const OBJECT: i32 = 1;
/// Its distance in front of the listener (cm).
const NEAR: f64 = 100.0;

struct Opts {
    sure: bool,
    secs: Option<f64>,
    loop_secs: f64,
    switches: Vec<(String, String)>,
}

fn main() -> Res<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let store = Arc::new(mvs_store::Store::open(mvs_store::dev_store_dir())?);
    if let [flag, prefix] = &args[..]
        && flag == "--list"
    {
        let audio = Audio::new(store, Backend::Offline)?;
        for (name, e) in &audio.init().events {
            if name.starts_with(prefix.as_str()) {
                let len = e.dur[1].map_or("?".to_owned(), |d| format!("{d:.2} s"));
                println!("{name}  {len}");
            }
        }
        return Ok(());
    }
    let mut o = Opts { sure: false, secs: None, loop_secs: 15.0, switches: vec![("physmat".into(), "flesh".into())] };
    while let Some(a) = args.first().filter(|a| a.starts_with("--")).cloned() {
        args.remove(0);
        let mut value = || if args.is_empty() { Err(format!("{a}: no value")) } else { Ok(args.remove(0)) };
        match a.as_str() {
            "--sure" => o.sure = true,
            "--secs" => o.secs = Some(value()?.parse()?),
            "--loop-secs" => o.loop_secs = value()?.parse()?,
            "--switch" => {
                let v = value()?;
                let (g, x) = v.split_once('=').ok_or("--switch <group>=<value>")?;
                o.switches.retain(|(h, _)| h != g);
                o.switches.push((g.to_owned(), x.to_owned()));
            }
            _ => return Err(format!("{a}: no such flag").into()),
        }
    }
    let Some((dir, events)) = args.split_first() else {
        return Err("usage: sound_wav [--sure] [--secs s] [--loop-secs s] [--switch g=v] <out dir> <event>... \
                    | --list <prefix>"
            .into());
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    for ev in events {
        render(&store, &o, &dir, ev)?;
    }
    Ok(())
}

fn call(audio: &mut Audio, call: Call) -> Res<()> {
    Ok(audio.call(&Line { tick: 0, call })?)
}

/// One event in a sound engine of its own.
fn render(store: &Arc<mvs_store::Store>, o: &Opts, dir: &Path, ev: &str) -> Res<()> {
    let mut audio = Audio::new(store.clone(), Backend::Offline)?;
    let Some(len) = audio.init().events.get(ev).map(|e| e.dur[1]) else {
        eprintln!("{ev}: no such event");
        return Ok(());
    };
    call(&mut audio, Call::Resume)?;
    call(&mut audio, Call::Scope { name: "wav".into(), keep: vec![ev.to_owned()], lazy: Vec::new() })?;
    let (right, up, front) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    call(&mut audio, Call::SetListener { pos: [0.0; 3], right, up, front })?;
    call(&mut audio, Call::SetEmitter { owner: OBJECT, pos: [NEAR, 0.0, 0.0], front: [-1.0, 0.0, 0.0] })?;
    for (group, value) in &o.switches {
        call(&mut audio, Call::SetSwitch { group: group.clone(), value: value.clone(), owner: OBJECT })?;
    }
    let _ = audio.take_output();
    let post = if o.sure {
        Call::PostSure { ev: ev.to_owned(), owner: OBJECT }
    } else {
        Call::Post { ev: ev.to_owned(), owner: Some(OBJECT), key: None, stop_key: None, at: None }
    };
    call(&mut audio, post)?;
    let seconds = o.secs.unwrap_or_else(|| len.map_or(o.loop_secs, |l| l + 1.0));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few seconds of quanta")]
    let quanta = (seconds * f64::from(RATE) / QUANTUM as f64).ceil() as usize;
    for _ in 0..quanta {
        audio.pump(0, QUANTUM);
    }
    let out = audio.take_output();
    let peak = out.iter().fold(0f32, |m, s| m.max(s.abs()));
    let path = dir.join(format!("{ev}.wav"));
    mvs_audio::out::write_wav(&path, RATE, 2, &out)?;
    let len = len.map_or("loop".to_owned(), |l| format!("{l:.2} s"));
    println!("{} ({len}, {seconds:.1} s rendered, peak {peak:.3})", path.display());
    Ok(())
}
