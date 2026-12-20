//! Why a crash happened, as the player reads it: one reason per report, the first that matches.

use super::{Ended, Kind, Report};
use mvs_ui::launcher::words as w;

/// A crash's reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The graphics device was lost (a driver update or a driver crash between frames).
    DeviceLost,
    /// An exception inside a graphics driver.
    Driver,
    /// The PC ran out of memory.
    OutOfMemory,
    /// The store could not be read: a pack missing or damaged.
    DamagedFiles,
    /// Anything else, with mods on.
    Mods,
    /// Anything else: a bug of ours.
    Bug,
}

impl Reason {
    /// The sentence the player reads: what happened and what to try.
    pub fn text(self) -> &'static str {
        match self {
            Reason::DeviceLost => w::DEVICE_LOST,
            Reason::Driver => w::CRASH_DRIVER,
            Reason::OutOfMemory => w::CRASH_MEMORY,
            Reason::DamagedFiles => w::CRASH_FILES,
            Reason::Mods => w::CRASH_MODS,
            Reason::Bug => w::CRASH_BUG,
        }
    }
}

/// The start of the file names of the graphics drivers' modules (NVIDIA, AMD, Intel), lower case.
const DRIVERS: [&str; 13] = [
    "nvwgf2um", "nvd3dum", "nvldumd", "nvoglv", "atidxx", "atiumd", "aticfx", "amdxx", "amdxc", "igd10", "igd11",
    "igdumd", "igc64",
];

/// The module `module` (a file name) is a graphics driver's.
pub fn is_driver(module: &str) -> bool {
    // (no allocation: the exception filter calls it)
    let m = module.as_bytes();
    DRIVERS.iter().any(|d| m.get(..d.len()).is_some_and(|p| p.eq_ignore_ascii_case(d.as_bytes())))
}

/// `r`'s reason.
pub fn pick(r: &Report) -> Reason {
    if r.kind == Kind::DeviceLost || r.ended == Some(Ended::Code(3)) {
        return Reason::DeviceLost;
    }
    if let Kind::Exception { module, .. } = &r.kind
        && is_driver(module)
    {
        return Reason::Driver;
    }
    // (Rust's message for an allocation that failed, which ends in an abort)
    let oom_line = |l: &str| l.contains("memory allocation of") && l.contains("failed");
    let oom_code = matches!(r.ended, Some(Ended::Code(0xC000_0017 | 0xC000_012D)));
    if oom_code || oom_line(&r.error) || r.log_tail.iter().any(|l| oom_line(l)) {
        return Reason::OutOfMemory;
    }
    if r.kind == (Kind::RunError { store: true }) {
        return Reason::DamagedFiles;
    }
    if r.mods_on { Reason::Mods } else { Reason::Bug }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crash::Program;

    fn report(kind: Kind) -> Report {
        Report {
            program: Program::Game,
            version: String::new(),
            at: "2026-12-19T13:03:22.000Z".into(),
            kind,
            error: String::new(),
            backtrace: String::new(),
            context: Vec::new(),
            mods_on: false,
            ended: None,
            went_on: false,
            log_tail: Vec::new(),
        }
    }

    #[test]
    fn each_reason_is_picked_from_its_report() {
        assert_eq!(pick(&report(Kind::DeviceLost)), Reason::DeviceLost);
        let driver = Kind::Exception { code: 0xC000_0005, module: "nvwgf2umx.dll".into(), offset: 16 };
        assert_eq!(pick(&report(driver)), Reason::Driver);
        let ours = Kind::Exception { code: 0xC000_0005, module: "MVS Classic.exe".into(), offset: 16 };
        assert_eq!(pick(&report(ours.clone())), Reason::Bug);
        let mut oom = report(Kind::Ended);
        oom.log_tail = vec!["memory allocation of 1048576 bytes failed".into()];
        assert_eq!(pick(&oom), Reason::OutOfMemory);
        assert_eq!(pick(&report(Kind::RunError { store: true })), Reason::DamagedFiles);
        let mut mods = report(ours);
        mods.mods_on = true;
        assert_eq!(pick(&mods), Reason::Mods);
        assert_eq!(pick(&report(Kind::Panic)), Reason::Bug);
    }

    #[test]
    fn a_driver_module_is_known_in_any_case() {
        assert!(is_driver("NVWGF2UMX.dll") && is_driver("igd10iumd64.dll") && is_driver("atidxx64.dll"));
        assert!(!is_driver("nv") && !is_driver("MVS Classic.exe") && !is_driver(""));
    }
}
