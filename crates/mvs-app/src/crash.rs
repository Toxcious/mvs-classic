//! Crash reports: one text file per crash in the data folder's `crashes/`, the newest [`KEPT`] kept, and the run's
//! log in `logs/`. The game writes what only it knows (the panic, the exception, what it was doing); the launcher,
//! which outlives the game, adds how the process ended and the log's last lines, and shows the notice. Reports stay
//! on the player's PC.

pub mod reason;
pub mod report;

use std::path::{Path, PathBuf};

pub use reason::Reason;
pub use report::{Ended, Kind, Report};

/// The reports' folder in the data folder.
pub const FOLDER: &str = "crashes";
/// The reports kept: the writer deletes the older ones.
pub const KEPT: usize = 10;
/// The run logs' folder in the data folder.
pub const LOG_FOLDER: &str = "logs";
/// The log of the game's current or last run: its stderr, handed to it by the launcher.
pub const GAME_LOG: &str = "game.log";
/// The run before it, renamed from [`GAME_LOG`] when a new run starts.
pub const GAME_LOG_PREV: &str = "game-prev.log";
/// The log lines a report keeps, the last ones.
pub const LOG_TAIL: usize = 200;

/// The program a report is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Game,
    Launcher,
}

impl Program {
    /// Its name in a report.
    pub fn name(self) -> &'static str {
        match self {
            Program::Game => "game",
            Program::Launcher => "launcher",
        }
    }

    /// The program a report's name is of.
    pub fn from_name(s: &str) -> Option<Program> {
        match s {
            "game" => Some(Program::Game),
            "launcher" => Some(Program::Launcher),
            _ => None,
        }
    }
}

/// The reports' folder of data folder `data`.
pub fn folder(data: &Path) -> PathBuf {
    data.join(FOLDER)
}

/// The game's run log in data folder `data`.
pub fn game_log(data: &Path) -> PathBuf {
    data.join(LOG_FOLDER).join(GAME_LOG)
}

/// The run log before it.
pub fn game_log_prev(data: &Path) -> PathBuf {
    data.join(LOG_FOLDER).join(GAME_LOG_PREV)
}

/// Writes a report for each panic of `program` and, on Windows, for an exception nothing else handles; replaces the
/// default panic message's only home, the console. Called first thing in each program's run.
pub fn install(data: &Path, program: Program) {
    // Not filled in yet: the program keeps its old panic hook until it is.
    let _ = (data, program);
}

/// The game's latest context line (its screen and, in a match, its setup), which a report written from the game
/// carries; the log gets the same line.
pub fn set_screen(line: String) {
    // Not filled in yet.
    let _ = line;
}
