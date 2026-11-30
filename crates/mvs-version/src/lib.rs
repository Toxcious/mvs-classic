//! The release's version. Only what must know it depends on this crate: each release changes it, and everything
//! above it compiles again. A library that other crates build on does not.

/// This build's version: `MVS_VERSION` when it was built (the packaging tool sets it), else this crate's own, which
/// is the release's.
pub const VERSION: &str = match option_env!("MVS_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// The line `mvs.exe --version` prints.
pub fn version_line() -> String {
    format!("mvs {VERSION}")
}

/// The line `mvs-launcher.exe --version` prints.
pub fn launcher_version_line() -> String {
    format!("mvs-launcher {VERSION}")
}
