//! The game's program: the window (Win32, or SDL3 on Linux) and its swap chain, keyboard and pad input into the sim's InputState, the match loop (the sim's 60 Hz ticks, the views, the renderer, the HUD and
//! the UI drawn on one back buffer), and the perf readouts.

pub mod app;
pub mod apply;
pub mod audio;
pub mod backdrop;
pub mod console;
pub mod crash;
pub mod film;
pub mod fps;
pub mod gauntlet;
pub mod highlight;
pub mod import;
pub mod input;
pub mod lab_backdrop;
pub mod lab_host;
pub mod lab_setup;
pub mod lab_tools;
pub mod launcher;
pub mod load_bench;
pub mod loading;
pub mod map_pictures;
pub mod match_chat;
pub mod match_lab;
pub mod match_sweep;
pub mod menu_audio;
pub mod menus;
pub mod mod_cache;
pub mod online;
#[cfg(feature = "custom-fighters")]
mod packages;
#[cfg(feature = "custom-fighters")]
pub use packages::preflight::report as fighter_report;
#[cfg(feature = "custom-fighters")]
pub use packages::trial::{report as fighter_trial, report_with_perk as fighter_trial_with_perk};
pub mod pause;
pub mod perf;
#[cfg(windows)]
pub mod platform;
#[cfg(not(windows))]
#[path = "platform_sdl.rs"]
pub mod platform;
mod platform_common;
pub mod pre_match_voice;
pub mod prepare;
pub mod rave_tier;
pub mod replay;
pub mod results;
pub mod results_test;
pub mod rules;
pub mod rumble;
pub mod run;
pub mod script;
pub mod self_check;
pub mod selftest;
pub mod shapes;
pub mod spectator;
pub mod swim_test;
pub mod tape;
pub mod tutorial;
pub mod update;
pub mod waves;
pub mod weather;
pub mod wheel;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A Win32 call that failed.
    #[cfg(windows)]
    #[error("{what}: {source}")]
    Os { what: String, source: windows::core::Error },
    /// A platform call that failed, or a platform piece not built yet.
    #[error("{0}")]
    Platform(String),
    #[error(transparent)]
    Store(#[from] mvs_store::StoreError),
    #[error(transparent)]
    Data(#[from] mvs_data::DataError),
    #[error(transparent)]
    Render(#[from] mvs_render::Error),
    #[error(transparent)]
    View(#[from] mvs_view::Error),
    #[error(transparent)]
    Ui(#[from] mvs_ui::Error),
    /// A match the setup or the trace does not make.
    #[error("{0}")]
    Match(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The exit code of a run the graphics device was lost in (`Error::is_device_lost`): 1 is any other failure, 2 a
/// command line that does not parse.
pub const EXIT_DEVICE_LOST: u8 = 3;

impl Error {
    /// The graphics device was lost (`mvs_render::Error::is_device_lost`): the run cannot go on.
    pub fn is_device_lost(&self) -> bool {
        match self {
            Error::Render(e) => e.is_device_lost(),
            Error::Ui(mvs_ui::Error::Render(e)) => e.is_device_lost(),
            _ => false,
        }
    }
}
