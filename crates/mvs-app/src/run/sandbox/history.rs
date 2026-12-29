//! Lab Tools checkpoints and recordings while the original Lab stays parked.
mod drivers;
use super::super::{MatchLoop, Ticks};
use crate::highlight::keep::Kept;
use drivers::{Drill, pressed};
use mvs_protocol::match_wire::WireInput;
use mvs_sim::{
    Event, InputState,
    input::NO_INPUT,
    sandbox::{self, Command},
    state::hash_of,
};
use mvs_ui::menu::{
    custom_text::sandbox::drill as words,
    screens::sandbox::{Train, Training},
};
use mvs_view::MatchCamera;
use std::{rc::Rc, sync::Arc};

const MAX_TRACKS: usize = 8;
const TRACK_LENGTH: usize = 3600;
type Bank = [Arc<Vec<InputState>>; MAX_TRACKS];

/// Input frames can cross a roster change. Their recording positions belong to the old world.
pub(super) struct Tracks(Bank);

struct Parked {
    lab: Box<Kept>,
    cam: MatchCamera,
    inputs: Vec<InputState>,
    elapsed: f64,
    hash: u64,
}

struct Checkpoint {
    state: Box<Kept>,
    cam: MatchCamera,
    inputs: Vec<InputState>,
    drill: Drill,
}

type Anchors = [Option<Rc<Checkpoint>>; MAX_TRACKS];

pub(super) struct Undo {
    current: Box<Checkpoint>,
    anchors: Anchors,
    recording: Option<Recording>,
}

#[derive(Clone)]
struct Recording {
    slot: usize,
    // None while waiting for the first input.
    start: Option<Rc<Checkpoint>>,
    frames: Vec<InputState>,
}

impl Recording {
    fn capture(&mut self, input: InputState, snapshot: impl FnOnce() -> Box<Checkpoint>) {
        if self.start.is_none() {
            if !pressed(input) {
                return;
            }
            self.start = Some(snapshot().into());
        }
        self.frames.push(input);
    }
}

pub(super) struct History {
    parked: Parked,
    initial: Box<Checkpoint>,
    saves: [Option<Box<Checkpoint>>; 4],
    selected: usize,
    drill: Drill,
    anchors: Anchors,
    recording: Option<Recording>,
    tick: u32,
    restore_pending: bool,
    reload_on_ko: bool,
}

// World::clone_from leaves out the pawn controllers and the Lab Tools fields. A full fork copies
// them and gives the copy its own script fault flag.
fn copy(snapshot: &Kept) -> Kept {
    Kept { tick: snapshot.tick, world: sandbox::fork(&snapshot.world), bots: snapshot.bots.clone() }
}

fn snapshot(m: &MatchLoop, tick: u32) -> Kept {
    Kept { tick, world: sandbox::fork(&m.world), bots: m.bots.clone() }
}

impl Checkpoint {
    fn new(m: &MatchLoop, tick: u32, drill: &Drill) -> Box<Self> {
        Box::new(Self {
            state: Box::new(snapshot(m, tick)),
            cam: m.cam.clone(),
            inputs: m.inputs.clone(),
            drill: drill.clone(),
        })
    }

    fn fork(&self) -> Box<Self> {
        Box::new(Self {
            state: Box::new(copy(&self.state)),
            cam: self.cam.clone(),
            inputs: self.inputs.clone(),
            drill: self.drill.clone(),
        })
    }
}

pub(super) fn sync_bots(state: &mut Kept, cmd: &Command) {
    drivers::sync_bots(&mut state.world, &mut state.bots, cmd);
}

impl History {
    pub(super) fn start(m: &mut MatchLoop) -> Option<Self> {
        let lab = m.lab.as_ref()?;
        if !matches!(m.ticks, Ticks::Local)
            || lab.menu.session.matchmaking
            || m.world.players.is_empty()
            || m.world.depth3d.is_some()
            || m.world.sandbox.is_some()
            || m.world.script_failed()
        {
            return None;
        }
        let mut world = sandbox::fork(&m.world);
        let mut bots = m.bots.clone();
        for bot in bots.iter_mut().flatten() {
            bot.set_keepable(true);
        }
        sandbox::enable(&mut world);
        let drill = Drill::new(&world);
        let parked = Parked {
            hash: hash_of(&m.world),
            inputs: std::mem::replace(&mut m.inputs, vec![NO_INPUT; world.players.len()]),
            cam: m.cam.clone(),
            elapsed: m.hud_time,
            lab: Box::new(Kept {
                tick: 0,
                world: std::mem::replace(&mut m.world, world),
                bots: std::mem::replace(&mut m.bots, bots),
            }),
        };
        m.world.events.clear();
        let initial = Checkpoint::new(m, 0, &drill);
        Some(Self {
            parked,
            initial,
            drill,
            saves: Default::default(),
            selected: 0,
            anchors: Default::default(),
            recording: None,
            tick: 0,
            restore_pending: false,
            reload_on_ko: false,
        })
    }

    pub(super) fn exit(self, m: &mut MatchLoop) {
        let parked = self.parked;
        m.world = parked.lab.world;
        m.bots = parked.lab.bots;
        m.cam = parked.cam;
        m.hud_time = parked.elapsed;
        m.inputs = parked.inputs;
        if hash_of(&m.world) != parked.hash {
            eprintln!("Lab Tools return point changed, resetting the original Lab");
            m.lab_reset_pending =
                Some(m.world.players.iter().map(|&f| f64::from(m.world.fighter(f).stats.starting_damage)).collect());
        }
    }

    // The loader may have appended bindings between parking the Lab and the first Lab Tools tick.
    pub(super) fn rebase(&mut self, m: &mut MatchLoop) {
        self.initial = Checkpoint::new(m, 0, &self.drill);
        self.tick = 0;
    }

    pub(super) fn ticks(&self) -> u32 {
        self.tick
    }
    pub(super) fn root_snapshot(&self) -> Kept {
        copy(&self.initial.state)
    }

    pub(super) fn save_preset(&self, m: &MatchLoop) -> Box<Undo> {
        Box::new(Undo {
            current: Checkpoint::new(m, self.tick, &self.drill),
            anchors: self.anchors.clone(),
            recording: self.recording.clone(),
        })
    }

    pub(super) fn undo_preset(&mut self, m: &mut MatchLoop, undo: Undo) {
        self.anchors = undo.anchors;
        self.recording = undo.recording;
        self.install(m, undo.current);
    }

    pub(super) fn apply_preset(
        &mut self,
        m: &mut MatchLoop,
        mut state: Kept,
        tracks: Option<Vec<Vec<WireInput>>>,
    ) -> Result<(), String> {
        if let Some(tracks) = tracks {
            self.set_tracks(tracks)?;
        } else {
            self.finish_recording();
        }
        sandbox::enable(&mut state.world);
        state.world.sandbox.as_mut().unwrap().controlled = None;
        let bank = self.drill.bank.clone();
        self.drill = Drill::new(&state.world);
        self.drill.bank = bank;
        self.restore(m, state);
        m.inputs.fill(NO_INPUT);
        Ok(())
    }

    fn restore(&mut self, m: &mut MatchLoop, state: Kept) {
        self.tick = state.tick;
        m.world = state.world;
        m.bots = state.bots;
        m.world.events.clear();
        self.reload_on_ko = false;
        self.restore_pending = true;
    }

    fn install(&mut self, m: &mut MatchLoop, c: Box<Checkpoint>) {
        self.restore(m, *c.state);
        m.cam = c.cam;
        m.inputs = c.inputs;
        self.drill = c.drill;
        self.drill.check(&mut m.world);
    }

    pub(super) fn reset(&mut self, m: &mut MatchLoop) {
        self.finish_recording();
        let mut fresh = self.initial.fork();
        fresh.drill.bank = self.drill.bank.clone();
        self.install(m, fresh);
    }

    pub(super) fn take_restore(&mut self) -> bool {
        std::mem::take(&mut self.restore_pending)
    }

    pub(super) fn changed(&mut self, m: &mut MatchLoop, cmd: &Command) {
        drivers::sync_bots(&mut m.world, &mut m.bots, cmd);
        if let Command::Behavior(target, _) = cmd {
            self.drill.change_behavior(&mut m.world, *target);
        }
        self.drill.check(&mut m.world);
    }

    pub(super) fn before(&mut self, m: &mut MatchLoop) {
        if let Some(record) = &mut self.recording {
            let input = m.inputs.first().copied().unwrap_or(NO_INPUT);
            // Capture the anchor before any bot advances or a drill redirects player one.
            record.capture(input, || Checkpoint::new(m, self.tick, &self.drill));
        }
        crate::replay::play::think(&mut m.world, &mut m.bots, &mut m.inputs, false);
        self.drill.route(&mut m.world, &mut m.inputs);
    }

    pub(super) fn stepped(&mut self, m: &mut MatchLoop) {
        self.drill.check(&mut m.world);
        self.reload_on_ko = self.drill.opts.on_ko && m.world.events.iter().any(|e| matches!(e, Event::Ko { .. }));
    }

    pub(super) fn after(&mut self, m: &mut MatchLoop) {
        self.tick += 1;
        if std::mem::take(&mut self.reload_on_ko) {
            if self.saves[self.selected].is_some() {
                self.finish_recording();
                self.load(m, self.selected);
                return;
            }
            sandbox::notice(&mut m.world, words::NO_CHECKPOINT);
        }
        if self.recording.as_ref().is_some_and(|r| r.frames.len() >= TRACK_LENGTH) {
            self.finish_recording();
            sandbox::notice(&mut m.world, words::TRACK_FULL);
        }
    }

    fn finish_recording(&mut self) {
        if let Some(record) = self.recording.take().filter(|r| !r.frames.is_empty()) {
            self.drill.bank[record.slot] = Arc::new(record.frames);
            self.anchors[record.slot] = record.start;
        }
    }

    fn load(&mut self, m: &mut MatchLoop, slot: usize) {
        let Some(checkpoint) = self.saves.get(slot).and_then(Option::as_ref) else { return };
        let mut next = checkpoint.fork();
        next.drill.bank = self.drill.bank.clone();
        next.drill.opts.on_ko = self.drill.opts.on_ko;
        self.selected = slot;
        self.install(m, next);
    }

    // The slot displayed in Training also controls the next automatic restore.
    fn select_checkpoint(&mut self, slot: usize) -> Result<(), String> {
        let checkpoint = self.saves.get(slot).ok_or(words::NO_CHECKPOINT)?;
        self.selected = slot;
        if checkpoint.is_none() {
            self.drill.opts.on_ko = false;
        }
        Ok(())
    }

    pub(super) fn training(&self) -> Training {
        let mut ui = self.drill.opts.clone();
        ui.checkpoint = self.selected;
        ui.checkpoints = std::array::from_fn(|i| self.saves[i].is_some());
        ui.tracks = std::array::from_fn(|i| self.drill.bank[i].len());
        ui.playing = self.drill.active();
        ui.cursor = self.drill.cursor();
        ui.limit = TRACK_LENGTH;
        if let Some(r) = &self.recording {
            ui.recording = Some(r.slot);
            ui.waiting = r.start.is_none();
            ui.cursor = r.frames.len();
            ui.tracks[r.slot] = r.frames.len();
        }
        ui
    }

    /// Called only when the old Lab is about to be dropped. A pending take with no
    /// frames leaves the previous recording in its slot.
    pub(super) fn take_tracks(&mut self) -> Tracks {
        self.finish_recording();
        Tracks(std::mem::take(&mut self.drill.bank))
    }

    /// Install into a fresh history. Playback, anchors and checkpoints stay with the old roster.
    pub(super) fn restore_tracks(&mut self, tracks: Tracks) {
        self.drill.bank = tracks.0;
    }

    pub(super) fn tracks(&self) -> Vec<Vec<WireInput>> {
        let mut tracks: Vec<Vec<WireInput>> = self
            .drill
            .bank
            .iter()
            .enumerate()
            .map(|(slot, t)| {
                let input = self
                    .recording
                    .as_ref()
                    .filter(|r| r.slot == slot && !r.frames.is_empty())
                    .map_or(t.as_slice(), |r| r.frames.as_slice());
                input.iter().map(mvs_net::codec::encode).collect()
            })
            .collect();
        while tracks.last().is_some_and(Vec::is_empty) {
            tracks.pop();
        }
        tracks
    }

    fn set_tracks(&mut self, tracks: Vec<Vec<WireInput>>) -> Result<(), String> {
        self.drill.bank = decode_tracks(tracks)?;
        self.anchors = Default::default();
        self.recording = None;
        Ok(())
    }

    pub(super) fn train(&mut self, m: &mut MatchLoop, cmd: &Train) -> Result<String, String> {
        let out = match *cmd {
            Train::SelectCheckpoint(slot) => {
                self.select_checkpoint(slot)?;
                ""
            }
            Train::Save(slot) => {
                if slot >= self.saves.len() {
                    return Err(words::NO_CHECKPOINT.into());
                }
                self.saves[slot] = Some(Checkpoint::new(m, self.tick, &self.drill));
                self.selected = slot;
                return Ok(words::saved(slot));
            }
            Train::Load(slot) => {
                if self.saves.get(slot).is_none_or(Option::is_none) {
                    return Err(words::NO_CHECKPOINT.into());
                }
                self.finish_recording();
                self.load(m, slot);
                return Ok(words::loaded(slot));
            }
            Train::Possess(target) => {
                let ids = sandbox::targets(&m.world, target);
                let [id] = ids.as_slice() else { return Err(words::ONE_TARGET.into()) };
                if sandbox::guest_controlled(&m.world, *id) {
                    return Err(words::GUEST.into());
                }
                self.finish_recording();
                self.drill.possess(&mut m.world, *id);
                words::CONTROL
            }
            Train::Record(slot) => {
                if slot >= MAX_TRACKS {
                    return Err(words::NO_TRACK.into());
                }
                self.drill.prepare_recording(&mut m.world, slot)?;
                self.finish_recording();
                self.recording = Some(Recording { slot, start: None, frames: Vec::new() });
                words::ON_INPUT
            }
            Train::Stop => {
                if let Some(record) = &self.recording {
                    let result = if record.frames.is_empty() { words::EMPTY } else { words::RECORDED };
                    self.finish_recording();
                    result
                } else {
                    self.drill.stop(&mut m.world);
                    words::STOPPED
                }
            }
            Train::Clear(slot) => {
                if slot >= MAX_TRACKS {
                    return Err(words::NO_TRACK.into());
                }
                if self.recording.as_ref().is_some_and(|r| r.slot == slot) {
                    self.recording = None;
                }
                self.drill.stop_slot(&mut m.world, slot);
                self.drill.bank[slot] = Arc::default();
                self.anchors[slot] = None;
                words::CLEARED
            }
            Train::Play(slot, target) => {
                let mut ids = sandbox::targets(&m.world, target);
                if ids.is_empty() {
                    return Err(words::NO_TARGET.into());
                }
                ids.retain(|&id| !sandbox::guest_controlled(&m.world, id));
                if ids.is_empty() {
                    return Err(words::GUEST.into());
                }
                self.finish_recording();
                if self.drill.bank.get(slot).is_none_or(|t| t.is_empty()) {
                    return Err(words::NO_TRACK.into());
                }
                for id in ids {
                    self.drill.play(&mut m.world, slot, id);
                }
                words::PLAYING
            }
            Train::Team(slot, target) => {
                let ids = sandbox::targets(&m.world, target);
                let [partner] = ids.as_slice() else { return Err(words::ONE_PARTNER.into()) };
                if sandbox::guest_controlled(&m.world, *partner) {
                    return Err(words::GUEST.into());
                }
                self.finish_recording();
                let Some(start) = self.anchors.get(slot).and_then(Option::as_ref) else {
                    // A shared track can play on anyone but has no in-memory recording position.
                    return Err(words::NO_START.into());
                };
                let source = start.drill.pilot.fighter;
                // Both the player handoff and playback run in the recorded world, whose
                // Body Swap map can differ from the one visible in the menu.
                if sandbox::guest_controlled(&start.state.world, *partner)
                    || sandbox::guest_controlled(&start.state.world, source)
                    || sandbox::guest_controlled(&m.world, source)
                {
                    return Err(words::GUEST.into());
                }
                if !drivers::same_fighter(&m.world, &start.state.world, *partner)
                    || *partner == source
                    || start.state.world.fighter(*partner).team.team != start.state.world.fighter(source).team.team
                {
                    return Err(words::ONE_PARTNER.into());
                }
                let mut start = start.fork();
                start.drill.bank = self.drill.bank.clone();
                start.drill.inherit_options(&self.drill);
                start.drill.possess(&mut start.state.world, *partner);
                start.drill.play(&mut start.state.world, slot, source);
                self.install(m, start);
                return Ok(words::PARTNER.into());
            }
            Train::RandomDi(target, _) | Train::Dodge(target, _) | Train::Attack(target, _) => {
                let mut opts = self.drill.opts.clone();
                match *cmd {
                    Train::RandomDi(_, on) => opts.random_di = on,
                    Train::Dodge(_, frames) => opts.dodge = frames.min(60),
                    Train::Attack(_, move_id) => opts.attack = move_id.min(6),
                    _ => unreachable!(),
                }
                self.drill.react(&m.world, target, opts)?;
                ""
            }
            Train::Loop(on) => {
                self.drill.opts.looping = on;
                ""
            }
            Train::Rotate(on) => {
                self.drill.opts.rotate = on;
                if on {
                    self.drill.opts.random = false;
                }
                ""
            }
            Train::Random(on) => {
                self.drill.opts.random = on;
                if on {
                    self.drill.opts.rotate = false;
                }
                ""
            }
            Train::Mirror(on) => {
                self.drill.opts.mirror = on;
                ""
            }
            Train::Delay(ticks) => {
                self.drill.opts.delay = ticks.min(TRACK_LENGTH as u32);
                ""
            }
            Train::OnInput(on) => {
                self.drill.opts.on_input = on;
                ""
            }
            Train::OnKo(on) => {
                if on && self.saves[self.selected].is_none() {
                    return Err(words::NO_CHECKPOINT.into());
                }
                self.drill.opts.on_ko = on;
                ""
            }
        };
        self.drill.check(&mut m.world);
        Ok(out.into())
    }
}

fn decode_tracks(tracks: Vec<Vec<WireInput>>) -> Result<Bank, String> {
    if tracks.len() > MAX_TRACKS || tracks.iter().any(|t| t.len() > TRACK_LENGTH) {
        return Err(words::INVALID_TRACK.into());
    }
    let mut bank = Bank::default();
    for (slot, source) in tracks.into_iter().enumerate() {
        let mut frames = Vec::with_capacity(source.len());
        for packet in source {
            let frame = mvs_net::codec::decode(&packet);
            if frame.taunt.is_some_and(|t| t > 3)
                || frame.force_dir.is_some_and(|d| d > 4)
                || frame.other_force_dir.is_some_and(|d| d > 4)
                || mvs_net::codec::encode(&frame) != packet
            {
                return Err(words::INVALID_TRACK.into());
            }
            frames.push(frame);
        }
        bank[slot] = Arc::new(frames);
    }
    Ok(bank)
}

#[cfg(test)]
mod tests;
