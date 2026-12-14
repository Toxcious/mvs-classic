//! A stretch of the game's sound as a WAV file, mixed offline from a tape of the sound engine's calls
//! (`mvs --audio-tape`): the sound of a filmed clip (`mvs --film`), whole or as stems.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mvs_audio::tape::post::{Call, Line};
use mvs_audio::{Audio, Backend, QUANTUM, RATE};

const HELP: &str = "\
tape-wav <tape.jsonl> [options] <from tick>-<to tick>=<out.wav>...

Mixes the sound of a recorded run offline and writes the ticks asked for as WAV files (stereo, float). The tape is
the file `mvs --audio-tape <file>` wrote: every call the game made to the sound engine, by tick. Every line is
played from the tape's start, so the match's states are what they were; a tick is 800 samples.

  --no-music          leave the stage's music out (a cut lays its own track over)
  --drop <ev>[,<ev>]  leave the posts of these events out (ui_ability_cooldown_alt: the \"cannot do that\" beep)
  --only <prefix>     keep the posts whose event starts with the prefix and no others (vo_: the voices as a stem)
  --store <dir>       the store to read the sounds from (the dev store without it)
";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// A tick's place on the mixer's clock: the mixer steps whole quanta.
fn time_of(tick: u32) -> u64 {
    (u64::from(tick) * 800).div_ceil(QUANTUM as u64) * QUANTUM as u64
}

struct Range {
    from: u32,
    to: u32,
    out: PathBuf,
    kept: Vec<f32>,
}

/// What of the tape is left out of the mix.
#[derive(Default)]
struct Cut {
    no_music: bool,
    drop: Vec<String>,
    only: Option<String>,
}

impl Cut {
    fn cuts(&self, call: &Call) -> bool {
        let Call::Post { ev, .. } = call else { return false };
        (self.no_music && ev == "mus_play")
            || self.drop.iter().any(|d| d == ev)
            || self.only.as_ref().is_some_and(|p| !ev.starts_with(p.as_str()))
    }
}

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let mut cut = Cut::default();
    let mut store = None;
    let mut rest = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            "--no-music" => cut.no_music = true,
            "--drop" => cut.drop = args.next().ok_or("--drop: no value")?.split(',').map(str::to_owned).collect(),
            "--only" => cut.only = Some(args.next().ok_or("--only: no value")?),
            "--store" => store = Some(PathBuf::from(args.next().ok_or("--store: no value")?)),
            _ => rest.push(a),
        }
    }
    if rest.len() < 2 {
        return Err("usage: tape-wav <tape.jsonl> [options] <from>-<to>=<out.wav>... (--help)".into());
    }
    let tape = rest.remove(0);
    let mut ranges = Vec::new();
    for r in &rest {
        let (ticks, out) = r.split_once('=').ok_or("a range is <from>-<to>=<out.wav>")?;
        let (from, to) = ticks.split_once('-').ok_or("a range is <from>-<to>=<out.wav>")?;
        ranges.push(Range { from: from.parse()?, to: to.parse()?, out: PathBuf::from(out), kept: Vec::new() });
    }
    let last = ranges.iter().map(|r| r.to).max().unwrap_or(0);
    let lines: Vec<Line> = mvs_audio::tape::read(Path::new(&tape))?;
    let store = Arc::new(mvs_store::Store::open(store.unwrap_or_else(mvs_store::dev_store_dir))?);
    let mut audio = Audio::new(store, Backend::Offline)?;
    let (mut k, mut done, mut failed, mut left_out) = (0, 0u64, 0, 0);
    for tick in 0..=last {
        while k < lines.len() && lines[k].tick <= tick {
            if cut.cuts(&lines[k].call) {
                left_out += 1;
            } else if let Err(e) = audio.call(&lines[k]) {
                failed += 1;
                if failed <= 5 {
                    eprintln!("tape-wav: line {}: {e}", k + 1);
                }
            }
            k += 1;
        }
        let end = time_of(tick + 1);
        audio.pump(tick, usize::try_from(end - done)?);
        done = end;
        let mixed = audio.take_output();
        for r in &mut ranges {
            if tick >= r.from && tick <= r.to {
                r.kept.extend_from_slice(&mixed);
            }
        }
    }
    for r in &ranges {
        let peak = r.kept.iter().fold(0f32, |m, s| m.max(s.abs()));
        mvs_audio::out::write_wav(&r.out, RATE, 2, &r.kept)?;
        println!(
            "{}: ticks {}..{}, {:.2} s, peak {peak:.3}",
            r.out.display(),
            r.from,
            r.to,
            r.kept.len() as f64 / 2.0 / f64::from(RATE)
        );
    }
    println!("{k} of {} lines played, {failed} refused, {left_out} posts left out", lines.len());
    Ok(())
}
