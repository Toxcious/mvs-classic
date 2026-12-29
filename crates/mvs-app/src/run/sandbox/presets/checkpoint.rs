//! A drill checkpoint is replayed from the Lab Tools entry fork. Only the validated result can replace live play.
use super::super::history::sync_bots;
use super::{Command, file::bounded, hash_of, words};
use crate::highlight::keep::Kept;
use mvs_protocol::match_wire::WireInput;
use mvs_sim::input::NO_INPUT;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub(super) const MAX_STEPS: usize = 600;
pub(super) const MAX_EDITS: usize = 1024;
const MAX_INPUTS: usize = MAX_STEPS * 4;
// A local file is untrusted. Never let a costly seek keep the menu hostage.
const MAX_WORK: Duration = Duration::from_millis(150);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit<C = Command> {
    pub tick: usize,
    pub command: C,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "C: Deserialize<'de>"))]
pub(super) struct Checkpoint<C = Command> {
    pub root: u64,
    pub end: u64,
    #[serde(deserialize_with = "bounded::<_, _, MAX_INPUTS>")]
    pub steps: Vec<WireInput>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_EDITS>")]
    pub edits: Vec<Edit<C>>,
}

impl Checkpoint {
    pub fn new(root: u64) -> Self {
        Self { root, end: root, steps: Vec::new(), edits: Vec::new() }
    }

    pub fn from_setup(root: u64, commands: Vec<Command>) -> Option<Self> {
        (commands.len() <= MAX_EDITS).then(|| Self {
            edits: commands.into_iter().map(|command| Edit { tick: 0, command }).collect(),
            ..Self::new(root)
        })
    }

    pub(super) fn play(&self, mut state: Kept, players: usize) -> Result<Kept, String> {
        let start = Instant::now();
        if players == 0
            || players != state.world.players.len()
            || state.bots.len() > players
            || hash_of(&state.world) != self.root
        {
            return Err(words::ROOT.into());
        }
        let mut edits = self.edits.iter().peekable();
        let mut inputs = vec![NO_INPUT; players];
        let mut frames = self.steps.chunks_exact(players);
        loop {
            while let Some(edit) = edits.next_if(|edit| edit.tick == state.tick as usize) {
                apply(&mut state, &edit.command, start)?;
            }
            let Some(frame) = frames.next() else { break };
            if start.elapsed() > MAX_WORK {
                return Err(words::LIMIT.into());
            }
            let w = &mut state.world;
            w.events.clear();
            crate::replay::play::think(w, &mut state.bots, &mut inputs, false);
            for (dst, wire) in inputs.iter_mut().zip(frame) {
                *dst = mvs_net::codec::decode(wire);
            }
            w.step(&inputs);
            w.events.clear();
            if w.script_failed() {
                return Err(words::MISMATCH.into());
            }
            state.tick += 1;
        }
        if edits.next().is_some() || !frames.remainder().is_empty() || hash_of(&state.world) != self.end {
            return Err(words::MISMATCH.into());
        }
        Ok(state)
    }
}

pub(super) fn apply_setup(w: &mut Kept, commands: &[Command]) -> Result<(), String> {
    let start = Instant::now();
    for cmd in commands {
        apply(w, cmd, start)?;
    }
    Ok(())
}

fn apply(state: &mut Kept, command: &Command, start: Instant) -> Result<(), String> {
    let w = &mut state.world;
    if start.elapsed() > MAX_WORK {
        return Err(words::LIMIT.into());
    }
    super::super::edit_world(w, command)?;
    if matches!(command, Command::Spawn(_)) && w.sandbox.as_ref().is_some_and(|s| !s.message.is_empty()) {
        return Err(words::CAPACITY.into());
    }
    if w.script_failed() {
        return Err(words::MISMATCH.into());
    }
    sync_bots(state, command);
    Ok(())
}
