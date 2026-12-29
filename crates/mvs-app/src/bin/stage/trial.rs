//! Play the actual stage with bots or explicit inputs. Restore the world and bot controllers
//! at fixed checkpoints and compare all subsequent ticks, including during the countdown.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
};

use mvs_sim::ai::bt::BtBot;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::{Event, World};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Options, Package, Result, Store, package, validate};
use crate::Shape;

const CHECKPOINT: u32 = 30;
const LOG_LIMIT: usize = 4096;
const MAX_TICKS: u32 = 36_000;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Script {
    shape: Option<String>,
    fighters: Option<Vec<String>>,
    seed: Option<i32>,
    ticks: Option<u32>,
    inputs: Vec<Input>,
    expect: Vec<Expected>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Expected {
    tick: Option<u32>,
    hazards: Option<bool>,
    phase: Option<i32>,
    signal: Option<i32>,
    object: Option<String>,
    #[serde(skip)]
    index: Option<usize>,
    x: Option<i32>,
    y: Option<i32>,
    centidegrees: Option<i32>,
    active: Option<bool>,
}

impl Expected {
    fn validate(&mut self, stage: &Package, ticks: u32) -> Result<()> {
        let logic = stage.logic.as_ref().ok_or("stage assertions need a logic document")?;
        if self.tick.is_some_and(|t| !(1..=ticks).contains(&t)) {
            return Err("expected tick outside the trial".into());
        }
        let transform = self.x.is_some() || self.y.is_some() || self.centidegrees.is_some() || self.active.is_some();
        if transform != self.object.is_some() {
            return Err("use object together with x, y, centidegrees or active".into());
        }
        if let Some(name) = &self.object {
            self.index = Some(logic.index(name).ok_or_else(|| format!("unknown stage object {name}"))?);
        }
        if !transform && self.signal.is_none() && self.phase.is_none() {
            return Err("check a signal, a phase or an object".into());
        }
        Ok(())
    }

    fn matches(&self, world: &World, tick: u32) -> bool {
        let Some(run) = world.stage_logic() else { return false };
        if self.tick.is_some_and(|t| t != tick)
            || self.signal.is_some_and(|v| !run.signals.contains(&v))
            || self.phase.is_some_and(|v| run.phase != v)
        {
            return false;
        }
        let Some(index) = self.index else { return true };
        let Some(state) = run.objects.get(index) else { return false };
        self.active.is_none_or(|v| state.active == v)
            && self.x.is_none_or(|v| state.x == v)
            && self.y.is_none_or(|v| state.y == v)
            && self.centidegrees.is_none_or(|v| state.centidegrees == v)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    tick: u32,
    player: usize,
    keys: String,
}

fn controls(keys: &str) -> Result<InputState> {
    let mut state = NO_INPUT;
    for key in keys.split_whitespace() {
        match key {
            "left" => state.x = -1.,
            "right" => state.x = 1.,
            "up" => state.y = 1.,
            "down" => state.y = -1.,
            "attack" => state.attack = true,
            "special" => state.special = true,
            "dodge" => state.dodge = true,
            "jump" => state.jump = true,
            "item" => state.item = true,
            _ => return Err(format!("unknown input {key}").into()),
        }
    }
    Ok(state)
}

pub(super) fn run(store: &Store, p: Package, o: &Options<'_>) -> Result<Value> {
    let mut script: Script = if let Some(path) = o.get("--script") {
        if fs::metadata(path)?.len() > 1024 * 1024 {
            return Err("trial scripts are limited to 1 MiB".into());
        }
        serde_json::from_slice(&fs::read(path)?).map_err(|e| format!("{path}: {e}"))?
    } else {
        Script::default()
    };
    let ticks = o.get("--ticks").map(str::parse).transpose()?.or(script.ticks).unwrap_or(600);
    let seed = o.get("--seed").map(str::parse).transpose()?.or(script.seed).unwrap_or(7);
    if !(1..=MAX_TICKS).contains(&ticks) {
        return Err(format!("trial must run 1 to {MAX_TICKS} ticks").into());
    }
    let shapes = o.get("--shape").or(script.shape.as_deref()).unwrap_or("1v1");
    if script.expect.len() > 256 || shapes.split(',').count() > 32 {
        return Err("use at most 256 assertions and 32 team splits per trial".into());
    }
    for (i, expect) in script.expect.iter_mut().enumerate() {
        expect.validate(&p, ticks).map_err(|e| format!("expect[{i}]: {e}"))?;
    }
    let mut timeline = BTreeMap::new();
    for input in script.inputs {
        let key = (input.tick, input.player);
        if !(1..=ticks).contains(&input.tick)
            || input.player == 0
            || timeline.insert(key, controls(&input.keys)?).is_some()
        {
            return Err(format!("duplicate or invalid input at tick {} for player {}", input.tick, input.player).into());
        }
    }
    let fighters = o.fighters(script.fighters)?;
    let data = Arc::new(validate(store, &p, &fighters.iter().map(String::as_str).collect::<Vec<_>>())?);
    let mut result = json!({"revision":p.revision,"id":p.id,"seed":seed,"checkpoint_ticks":CHECKPOINT});
    let logic = p.logic.is_some();
    package::activate(vec![p], vec![])?;
    let mut cases = Vec::new();
    for shape in shapes.split(',') {
        let mut setup = mvs_app::run::default_setup();
        Shape::parse(shape).ok_or_else(|| format!("invalid team split {shape}"))?.apply(&mut setup);
        if !starts(&data.stage, &setup) {
            return Err(format!("the stage lacks suitable starts or respawns for {shape}").into());
        }
        if let Some(rules) = &mut setup.rules {
            rules.duration = 610.;
        }
        if timeline.keys().any(|&(_, slot)| slot > setup.players.len()) {
            return Err(format!("a script input names a player outside the {shape} match").into());
        }
        for (i, p) in setup.players.iter_mut().enumerate() {
            p.character = Some(fighters[i.min(fighters.len() - 1)].clone());
            p.bot = !timeline.keys().any(|&(_, slot)| slot == i + 1);
            p.difficulty = p.bot.then_some(2.);
        }
        for hazards in [false, true] {
            setup.allow_hazards = hazards;
            let world = World::new(data.clone(), seed, &setup).map_err(|e| format!("binding the stage: {e:?}"))?;
            if logic && world.stage_logic().is_none() {
                return Err("the stage's logic was not bound".into());
            }
            let mut case = play(world, ticks, &timeline, &script.expect)
                .map_err(|e| format!("{shape}, hazards {hazards}: {e}"))?;
            case["shape"] = json!(shape);
            case["hazards"] = json!(hazards);
            case["fighters"] = json!(setup.players.iter().map(|p| &p.character).collect::<Vec<_>>());
            cases.push(case);
        }
    }
    result["cases"] = Value::Array(cases);
    Ok(result)
}

fn step(w: &mut World, bots: &mut [Option<BtBot>], held: &[InputState]) -> u64 {
    w.events.clear();
    let mut inputs = held.to_vec();
    mvs_app::replay::play::think(w, bots, &mut inputs, false);
    w.step(&inputs);
    hash_of(w)
}

fn play(
    mut world: World,
    ticks: u32,
    inputs: &BTreeMap<(u32, usize), InputState>,
    expected: &[Expected],
) -> Result<Value> {
    let mut bots = mvs_app::run::match_bots(&mut world);
    let mut held = vec![NO_INPUT; world.players.len()];
    let mut signals = BTreeSet::new();
    let mut events = Vec::new();
    let mut event_count = 0;
    let mut phase = 0;
    // The final intro step starts the match before applying inputs and advancing stage logic.
    let countdown = if world.setup.flow { mvs_sim::setup::MATCH_START_TICKS - 1 } else { 0 };
    let mut tick = 0;
    let mut steps = 0_u32;
    let mut pending: Vec<_> =
        expected.iter().enumerate().filter(|(_, e)| e.hazards.is_none_or(|h| h == world.setup.allow_hazards)).collect();
    let checks = pending.len();
    let mut saved = SnapshotRing::new(1, &world);
    let mut saved_bots = bots.clone();
    // Trial reruns think for summoned pawns too. The rollback ring deliberately
    // skips their controllers, which normal network prediction does not step.
    let mut saved_pawns = world.pawn_ctl.clone();
    let mut queued = Vec::new();
    let mut frames = Vec::with_capacity(CHECKPOINT as usize);
    let mut checkpoint = 0;
    while tick < ticks && !world.flow.match_over {
        if frames.is_empty() {
            checkpoint = steps;
            saved.save(steps, &world);
            saved_bots.clone_from(&bots);
            saved_pawns.clone_from(&world.pawn_ctl);
            // The ring skips presentation output. In particular a fresh match has spawn
            // events queued on its fighters which the first step appends to world.events.
            queued.extend(world.fighters.iter().map(|(id, f)| (id, f.events.clone(), f.controls.ui_state_ops.clone())));
        }
        steps += 1;
        tick = steps.saturating_sub(countdown);
        if tick > 0 {
            for (i, h) in held.iter_mut().enumerate() {
                if let Some(new) = inputs.get(&(tick, i + 1)) {
                    *h = *new;
                }
            }
        }
        let hash = step(&mut world, &mut bots, &held);
        if tick == 1 && world.setup.flow && !world.flow.match_started {
            return Err("the match never started".into());
        }
        frames.push((
            steps,
            held.clone(),
            hash,
            hash_of(&world.stage_logic),
            hash_of(&world.stage_run),
            world.events.clone(),
        ));
        if tick > 0 {
            pending.retain(|(_, e)| !e.matches(&world, tick));
        }
        let mut log = |kind: &str, data: Value| {
            event_count += 1;
            if events.len() < LOG_LIMIT {
                events.push(json!({"step":steps,"tick":tick,"event":kind,"data":data}));
            }
        };
        if let Some(state) = world.stage_logic() {
            if let Some(error) = &state.fault {
                return Err(format!("stage script fault at step {steps}: {error}").into());
            }
            if phase != state.phase {
                phase = state.phase;
                log("phase", json!(phase));
            }
            for &signal in &state.signals {
                if signals.len() < LOG_LIMIT {
                    signals.insert(signal);
                }
                log("signal", json!(signal));
            }
            if tick > 0 {
                for event in &state.events {
                    log("stage", json!(event));
                }
            }
        }
        for event in &world.events {
            match event {
                Event::Hit { damage, x, y, .. } => log("hit", json!({"damage":damage,"x":x,"y":y})),
                Event::Ko { fighter } => log("ko", json!(format!("{fighter:?}"))),
                _ => {}
            }
        }
        if frames.len() == CHECKPOINT as usize || tick == ticks || world.flow.match_over {
            if !saved.load(checkpoint, &mut world) {
                return Err(format!("missing checkpoint {checkpoint}").into());
            }
            bots.clone_from(&saved_bots);
            world.pawn_ctl.clone_from(&saved_pawns);
            for (id, events, ops) in queued.drain(..) {
                let f = world.fighter_mut(id);
                f.events = events;
                f.controls.ui_state_ops = ops;
            }
            for (at, held, hash, logic, terrain, events) in frames.drain(..) {
                let replay = step(&mut world, &mut bots, &held);
                if replay != hash {
                    let part = if hash_of(&world.stage_logic) != logic {
                        "stage logic"
                    } else if hash_of(&world.stage_run) != terrain {
                        "stage collision"
                    } else {
                        "world"
                    };
                    return Err(
                        format!("restored {part} diverged at step {at}: {replay:016x} versus {hash:016x}").into()
                    );
                }
                if world.events != events {
                    let same = world.events.iter().zip(&events).take_while(|(a, b)| a == b).count();
                    return Err(format!(
                        "restored events diverged at step {at}, event {same}: {:?} versus {:?}",
                        world.events.get(same),
                        events.get(same)
                    )
                    .into());
                }
            }
        }
    }
    if tick == 0 {
        return Err("match ended before the first playable tick".into());
    }
    if let Some((i, expected)) = pending.first() {
        return Err(format!("expect[{i}] was not observed in {tick} ticks: {expected:?}").into());
    }
    Ok(json!({"ticks":tick,"replayed_steps":steps,"checks":checks,"match_over":world.flow.match_over,
        "final_hash":format!("{:016x}",hash_of(&world)),"events":events,"event_count":event_count,"signals":signals}))
}

/// Check the exact indexes the match will request, including asymmetric teams.
fn starts(stage: &mvs_data::StageData, setup: &mvs_sim::MatchSetup) -> bool {
    use mvs_sim::setup::{START_TAGS, player_team, start_style};
    use mvs_sim::world::starts::{StartKind, grounded, match_starts, sorted_index};
    let n = setup.players.len();
    let teams: Vec<_> = (0..n).map(|i| i32::from(player_team(setup, i))).collect();
    let indexes: Vec<_> = (0..n).map(|i| sorted_index(setup, &teams, i)).collect();
    let tag = START_TAGS[start_style(setup) as usize];
    [StartKind::Spawn, StartKind::Respawn].into_iter().all(|kind| {
        match_starts(stage, kind, tag, &indexes).is_some_and(|points| points.into_iter().all(|p| grounded(stage, p)))
    })
}

pub(super) fn teams(stage: &mvs_data::StageData) -> Vec<String> {
    use mvs_protocol::lobby_rules::{BUILD_MAX_PLAYERS, FFA_MIN_PLAYERS, MAX_LOBBY_PLAYERS, TEAM_COUNTS, versus_cap};
    use mvs_sim::setup::TeamStyle;
    use mvs_sim::world::starts::big_match_starts_ok;
    // The menu admits big matches by style. Three and four teams use Free For All starts.
    let pairs = big_match_starts_ok(stage, TeamStyle::TwoVsTwo);
    let free = big_match_starts_ok(stage, TeamStyle::FreeForAll);
    let mut valid = Vec::new();
    for count in TEAM_COUNTS {
        let cap = versus_cap(usize::from(count));
        let big = if count == 2 { pairs } else { free };
        let mut sizes: Vec<(String, usize)> = (1..=cap).map(|i| (i.to_string(), i)).collect();
        for _ in 1..count {
            sizes = sizes
                .into_iter()
                .flat_map(|(name, total)| (1..=cap).map(move |n| (format!("{name}v{n}"), total + n)))
                .collect();
        }
        valid.extend(sizes.into_iter().filter(|(_, n)| big || *n <= BUILD_MAX_PLAYERS).map(|(name, _)| name));
    }
    let limit = if free { MAX_LOBBY_PLAYERS } else { BUILD_MAX_PLAYERS };
    valid.extend((FFA_MIN_PLAYERS..=limit).map(|n| format!("ffa{n}")));
    valid
}

/// With this roster a summoned pawn survives a checkpoint. Keeping its future
/// controller changes the first resimulated step at 1171.
#[test]
fn trial_rewinds_summoned_controllers_with_their_owners() {
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("skip: no dev store for summoned controller trial");
        return;
    };
    let temp = super::Scratch::new().unwrap();
    let folder = temp.0.join("landing");
    package::landing(&folder, "landing", "Landing").unwrap();
    let p = super::read(&folder).unwrap();
    let fighters = ["shaggy", "steven", "bugs", "shaggy", "steven", "bugs", "shaggy", "steven"];
    let data = Arc::new(validate(&store.base(), &p, &fighters).unwrap());
    let mut setup = mvs_app::run::default_setup();
    Shape::parse("4v4").unwrap().apply(&mut setup);
    setup.allow_hazards = false;
    for (player, key) in setup.players.iter_mut().zip(fighters) {
        player.character = Some(key.into());
        player.bot = true;
        player.difficulty = Some(2.);
    }
    let world = World::new(data, 7, &setup).unwrap();
    let case = play(world, 900, &BTreeMap::new(), &[]).unwrap();
    assert!(case["replayed_steps"].as_u64().unwrap() >= 1171);
}
