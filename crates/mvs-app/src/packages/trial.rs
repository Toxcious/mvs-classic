//! Store-backed offline trials. The installed catalog is pinned once per suite.
//! Each case starts fresh and repeats from checkpoints without trusting the guest.
#[cfg(all(test, feature = "package-parity"))]
mod actor_counts;
mod observe;
mod scenario;

use super::{Catalog, Entry, Plan, Samples};
use crate::prepare::{PrepKey, PrepareJob};
use mvs_sim::{InputState, World, package::debug, state::hash_of};
use mvs_store::Store;
use scenario::Case;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

const CHECKPOINT: usize = 30;

pub fn report(store: &Path, root: &Path, path: &Path, trace: Option<&Path>) -> Value {
    report_with_perk(store, root, path, trace, None)
}

pub fn report_with_perk(store: &Path, root: &Path, path: &Path, trace: Option<&Path>, perk: Option<&str>) -> Value {
    run(store, root, path, trace, perk).unwrap_or_else(|error| json!({"schema":1,"ok":false,"error":error}))
}

fn run(store: &Path, root: &Path, path: &Path, trace: Option<&Path>, perk: Option<&str>) -> Result<Value, String> {
    let suite = scenario::read(path)?;
    // Pin the catalog revisions, keeping only the tested fighter and current opponent resident.
    let index = Catalog::strict(root)?;
    let mut catalog = BTreeMap::new();
    let mut target = None;
    for row in &index.rows {
        let loaded = row.load(true)?;
        catalog.insert(loaded.id.clone(), loaded.revision());
        if loaded.id == suite.fighter {
            if let Some(id) = perk
                && row.base.is_none()
                && !row.perks.iter().any(|p| p.id == id)
            {
                return Err(format!("unknown perk {id} for {}", loaded.id));
            }
            target = Some(Arc::new(loaded));
        }
    }
    let entry = target.ok_or("fighter missing from catalog")?;
    let mut plan = Plan(Arc::from([entry.clone()]), Arc::new(index));
    let revision = entry.revision();
    if let Some(expected) = &suite.revision
        && expected != &revision
    {
        return Err(format!("expected revision {expected}, found {revision}"));
    }
    let store = Store::open(store).map_err(|e| format!("store: {e}"))?;
    let mut trace =
        trace.map(|path| File::create_new(path).map(BufWriter::new)).transpose().map_err(|e| format!("trace: {e}"))?;
    let mut reached = BTreeSet::new();
    let mut cases = Vec::new();
    for case in &suite.cases {
        let mut start = key(Plan::default(), &entry.id, &case.opponent);
        if let Some(id) = perk {
            start.setup.players[0].perks = vec![format!("{}#{id}", entry.id)];
        }
        plan = plan.select(&start.setup)?;
        start.packages = plan.clone();
        for active in plan.0.iter() {
            if catalog.get(&active.id) != Some(&active.revision()) {
                return Err(format!("{} changed during trial", active.id));
            }
        }
        let row = play(&store, start, &entry, case, &mut trace).map_err(|e| format!("case {}: {e}", case.name))?;
        reached.extend(row.first.keys().cloned());
        cases.push(row.summary(case));
    }
    if let Some(out) = trace.as_mut() {
        out.flush().map_err(|e| e.to_string())?;
    }
    let mut missing: BTreeSet<&str> =
        entry.debug_moves.iter().flat_map(|m| m.keys()).map(String::as_str).filter(|k| !reached.contains(*k)).collect();
    let mut direct_hits = None;
    if let Some(variant) = entry.definition.variant() {
        missing.extend(variant.changed_montages().filter(|name| !reached.contains(*name)));
        let data = mvs_data::char_data(&store.base(), &variant.base).map_err(|why| why.to_string())?;
        direct_hits = Some(json!(mvs_sim::package::Variant::hit_counts(&data)));
    }
    let ok = cases.iter().all(|c| c["ok"] == true) && (!suite.require_all_moves || missing.is_empty());

    let mut report = json!({
        "schema":1, "ok":ok, "fighter":entry.id,"revision":revision,"catalog":catalog,
        "perk":perk,"stage":mvs_sim_trace::TRACE_STAGE,"seed":7,"checkpoint_ticks":CHECKPOINT,
        "require_all_moves":suite.require_all_moves,"reached":reached,"unreached":missing,
        "track_bytes":entry.definition.track_bytes(),"rig":entry.rig.as_ref().map(super::rig::Rig::summary),
        "cases":cases
    });
    if let Some(counts) = direct_hits {
        report["variant_hit_counts"] = counts;
    }
    Ok(report)
}

#[derive(Default)]
struct Results {
    first: BTreeMap<String, usize>,
    peaks: BTreeMap<&'static str, u64>,
    failures: Vec<Value>,
    errors: usize,
    checked: usize,
    sounds: u64,
}

fn matches_value(actual: &Value, expected: &Value) -> bool {
    actual == expected
        || (actual.is_number()
            && expected.is_number()
            && (actual.is_f64() || expected.is_f64())
            && actual.as_f64() == expected.as_f64())
}

impl Results {
    fn fail(&mut self, tick: usize, field: &str, expected: &Value, actual: Option<&Value>) {
        self.errors += 1;
        if self.failures.len() < 12 {
            self.failures.push(
                json!({"tick":tick,"field":field,"expected":expected,"actual":actual,"available":actual.is_some()}),
            );
        }
    }

    fn record(&mut self, tick: usize, row: &Value, expected: Option<&Value>) {
        if let Some(name) = row["move"].as_str()
            && !self.first.contains_key(name)
        {
            self.first.insert(name.into(), tick);
        }
        for field in ["fuel", "calls", "actors", "projectiles", "solids", "visible_triangles"] {
            if let Some(n) = row[field].as_u64() {
                let peak = self.peaks.entry(field).or_default();
                *peak = (*peak).max(n);
            }
        }
        self.sounds += u64::from(row["sound_mask"].as_u64().unwrap_or(0).count_ones());
        if row["disabled"] == true || row["strikes"].as_u64().is_some_and(|n| n > 0) {
            self.fail(tick, "guest_fault", &json!(false), Some(&json!(true)));
        }
        if let Some(fields) = expected.and_then(Value::as_object) {
            for (field, value) in fields {
                self.checked += 1;
                if !row.get(field).is_some_and(|a| matches_value(a, value)) {
                    self.fail(tick, field, value, row.get(field));
                }
            }
        }
    }

    fn summary(&self, case: &Case) -> Value {
        json!({"name":case.name,"opponent":case.opponent,"ok":self.errors==0,
            "ticks":case.ticks,"replayed":case.ticks,"checks":self.checked,
            "first_move_ticks":self.first,"peaks":self.peaks,"sound_cues":self.sounds,
            "failure_count":self.errors,"failures":self.failures})
    }
}

fn step(w: &mut World, input: &[InputState; 2], entry: &Entry, audio: &mut Samples) -> Value {
    let id = w.players[0];
    let events = debug::step(w, input, id);
    let mut row = observe::observe(w, entry.debug_moves.as_deref());
    let drops = events.iter().filter(|e| matches!(e, debug::Event::Dropped { .. })).count();
    row["dropped"] = json!(drops);
    if let Some(rig) = &entry.rig {
        let pose = rig.trial_pose(w, audio);
        row.as_object_mut().unwrap().extend(pose.as_object().unwrap().clone());
    }
    row
}

pub(super) fn key(plan: Plan, a: &str, b: &str) -> PrepKey {
    let mut setup = crate::run::default_setup();
    setup.flow = false;
    for (p, id) in setup.players.iter_mut().zip([a, b]) {
        p.character = Some(id.into());
        p.bot = false
    }
    PrepKey {
        packages: plan,
        setup,
        seed: 7,
        stage: mvs_sim_trace::TRACE_STAGE.into(),
        stage_pin: None,
        me: 0,
        online: false,
        prefs: Default::default(),
        level_kept: false,
    }
}

fn play(
    store: &Store,
    key: PrepKey,
    entry: &Entry,
    case: &Case,
    trace: &mut Option<BufWriter<File>>,
) -> Result<Results, String> {
    key.packages.validate(&key.setup)?;
    let mut direct = key.bind(key.data(store).map_err(|e| e.to_string())?, store)?;
    let mut world = PrepareJob::headless(key, store.clone()).run()?.world;
    if hash_of(&world) != hash_of(&direct) {
        return Err("direct and prepared start differ".into());
    }
    let mut result = Results::default();
    let mut audio = Samples::default();
    for (chunk, inputs) in case.inputs.chunks(CHECKPOINT).enumerate() {
        let mut saved = world.clone();
        let mut saved_audio = audio.clone();
        let start = chunk * CHECKPOINT + 1;
        let mut frames = Vec::with_capacity(inputs.len());
        for (i, input) in inputs.iter().enumerate() {
            let tick = start + i;
            direct.step(input);
            let row = step(&mut world, input, entry, &mut audio);
            let hash = hash_of(&world);
            if hash != hash_of(&direct) {
                return Err(format!("direct and prepared simulation differ at tick {tick}"));
            }
            if row["sound_mask"].as_u64().is_some_and(|mask| mask != 0)
                && let Some(rig) = &entry.rig
                && rig.trial_pose(&world, &mut audio)["sound_mask"] != 0
            {
                return Err(format!("repeated sound on the same tick {tick}"));
            }
            result.record(tick, &row, case.expect.get(&tick));
            if let Some(out) = trace.as_mut() {
                let shots: Vec<_> = world.actors.projectiles.iter().filter(|(_, p)| !p.dead).map(|(_, p)| json!({
                    "id":p.seq, "class":world.names.str(p.cls), "owner":p.owner.map_or(-1, |f|world.fighter(f).id), "age":p.age,
                    "x":p.x, "y":p.y, "vx":p.vx, "vy":p.vy, "facing":p.facing,
                    "hit_on":p.hit_on, "hit_radius":p.hit_radius, "hurt_radius":p.hurt_radius
                })).collect();
                let line =
                    json!({"case":case.name,"tick":tick,"hash":format!("{hash:016x}"),"state":row,"shots":shots});
                writeln!(out, "{line}").map_err(|e| format!("trace: {e}"))?;
            }
            frames.push((hash, row));
        }
        for (i, (input, (hash, row))) in inputs.iter().zip(frames).enumerate() {
            let replay = step(&mut saved, input, entry, &mut saved_audio);
            if hash != hash_of(&saved) || row != replay {
                return Err(format!("restored simulation or presentation differs at tick {}", start + i));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercise an external fighter through real input. Branch at spawn to
    /// distinguish wall contact from lifetime, hitting a player or landing.
    #[test]
    #[ignore = "needs MVS_STORE, MVS_LAB_FIGHTERS and MVS_WALL_SUITE"]
    fn projectile_wall_policy() {
        let folder = std::env::var_os("MVS_LAB_FIGHTERS").expect("package folder");
        let suite = scenario::read(Path::new(&std::env::var_os("MVS_WALL_SUITE").expect("wall suite"))).unwrap();
        let store = Store::open(std::env::var_os("MVS_STORE").unwrap()).unwrap();
        let plan = Plan::read(Path::new(&folder)).unwrap();
        for (case_name, model, passes) in [("Rush projectile", "Twister", true), ("Tap stake", "Stake", false)] {
            let case = suite.cases.iter().find(|c| c.name == case_name).expect("wall case");
            let k = key(plan.clone(), &suite.fighter, &case.opponent);
            let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
            let id = case
                .inputs
                .iter()
                .find_map(|input| {
                    w.step(input);
                    w.actors.projectiles.iter().find_map(|(id, p)| {
                        (!p.dead
                            && mvs_sim::actors::projectile::class_p(&w, p)
                                .get("@model")
                                .and_then(mvs_data::Value::as_str)
                                == Some(model))
                        .then_some(id)
                    })
                })
                .expect("shot spawned");
            let mut open = w.clone();
            let p = w.actors.projectiles.get(id).unwrap();
            assert!(p.vx > 0.);
            let wall = f64::from(p.x) + 120.;
            w.stage.ground.left = wall;
            w.stage.ground.top = f64::from(p.y) + 150.;
            for _ in 0..10 {
                for world in [&mut open, &mut w] {
                    world.step(&[InputState::default(); 2]);
                }
            }
            let position = |world: &World| world.actors.projectiles.get(id).filter(|p| !p.dead).map(|p| f64::from(p.x));
            assert!(position(&open).is_some_and(|x| x > wall), "{model} control");
            assert_eq!(position(&w), if passes { position(&open) } else { None }, "{model} wall");
        }
    }

    #[test]
    fn unavailable_fields_and_faults_cannot_pass_silently() {
        let mut results = Results::default();
        let row = json!({"move":null,"damage":5.0,"strikes":1});
        let expected = json!({"move":null,"damage":5,"typo":null});
        results.record(1, &row, Some(&expected));
        assert_eq!(results.checked, 3);
        assert_eq!(results.errors, 2);
        assert_eq!(results.failures[0]["field"], "guest_fault");
        assert_eq!(results.failures[1]["available"], false);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn squall_trials_cover_the_installed_moves() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let store = std::env::var_os("MVS_STORE").unwrap();
        let result = report(
            Path::new(&store),
            &examples.join("lab-fighters"),
            &examples.join("fighter-trials/squall.json"),
            None,
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["reached"], json!(["Gust", "Sweep", "Tuck"]));
    }
}
