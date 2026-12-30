//! The game. With `--play`: the title, the menus and their matches on the store `--store` names (the launcher,
//! `mvs-launcher.exe`, starts it so). `stage` runs the offline creator tools. Otherwise one match in a window.
//!
//! Its command line, as `mvs --help` prints it:
//! ```text
#![doc = include_str!("mvs.help.txt")]
//! ```

// a desktop program: no console window of its own (mvs_app::console)
#![windows_subsystem = "windows"]

mod stage;

use std::path::PathBuf;
use std::process::ExitCode;

use mvs_app::app::{App, Go, MatchStart, RunOptions, Shell, ShellOptions};
use mvs_app::crash::{self, test::CrashTest};
use mvs_app::online::OnlineOptions;
use mvs_app::run::MatchOptions;
use mvs_app::script::ScriptOptions;
use mvs_net::link::relay::NetFaults;

/// `--net-cut` starts this long after the online match's go unless `--net-cut-at` says (s).
const NET_CUT_AT_S: f64 = 10.0;

/// (the port's own, dev) `--shape`'s match: a Free For All of n, or the team sizes of a Versus.
#[derive(Clone, Debug)]
enum Shape {
    FreeForAll(usize),
    Teams(Vec<usize>),
}

impl Shape {
    fn parse(v: &str) -> Option<Shape> {
        let ok = |n: usize| (1..=mvs_protocol::lobby_rules::MAX_LOBBY_PLAYERS).contains(&n);
        if let Some(n) = v.strip_prefix("ffa") {
            return n.parse().ok().filter(|&n| ok(n) && n >= 2).map(Shape::FreeForAll);
        }
        let sizes: Vec<usize> = v.split('v').map(str::parse).collect::<Result<_, _>>().ok()?;
        let fits = (2..=4).contains(&sizes.len()) && sizes.iter().all(|&n| (1..=4).contains(&n));
        (fits && ok(sizes.iter().sum())).then_some(Shape::Teams(sizes))
    }

    /// The match's players and teams: the sizes' players dealt round the teams, as a lobby's alternate.
    fn apply(&self, s: &mut mvs_sim::setup::MatchSetup) {
        use mvs_sim::setup::TeamStyle;
        let p = s.players.first().cloned().unwrap_or_default();
        match self {
            Shape::FreeForAll(n) => {
                s.team_style = TeamStyle::FreeForAll;
                s.players = vec![p; *n];
            }
            Shape::Teams(sizes) => {
                s.team_style = if sizes.iter().all(|&n| n == 1) && sizes.len() == 2 {
                    TeamStyle::OneVsOne
                } else {
                    TeamStyle::TwoVsTwo
                };
                let mut left = sizes.clone();
                s.players.clear();
                while left.iter().any(|&n| n > 0) {
                    for (t, n) in left.iter_mut().enumerate() {
                        if *n > 0 {
                            *n -= 1;
                            s.players.push(mvs_sim::setup::MatchPlayer { team: u8::try_from(t).ok(), ..p.clone() });
                        }
                    }
                }
                s.teams = (sizes.len() > 2).then(|| u8::try_from(sizes.len()).unwrap_or(4));
            }
        }
    }
}

/// What `--help` prints: every flag, one copy for the program and this file's header (`flags_are_in_the_help`
/// fails when a flag the parser takes is missing from it).
const USAGE: &str = include_str!("mvs.help.txt");

/// The exe's arguments.
struct Args {
    shell: ShellOptions,
    /// `--play`: the title first; else the command line's match, once.
    play: bool,
    /// `--data` and `--online-defaults` as given (a `--play` with no store hands them to the launcher).
    data_given: Option<PathBuf>,
    online_defaults_given: Option<PathBuf>,
    seed: i32,
    /// `--stage`: the stage key of the command line's match (an online host's too; the guest takes the host's).
    stage: String,
    /// (the port's own, dev) `--stage-layout <file>`: the command line's match on a custom stage, its layout's base
    /// the stage.
    layout: Option<std::sync::Arc<mvs_stage::Layout>>,
    replay: Option<String>,
    /// (the port's own, dev) `--play-replay <file>`: a replay file played (`mvs_app::replay`).
    play_replay: Option<PathBuf>,
    run: RunOptions,
    /// `--size` or `--full-screen` given: the window opens as they say, not as the settings saved it.
    window_given: bool,
    /// `--online-config <file>`: the menus' online play over the net service, its backends from that file over the
    /// player's (a dev run; a `--play` run without it signs in on the release's online.json).
    online_config: Option<PathBuf>,
    /// `--direct-loopback`: every listen, link and LAN announce on 127.0.0.1 alone (the two-exe runs).
    loopback: bool,
    /// `--online-open`: the session the menus open at their first frame (the dev runs'); `join:<code>` opens the
    /// lobby screen on the code (a join link's start), as the join box does.
    online_open: Option<mvs_ui::menu::online::OnlineCmd>,
    /// `--online-lag <ms>`: a test delay on this side's match packets.
    online_lag: f64,
    /// `--online-desync-at <tick>`: this side's state hash at that confirmed tick made wrong (the desync report's
    /// checks).
    online_desync_at: Option<u32>,
    /// `--net-cut`, `--net-cut-at`, `--net-loss`, `--net-delay`, `--net-jitter`: the relay client's faults.
    net_faults: NetFaults,
    online_feed: Option<String>,
    /// (dev) `--queue-fake`: the queue with no server, its options; an input script's
    /// `{"query": ..}` line sets the same (queue=fake, queueBots, queueStart, queueVote=no).
    queue_fake: Option<mvs_app::online::fake_queue::FakeOptions>,
    /// (dev) `--fake-lobbies`: the custom games list shows this many made-up lobbies.
    fake_lobbies: Option<u32>,
    /// (dev) `--fake-online`: the social panel shown signed in, its online list made-up players.
    fake_online: bool,
    /// `--load-bench`: the loads timed (`mvs_app::load_bench`), then the program leaves.
    load_bench: bool,
    /// `--match-sweep`: every fighter and skin through a custom game's load and first ticks (`mvs_app::match_sweep`).
    sweep: Option<mvs_app::match_sweep::SweepOptions>,
    /// Only a normal Play may rebuild this profile's cosmetic layer.
    refresh_cosmetics: bool,
    /// The sound mixed but not heard: `--mute`, a run without `--play` or a test run's flag (`TEST_FLAGS`), unless
    /// `--sound`.
    muted: bool,
    /// The window opened in the background (`platform::set_background`): the same runs as `muted`, unless
    /// `--foreground`; `--background` for any run.
    background: bool,
    /// `--audio-tape <file>`: every call any screen hands the sound engine written to this file from the program's
    /// start (the post tape's lines: `mvs_app::audio::TapeWriter`).
    audio_tape: Option<PathBuf>,
    /// (the port's own) `--waves endless|100`: the command line's match is a Waves run (`mvs_app::waves`).
    waves: Option<mvs_sim::setup::WavesVariant>,
    /// (the port's own, dev) `--gauntlet <fighter>`: the command line's match is a Gauntlet run of that fighter
    /// (`mvs_app::gauntlet`).
    gauntlet: Option<String>,
    /// `--character <key>`: the Waves run's fighter (None: the default one).
    character: Option<String>,
    /// (dev) `--waves-bot <level>`: a match bot of that level in the Waves run's player seat (a run that lasts).
    waves_bot: Option<u8>,
    /// (dev) `--bots <level>`: every player of the command line's match a match bot of that level (a match that
    /// plays itself, on a custom stage's layout say).
    bots: Option<u8>,
    /// (the port's own, dev) `--hazards`: the match's stage hazards on (a custom map's tide), as the lobby's switch.
    hazards: bool,
    /// (the port's own, dev) `--wheel`: the Chaos Wheel rule in the matches of `mvs_app::wheel::switched`.
    wheel: bool,
    /// (dev) `--wheel-seconds <n>`: `--wheel` with a window of that many seconds (a picture of a change needs no
    /// 20 seconds' wait).
    wheel_seconds: Option<f64>,
    /// (dev) `--wheel-pool <key>[,..]`: `--wheel` drawing these mutators alone (one to see a rule every window).
    wheel_pool: Option<Vec<String>>,
    /// (the port's own, dev) `--free-cam [<yaw>,<pitch>,<zoom>]`: the free camera, from that orbit.
    free_cam: Option<[f64; 3]>,
    /// (the port's own, dev) `--test-3d`: the local matches run the 3D feel test.
    test_3d: bool,
    /// (the port's own, dev) `--ko-cam`: the KO cam in any local match (`--ko-cam-shot` with it).
    ko_cam: bool,
    /// (the port's own, dev) `--play-of-match`: the play of the match in any local match (`--play-shot` with it).
    play_of_match: bool,
    /// (the port's own, dev) `--spectate-test`: the command line's match watched, not played (every player a bot, this
    /// game no fighter of it): a spectator's screens without a relay.
    spectate_test: bool,
    /// (the port's own, dev) `--backdrop`: the stage select screen's backdrops asked for on the main menu.
    backdrops: Vec<mvs_app::backdrop::DevBackdrop>,
    /// (the port's own, dev) `--swim-test <key>[,<key>]`: the command line's match a Flood match of these fighters
    /// whose inputs are scripted (`mvs_app::swim_test`), to picture the swim pose; with `--wheel` the water is the
    /// wheel's (`--wheel-pool Chaos_Flood`: a longer window).
    swim_test: Option<Vec<String>>,
    /// (dev) `--fighters <key>[,..]`: the command line's match's fighters, player by player (the last one for the
    /// players past the list): a picture of any fighter, a mod's say.
    fighters: Option<Vec<String>>,
    /// (the port's own, dev) `--shape ffa<n> | <n>v<n>[v<n>..]`: the command line's match a Free For All of n, or a
    /// Versus of those team sizes (two teams a Teams match, three or four a match of that many teams): pictures of a
    /// big match's HUD without a lobby.
    shape: Option<Shape>,
    /// (dev) `--skins <SkinData name>[,..]`: the command line's match's skins, player by player as `--fighters` ("-"
    /// the default skin): a picture of a skin's podium, say.
    skins: Option<Vec<String>>,
    /// (the port's own, dev) `--results-test <spec>`: the results screen at once on a made-up match's end
    /// (`mvs_app::results_test`).
    results_test: Option<mvs_app::results_test::ResultsTest>,
    /// (the port's own, dev) `--weather <pick>`: every match of the run takes this weather pick.
    weather: Option<mvs_protocol::weather::Weather>,
    /// (the port's own, dev) `--rave-tier high|low`: a Rave match keeps this tier.
    rave_tier: Option<mvs_render::weather::RaveTier>,
    /// (dev) `--crash-test <kind>`: the game crashes that way once the title has drawn (`mvs_app::crash::test`).
    crash_test: Option<CrashTest>,
}

/// The flags of a test or scripted run: one of them mutes the device unless `--sound` is given, so a run the agents
/// make does not play over the user's own work.
const TEST_FLAGS: [&str; 19] = [
    "--results-test",
    "--film",
    "--ko-cam-shot",
    "--play-shot",
    "--input-script",
    "--menu-tape",
    "--shot-frames",
    "--bench",
    "--shot",
    "--shot-results",
    "--press-results",
    "--replay",
    "--play-replay",
    "--throttle",
    "--direct-loopback",
    "--queue-fake",
    "--online-config",
    "--fake-device-lost",
    "--crash-test",
];

/// `--online-open`'s value as the menus' command.
fn online_open_of(v: &str) -> Result<mvs_ui::menu::online::OnlineCmd, String> {
    use mvs_net::service::api::SessionTarget;
    use mvs_ui::menu::online::OnlineCmd;
    if v == "host" {
        return Ok(OnlineCmd::Open(SessionTarget::Host));
    }
    if let Some(code) = v.strip_prefix("join:") {
        return Ok(OnlineCmd::Open(SessionTarget::Join(code.to_owned())));
    }
    if let Some(list) = v.strip_prefix("queue:") {
        let modes = list
            .split(',')
            .map(|m| mvs_protocol::online::QueueMode::of(m).ok_or(format!("--online-open: no queue mode {m}")))
            .collect::<Result<Vec<_>, String>>()?;
        return Ok(OnlineCmd::Queue { modes });
    }
    Err(format!("--online-open: {v} is not host, join:<code> or queue:<modes>"))
}

fn parse(it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut it = it.peekable();
    let num = |v: Option<String>, what: &str| -> Result<u32, String> {
        let v = v.ok_or(format!("{what}: no value"))?;
        v.parse().map_err(|_| format!("{what}: {v} is not a count"))
    };
    let secs = |v: Option<String>, what: &str| -> Result<f64, String> {
        let v = v.ok_or(format!("{what}: no value"))?;
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x > 0.0)
            .ok_or(format!("{what}: {v} is not a finite positive number"))
    };
    let at_least_0 = |v: Option<String>, what: &str| -> Result<f64, String> {
        let v = v.ok_or(format!("{what}: no value"))?;
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or(format!("{what}: {v} is not a finite number of 0 or more"))
    };
    let mut store = None;
    let mut data = None;
    let mut online = OnlineOptions::default();
    let mut relay = None;
    let mut a = Args {
        shell: ShellOptions {
            store: None,
            data: PathBuf::new(),
            size: [1920, 1080],
            full_screen: false,
            adapter: None,
            ui: true,
            audio: true,
            audio_offline: false,
            online_defaults: std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| mvs_release::online_json(&mvs_release::app_root(d))))
                .unwrap_or_else(|| PathBuf::from(mvs_release::ONLINE_JSON)),
            fake_device_lost: None,
        },
        play: false,
        data_given: None,
        online_defaults_given: None,
        seed: 1,
        stage: mvs_sim_trace::TRACE_STAGE.to_owned(),
        layout: None,
        replay: None,
        play_replay: None,
        run: RunOptions {
            first: MatchOptions::default(),
            results_press: None,
            once: true,
            bench: None,
            script: ScriptOptions::default(),
            online: None,
        },
        window_given: false,
        online_config: None,
        loopback: false,
        online_open: None,
        online_lag: 0.0,
        online_desync_at: None,
        net_faults: NetFaults { cut_at_s: NET_CUT_AT_S, ..NetFaults::default() },
        online_feed: None,
        queue_fake: None,
        fake_lobbies: None,
        fake_online: false,
        load_bench: false,
        sweep: None,
        refresh_cosmetics: false,
        muted: false,
        background: false,
        audio_tape: None,
        waves: None,
        gauntlet: None,
        character: None,
        waves_bot: None,
        bots: None,
        hazards: false,
        wheel: false,
        wheel_seconds: None,
        wheel_pool: None,
        free_cam: None,
        test_3d: false,
        ko_cam: false,
        play_of_match: false,
        spectate_test: false,
        backdrops: Vec::new(),
        swim_test: None,
        fighters: None,
        shape: None,
        skins: None,
        results_test: None,
        weather: None,
        rave_tier: None,
        crash_test: None,
    };
    let (mut mute, mut sound, mut test, mut back, mut front) = (false, false, false, false, false);
    let (mut audio_tape, mut results_press) = (None, None);
    let o = &mut a.run.first;
    while let Some(arg) = it.next() {
        test |= TEST_FLAGS.contains(&arg.as_str());
        match arg.as_str() {
            "--play" => a.play = true,
            "--mute" => mute = true,
            "--sound" => sound = true,
            "--background" => back = true,
            "--foreground" => front = true,
            "--load-bench" => {
                a.load_bench = true;
                a.shell.audio_offline = true;
                a.shell.size = [640, 360];
            }
            "--match-sweep" => {
                a.sweep = Some(mvs_app::match_sweep::SweepOptions::default());
                a.shell.audio_offline = true;
                a.shell.size = [640, 360];
            }
            "--sweep-ticks" => {
                let n = num(it.next(), "--sweep-ticks")?;
                a.sweep.get_or_insert_with(Default::default).ticks = n;
            }
            "--sweep-only" => {
                let v = it.next().ok_or("--sweep-only: no value")?;
                a.sweep.get_or_insert_with(Default::default).only = v.split(',').map(str::to_owned).collect();
            }
            "--data" => data = Some(PathBuf::from(it.next().ok_or("--data: no value")?)),
            "--store" => store = Some(PathBuf::from(it.next().ok_or("--store: no value")?)),
            "--size" => {
                let v = it.next().ok_or("--size: no value")?;
                let (w, h) = v.split_once('x').ok_or(format!("--size: {v} is not WxH"))?;
                a.shell.size = [num(Some(w.to_string()), "--size")?, num(Some(h.to_string()), "--size")?];
                a.window_given = true;
            }
            "--full-screen" => {
                a.shell.full_screen = true;
                a.window_given = true;
            }
            "--adapter" => a.shell.adapter = Some(it.next().ok_or("--adapter: no value")?),
            "--seed" => {
                let v = it.next().ok_or("--seed: no value")?;
                a.seed = v.parse().map_err(|_| format!("--seed: {v} is not a number"))?;
            }
            "--no-ui" => a.shell.ui = false,
            "--no-audio" => a.shell.audio = false,
            "--stage" => a.stage = it.next().ok_or("--stage: no value")?,
            "--stage-layout" => {
                let path = it.next().ok_or("--stage-layout: no value")?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("--stage-layout {path}: {e}"))?;
                let l = mvs_stage::Layout::read(&text).map_err(|e| format!("--stage-layout {path}: {e}"))?;
                mvs_stage::check(&l).map_err(|e| format!("--stage-layout {path}: {e}"))?;
                a.layout = Some(std::sync::Arc::new(l));
            }
            "--replay" => a.replay = Some(it.next().ok_or("--replay: no value")?),
            "--play-replay" => a.play_replay = Some(PathBuf::from(it.next().ok_or("--play-replay: no value")?)),
            "--waves" => {
                let v = it.next().ok_or("--waves: no value")?;
                a.waves = Some(mvs_app::waves::variant_of(&v).ok_or(format!("--waves: {v} is not endless or 100"))?);
            }
            "--gauntlet" => {
                let v = it.next().ok_or("--gauntlet: no value")?;
                if !mvs_protocol::roster::CHARACTERS.contains(&v.as_str()) {
                    return Err(format!("--gauntlet: {v} is not a fighter"));
                }
                a.gauntlet = Some(v);
            }
            "--character" => {
                let v = it.next().ok_or("--character: no value")?;
                if !mvs_protocol::roster::CHARACTERS.contains(&v.as_str()) {
                    return Err(format!("--character: {v} is not a roster key"));
                }
                a.character = Some(v);
            }
            "--swim-test" => {
                let keys: Vec<String> =
                    it.next().ok_or("--swim-test: no value")?.split(',').map(str::to_owned).collect();
                if let Some(k) = keys.iter().find(|k| !mvs_protocol::roster::CHARACTERS.contains(&k.as_str())) {
                    return Err(format!("--swim-test: {k} is not a roster key"));
                }
                o.swim_test = true;
                a.swim_test = Some(keys);
            }
            "--fighters" => {
                let keys: Vec<String> =
                    it.next().ok_or("--fighters: no value")?.split(',').map(str::to_owned).collect();
                if let Some(k) = keys.iter().find(|k| !mvs_protocol::roster::CHARACTERS.contains(&k.as_str())) {
                    return Err(format!("--fighters: {k} is not a roster key"));
                }
                a.fighters = Some(keys);
            }
            "--shape" => {
                let v = it.next().ok_or("--shape: no value")?;
                a.shape = Some(Shape::parse(&v).ok_or(format!("--shape: {v} is not ffa<n> or <n>v<n>[v<n>..]"))?);
            }
            "--results-test" => {
                let v = it.next().ok_or("--results-test: no value")?;
                a.results_test = Some(mvs_app::results_test::ResultsTest::parse(&v)?);
            }
            "--skins" => {
                a.skins = Some(it.next().ok_or("--skins: no value")?.split(',').map(str::to_owned).collect());
            }
            "--bots" => {
                let v = it.next().ok_or("--bots: no value")?;
                a.bots = Some(v.parse().map_err(|_| format!("--bots: {v} is not a bot level"))?);
            }
            "--waves-bot" => {
                let v = it.next().ok_or("--waves-bot: no value")?;
                a.waves_bot = Some(v.parse().map_err(|_| format!("--waves-bot: {v} is not a bot level"))?);
            }
            "--hazards" => a.hazards = true,
            "--wheel" => a.wheel = true,
            "--wheel-seconds" => {
                a.wheel = true;
                a.wheel_seconds = Some(secs(it.next(), "--wheel-seconds")?);
            }
            "--wheel-pool" => {
                a.wheel = true;
                let v = it.next().ok_or("--wheel-pool: no value")?;
                let keys: Vec<String> = v.split(',').map(str::to_owned).collect();
                if let Some(k) = keys.iter().find(|k| mvs_mutators::find(k).is_none()) {
                    return Err(format!("--wheel-pool: {k} is no mutator of the wheel's list"));
                }
                a.wheel_pool = Some(keys);
            }
            "--test-3d" => a.test_3d = true,
            "--ko-cam" => a.ko_cam = true,
            "--ko-cam-shot" => {
                let v = it.next().ok_or("--ko-cam-shot: no value")?;
                o.ko_cam_shot = Some(v.parse().map_err(|_| format!("--ko-cam-shot: {v} is not a tick"))?);
                a.ko_cam = true;
            }
            "--play-of-match" => a.play_of_match = true,
            "--play-shot" => {
                let v = it.next().ok_or("--play-shot: no value")?;
                o.play_shot = Some(v.parse().map_err(|_| format!("--play-shot: {v} is not a tick"))?);
                a.play_of_match = true;
            }
            "--spectate-test" => a.spectate_test = true,
            "--backdrop" => {
                let v = it.next().ok_or("--backdrop: no value")?;
                a.backdrops.push(mvs_app::backdrop::DevBackdrop::parse(&v)?);
            }
            "--weather" => {
                let v = it.next().ok_or("--weather: no value")?;
                let pick = mvs_protocol::weather::Weather::of_name(&v);
                a.weather = Some(pick.ok_or_else(|| format!("--weather: {v} is no weather pick"))?);
            }
            "--crash-test" => {
                let v = it.next().ok_or("--crash-test: no value")?;
                let t = CrashTest::parse(&v);
                a.crash_test =
                    Some(t.ok_or_else(|| {
                        format!("--crash-test: {v} is not panic, worker, native, abort, stack or oom")
                    })?);
            }
            "--rave-tier" => {
                let v = it.next().ok_or("--rave-tier: no value")?;
                let tier = mvs_render::weather::RaveTier::of_name(&v);
                a.rave_tier = Some(tier.ok_or_else(|| format!("--rave-tier: {v} is not high or low"))?);
            }
            "--free-cam" => {
                // (a start orbit follows when the next word is numbers)
                let orbit = it.next_if(|v| v.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.'));
                a.free_cam = Some(match orbit {
                    None => [0.0, 0.0, 1.0],
                    Some(v) => {
                        let n: Vec<f64> = v.split(',').filter_map(|p| p.parse().ok()).collect();
                        <[f64; 3]>::try_from(n).map_err(|_| format!("--free-cam: {v} is not <yaw>,<pitch>,<zoom>"))?
                    }
                });
            }
            "--film" => {
                let v = PathBuf::from(it.next().ok_or("--film: no value")?);
                o.film = Some(mvs_app::film::Film::read(&v).map_err(|e| format!("--film: {e}"))?);
            }
            "--film-preview" => {
                let v = PathBuf::from(it.next().ok_or("--film-preview: no value")?);
                o.film = Some(mvs_app::film::Film::read_preview(&v).map_err(|e| format!("--film-preview: {e}"))?);
            }
            "--shot" => {
                for t in it.next().ok_or("--shot: no value")?.split(',') {
                    o.shots.push(num(Some(t.to_string()), "--shot")?);
                }
            }
            "--out" => o.out = PathBuf::from(it.next().ok_or("--out: no value")?),
            "--trace-out" => o.trace_out = Some(PathBuf::from(it.next().ok_or("--trace-out: no value")?)),
            "--audio-tape" => audio_tape = Some(PathBuf::from(it.next().ok_or("--audio-tape: no value")?)),
            "--press-results" => {
                let v = it.next().ok_or("--press-results: no value")?;
                results_press = Some(v.parse().map_err(|_| format!("--press-results: {v} is not a number"))?);
            }
            "--shot-results" => {
                let v = it.next().ok_or("--shot-results: no value")?;
                o.results_shot = Some(v.parse().map_err(|_| format!("--shot-results: {v} is not a number"))?);
            }
            "--bench" => a.run.bench = Some(secs(it.next(), "--bench")?),
            "--throttle" => o.throttle = secs(it.next(), "--throttle")?.max(1.0),
            "--real-pace" => o.real_pace = true,
            "--relay" => relay = Some(it.next().ok_or("--relay: no value")?),
            "--host" => online.host = true,
            "--join" => online.join = Some(it.next().ok_or("--join: no value")?),
            "--key" => online.key = Some(PathBuf::from(it.next().ok_or("--key: no value")?)),
            "--feed" => online.feed = Some(it.next().ok_or("--feed: no value")?),
            "--online-defaults" => {
                a.shell.online_defaults = PathBuf::from(it.next().ok_or("--online-defaults: no value")?);
                a.online_defaults_given = Some(a.shell.online_defaults.clone());
            }
            "--online-config" => a.online_config = Some(PathBuf::from(it.next().ok_or("--online-config: no value")?)),
            "--direct-loopback" => a.loopback = true,
            "--online-open" => a.online_open = Some(online_open_of(&it.next().ok_or("--online-open: no value")?)?),
            "--online-lag" => {
                let v = it.next().ok_or("--online-lag: no value")?;
                a.online_lag = v.parse().map_err(|_| format!("--online-lag: {v} is not a number"))?;
            }
            "--online-desync-at" => {
                let v = it.next().ok_or("--online-desync-at: no value")?;
                a.online_desync_at = Some(v.parse().map_err(|_| format!("--online-desync-at: {v} is not a tick"))?);
            }
            "--net-cut" => a.net_faults.cut_s = secs(it.next(), "--net-cut")?,
            "--net-cut-at" => a.net_faults.cut_at_s = at_least_0(it.next(), "--net-cut-at")?,
            "--net-loss" => {
                let v = at_least_0(it.next(), "--net-loss")?;
                if v > 1.0 {
                    return Err(format!("--net-loss: {v} is over 1"));
                }
                a.net_faults.loss = v;
            }
            "--net-delay" => a.net_faults.delay_ms = at_least_0(it.next(), "--net-delay")?,
            "--net-jitter" => a.net_faults.jitter_ms = at_least_0(it.next(), "--net-jitter")?,
            "--queue-fake" => {
                a.queue_fake.get_or_insert_with(Default::default);
            }
            "--queue-bots" => {
                a.queue_fake.get_or_insert_with(Default::default).find_s = secs(it.next(), "--queue-bots")?
            }
            "--fake-lobbies" => a.fake_lobbies = Some(10),
            "--fake-online" => a.fake_online = true,
            "--fake-device-lost" => a.shell.fake_device_lost = Some(u64::from(num(it.next(), "--fake-device-lost")?)),
            "--queue-start" => {
                a.queue_fake.get_or_insert_with(Default::default).start_s = secs(it.next(), "--queue-start")?
            }
            "--queue-vote-no" => a.queue_fake.get_or_insert_with(Default::default).vote_no = true,
            "--queue-path" => {
                let v = it.next().ok_or("--queue-path: no value")?;
                let m = serde_json::from_str::<mvs_protocol::messages::ServerMessage>(&v)
                    .ok()
                    .filter(|m| matches!(m, mvs_protocol::messages::ServerMessage::PmPath { .. }))
                    .ok_or("--queue-path: not a pm.path message")?;
                a.queue_fake.get_or_insert_with(Default::default).path = Some(m);
            }
            _ if a.run.script.flag(&arg, &mut it)? => {}
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if a.play && a.stage != mvs_sim_trace::TRACE_STAGE {
        return Err("--stage: not with --play (the menus pick the stage from the map)".to_owned());
    }
    if a.layout.is_some() && (a.play || a.replay.is_some() || a.waves.is_some() || relay.is_some()) {
        return Err("--stage-layout: not with --play, --replay, --waves or --relay".to_owned());
    }
    if let Some(l) = &a.layout {
        // (the layout names its base: the stage loaded under it)
        a.stage.clone_from(&l.base);
    }
    if a.play_replay.is_some()
        && (a.play
            || a.replay.is_some()
            || a.waves.is_some()
            || relay.is_some()
            || a.online_config.is_some()
            || a.layout.is_some()
            || a.bots.is_some()
            || a.spectate_test
            || a.stage != mvs_sim_trace::TRACE_STAGE)
    {
        return Err(
            "--play-replay: not with --play, --replay, --waves, --relay, --online-config, --stage, --stage-layout, "
                .to_owned()
                + "--bots or --spectate-test (the file names its match)",
        );
    }
    if a.replay.is_some() && a.stage != mvs_sim_trace::TRACE_STAGE {
        return Err("--stage: not with --replay (the trace's header names the stage)".to_owned());
    }
    if a.waves.is_some() && (a.play || a.replay.is_some() || relay.is_some() || a.run.script.input_script.is_some()) {
        return Err("--waves: not with --play, --replay, --relay or --input-script".to_owned());
    }
    if a.gauntlet.is_some()
        && (a.waves.is_some()
            || a.play
            || a.replay.is_some()
            || a.play_replay.is_some()
            || relay.is_some()
            || a.run.script.input_script.is_some()
            || a.layout.is_some()
            || a.bots.is_some()
            || a.spectate_test)
    {
        return Err("--gauntlet: not with --waves, --play, --replay, --play-replay, --relay, --input-script, --stage-layout, --bots or --spectate-test".to_owned());
    }
    if a.wheel && (a.waves.is_some() || a.replay.is_some()) {
        return Err("--wheel: not with --waves or --replay".to_owned());
    }
    if a.bots.is_some() && (a.play || a.replay.is_some() || a.waves.is_some() || relay.is_some()) {
        return Err("--bots: not with --play, --replay, --waves or --relay".to_owned());
    }
    if a.spectate_test && (a.play || a.replay.is_some() || a.waves.is_some() || relay.is_some()) {
        return Err("--spectate-test: not with --play, --replay, --waves or --relay".to_owned());
    }
    if a.character.is_some() && a.waves.is_none() {
        return Err("--character: no --waves (--gauntlet takes the fighter itself)".to_owned());
    }
    if a.waves_bot.is_some() && a.waves.is_none() && a.gauntlet.is_none() {
        return Err("--waves-bot: no --waves or --gauntlet".to_owned());
    }
    if o.trace_out.is_some() && a.replay.is_none() {
        return Err("--trace-out: no --replay".to_owned());
    }
    if o.real_pace && a.replay.is_none() && a.run.script.input_script.is_none() {
        return Err("--real-pace: no --replay or --input-script".to_owned());
    }
    a.run.script.check()?;
    a.audio_tape = audio_tape;
    a.run.results_press = results_press;
    let test = test || !a.play;
    a.refresh_cosmetics = !test
        && !a.fake_online
        && a.fake_lobbies.is_none()
        && !a.load_bench
        && a.sweep.is_none()
        && !a.test_3d
        && a.audio_tape.is_none()
        && o.film.is_none();
    a.muted = (mute || test) && !sound;
    a.background = (back || test) && !front;
    // (an online match: a relay and one way into its lobby)
    match relay {
        Some(r) => {
            if online.host == online.join.is_some() {
                return Err("--relay: --host or --join <lobby>, one of them".to_owned());
            }
            a.run.online = Some(OnlineOptions { relay: r, faults: a.net_faults, ..online.clone() });
        }
        // (--feed alone: a menus' online match's, with --online-config)
        None if a.online_config.is_some()
            && online == OnlineOptions { feed: online.feed.clone(), ..Default::default() } => {}
        None if online != OnlineOptions::default() => {
            return Err("--host, --join, --key, --feed: no --relay".to_owned());
        }
        None => {}
    }
    if a.online_config.is_none() && (a.loopback || a.online_lag != 0.0 || a.online_desync_at.is_some()) {
        return Err("--direct-loopback, --online-lag, --online-desync-at: no --online-config".to_owned());
    }
    // (a player's run takes a join link's `--online-open join:<code>` from the launcher)
    if a.online_config.is_none() && !a.play && a.online_open.is_some() {
        return Err("--online-open: no --online-config or --play".to_owned());
    }
    if a.online_config.is_some() && a.run.online.is_some() {
        return Err("--online-config: not with --relay".to_owned());
    }
    if let Some(path) = &a.run.script.input_script {
        // (the script's queue options)
        let s = mvs_app::script::Script::read(path).map_err(|e| e.to_string())?;
        let q: Vec<(&str, &str)> =
            s.query.trim_start_matches('?').split('&').map(|kv| kv.split_once('=').unwrap_or((kv, ""))).collect();
        let get = |k: &str| q.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        if get("queue") == Some("fake") {
            let f = a.queue_fake.get_or_insert_with(Default::default);
            if let Some(v) = get("queueStart").and_then(|v| v.parse().ok()) {
                f.start_s = v;
            }
            f.vote_no |= get("queueVote") == Some("no");
        }
        if let Some(v) = get("queueBots").and_then(|v| v.parse::<f64>().ok())
            && let Some(f) = a.queue_fake.as_mut()
        {
            f.find_s = v;
        }
    }
    if a.fake_lobbies.is_some() && !a.play {
        return Err("--fake-lobbies: only with --play".to_owned());
    }
    if a.fake_online && !a.play {
        return Err("--fake-online: only with --play".to_owned());
    }
    if a.queue_fake.is_some() && !a.play {
        return Err(
            "--queue-fake, --queue-bots (or the input script's {\"query\"} line with queue=fake / queueBots): only with --play"
                .to_owned(),
        );
    }
    if a.online_config.is_some() && !a.play {
        return Err("--online-config: only with --play (the menus' online play)".to_owned());
    }
    a.online_feed = online.feed.clone().filter(|_| a.online_config.is_some());
    a.shell.data = mvs_settings::data_dir(data.as_deref());
    a.data_given = data;
    if a.play {
        a.run.once = false;
        a.shell.store = store;
        if !a.window_given {
            // The window opens as it was left: its mode and its size, placed by
            // `Shell::place_window` once it is made.
            let w = mvs_settings::Settings::load(&a.shell.data).window;
            a.shell.size = if w.width > 0 && w.height > 0 { [w.width, w.height] } else { mvs_app::platform::FIRST_RUN };
            a.shell.full_screen = w.mode == mvs_settings::WindowMode::WindowedFullscreen;
        }
    } else {
        a.shell.store = Some(store.unwrap_or_else(mvs_store::dev_store_dir));
    }
    Ok(a)
}

/// Only the owner may open or update this profile. A link can race the
/// launcher between its last check and the child's first instruction.
fn player_instance(
    data: &std::path::Path,
    open: Option<&mvs_ui::menu::online::OnlineCmd>,
) -> mvs_app::Result<Option<mvs_app::online::link::Instance>> {
    use mvs_app::online::link;
    use mvs_net::service::api::SessionTarget;
    use mvs_ui::menu::online::OnlineCmd;
    if let Some(instance) = link::hold_instance(data) {
        return Ok(Some(instance));
    }
    if link::running_game(data).is_none() {
        return Err(mvs_app::Error::Platform(format!("Could not lock {}", data.display())));
    }
    if let Some(OnlineCmd::Open(SessionTarget::Join(code))) = open {
        let code = link::plain_code(code).map_err(mvs_app::Error::Match)?;
        link::hand_over(data, code).map_err(|e| mvs_app::Error::Platform(e.to_string()))?;
    }
    Ok(None)
}

fn run(a: Args) -> mvs_app::Result<()> {
    crash::install(&a.shell.data, crash::Program::Game);
    if let Some(t) = a.crash_test {
        crash::test::arm(t);
    }
    // a player's run: online for the app's life on the release's online.json (below), the data folder's game for
    // join links from its first moment (a link's launcher looks for it while the window opens)
    let player_run = a.online_config.is_none() && a.play && !a.run.script.active() && a.queue_fake.is_none();
    // (held to the run's end)
    let instance = if player_run {
        let Some(owner) = player_instance(&a.shell.data, a.online_open.as_ref())? else { return Ok(()) };
        Some(owner)
    } else {
        None
    };
    if a.layout.is_none() {
        mvs_app::launcher::activate(&a.shell.data).map_err(mvs_app::Error::Match)?;
    }
    let archive = mvs_app::mod_cache::Session::start(&a.shell.data);
    if a.refresh_cosmetics
        && instance.is_some()
        && let Some(dir) = &a.shell.store
    {
        mvs_app::import::cosmetics::prepare(&a.shell.data, dir);
    }
    // (before the store opens: its base scope is the tape's first line)
    if let Some(path) = &a.audio_tape {
        mvs_app::audio::TapeWriter::open(path)?;
    }
    // (an online match meets its other player before the window opens)
    let online = match &a.run.online {
        Some(o) => Some(mvs_app::online::connect(o, &a.shell.data, a.seed, &a.stage)?),
        None => None,
    };
    let mut shell = Shell::new(&a.shell)?;
    shell.free_cam = a.free_cam;
    shell.test_3d = a.test_3d;
    shell.ko_cam = a.ko_cam;
    shell.play_of_match = a.play_of_match;
    shell.dev_backdrops = a.backdrops.clone();
    shell.weather = a.weather;
    shell.rave_tier = a.rave_tier;
    shell.wheel = a.wheel.then(|| mvs_app::wheel::switch_rule(a.wheel_seconds, a.wheel_pool.clone()));
    if a.load_bench {
        return mvs_app::load_bench::run(&mut shell);
    }
    if let Some(o) = &a.sweep {
        return mvs_app::match_sweep::run(&mut shell, o);
    }
    if a.play && !a.window_given {
        shell.place_window()?;
    }
    crash::context::set_window(shell.window.size, shell.window.mode());
    if let Some(file) = &a.online_config {
        let (net, hub) = mvs_app::online::glue::start(
            file,
            &shell.settings,
            &shell.data,
            a.loopback,
            true,
            String::new(),
            a.online_lag,
            a.net_faults,
        );
        // (run at the menus' first frame, once the compatibility id is made; a join opens the lobby screen)
        if let Some(c) = a.online_open.clone() {
            hub.borrow_mut().push_open(c);
        }
        hub.borrow_mut().desync_at = a.online_desync_at;
        shell.net = Some(net);
        shell.online = Some(hub);
        shell.online_feed.clone_from(&a.online_feed);
    } else if player_run {
        // a player's run: online for the app's life, on the release's
        // online.json with the player's own settings over it
        let defaults = shell.online_defaults.clone();
        let (net, hub) = mvs_app::online::glue::start(
            &defaults,
            &shell.settings,
            &shell.data,
            false,
            false,
            String::new(),
            0.0,
            a.net_faults,
        );
        // (a join link's join: the lobby screen on its code, once the sign-in and the gate let it)
        if let Some(c) = a.online_open.clone() {
            hub.borrow_mut().push_open(c);
        }
        shell.net = Some(net);
        shell.online = Some(hub);
    }
    if a.queue_fake.is_some() {
        // (the fake queue needs no service: a client with no port when there is none)
        let hub = shell.online.get_or_insert_with(|| mvs_app::online::glue::start_offline(&shell.data)).clone();
        let mut h = hub.borrow_mut();
        h.fake = a.queue_fake.clone().map(mvs_app::online::fake_queue::FakeCore::new);
    }
    if a.fake_lobbies.is_some() {
        let hub = shell.online.get_or_insert_with(|| mvs_app::online::glue::start_offline(&shell.data)).clone();
        hub.borrow_mut().fake_lobbies =
            a.fake_lobbies.map(|count| mvs_app::online::fake_lobbies::FakeLobbies { count, icons: Vec::new() });
    }
    if a.fake_online {
        let hub = shell.online.get_or_insert_with(|| mvs_app::online::glue::start_offline(&shell.data)).clone();
        hub.borrow_mut().fake_online = true;
    }
    let online_on = shell.online.is_some() || a.run.online.is_some();
    crash::set_line("online", (if online_on { "on" } else { "off" }).to_owned());
    // Replays, results and spectator previews take the script's input on their own screen.
    let first = if a.run.script.active() && a.play_replay.is_none() && a.results_test.is_none() && !a.spectate_test {
        Go::Title
    } else if let Some(t) = a.results_test {
        let fighters = a.fighters.clone().unwrap_or_else(|| vec!["shaggy".to_owned()]);
        Go::Results(Box::new(mvs_app::results::ResultsStart {
            eog: t.end_of_game(&fighters),
            then: mvs_app::app::MatchEnd::Home,
            shot: a.run.first.results_shot,
            out: a.run.first.out.clone(),
            preview_rematch: t.rematch,
            offline_rematch: None,
            toast: t.toast,
        }))
    } else if let Some(start) = online {
        Go::Match(Box::new(start))
    } else if a.play {
        Go::Title
    } else if let Some(path) = &a.play_replay {
        let content = shell.store().map(|s| mvs_app::online::glue::replay_id(s.manifest())).unwrap_or_default();
        Go::Match(Box::new(
            mvs_app::replay::play::start_of_in(path, &content, &shell.data).map_err(mvs_app::Error::Match)?,
        ))
    } else {
        Go::Match(Box::new(match &a.replay {
            Some(name) => MatchStart::replay(name),
            None if a.gauntlet.is_some() => {
                let roster =
                    shell.ui.as_ref().and_then(|u| u.menu.menu.as_ref()).map_or(&[][..], |m| m.roster.as_slice());
                // (Sky Arena, unless a dev's `--stage` names another)
                let stage =
                    if a.stage == mvs_sim_trace::TRACE_STAGE { mvs_sim::modes::gauntlet::STAGE } else { &a.stage };
                let (settings, bot) = (&shell.settings, a.waves_bot);
                mvs_app::gauntlet::gauntlet_match(a.gauntlet.as_deref(), bot, settings, roster, a.seed, stage)
            }
            None => match a.waves {
                Some(variant) => {
                    let roster =
                        shell.ui.as_ref().and_then(|u| u.menu.menu.as_ref()).map_or(&[][..], |m| m.roster.as_slice());
                    let character = a.character.as_deref();
                    let (settings, bot) = (&shell.settings, a.waves_bot);
                    mvs_app::waves::waves_match(variant, character, bot, settings, roster, a.seed, &a.stage)
                }
                None => {
                    let mut start = MatchStart::default_match(a.seed);
                    if let Some(level) = a.bots {
                        for p in &mut start.setup.players {
                            p.bot = true;
                            p.difficulty = Some(mvs_sim::Real::from(level));
                        }
                    }
                    if let Some(keys) = &a.swim_test {
                        for (k, p) in start.setup.players.iter_mut().enumerate() {
                            p.character = Some(keys[k.min(keys.len() - 1)].clone());
                        }
                        if !a.wheel {
                            start.setup.mutators = vec!["Chaos_Flood".to_owned()];
                        }
                    }
                    if let Some(shape) = &a.shape {
                        shape.apply(&mut start.setup);
                    }
                    if a.spectate_test {
                        for p in &mut start.setup.players {
                            p.bot = true;
                            p.difficulty.get_or_insert(mvs_sim::Real::from(5.0_f32));
                        }
                        // Size the spectator slot after applying the selected team layout.
                        start.me = start.setup.players.len();
                    }
                    if let Some(keys) = &a.fighters {
                        for (k, p) in start.setup.players.iter_mut().enumerate() {
                            p.character = Some(keys[k.min(keys.len() - 1)].clone());
                        }
                    }
                    if let Some(skins) = &a.skins {
                        for (k, p) in start.setup.players.iter_mut().enumerate() {
                            let s = &skins[k.min(skins.len() - 1)];
                            p.skin = (s != "-").then(|| s.clone());
                        }
                    }
                    if a.hazards {
                        start.setup.allow_hazards = true;
                    }
                    // (`--ko-cam-shot`: the match won by its first ring-out, with time for one, so it has a KO cam)
                    if a.run.first.ko_cam_shot.is_some()
                        && let Some(r) = &mut start.setup.rules
                    {
                        r.knockouts_to_win = 1.0;
                        r.duration = 600.0;
                    }
                    start.stage.clone_from(&a.stage);
                    start.layout.clone_from(&a.layout);
                    start
                }
            },
        }))
    };
    let mut app = App::new(shell, first, &a.run)?;
    let r = app.run(&a.run);
    // (the window closed first: an online match's end may still wait for the other player)
    drop(app);
    mvs_app::online::settle();
    mvs_app::replay::record::settle();
    if let Some(session) = archive {
        session.finish();
    }
    r
}

/// `--play` with no store: the release's launcher started with `--play` (the game
/// alone when the store is ready, else the launcher), this program leaving.
fn to_launcher(a: &Args) -> ExitCode {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| mvs_release::launcher_exe(&mvs_release::app_root(d))));
    let Some(exe) = exe.filter(|e| e.is_file()) else {
        eprintln!("mvs: --play needs --store <dir>: start the game from {}", mvs_release::PLATFORM_LAUNCHER_EXE);
        return ExitCode::from(2);
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--play");
    if let Some(d) = &a.data_given {
        cmd.arg("--data").arg(d);
    }
    if let Some(f) = &a.online_defaults_given {
        cmd.arg("--online-defaults").arg(f);
    }
    if let Some(g) = &a.shell.adapter {
        cmd.arg("--adapter").arg(g);
    }
    match cmd.spawn() {
        Ok(_) => {
            eprintln!("mvs: --play with no --store: {} starts the game", exe.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("mvs: {} did not start: {e}", exe.display());
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    // (DXVK-native's settings, before any thread: the device reads them)
    mvs_d3d::set_linux_wsi();
    mvs_app::console::attach_parent();
    if std::env::args().nth(1).as_deref() == Some("stage") {
        return stage::main(std::env::args().skip(2).collect());
    }
    if std::env::args().skip(1).any(|a| a == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "--import-worker") {
        let op = args.nth(1).unwrap_or_default();
        return ExitCode::from(u8::try_from(mvs_app::import::worker_main(&op)).unwrap_or(1));
    }
    // (the custom maps' pictures, made with no window: mvs_app::map_pictures)
    if args.peek().is_some_and(|a| a == mvs_app::map_pictures::FLAG) {
        args.next();
        let data = if args.peek().is_some_and(|a| a == "--data") {
            let Some(path) = args.nth(1) else {
                eprintln!("mvs: --data: no folder");
                return ExitCode::from(2);
            };
            PathBuf::from(path)
        } else {
            mvs_settings::data_dir(None)
        };
        return ExitCode::from(mvs_app::map_pictures::maker_main(args, &data));
    }
    // The updater's jobs, with no window (mvs_app::update).
    if args.peek().is_some_and(|a| a == "--update-now") {
        return ExitCode::from(mvs_app::update::update_now_main());
    }
    if args.peek().is_some_and(|a| a == "--finish-update") {
        let job: Vec<String> = args.skip(1).collect();
        let pid = match job.get(1).map(String::as_str) {
            None => None,
            Some("--wait-pid") => job.get(2).and_then(|p| p.parse().ok()),
            Some(_) => None,
        };
        let (Some(target), true) = (job.first(), job.len() == 1 || pid.is_some() && job.len() == 3) else {
            eprintln!("mvs: usage: mvs --finish-update <dir> [--wait-pid <pid>]");
            return ExitCode::from(2);
        };
        return ExitCode::from(mvs_app::update::finish_update_main(std::path::Path::new(target), pid));
    }
    // (before anything opens: no window, no store, no settings read)
    if args.peek().is_some_and(|a| a == "--version") {
        println!("{}", mvs_version::version_line());
        return ExitCode::SUCCESS;
    }
    // (the compatibility id a fresh import gets: the release's reference file must be for it)
    if args.peek().is_some_and(|a| a == "--compat-id") {
        return match mvs_app::online::glue::code_compat_id() {
            Ok(id) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("mvs: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.peek().is_some_and(|a| a == "--self-test") {
        return ExitCode::from(mvs_app::selftest::main(args.skip(1)));
    }
    if args.peek().is_some_and(|a| a == "--net-test") {
        return ExitCode::from(mvs_app::launcher::net_test::main(args.skip(1)));
    }
    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("mvs: {e}\n(mvs --help lists every flag)");
            return ExitCode::from(2);
        }
    };
    if a.play && a.shell.store.is_none() {
        return to_launcher(&a);
    }
    mvs_audio::out::wasapi::set_muted(a.muted);
    mvs_app::platform::set_background(a.background);
    let data = a.shell.data.clone();
    let code = match run(a) {
        // (a clean exit: a panic the game went on after is marked, not told as a crash)
        Ok(()) => {
            crash::went_on();
            ExitCode::SUCCESS
        }
        // (a driver update or crash: the player is told, the reason kept in a crash report)
        Err(e) if e.is_device_lost() => {
            eprintln!("mvs: {e}");
            crash::write_run_error(&data, &e);
            mvs_app::platform::device_lost(&e);
            ExitCode::from(mvs_app::EXIT_DEVICE_LOST)
        }
        // (a game the launcher started shows no console: the reason is kept in a crash report too)
        Err(e) => {
            eprintln!("mvs: {e}");
            crash::write_run_error(&data, &e);
            ExitCode::FAILURE
        }
    };
    // (the run's last lines reach its log before the process ends)
    crash::stderr::drain();
    code
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_second_game_delivers_its_invitation_then_stops_before_loading() {
        use mvs_app::online::link;
        let dir = std::env::temp_dir().join(format!("mvs-join-race-{}", std::process::id()));
        let owner = super::player_instance(&dir, None).unwrap().unwrap();
        let join = super::online_open_of("join:ABCD").unwrap();
        assert!(super::player_instance(&dir, Some(&join)).unwrap().is_none());
        assert!(super::player_instance(&dir, None).unwrap().is_none());
        assert_eq!(link::take_link(&dir).as_deref(), Some("ABCD"));
        drop(owner);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_player_start_may_refresh_cosmetics() {
        let parse = |extra: &[&str]| {
            let args = ["--store", "test-store", "--data", "test-profile"];
            super::parse(args.iter().chain(extra).map(|s| s.to_string())).unwrap().refresh_cosmetics
        };
        assert!(parse(&["--play"]));
        assert!(!parse(&[]));
        assert!(!parse(&["--play", "--bench", "1"]));
        assert!(!parse(&["--play", "--audio-tape", "test.tape"]));
    }

    /// Every flag this file names in a string (the parser's arms, the early modes `main` peeks at) is in the help.
    #[test]
    fn flags_are_in_the_help() {
        let source = include_str!("mvs.rs");
        let mut missing = Vec::new();
        for part in source.split('"').skip(1).step_by(2) {
            let flag = part.strip_prefix("--").is_some_and(|f| {
                !f.is_empty() && f.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            });
            if flag && !super::USAGE.contains(part) && !missing.contains(&part) {
                missing.push(part);
            }
        }
        assert!(missing.is_empty(), "flags missing from mvs.help.txt: {missing:?}");
    }
}
