//! Offline Lab diagnostics. Capture from the live local step, never a render,
//! prediction or review replay. Review reads its own world without live history.
use super::Plan;
use mvs_sim::{
    InputState, World, fighter,
    package::{Reading, debug, inspect},
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
mod panel;
pub(crate) use panel::notices;

fn page() -> usize {
    std::env::var("MVS_LAB_INSPECTOR").ok().and_then(|p| p.parse().ok()).unwrap_or(0)
}
pub(super) fn enabled() -> bool {
    page() > 0 || std::env::var_os("MVS_LAB_TRACE").is_some_and(|p| !p.is_empty())
}

fn output(dir: &Path) -> io::Result<BufWriter<File>> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("lab-{}-{}.jsonl", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let out = File::create_new(&file)?;
    eprintln!("Lab trace: {}", file.display());
    Ok(BufWriter::new(out))
}

#[derive(Serialize)]
struct Slot {
    name: String,
    kind: String,
    value: i32,
    min: i32,
    max: i32,
    reset: &'static str,
    paused: bool,
}
#[derive(Serialize)]
struct Guard {
    name: String,
    pass: bool,
    expression: String,
}
#[derive(Serialize)]
struct Cancel {
    target: String,
    input: String,
    window: String,
    blocked_by: Vec<String>,
}
#[derive(Serialize)]
struct Script {
    words: Vec<i32>,
    disabled: bool,
    strikes: u32,
    fuel: u32,
    calls: u32,
    notice: Option<String>,
    notice_tick: u32,
}

#[derive(Serialize, Default)]
struct Frame {
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    script: Option<Script>,
    tick: i32,
    player: usize,
    fighter: String,
    grounded: bool,
    dead: bool,
    hit_pause: bool,
    #[serde(skip)]
    uid: Option<u32>,
    #[serde(rename = "move")]
    movement: Option<String>,
    section: Option<String>,
    charge: Option<f32>,
    released: bool,
    aim: Vec<f32>,
    air_used: i32,
    air_max: Option<f32>,
    frame: u16,
    frames: u16,
    windows: Vec<String>,
    cancels: Vec<Cancel>,
    slots: Vec<Slot>,
    guards: Vec<Guard>,
    events: Vec<Event>,
}
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    Script { phase: String, fuel: u32, issue: Option<String> },
    ReloadFailed { reason: String },
    Move { name: String },
    Spawn { actor: String },
    Dropped { actor: String, limit: usize },
    Write { slot: String, old: i32, new: i32, source: String, op: String },
    Expired { slot: String },
}

impl Frame {
    fn read(w: &World, player: usize, moves: &debug::Moves) -> Self {
        let f = w.players[player];
        let pawn = w.fighter(f);
        let mut r = Self {
            script: mvs_sim::package::script::inspect(w, f).map(|s| Script {
                words: s.words.to_vec(),
                disabled: s.disabled,
                strikes: s.strikes,
                fuel: s.fuel,
                calls: s.calls,
                notice: s.notice.map(str::to_owned),
                notice_tick: s.notice_tick,
            }),
            player: player + 1,
            fighter: w.names.str(pawn.ch).into(),
            tick: w.flow.tick,
            air_used: pawn.air.air_specials,
            air_max: Some(fighter::air_special_max(w, f)).filter(|n| *n != f32::MAX),
            grounded: fighter::grounded(w, f),
            dead: pawn.life.dead > 0.,
            hit_pause: pawn.hit.hitpause > 0.,
            ..Default::default()
        };
        for row in inspect(w, f) {
            match row {
                Reading::Slot { name, value, min, max, paused, stock } => r.slots.push(Slot {
                    name: name.into(),
                    kind: debug::kind(w, f, r.slots.len()).into(),
                    value,
                    min,
                    max,
                    paused,
                    reset: if stock { "stock" } else { "match" },
                }),
                Reading::Guard { name, pass } => {
                    r.guards.push(Guard { name: name.into(), pass, expression: debug::expression(w, f, name) })
                }
            }
        }
        if let Some(m) = pawn.montages.montage.as_ref().filter(|m| !m.ended && !m.terminated)
            && let Some((name, data)) = debug::move_details(w, f, w.names.str(m.montage.name), Some(moves))
        {
            r.uid = Some(m.montage.uid);
            r.movement = Some(name.into());
            r.frames = data.frames;
            if let Some(md) = fighter::anim::montage_data(w, f, m.montage.name) {
                r.section = md
                    .sections
                    .get(m.section_index_at(md, m.pos))
                    .map(|s| s.name.clone())
                    .filter(|name| name != "Default");
                if pawn.charge.charge_notify >= 0 && md.notifies.iter().any(|n| n.p.contains_key("@hold")) {
                    r.charge = Some(pawn.charge.charge_pct);
                    r.released = pawn.charge.charge_released;
                }
            }
            // Authored frame zero is the first advance through the mark at 0.5 / 60.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                r.frame = ((m.pos * 60. - 0.5).floor() as u16).min(data.frames - 1);
            }
            for (key, &[start, end]) in &data.windows {
                if (start..end).contains(&m.pos) {
                    r.windows.push(key.clone());
                }
            }
            for edge in &data.cancels {
                if !r.windows.contains(&edge.window) {
                    continue;
                }
                let blocked_by = edge
                    .guards
                    .iter()
                    .filter(|key| !r.guards.iter().any(|g| g.name == **key && g.pass))
                    .cloned()
                    .collect();
                r.cancels.push(Cancel {
                    target: edge.target.clone(),
                    input: format!("{} {}", edge.direction, edge.button),
                    window: edge.window.clone(),
                    blocked_by,
                });
            }
        }
        r
    }

    fn trace(&mut self, raw: Vec<debug::Event>, previous: Option<u32>) {
        if self.uid != previous
            && let Some(name) = &self.movement
        {
            self.events.push(Event::Move { name: name.clone() });
        }
        for e in raw {
            self.events.push(match e {
                debug::Event::Dropped { actor, limit } => Event::Dropped { actor, limit },
                debug::Event::Aim { degrees } => {
                    self.aim.push(degrees);
                    continue;
                }
                debug::Event::Script { phase, fuel, issue } => Event::Script { phase, fuel, issue },
                debug::Event::Spawn { actor } => Event::Spawn { actor },
                debug::Event::Expired { slot } => Event::Expired { slot: self.slots[slot].name.clone() },
                debug::Event::Write { slot, old, new, source, op } => {
                    Event::Write { slot: self.slots[slot].name.clone(), old, new, source, op }
                }
            });
        }
    }
}

pub(crate) struct Inspector {
    player: usize,
    moves: Arc<debug::Moves>,
    page: usize,
    out: Option<BufWriter<File>>,
    last: Frame,
    reload_failure: Option<String>,
    history: VecDeque<(i32, Event)>,
}
impl Inspector {
    pub(crate) fn open(w: &World, plan: &Plan) -> Option<Box<Self>> {
        if plan.0.is_empty() || !enabled() {
            return None;
        }
        let (player, entry) = w
            .players
            .iter()
            .enumerate()
            .find_map(|(i, &f)| plan.0.iter().find(|e| e.id == w.names.str(w.fighter(f).ch)).map(|e| (i, e)))?;
        let out = std::env::var_os("MVS_LAB_TRACE")
            .filter(|p| !p.is_empty())
            .and_then(|dir| output(Path::new(&dir)).map_err(|e| eprintln!("Lab trace: {e}")).ok());
        if out.is_none() && page() == 0 {
            return None;
        }
        let moves = entry.debug_moves.clone().unwrap_or_default();
        let mut last = Frame::read(w, player, &moves);
        last.revision = entry.revision();
        Some(Box::new(Self { player, moves, page: page(), last, out, reload_failure: None, history: VecDeque::new() }))
    }

    pub(crate) fn reload_failed(&mut self, reason: &str) {
        self.reload_failure = Some(reason.to_owned());
    }

    pub(crate) fn step(&mut self, w: &mut World, inputs: &[InputState]) {
        let f = w.players[self.player];
        let events = debug::step(w, inputs, f);
        let mut frame = Frame::read(w, self.player, &self.moves);
        if frame.tick < self.last.tick {
            self.history.clear();
        }
        frame.revision = std::mem::take(&mut self.last.revision);
        if let Some(reason) = self.reload_failure.take() {
            frame.events.push(Event::ReloadFailed { reason });
        }
        frame.trace(events, self.last.uid);
        for event in &frame.events {
            // Trace every call. Routine input polls would otherwise push all useful history off the panel.
            if matches!(event, Event::Script { issue: None, .. }) {
                continue;
            }
            if self.history.len() >= 64 {
                self.history.pop_front();
            }
            self.history.push_back((frame.tick, event.clone()));
        }
        if let Some(out) = &mut self.out
            && let Err(e) = serde_json::to_writer(&mut *out, &frame)
                .map_err(io::Error::other)
                .and_then(|_| out.write_all(b"\n"))
                .and_then(|_| out.flush())
        {
            eprintln!("Lab trace stopped: {e}");
            self.out = None;
        }
        self.last = frame;
    }
}

#[test]
fn script_trace_keeps_faults_and_word_indices() {
    let mut frame = Frame {
        revision: "abc123".into(),
        script: Some(Script {
            words: (0..18).collect(),
            disabled: true,
            strikes: 3,
            calls: 42,
            fuel: 100,
            notice: Some("overrun".into()),
            notice_tick: 41,
        }),
        ..Default::default()
    };
    frame.trace(
        vec![debug::Event::Script { phase: "before_control".into(), fuel: 100, issue: Some("overrun".into()) }],
        None,
    );
    let row = serde_json::to_value(frame).unwrap();
    assert_eq!(row["script"]["words"][17], 17);
    assert_eq!(row["script"]["disabled"], true);
    assert_eq!(row["events"][0]["type"], "script");
    assert_eq!(row["events"][0]["issue"], "overrun");
    assert_eq!(row["revision"], "abc123");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn trace_matches_live_step() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = Plan::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters").as_path()).unwrap();
    let k = super::tests::key(plan, "mod.example.pip", "shaggy");
    let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    let mut control = w.clone();
    let moves =
        Arc::new(debug::describe(include_str!("../../../../examples/lab-fighters/pip/moves/main.toml")).unwrap());
    let dir = std::env::temp_dir().join(format!("mvs-lab-trace-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut log = Inspector {
        player: 0,
        last: Frame::read(&w, 0, &moves),
        reload_failure: None,
        moves,
        page: 1,
        out: Some(output(&dir).unwrap()),
        history: VecDeque::new(),
    };
    for i in 0..90 {
        let inputs = [InputState { attack: i == 0, special: i == 24, ..Default::default() }, InputState::default()];
        control.step(&inputs);
        log.step(&mut w, &inputs);
        assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&control));
    }
    drop(log);
    let path = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let json = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    let frames: Vec<serde_json::Value> = json.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(frames.len(), 90);
    assert_eq!(frames[3]["guards"][0]["expression"], "card == 0");
    assert_eq!(frames[3]["guards"][0]["pass"], false);
    let has = |r: &serde_json::Value, kind: &str| r["events"].as_array().unwrap().iter().any(|e| e["type"] == kind);
    assert!(frames.iter().any(|r| r["move"] == "Draw" && r["frame"] == 2 && has(r, "write")));
    assert!(frames.iter().any(|r| r["move"] == "Throw" && has(r, "spawn") && has(r, "write")));
    assert!(frames.iter().any(|r| has(r, "expired") && has(r, "write")));
}
