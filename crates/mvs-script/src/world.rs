//! World scripts read an immutable tick and propose one batch. Only the selected
//! interface is linked, so a stage cannot score and a rule cannot edit terrain.
use crate::{
    Budget, Fault,
    host::{self, Access, Call, Host, charge, fail},
};
use std::fmt::Debug;
use wasmtime::{Linker, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interface {
    Stage,
    Mutator,
    Mode,
}

impl Interface {
    pub const fn namespace(self) -> &'static str {
        match self {
            Self::Stage => "mvs_stage_v1",
            Self::Mutator => "mvs_mutator_v1",
            Self::Mode => "mvs_mode_v1",
        }
    }

    pub(super) fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Stage => &["move", "enable", "rotate", "timer", "phase"],
            Self::Mutator => &["effect"],
            Self::Mode => &["score", "finish"],
        }
    }
}

pub(super) const COMMON: &[&str] =
    &["read_i32", "write_i32", "input", "setting", "player", "object", "event", "signal"];

/// Fixed-width rows in simulation order. Each interface defines the fields
/// of its rows. Coordinates are integral and never read from presentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldView {
    pub tick: u32,
    pub seed: u32,
    pub hazards: bool,
    pub phase: i32,
    pub settings: [i32; 8],
    pub players: Vec<[i32; 8]>,
    pub objects: Vec<[i32; 8]>,
    pub events: Vec<[i32; 8]>,
}

impl WorldView {
    pub(super) fn check(&self) -> Result<(), Fault> {
        if self.players.len() > 32 || self.objects.len() > 256 || self.events.len() > 256 {
            return Err(Fault::Invalid("world snapshot size"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldCommand {
    Move { object: u32, x: i32, y: i32 },
    Enable { object: u32, active: bool },
    Rotate { object: u32, centidegrees: i32 },
    Timer { object: u32, ticks: u32 },
    Phase(i32),
    Effect { index: u32, x: i32, y: i32 },
    Score { team: u32, points: u32 },
    Finish { team: u32 },
    Signal(i32),
}

pub trait WorldProgram: Send + Sync + Debug {
    fn interface(&self) -> Interface;

    /// Pass a copy of the owner's words. Accept the new words and all commands
    /// together only after checking placement, capacity and game-specific limits.
    fn tick(&self, view: &WorldView, words: &mut [i32], budget: &mut Budget) -> Result<Vec<WorldCommand>, Fault>;
}

impl WorldCommand {
    fn valid(self, objects: usize) -> bool {
        use WorldCommand::*;
        let position = |x: i32, y: i32| x.unsigned_abs() <= 65535 && y.unsigned_abs() <= 65535;
        match self {
            Move { object, x, y } => (object as usize) < objects && position(x, y),
            Enable { object, .. } => (object as usize) < objects,
            Rotate { object, centidegrees } => (object as usize) < objects && centidegrees.unsigned_abs() <= 36000,
            Timer { object, ticks } => (object as usize) < objects && ticks <= 65535,
            Phase(phase) => phase >= 0,
            Effect { index, x, y } => index < 256 && position(x, y),
            Score { team, points } => team < 32 && (1..=65535).contains(&points),
            Finish { team } => team < 32,
            Signal(_) => true,
        }
    }

    fn conflicts(self, other: Self) -> bool {
        use WorldCommand::*;
        match (self, other) {
            (Move { object: a, .. }, Move { object: b, .. })
            | (Enable { object: a, .. }, Enable { object: b, .. })
            | (Rotate { object: a, .. }, Rotate { object: b, .. })
            | (Timer { object: a, .. }, Timer { object: b, .. })
            | (Score { team: a, .. }, Score { team: b, .. }) => a == b,
            (Phase(_), Phase(_)) | (Finish { .. }, Finish { .. }) => true,
            _ => false,
        }
    }
}

fn issue(mut call: Call<'_>, command: WorldCommand) -> Result<()> {
    charge(&mut call, Access::Command)?;
    let h = call.data();
    if h.batch.len() >= 32 {
        return fail(&mut call, Fault::Overrun);
    }
    if !command.valid(h.world.objects.len()) {
        return fail(&mut call, Fault::Invalid("world command bounds"));
    }
    if h.batch.iter().any(|&old| command.conflicts(old)) {
        return fail(&mut call, Fault::Invalid("conflicting world commands"));
    }
    call.data_mut().batch.push(command);
    Ok(())
}

pub(super) fn imports(linker: &mut Linker<Host>, interface: Interface) -> Result<()> {
    use WorldCommand::*;
    let abi = interface.namespace();
    host::words(linker, abi)?;
    linker.func_wrap(abi, "input", |mut c: Call<'_>, field: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        let view = &c.data().world;
        Ok(match field {
            0 => view.tick.cast_signed(),
            1 => view.seed.cast_signed(),
            2 => i32::from(view.hazards),
            3 => view.phase,
            4 => view.players.len() as i32,
            5 => view.objects.len() as i32,
            6 => view.events.len() as i32,
            _ => return fail(&mut c, Fault::Invalid("world field")),
        })
    })?;
    linker.func_wrap(abi, "setting", |mut c: Call<'_>, index: u32| -> Result<i32> {
        charge(&mut c, Access::Scalar)?;
        match c.data().world.settings.get(index as usize) {
            Some(&value) => Ok(value),
            None => fail(&mut c, Fault::Invalid("setting index")),
        }
    })?;
    for name in ["player", "object", "event"] {
        linker.func_wrap(abi, name, move |mut c: Call<'_>, row: u32, field: u32| -> Result<i32> {
            charge(&mut c, Access::Scalar)?;
            let view = &c.data().world;
            let rows = match name {
                "player" => &view.players,
                "object" => &view.objects,
                _ => &view.events,
            };
            match rows.get(row as usize).and_then(|values| values.get(field as usize)) {
                Some(&value) => Ok(value),
                None => fail(&mut c, Fault::Invalid("world row or field")),
            }
        })?;
    }
    linker.func_wrap(abi, "signal", |c: Call<'_>, id: i32| issue(c, Signal(id)))?;
    match interface {
        Interface::Stage => {
            linker
                .func_wrap(abi, "move", |c: Call<'_>, object: u32, x: i32, y: i32| issue(c, Move { object, x, y }))?;
            linker.func_wrap(abi, "enable", |mut c: Call<'_>, object: u32, active: u32| {
                if active > 1 {
                    charge(&mut c, Access::Command)?;
                    return fail(&mut c, Fault::Invalid("enable flag"));
                }
                issue(c, Enable { object, active: active != 0 })
            })?;
            linker.func_wrap(abi, "rotate", |c: Call<'_>, object: u32, centidegrees: i32| {
                issue(c, Rotate { object, centidegrees })
            })?;
            linker.func_wrap(abi, "timer", |c: Call<'_>, object: u32, ticks: u32| issue(c, Timer { object, ticks }))?;
            linker.func_wrap(abi, "phase", |c: Call<'_>, phase: i32| issue(c, Phase(phase)))?;
        }
        Interface::Mutator => {
            linker
                .func_wrap(abi, "effect", |c: Call<'_>, index: u32, x: i32, y: i32| issue(c, Effect { index, x, y }))?;
        }
        Interface::Mode => {
            linker.func_wrap(abi, "score", |c: Call<'_>, team: u32, points: u32| issue(c, Score { team, points }))?;
            linker.func_wrap(abi, "finish", |c: Call<'_>, team: u32| issue(c, Finish { team }))?;
        }
    }
    Ok(())
}
