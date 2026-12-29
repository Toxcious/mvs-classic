//! Two peers play one tape as online play runs it: the direct world never leaves the confirmed line, the other
//! guesses ahead, goes back and runs again. Both must agree at every confirmed tick.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{self, Definition, script},
    setup::{KoZoomRule, MatchPlayer},
    snapshot::SnapshotRing,
    state::hash_of,
};
use std::path::Path;

use crate::spark;

/// Ticks a frame confirms and ticks it then predicts. The last is a session's deepest rollback
/// (mvs-net `KEEP_BEHIND` + `MAX_PREDICTION`).
const DEPTHS: [(usize, usize); 4] = [(1, 1), (1, 3), (1, 6), (8, 16)];
/// A guess repeats the last confirmed input this long, then lets go.
const HOLD: usize = 8;

/// Every stateful host service in one guest: moves on attack, bodies on special, a gate on up special, a clock on down special, a
/// mark on jump and a rewind on dodge.
const SERVICES: &str = r#"(module
    (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
    (import "mvs_v1" "axis" (func $axis (param i32) (result f32)))
    (import "mvs_v1" "input" (func $held (param i32) (result i32)))
    (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
    (import "mvs_v1" "consume" (func $consume (param i32)))
    (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
    (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
    (import "mvs_v1" "body" (func $body (param i32 i32) (result f32)))
    (import "mvs_v1" "puppet" (func $puppet (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
    (import "mvs_v1" "portal" (func $portal (param i32) (result f32)))
    (import "mvs_v1" "gate" (func $gate (param i32 i32 f32 f32 f32 f32 f32 i32 i32)))
    (import "mvs_v1" "clock" (func $clock (param i32 i32 i32 i32)))
    (import "mvs_v1" "mark" (func $mark (param i32 i32 i32) (result i32)))
    (import "mvs_v1" "set_mark" (func $set_mark (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
    (import "mvs_v1" "history" (func $history (param i32 i32) (result f32)))
    (import "mvs_v1" "start_move" (func $start (param i32)))
    (import "mvs_v1" "rewind" (func $rewind (param i32 i32)))
    (memory (export "memory") 1 1)
    (func $count (param $word i32)
        (call $write (local.get $word) (i32.add (call $read (local.get $word)) (i32.const 1))))
    (func $foe (param i32) (result i32) (i32.trunc_f32_s (call $fighter (i32.const 1) (local.get 0))))
    (func (export "hit_given") (param $damage f32)
        (call $write (i32.const 0) (i32.add (call $read (i32.const 0))
            (i32.trunc_f32_s (f32.mul (local.get $damage) (f32.const 100))))))
    (func (export "hit_taken") (param f32) (call $count (i32.const 1)))
    (func (export "outcome") (param i32 i32) (call $count (i32.const 2)))
    (func $spawn (param $slot i32) (param $x f32)
        (if (f32.lt (call $body (local.get $slot) (i32.const 10)) (f32.const 0)) (then
            (call $puppet (local.get $slot) (i32.trunc_f32_s (call $body (local.get $slot) (i32.const 12)))
                (i32.const 1) (local.get $x) (f32.const 20) (i32.const 240)
                (f32.const 0) (f32.const 0) (i32.const 0)))))
    (func $drive (param $slot i32)
        (if (f32.ge (call $body (local.get $slot) (i32.const 10)) (f32.const 0)) (then
            (call $puppet (local.get $slot) (i32.trunc_f32_s (call $body (local.get $slot) (i32.const 12)))
                (i32.const 0) (f32.const 0) (f32.const 0) (i32.const 0)
                (call $axis (i32.const 0)) (f32.const 0) (call $held (i32.const 0))))))
    (func (export "before_control") (local $y f32)
        (if (call $pressed (i32.const 0)) (then
            (call $consume (i32.const 0))
            (call $start (if (result i32) (call $held (i32.const 4)) (then (i32.const 2))
                (else (i32.and (call $read (i32.const 1)) (i32.const 1)))))
            (return)))
        (if (call $pressed (i32.const 1)) (then
            (call $consume (i32.const 1))
            (if (f32.gt (call $axis (i32.const 1)) (f32.const 0.5)) (then
                (call $count (i32.const 3))
                (local.set $y (f32.add (call $fighter (i32.const 0) (i32.const 1)) (f32.const 12)))
                (call $gate (i32.trunc_f32_s (call $portal (i32.const 0))) (i32.const 1)
                    (call $fighter (i32.const 0) (i32.const 0)) (local.get $y)
                    (f32.sub (f32.const 0) (call $fighter (i32.const 0) (i32.const 0)))
                    (f32.add (local.get $y) (f32.const 200))
                    (f32.const 60) (i32.const 180) (i32.const 15))
                (return)))
            (if (f32.lt (call $axis (i32.const 1)) (f32.const -0.5)) (then
                (if (i32.ge_s (call $foe (i32.const 10)) (i32.const 0)) (then
                    (call $clock (call $foe (i32.const 10)) (call $foe (i32.const 11))
                        (i32.const 20000) (i32.const 45))))
                (return)))
            (call $spawn (i32.const 0) (f32.const -160))
            (call $spawn (i32.const 1) (f32.const 160))
            (return)))
        (if (call $pressed (i32.const 3)) (then
            (if (f32.gt (call $history (i32.const 0) (i32.const 0)) (f32.const 40)) (then
                (call $consume (i32.const 3))
                (call $rewind (i32.const 30) (i32.const 3))
                (return)))))
        (if (i32.and (call $pressed (i32.const 2)) (i32.ge_s (call $foe (i32.const 10)) (i32.const 0))) (then
            (call $set_mark (i32.const 0) (call $mark (i32.const -1) (i32.const 0) (i32.const 0))
                (call $foe (i32.const 10)) (call $foe (i32.const 11)) (i32.const 19)
                (i32.add (call $mark (i32.const -1) (i32.const 0) (i32.const 4)) (i32.const 1))
                (i32.const 200) (i32.const -1) (i32.const 0))))
        (call $write (i32.const 4) (call $mark (i32.const -1) (i32.const 0) (i32.const 4)))
        (call $drive (i32.const 0))
        (call $drive (i32.const 1))))"#;

struct Match {
    defs: Vec<Definition>,
    setup: MatchSetup,
}

impl Match {
    fn new(players: Vec<MatchPlayer>, defs: Vec<Definition>, ko_zoom: KoZoomRule) -> Self {
        Self { defs, setup: MatchSetup { players, ko_zoom, ..Default::default() } }
    }

    fn world(&self, defs: &[Definition]) -> World {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let mut keys: Vec<_> = self
            .setup
            .players
            .iter()
            .filter_map(|p| p.character.as_deref())
            .filter(|k| !mvs_data::is_package_key(k))
            .collect();
        keys.dedup();
        if keys.is_empty() {
            keys.push("shaggy");
        }
        let mut data = mvs_data::GameData::load(&store, &keys, "trainingroomsmall").unwrap();
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
        let mut defs = defs.to_vec();
        if defs.iter().any(Definition::needs_contacts) {
            let sources = mvs_data::ContactSources::read(&store).unwrap();
            for d in &mut defs {
                d.resolve_contacts(&data, &sources).unwrap();
            }
        }
        package::lab_world(data, 7, &self.setup, &defs).unwrap()
    }
}

fn player(id: &str) -> MatchPlayer {
    MatchPlayer { character: Some(id.into()), ..Default::default() }
}

struct Dice(u32);

impl Dice {
    fn next(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }

    fn stick(&mut self) -> f32 {
        [-1., 0., 1.][self.next(3) as usize]
    }

    fn input(&mut self) -> InputState {
        InputState {
            x: self.stick(),
            y: self.stick(),
            attack: self.next(3) == 0,
            special: self.next(3) == 0,
            jump: self.next(4) == 0,
            dodge: self.next(6) == 0,
            item: self.next(9) == 0,
            ..Default::default()
        }
    }
}

/// Presses random buttons near the opponent. Each player in turn also walks off the stage.
struct Pilot {
    dice: Dice,
    left: u32,
    now: InputState,
}

impl Pilot {
    fn input(&mut self, w: &World, me: usize, tick: usize) -> InputState {
        let x = w.fighter(w.players[me]).body.x;
        let phase = tick / 500;
        if phase % 2 == 1 && phase / 2 % w.players.len() == me && tick % 500 < 320 {
            return InputState { x: if x < 0. { -1. } else { 1. }, ..Default::default() };
        }
        if self.left == 0 {
            self.left = 2 + self.dice.next(14);
            self.now = self.dice.input();
            if self.dice.next(3) != 0 {
                let foe = w.fighter(w.players[(me + 1) % w.players.len()]).body.x;
                self.now.x = if foe < x { -1. } else { 1. };
            }
        }
        self.left -= 1;
        self.now
    }
}

/// What the tape reached, so a tape that stops reaching it fails instead of passing on an idle match.
#[derive(Debug, Default)]
struct Reached {
    kos: i32,
    damage: f32,
    actors: usize,
    bodies: usize,
    clocks: usize,
    gates: usize,
    stops: usize,
    rewinds: usize,
    /// Only of the services guest, which copies its mark's stacks to word 4.
    marks: usize,
    forms: usize,
    disabled: bool,
}

struct Tape {
    inputs: Vec<Vec<InputState>>,
    hashes: Vec<u64>,
    reached: Reached,
}

/// A local fighter may have only a ground neutral. Start both worlds in
/// reach, as in package_moves, so even a slow fighter can land the opening hit.
fn face_off(w: &mut World) {
    for (id, x, dir) in [(w.players[0], -52.5, 1.), (w.players[1], 52.5, -1.)] {
        let body = &mut w.fighter_mut(id).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = dir;
    }
}

fn record(w: &mut World, ticks: usize, local: bool) -> Tape {
    let mut pilots: Vec<_> = (1..=w.players.len() as u32)
        .map(|i| Pilot { dice: Dice(977 * i), left: 0, now: InputState::default() })
        .collect();
    let mut tape = Tape { inputs: Vec::new(), hashes: vec![hash_of(w)], reached: Reached::default() };
    let r = &mut tape.reached;
    // Keep every random tick, the original dice streams and the walk-off schedule.
    let opening = if local { 225 } else { 0 };
    for frame in 0..opening + ticks {
        let inputs = if frame < opening {
            // Let both players land before pressing neutral attack.
            let mut opening_inputs = vec![InputState::default(); 2];
            opening_inputs[0].attack = frame == 90;
            opening_inputs
        } else {
            pilots.iter_mut().enumerate().map(|(i, p)| p.input(w, i, frame - opening)).collect()
        };
        let samples: Vec<_> = w.players.iter().map(|&f| script::history::len(w, f)).collect();
        w.step(&inputs);
        w.events.clear();
        tape.inputs.push(inputs);
        tape.hashes.push(hash_of(w));
        r.actors = r.actors.max(w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count());
        r.bodies = r.bodies.max(w.pawns.as_ref().map_or(0, |p| p.len() - w.players.len()));
        r.stops += script::time::cues(w).count();
        r.kos = w.players.iter().map(|&f| w.fighter(f).stats.kos).sum();
        for (&f, had) in w.players.iter().zip(samples) {
            r.damage = mvs_sim::math::max(r.damage, w.fighter(f).stats.damage);
            r.clocks += usize::from(script::clock(w, f)[0] >= 0);
            r.gates += usize::from(script::portal(w, f)[1] > 0.);
            r.forms += usize::from(script::active_form(w, f) != 0);
            r.rewinds += usize::from(had > 0 && (1..had).contains(&script::history::len(w, f)));
            if let Some(s) = script::inspect(w, f) {
                r.disabled |= s.disabled;
                r.marks += usize::from(s.words.get(4).is_some_and(|&n| n > 0));
            }
        }
    }
    tape
}

fn guess(tape: &Tape, confirmed: usize, k: usize, local: usize, mut noise: Option<&mut Dice>) -> Vec<InputState> {
    let mut inputs = tape.inputs[k].clone();
    let last = confirmed - 1;
    for (i, input) in inputs.iter_mut().enumerate().filter(|(i, _)| *i != local) {
        *input = match &mut noise {
            Some(dice) => dice.input(),
            None if k - last <= HOLD => tape.inputs[last][i],
            None => InputState::default(),
        };
    }
    inputs
}

fn roll_back(mut w: World, tape: &Tape, (burst, ahead): (usize, usize)) {
    let at = format!("{burst} confirmed, {ahead} predicted");
    let players = w.players.len();
    let end = tape.inputs.len();
    let mut dice = Dice(31);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let (mut confirmed, mut saved, mut frame) = (0, 0, 0);
    while confirmed < end {
        assert!(ring.load(saved, &mut w));
        for _ in 0..burst.min(end - confirmed) {
            w.step(&tape.inputs[confirmed]);
            w.events.clear();
            confirmed += 1;
            assert_eq!(hash_of(&w), tape.hashes[confirmed], "{at}: tick {confirmed} differs");
        }
        saved = u32::try_from(confirmed).unwrap();
        ring.save(saved, &w);
        w.predicted = true;
        for k in confirmed..end.min(confirmed + ahead) {
            // A session keeps a line whose guesses held, so a right guess must run to the confirmed state too.
            let inputs = match frame % 3 {
                0 => guess(tape, confirmed, k, frame % players, None),
                1 => guess(tape, confirmed, k, frame % players, Some(&mut dice)),
                _ => tape.inputs[k].clone(),
            };
            w.step(&inputs);
            w.events.clear();
            if frame % 3 == 2 {
                assert_eq!(hash_of(&w), tape.hashes[k + 1], "{at}: right guess of tick {} differs", k + 1);
            }
        }
        w.predicted = false;
        frame += 1;
    }
}

/// The second peer loads its own data and lists the packages in another order. Its rollbacks run on other threads,
/// which start without a script instance.
fn check(name: &str, m: &Match, ticks: usize) -> Reached {
    check_tape(name, m, ticks, false)
}

fn check_tape(name: &str, m: &Match, ticks: usize, local: bool) -> Reached {
    let mut direct = m.world(&m.defs);
    let mut peer = m.world(&m.defs.iter().rev().cloned().collect::<Vec<_>>());
    if local {
        face_off(&mut direct);
        face_off(&mut peer);
    }
    peer.events.clear();
    let tape = record(&mut direct, ticks, local);
    assert_eq!(hash_of(&peer), tape.hashes[0], "{name}: the peers start apart");
    std::thread::scope(|s| {
        for depth in DEPTHS {
            let (w, tape) = (peer.clone(), &tape);
            s.spawn(move || roll_back(w, tape, depth));
        }
    });
    eprintln!("{name}: {} ticks, {:?}", tape.inputs.len(), tape.reached);
    assert!(!direct.script_failed() && !peer.script_failed(), "{name}: runtime failure");
    assert!(!tape.reached.disabled, "{name}: a script was disabled");
    assert!(tape.reached.kos > 0 && tape.reached.damage > 0., "{name}: no knockout or hit");
    tape.reached
}

#[test]
#[ignore = "needs MVS_STORE"]
fn bodies_gates_clocks_marks_and_rewinds() {
    let manifest = spark::SQUALL.0.replace(r#"["charge"]"#, r#"["charge", "taken", "seen", "gates", "marks"]"#);
    let (id, def) = spark::package((&manifest, spark::SQUALL.1), &wat::parse_str(SERVICES).unwrap());
    let m = Match::new(vec![player(&id); 2], vec![def], KoZoomRule::Off);
    let r = check("services mirror", &m, 3000);
    assert!(r.bodies > 1 && r.clocks > 0 && r.gates > 0 && r.marks > 0 && r.rewinds > 0, "{r:?}");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn helper_mirror() {
    let (id, def) = spark::package(spark::ORBIT, spark::ORBIT_WASM);
    let m = Match::new(vec![player(&id); 2], vec![def], KoZoomRule::Off);
    assert!(check("helpers mirror", &m, 2000).actors >= 16);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn time_stop_forms_and_ko_zoom() {
    let (a, stop) = spark::package(spark::ECLIPSE, spark::ECLIPSE_WASM);
    let (b, form) = spark::package(spark::PRISM, spark::PRISM_WASM);
    let m = Match::new(vec![player(&a), player(&b)], vec![stop, form], KoZoomRule::EveryKo);
    let r = check("time stop against forms", &m, 3000);
    assert!(r.stops > 0 && r.forms > 0, "{r:?}");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn four_players_with_a_beta_fighter() {
    let (a, links) = spark::package(spark::WINCH, spark::WINCH_WASM);
    let (b, contacts) = spark::package(spark::RELAY, spark::RELAY_WASM);
    let (c, team) = spark::package(spark::RALLY, spark::RALLY_WASM);
    let players = vec![player(&a), player(&b), player(&c), player("shaggy")];
    check("four players", &Match::new(players, vec![links, contacts, team], KoZoomRule::Off), 2000);
}

fn local_folder() -> Option<std::ffi::OsString> {
    let folder = std::env::var_os("MVS_ROLLBACK_FIGHTER").filter(|p| !p.is_empty());
    if folder.is_none() {
        eprintln!("skip: set MVS_ROLLBACK_FIGHTER to the folder containing fighter.toml");
    }
    folder
}

/// Set MVS_ROLLBACK_FIGHTER to the folder containing fighter.toml. Set MVS_ROLLBACK_OTHER
/// to a different fighter folder to also exercise the pair in reversed catalog order.
#[test]
#[ignore = "needs MVS_STORE and MVS_ROLLBACK_FIGHTER"]
fn local_package() {
    let Some(folder) = local_folder() else { return };
    let (id, def, perks) = read(Path::new(&folder));
    let me = MatchPlayer { perks, ..player(&id) };
    for (name, other) in [("local mirror", me.clone()), ("local against a beta fighter", player("shaggy"))] {
        check_tape(name, &Match::new(vec![me.clone(), other], vec![def.clone()], KoZoomRule::Off), 6000, true);
    }
    if let Some(other) = std::env::var_os("MVS_ROLLBACK_OTHER").filter(|p| !p.is_empty()) {
        let (key, second, perks) = read(Path::new(&other));
        let foe = MatchPlayer { perks, ..player(&key) };
        check_tape("two local fighters", &Match::new(vec![me, foe], vec![def, second], KoZoomRule::Off), 6000, true);
    }
}

fn read(folder: &Path) -> (String, Definition, Vec<String>) {
    use mvs_fighter_format::author;
    let path = folder.join("fighter.toml");
    let (header, moves) = author::load(&path).unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&header).unwrap();
    let fields = m.as_object_mut().unwrap();
    let id = fields["id"].as_str().unwrap().to_owned();
    let full = fields.remove("simulation").is_some();
    let short = fields.remove("moves").and_then(|v| v.as_bool()).unwrap_or_default();
    let mut take = |key: &str| fields.remove(key).unwrap_or_else(|| serde_json::json!([]));
    let (state, guards, perks, config) = (take("state"), take("guards"), take("perks"), take("script"));
    for key in [
        "creator",
        "page",
        "costumes",
        "default_skin",
        "roster",
        "recommended",
        "move_list",
        "format",
        "id",
        "version",
        "name",
        "presentation",
        "rig",
        "bindings",
    ] {
        take(key);
    }
    let perks = perks.as_array().unwrap().first().map(|p| format!("{id}#{}", p["id"].as_str().unwrap()));
    let mut def = Definition::new(&id, serde_json::from_value(m).unwrap()).unwrap();
    if full {
        let (json, samples) = author::simulation(&path).unwrap();
        def = def.with_simulation(&json, &samples).unwrap();
    } else {
        def = def.with_state(serde_json::from_value(state).unwrap(), serde_json::from_value(guards).unwrap()).unwrap();
    }
    if config.is_object() {
        let code = author::script(&path).unwrap();
        def = def.with_script(serde_json::from_value(config).unwrap(), &code).unwrap();
    }
    if short {
        def = def.with_moves(&moves).unwrap();
    }
    (id, def, perks.into_iter().collect())
}

/// The cost of a session's deepest rollback beside the same frame with two beta fighters.
#[test]
#[ignore = "isolated timing, needs MVS_STORE and MVS_ROLLBACK_FIGHTER"]
fn rollback_cost() {
    let Some(folder) = local_folder() else { return };
    let (id, def, perks) = read(Path::new(&folder));
    let me = MatchPlayer { perks, ..player(&id) };
    let local = Match::new(vec![me; 2], vec![def], KoZoomRule::Off);
    let beta = Match::new(vec![player("shaggy"), player("batman")], Vec::new(), KoZoomRule::Off);
    let move_of = |w: &World| w.fighter(w.players[0]).montages.montage.as_ref().map(|m| m.montage.uid);
    for (name, m) in [("beta", &beta), ("local", &local)] {
        let mut w = m.world(&m.defs);
        let start = w.clone();
        let tape = record(&mut w, 3000, false);
        w.clone_from(&start);
        let mut ring = SnapshotRing::new(2, &w);
        let (mut frames, mut steps, mut starts, mut saves) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for at in 0..tape.inputs.len() - 24 {
            ring.save(0, &w);
            let begin = std::time::Instant::now();
            assert!(ring.load(0, &mut w));
            for (n, inputs) in tape.inputs[at..at + 24].iter().enumerate() {
                let before = move_of(&w);
                let step = std::time::Instant::now();
                w.step(inputs);
                w.events.clear();
                let took = step.elapsed();
                let after = move_of(&w);
                if after.is_some() && after != before { &mut starts } else { &mut steps }.push(took);
                if n == 7 {
                    let save = std::time::Instant::now();
                    ring.save(1, &w);
                    saves.push(save.elapsed());
                }
            }
            frames.push(begin.elapsed());
            assert!(ring.load(0, &mut w));
            w.step(&tape.inputs[at]);
            w.events.clear();
        }
        eprintln!("{name}: {:?}", tape.reached);
        for (what, mut t) in
            [("24 tick rollback", frames), ("step", steps), ("step that starts a move", starts), ("save", saves)]
        {
            t.sort_unstable();
            let n = t.len();
            eprintln!("  {what}: median {:?}, p99 {:?}, max {:?}, n {n}", t[n / 2], t[n * 99 / 100], t[n - 1]);
        }
    }
}
