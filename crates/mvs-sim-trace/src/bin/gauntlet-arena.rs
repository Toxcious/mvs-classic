//! `gauntlet-arena`: headless runs of the port's own Gauntlet mode (`mvs_sim::modes::gauntlet`) on the dev store, a
//! bot in the player's seat picking its own cards: how far a run gets and how long it takes (the curve's tuning),
//! and a crash finder.
//!
//!   gauntlet-arena [--runs <n>] [--char <key>] [--level <0..3>] [--minutes <n>] [--seed <n>] [--cast <a,b,..>]
//!                  [--jobs <n>] [--from <wave> [--start-level <n>] [--gold <n>] [--second-wind]]
//!
//! Each run is its own World on the mode's stage: the player's bot at `--level` (3, Hard, by default) playing
//! `--char` (Superman), the cast drawn from the run's seed over the roster (or `--cast`), up to `--minutes` of match
//! time (20); `--from` starts each run at a later wave (`gauntlet::start_at`, as a trace's `gauntletFrom`). One line per run: the World's seed, the end (won, fell, or the time limit), the wave reached, the run's
//! time, the level, the build and the player's damage at the end; a run whose sim panics prints its message and seed.
//! Runs at idle priority; `--jobs` runs at once (a quarter of the logical processors by default).

use mvs_sim::modes::gauntlet::{self, Phase, catalogue};
use mvs_sim_trace::gauntlet::bot_setup;
use mvs_sim_trace::waves as run;
use std::process::ExitCode;
use std::sync::Mutex;

const USAGE: &str = "usage: gauntlet-arena [--runs <n>] [--char <key>] [--level <0..3>] [--minutes <n>] [--seed <n>] \
                     [--cast <a,b,..>] [--jobs <n>] [--from <wave>] [--start-level <n>] [--gold <n>] [--second-wind]";

struct Args {
    runs: usize,
    character: String,
    level: i32,
    minutes: u32,
    seed: i32,
    cast: Option<Vec<String>>,
    jobs: usize,
    from: i32,
    start_level: i32,
    gold: i32,
    second_wind: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        runs: 4,
        character: "superman".to_owned(),
        level: 3,
        minutes: 20,
        seed: 1,
        cast: None,
        from: 1,
        start_level: 0,
        gold: 0,
        second_wind: false,
        jobs: std::thread::available_parallelism().map_or(2, |n| (n.get() / 4).max(1)),
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut v = || it.next().ok_or_else(|| format!("{k} needs a value"));
        match k.as_str() {
            "--runs" => a.runs = v()?.parse().map_err(|e| format!("--runs: {e}"))?,
            "--char" => a.character = v()?,
            "--level" => a.level = v()?.parse().map_err(|e| format!("--level: {e}"))?,
            "--minutes" => a.minutes = v()?.parse().map_err(|e| format!("--minutes: {e}"))?,
            "--seed" => a.seed = v()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--cast" => a.cast = Some(v()?.split(',').map(str::to_owned).collect()),
            "--from" => a.from = v()?.parse().map_err(|e| format!("--from: {e}"))?,
            "--start-level" => a.start_level = v()?.parse().map_err(|e| format!("--start-level: {e}"))?,
            "--gold" => a.gold = v()?.parse().map_err(|e| format!("--gold: {e}"))?,
            "--second-wind" => a.second_wind = true,
            "--jobs" => a.jobs = v()?.parse().map_err(|e| format!("--jobs: {e}"))?,
            _ => return Err(USAGE.to_owned()),
        }
    }
    Ok(a)
}

fn play(store: &mvs_store::Store, a: &Args, seed: i32) -> Result<String, String> {
    let roster: Vec<String> = mvs_protocol::roster::CHARACTERS.iter().map(|s| (*s).to_owned()).collect();
    let cast = a.cast.clone().unwrap_or_else(|| gauntlet::draw_cast(seed, &roster));
    let setup = bot_setup(&a.character, a.level, cast);
    let data = run::data_for(store, &setup, gauntlet::STAGE)?;
    let mut w = run::world(&data, &setup, seed)?;
    if a.from > 1 {
        gauntlet::start_at(&mut w, a.from, a.start_level, a.gold);
        if let Some(r) = w.gauntlet.as_deref_mut() {
            r.second_wind = a.second_wind;
        }
    }
    let (mut event, mut shop) = (None, None);
    for _ in 0..a.minutes * 3600 {
        run::step(&mut w);
        if let Some(r) = w.gauntlet.as_deref() {
            if event.is_none() && r.event.is_some() {
                event = Some((r.wave, w.flow.tick));
            }
            if shop.is_none() && r.phase == Phase::Shop {
                shop = Some(w.flow.tick);
            }
        }
        if gauntlet::status(&w).is_some_and(|s| matches!(s.phase, Phase::Won | Phase::Fell)) {
            break;
        }
    }
    let s = gauntlet::status(&w).ok_or("no Gauntlet run")?;
    let end = match s.phase {
        Phase::Won => "won",
        Phase::Fell => "fell",
        _ => "time",
    };
    let build: Vec<String> = s.build.iter().map(|&(id, l)| format!("{}:{l}", catalogue::key(id))).collect();
    let damage = w.gauntlet.as_ref().and_then(|r| r.player).map_or(0.0, |p| w.fighter(p).stats.damage);
    Ok(format!(
        "seed {seed:>6}  {end:<5} wave {:>2}/{}  {:>2}:{:02} ({} ticks)  level {:>2}  gold {:>4}  score {:>5}  ro {} elites {} bosses {}  player at {damage:.0}  event {event:?} shop {shop:?}  [{}]",
        s.wave,
        s.waves,
        s.ticks / 3600,
        (s.ticks / 60) % 60,
        s.ticks,
        s.level,
        s.gold,
        s.score,
        s.stats.ring_outs,
        s.stats.elites,
        s.stats.bosses,
        build.join(" "),
    ))
}

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    mvs_sim_trace::machine::lower_priority();
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("the dev store: {e:?}");
            return ExitCode::FAILURE;
        }
    };
    let seeds: Vec<i32> =
        (0..a.runs).map(|r| a.seed.wrapping_mul(7919).wrapping_add(i32::try_from(r).expect("a few runs"))).collect();
    let next = Mutex::new(0usize);
    let crashed = Mutex::new(false);
    // (a panic's message comes through the hook; the default one would print it with no seed)
    std::panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|sc| {
        for _ in 0..a.jobs.max(1) {
            sc.spawn(|| {
                loop {
                    let i = {
                        let mut n = next.lock().expect("no job panicked");
                        let i = *n;
                        *n += 1;
                        i
                    };
                    let Some(&seed) = seeds.get(i) else { break };
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(&store, &a, seed))) {
                        Ok(Ok(line)) => println!("{line}"),
                        Ok(Err(e)) => {
                            println!("seed {seed:>6}  error: {e}");
                            *crashed.lock().expect("no job panicked") = true;
                        }
                        Err(p) => {
                            let msg = p
                                .downcast_ref::<String>()
                                .cloned()
                                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                                .unwrap_or_default();
                            println!("seed {seed:>6}  CRASH: {msg}");
                            *crashed.lock().expect("no job panicked") = true;
                        }
                    }
                }
            });
        }
    });
    if *crashed.lock().expect("no job panicked") { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
