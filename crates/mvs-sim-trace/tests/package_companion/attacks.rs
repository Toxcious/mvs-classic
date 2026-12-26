//! Pick and press each imported attack in the Lab. Only starting positions,
//! airborne placement and the explicit second-tick montage stop are forced.
//! Get the detached rows by firing a real slingshot and waiting for it to land.
use super::{Book, Case, Frame, InputState, Store, World, comparison, frame_of};
use mvs_data::fighter::AttackEntry;
use mvs_sim::{
    MatchSetup,
    actors::{ProjectileExt, WorldActorState, actor_montage::montage_active},
    chars::CharState,
    events::Event,
    fighter::{self, anim::stop_montage, control},
    input::{Btn, Dir, NO_INPUT},
    package::{lab_world, script},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
};
use std::{
    collections::BTreeSet,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::OnceLock,
};

const CASE: Case = Case { name: "directed", ticks: 0, seed: 7, players: &[(0, false, false)] };
const TABLES: [(&str, &str, usize); 4] = [
    ("NG", "AttacksNormalGround", 6),
    ("NA", "AttacksNormalAir", 5),
    ("SG", "AttacksSpecialGround", 7),
    ("SA", "AttacksSpecialAir", 7),
];

#[derive(Clone)]
struct Row {
    code: String,
    table: &'static str,
    index: usize,
    attack: AttackEntry,
}

impl Row {
    fn out(&self) -> bool {
        self.attack.conditions.iter().flatten().any(|g| g == "JerryOutCondition_C")
    }

    fn tennis(&self) -> bool {
        self.out() && self.button() == Btn::Special && self.dir() == Dir::Neutral
    }

    fn air_cast(&self) -> bool {
        matches!(self.code.as_str(), "SA3" | "SA4")
    }

    fn button(&self) -> Btn {
        match self.attack.required_button_input {
            0 => Btn::Attack,
            1 => Btn::Special,
            n => panic!("{} unexpected button {n}", self.code),
        }
    }

    fn dir(&self) -> Dir {
        control::dir_of(self.attack.required_direction_input).unwrap()
    }

    fn press(&self) -> InputState {
        InputState {
            attack: self.button() == Btn::Attack,
            special: self.button() == Btn::Special,
            atk_dir: Some(self.dir()),
            ..NO_INPUT
        }
    }

    fn pick(&self, w: &World) {
        let f = w.players[0];
        assert_eq!(fighter::in_air(w, f), self.table.ends_with("Air"), "{}", self.code);
        let rows = control::pawn_table(&w.data, w, f, self.table);
        let mut matches = rows.iter().enumerate().filter(|(_, row)| {
            row.required_button_input == self.attack.required_button_input
                && row.required_direction_input == self.attack.required_direction_input
                && row.attack_montage == self.attack.attack_montage
        });
        assert_eq!(matches.next().map(|(i, _)| i), Some(self.index), "{}", self.code);
        assert!(matches.next().is_none(), "{} ambiguous row", self.code);
        // Run the real selector on a clone. Both worlds still see the full
        // table, slot charges and unmodified conditions at the press.
        let a = control::pick_attack(&mut w.clone(), f, self.button(), self.dir(), self.dir(), None)
            .unwrap_or_else(|| panic!("{} no eligible attack", self.code));
        assert!(!a.item, "{}", self.code);
        assert_eq!(w.names.str(a.montage), self.attack.attack_montage, "{}", self.code);
        assert_eq!(a.ability_slot, self.attack.ability_slot, "{}", self.code);
        assert_eq!(a.allow_pre_attack_rotation, self.attack.allow_pre_attack_rotation, "{}", self.code);
        let expected: Vec<_> = rows[self.index].conditions.iter().flatten().map(|name| w.lit(name)).collect();
        assert_eq!(a.conditions.as_ref(), Some(&expected), "{}", self.code);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Goal {
    Hit,
    Miss,
    Interrupt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    x: f32,
    height: f32,
    distance: f32,
    target_height: f32,
}

impl Placement {
    fn apply(self, w: &mut World) {
        let positions = [(self.x, self.height), (self.x + self.distance, self.target_height)];
        for (i, (x, y)) in positions.into_iter().enumerate() {
            let f = w.players[i];
            assert!(!fighter::in_air(w, f));
            if y > 0. {
                fighter::set_grounded(w, f, false);
            }
            let body = &mut w.fighter_mut(f).body;
            body.x = x;
            body.prev_x = x;
            body.y += y;
            body.prev_y = body.y;
            body.facing_dir = if i == 0 || self.distance < 0. { 1. } else { -1. };
        }
    }
}

struct Trial {
    row: Row,
    goal: Goal,
    place: Placement,
    presses: Vec<InputState>,
}

impl Trial {
    fn begin(&self, w: &mut World) {
        self.place.apply(w);
        self.row.pick(w);
    }

    fn step(&self, w: &mut World, tick: usize) {
        let f = w.players[0];
        if self.goal == Goal::Interrupt && tick == 1 {
            let uid = w.fighter(f).montages.montage.as_ref().expect("active before interrupt").montage.uid;
            stop_montage(w, f, Some(0.), None);
            assert!(w.fighter(f).montages.montage.as_ref().is_none_or(|m| m.montage.uid != uid), "{}", self.row.code);
        }
        let before = w.fighter(f).montages.play_seq;
        w.step(&[self.presses[tick], NO_INPUT]);
        if tick == 0 {
            let fighter = w.fighter(f);
            let key = w.lit(&self.row.attack.attack_montage);
            assert!(fighter.montages.play_seq > before, "{} no start", self.row.code);
            assert!(
                fighter.controls.recent_attacks.contains(&(self.row.button(), Some(key))),
                "{} did not start {}",
                self.row.code,
                self.row.attack.attack_montage
            );
        }
    }
}

fn hit(w: &World) -> bool {
    w.events.iter().any(|e| matches!(e, Event::Hit { attacker: 0, victim: 1, .. }))
}

// SG6 and SA2 fire an inert ball. Jerry's return swing hits enemies
// around him. A later fighter reflect would power up the ball itself.
#[derive(Default, Debug)]
struct Outcome {
    hit: bool,
    returned: bool,
    swing_hit: bool,
}

impl Outcome {
    fn observe(&mut self, w: &World, row: &Row) {
        self.hit |= hit(w);
        if !row.tennis() || self.returned {
            return;
        }
        self.returned = w.actors.projectiles.iter().any(|(_, p)| {
            let ProjectileExt::TennisBall(ball) = &p.ext else { return false };
            p.owner == Some(w.players[0])
                && !p.dead
                && !p.hit_on
                && !ball.is_reflected
                && ball.do_once_closed
                && ball.bounce_number == 1
                && !ball.home_on
                && ball
                    .jerry
                    .and_then(|j| montage_active(w, j))
                    .is_some_and(|m| w.names.str(m) == "Tom_and_Jerry_Only_Jerry_ReflectSwing_Montage")
        });
        if self.returned {
            self.swing_hit =
                w.events.iter().any(|e| matches!(e, Event::Hit { attacker: 0, victim: 1, pain_damage: 6., .. }));
        }
    }

    fn matches(&self, trial: &Trial) -> bool {
        self.hit == (trial.goal == Goal::Hit)
            && (!trial.row.tennis() || (self.returned == (trial.goal != Goal::Interrupt) && self.swing_hit == self.hit))
    }
}

// Keep a real, settled companion available for the tennis shot. Never seed a
// guest word, hide a mesh or edit either fighter's availability flags.
fn launch(ready: &World, row: &Row) -> (Trial, World) {
    for (x, y) in [(-450., -1.), (-650., -1.), (-700., 0.), (-350., -1.)] {
        let mut w = ready.clone();
        let mut trial = Trial {
            row: row.clone(),
            goal: Goal::Miss,
            place: Placement { x, height: 0., distance: -200., target_height: 0. },
            presses: vec![row.press()],
        };
        trial.begin(&mut w);
        for tick in 0..180 {
            if tick > 0 {
                trial.presses.push(InputState { y: if tick < 36 { y } else { 0. }, ..NO_INPUT });
            }
            trial.step(&mut w, tick);
            if hit(&w) {
                break;
            }
            w.events.clear();
            let a = w.fighter(w.players[0]);
            let CharState::TomAndJerry(s) = &a.cs else { unreachable!() };
            // Leave room around the next starting point at x = 0 so an
            // immediate pickup cannot consume the press under test.
            if !s.jerry_attached
                && a.montages.montage.is_none()
                && w.actors.actors.iter().any(|(_, a)| {
                    !a.dead
                        && matches!(&a.state, WorldActorState::JerryActor(j)
                        if !j.hit_on && j.following.is_none() && j.x.abs() > 225.)
                })
            {
                return (trial, w);
            }
        }
    }
    panic!("neutral special failed to leave a live, landed companion");
}

// An airborne opponent falls past the lure while the caster's gravity
// is suspended. Measure the fall during an unopposed cast, then replay
// from the start with the target lined up for the reel or the flight.
// Neither actor moves by hand after the input.
fn air_cast_targets(start: &World, row: &Row, side: f32, hold: usize) -> Vec<Placement> {
    let mut w = start.clone();
    let place = Placement { x: 0., height: 320., distance: -side * 700., target_height: 2100. };
    let mut cast = Trial { row: row.clone(), goal: Goal::Miss, place, presses: vec![NO_INPUT; 100] };
    cast.presses[..hold].fill(row.press());
    cast.begin(&mut w);
    let mut targets = Vec::new();
    for tick in 0..cast.presses.len() {
        cast.step(&mut w, tick);
        assert!(!hit(&w), "{} probe hit the target behind the caster", row.code);
        w.events.clear();
        let Some((p, lure)) = w.actors.projectiles.iter().find_map(|(_, p)| match &p.ext {
            ProjectileExt::Lure(lure) if !p.dead => Some((p, lure)),
            _ => None,
        }) else {
            continue;
        };
        let offset = p.y - fighter::actor_y(&w, w.players[1]);
        let target_height = place.target_height + offset;
        if (p.hit_on || lure.activate_closed) && p.x * side > 200. && (0.0..=2100.).contains(&target_height) {
            targets.push(Placement { distance: p.x, target_height, ..place });
        }
        if lure.activate_closed || lure.has_bounced {
            break;
        }
    }
    targets.reverse();
    targets.into_iter().step_by(4).take(5).collect()
}

fn placements(start: &World, row: &Row, goal: Goal, hold: usize) -> Vec<Placement> {
    let high = if row.table.ends_with("Air") { 320. } else { 0. };
    let side = if row.dir() == Dir::Back { -1. } else { 1. };
    if row.air_cast() && goal == Goal::Hit {
        let mut places = air_cast_targets(start, row, side, hold);
        for distance in [1200., 1050., 1350., 900.] {
            places.push(Placement { x: 0., height: high, distance: side * distance, target_height: 0. });
        }
        return places;
    }
    let mut places = Vec::new();
    let mut add = |place| {
        if !places.contains(&place) {
            places.push(place);
        }
    };
    if row.tennis() && goal != Goal::Interrupt {
        let j = start
            .actors
            .actors
            .iter()
            .find_map(|(_, a)| match &a.state {
                WorldActorState::JerryActor(j) if !a.dead && !j.hit_on && j.following.is_none() => Some(j.x),
                _ => None,
            })
            .expect("live companion from launch");
        let away = if j < 0. { 700. } else { -700. };
        // A ground or air serve aims at the same landed companion.
        // Test a flight across the stage, then the close-range return.
        for height in [high, high * 0.5] {
            for x in [0., j - 220., j + 220., j - 350., j + 350.] {
                let target = if goal == Goal::Hit { j } else { away };
                add(Placement { x, height, distance: target - x, target_height: 0. });
            }
        }
        return places;
    }

    // Try proven one-tap placements first. The lure travels past the
    // point-blank target used for the other attacks.
    let first = match (row.code.as_str(), goal) {
        ("SG2" | "SG3", Goal::Hit) => 750.,
        ("SA7", Goal::Hit) => 170.,
        ("SG7" | "SA7", Goal::Miss) => 760.,
        (_, Goal::Hit) => 110.,
        _ => -700.,
    };
    add(Placement { x: 0., height: high, distance: side * first, target_height: high });
    if goal == Goal::Hit && matches!(row.code.as_str(), "SG2" | "SG3") {
        for distance in [850., 950.] {
            add(Placement { x: 0., height: high, distance: side * distance, target_height: high });
        }
    }
    let distances: &[f32] = if goal == Goal::Hit {
        &[110., 50., 170., 240., 330., 450., 600., 750., 0., -60., -150.]
    } else {
        &[-700., -500., 760., -850.]
    };
    for target_height in [high, high + 140., high + 300., 600., 0.] {
        for &distance in distances {
            add(Placement { x: 0., height: high, distance: side * distance, target_height });
        }
    }
    places
}

fn find(start: &World, row: &Row, goal: Goal) -> Trial {
    let duration = if goal == Goal::Interrupt { 90 } else { 240 };
    let mut example = Outcome::default();
    // The air cast starts charging around tick 43. A 24-tick press
    // releases at the same time as a tap.
    let holds = if row.air_cast() && goal == Goal::Hit { [1, 72] } else { [1, 24] };
    for hold in holds {
        for place in placements(start, row, goal, hold) {
            let mut trial = Trial { row: row.clone(), goal, place, presses: vec![NO_INPUT; duration] };
            trial.presses[..hold].fill(row.press());
            let mut probe = start.clone();
            trial.begin(&mut probe);
            let mut outcome = Outcome::default();
            let mut cast = false;
            for tick in 0..duration {
                trial.step(&mut probe, tick);
                outcome.observe(&probe, row);
                probe.events.clear();
                if outcome.hit && goal != Goal::Hit {
                    break;
                }
                // This cast deals no damage after its single lure ends.
                // Only discard failed probes. Keep all ticks of accepted cases.
                if row.air_cast() && goal == Goal::Hit && !outcome.hit {
                    let live = probe
                        .actors
                        .projectiles
                        .iter()
                        .any(|(_, p)| !p.dead && matches!(p.ext, ProjectileExt::Lure(_)));
                    if cast && !live {
                        break;
                    }
                    cast |= live;
                }
            }
            if outcome.matches(&trial) {
                eprintln!("{} {goal:?} {place:?} hold={hold} {}", row.code, row.attack.attack_montage);
                return trial;
            }
            if outcome.hit || outcome.returned {
                example = outcome;
            }
        }
    }
    panic!("{} no native {goal:?} found for {}, observed {example:?}", row.code, row.attack.attack_montage);
}

// Keep the full assertion output for each failing case. Each probe and
// comparison starts from a fresh clone, so a panic never taints the next.
#[derive(Clone, Default)]
struct Failures(Vec<String>);

impl Failures {
    fn attempt<T>(&mut self, label: &str, run: impl FnOnce() -> T) -> Option<T> {
        match catch_unwind(AssertUnwindSafe(run)) {
            Ok(value) => Some(value),
            Err(_) => {
                eprintln!("FAILED {label}");
                self.0.push(label.to_owned());
                None
            }
        }
    }

    fn check(&self) {
        assert!(self.0.is_empty(), "{} failures: {}", self.0.len(), self.0.join(", "));
    }
}

struct Matrix {
    release: Trial,
    trials: Vec<Trial>,
    failures: Failures,
}

// Both tests use the same seed, data and setup. Share only native input
// recipes and failures, never the worlds or the results of the paired run.
fn matrix(start: &World) -> &'static Matrix {
    static RECIPES: OnceLock<Matrix> = OnceLock::new();
    RECIPES.get_or_init(|| probe_rows(start))
}

fn probe_rows(start: &World) -> Matrix {
    let mut ready = start.clone();
    for _ in 0..90 {
        ready.step(&[NO_INPUT; 2]);
        ready.events.clear();
    }
    let mut rows = vec![];
    for (prefix, table, count) in TABLES {
        let entries = control::pawn_table(&ready.data, &ready, ready.players[0], table);
        assert_eq!(entries.len(), count, "{table}");
        for (index, attack) in entries.into_iter().enumerate() {
            rows.push(Row { code: format!("{prefix}{}", index + 1), table, index, attack });
        }
    }
    assert_eq!(rows.len(), 25);
    assert_eq!(rows.iter().filter(|r| r.out()).count(), 5);
    assert_eq!(rows.iter().filter(|r| r.tennis()).map(|r| r.code.as_str()).collect::<Vec<_>>(), ["SG6", "SA2"]);
    let (release, detached) = launch(&ready, rows.iter().find(|r| r.code == "SG5").unwrap());
    let mut failures = Failures::default();
    let mut trials = Vec::new();
    for row in &rows {
        let w = if row.out() { &detached } else { &ready };
        for goal in [Goal::Hit, Goal::Miss, Goal::Interrupt] {
            let label = format!("native {} {goal:?}", row.code);
            if let Some(trial) = failures.attempt(&label, || find(w, row, goal)) {
                trials.push(trial);
            }
        }
    }
    assert_eq!(trials.len() + failures.0.len(), 75);
    Matrix { release, trials, failures }
}

fn native(store: &Store) -> (World, MatchSetup) {
    let data = mvs_data::GameData::load(store, &["tomandjerry", "shaggy"], "trainingroomsmall").unwrap();
    let setup = MatchSetup {
        players: ["tomandjerry", "shaggy"]
            .map(|name| MatchPlayer { character: Some(name.into()), ..Default::default() })
            .into(),
        ..Default::default()
    };
    (World::new(data.into(), CASE.seed, &setup).unwrap(), setup)
}

fn record(w: &World, book: &Book, inputs: &[InputState], label: &str) -> Frame {
    let written = frame_of(w, book, inputs, &w.events);
    assert!(written.unmapped.is_empty(), "{label}: {:?}", written.unmapped);
    assert!(written.unrecorded.is_empty(), "{label}: {:?}", written.unrecorded);
    written.frame
}

#[derive(Clone)]
struct Pair {
    native: World,
    package: World,
}

impl Pair {
    // A setup mismatch stays fatal. Replay its inputs independently from
    // fresh worlds for diagnostics so one mismatch cannot hide every row.
    fn prepare(&mut self, failures: &mut Failures, label: &str, trial: Option<&Trial>) {
        let mut checked = self.clone();
        if failures.attempt(label, || checked.run(trial)).is_some() {
            *self = checked;
            return;
        }
        for w in [&mut self.native, &mut self.package] {
            if let Some(t) = trial {
                t.place.apply(w);
            }
            for tick in 0..trial.map_or(90, |t| t.presses.len()) {
                w.step(&[trial.map_or(NO_INPUT, |t| t.presses[tick]), NO_INPUT]);
                w.events.clear();
            }
        }
    }

    fn run(&mut self, trial: Option<&Trial>) {
        let name = trial.map_or_else(|| "warmup".into(), |t| format!("{} {:?} {:?}", t.row.code, t.goal, t.place));
        let ticks = trial.map_or(90, |t| t.presses.len());
        if let Some(t) = trial {
            t.begin(&mut self.native);
            t.begin(&mut self.package);
        }
        let a = Book::new(&self.native.data);
        let b = Book::new(&self.package.data);
        let replay = Book::new(&self.package.data);
        let mut seen = BTreeSet::new();
        let id = self.package.char_data(self.package.players[0]).key.clone();
        let left = record(&self.native, &a, &[], &name);
        let right = record(&self.package, &b, &[], &name);
        comparison::compare(
            &CASE,
            (&id, &self.native.data.chars["tomandjerry"]),
            &left,
            &right,
            &self.package,
            &mut seen,
            &name,
        );
        comparison::check(&right, &record(&self.package, &replay, &[], &name), &name, "setup");
        let step = |w: &mut World, tick| match trial {
            None => w.step(&[NO_INPUT; 2]),
            Some(t) => t.step(w, tick),
        };
        let mut ring = SnapshotRing::new(1, &self.package);
        // SnapshotRing skips World.events. The first step also drains
        // events queued at match creation, already compared at setup.
        let mut pending = Vec::new();
        let mut queued = Vec::new();
        let mut window = Vec::with_capacity(12);
        let mut outcome = Outcome::default();
        for tick in 0..ticks {
            let at = format!("{name} tick {tick}");
            let inputs = [trial.map_or(NO_INPUT, |t| t.presses[tick]), NO_INPUT];
            if window.is_empty() {
                ring.save(0, &self.package);
                pending.clone_from(&self.package.events);
                // The first pawn flush also drains outputs staged before
                // the step. These per-fighter queues are outside the hash.
                queued.extend(self.package.players.iter().map(|&id| {
                    let f = self.package.fighter(id);
                    (id, f.events.clone(), f.controls.ui_state_ops.clone())
                }));
            }
            step(&mut self.native, tick);
            step(&mut self.package, tick);
            let left = record(&self.native, &a, &inputs, &at);
            let right = record(&self.package, &b, &inputs, &at);
            comparison::compare(
                &CASE,
                (&id, &self.native.data.chars["tomandjerry"]),
                &left,
                &right,
                &self.package,
                &mut seen,
                &at,
            );
            let s = script::inspect(&self.package, self.package.players[0]).expect("live guest");
            assert!(!s.disabled && s.strikes == 0 && s.notice.is_none(), "{at}: {:?}", s.notice);
            if let Some(t) = trial {
                outcome.observe(&self.native, &t.row);
            } else {
                assert!(!hit(&self.native), "{at}: unexpected hit");
            }
            window.push((tick, inputs, hash_of(&self.package), right));
            self.native.events.clear();
            self.package.events.clear();
            if window.len() == 12 || tick + 1 == ticks {
                assert!(ring.load(0, &mut self.package));
                self.package.events.clone_from(&pending);
                for (id, events, ops) in queued.drain(..) {
                    let f = self.package.fighter_mut(id);
                    f.events = events;
                    f.controls.ui_state_ops = ops;
                }
                for (offset, input, hash, frame) in window.drain(..) {
                    let at = format!("{name} rewind tick {offset}");
                    step(&mut self.package, offset);
                    assert_eq!(hash, hash_of(&self.package), "{at} state");
                    comparison::check(&frame, &record(&self.package, &replay, &input, &at), &at, "frame");
                    self.package.events.clear();
                }
            }
        }
        if let Some(t) = trial {
            assert!(outcome.matches(t), "{name}: {outcome:?}");
        }
    }
}

#[test]
#[ignore = "requires the developer store"]
fn native_companion_attack_rows() {
    let store = Store::open(mvs_store::dev_store_dir()).unwrap();
    matrix(&native(&store).0).failures.check();
}

#[test]
#[ignore = "requires the developer store"]
fn companion_attack_rows() {
    let store = Store::open(mvs_store::dev_store_dir()).unwrap();
    let (native, mut setup) = native(&store);
    let matrix = matrix(&native);
    let mut failures = matrix.failures.clone();
    let mut data = (*native.data).clone();
    let reference = data.chars.shift_remove("tomandjerry").unwrap();
    let definition = comparison::candidate(&reference);
    setup.players[0].character = Some(definition.data().key.clone());
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let package = lab_world(data, CASE.seed, &setup, &[definition]).unwrap();
    let mut ready = Pair { native, package };
    ready.prepare(&mut failures, "warmup", None);
    let mut detached = ready.clone();
    detached.prepare(&mut failures, "detach", Some(&matrix.release));
    for trial in &matrix.trials {
        let start = if trial.row.out() { &detached } else { &ready };
        let label = format!("paired {} {:?}", trial.row.code, trial.goal);
        let _ = failures.attempt(&label, || start.clone().run(Some(trial)));
    }
    failures.check();
}
