//! The context lines a report carries and the run's log prints: the system, the GPU and its driver, the window, the
//! mods, online, and the screen with its match.

use crate::app::{Go, MatchKind, MatchStart};
use mvs_render::gpu::Gpu;
use mvs_settings::WindowMode;
use mvs_sim::setup::TeamStyle;

/// The GPU's lines: its name and its user-mode driver's version (none where the adapter does not say, as under
/// DXVK).
pub fn set_gpu(gpu: &Gpu) {
    super::set_line("gpu", gpu.adapter.clone());
    if let Some(v) = umd_version(gpu) {
        super::set_line("driver", driver_line(v));
    }
}

/// The window's line.
pub fn set_window(size: [u32; 2], mode: WindowMode) {
    super::set_line("window", window_line(size, mode));
}

/// The state seen after pumping events and the last loss of focus, which can fall between two frames.
pub(crate) fn set_focus(state: &str, last_blur: Option<std::time::SystemTime>) {
    use crate::import::serve::iso_utc;

    let at = iso_utc(std::time::SystemTime::now());
    let mut line = format!("{state} at {at}");
    if let Some(lost) = last_blur {
        line += &format!(", last focus loss {}", iso_utc(lost));
    }
    super::set_line("focus", line);
}

/// The mods' line of the store `store`: its layer's paks.
pub fn set_store(store: &mvs_store::Store) {
    let names: Vec<String> =
        store.mods_layer().map(|l| l.mods.iter().map(|m| m.file.clone()).collect()).unwrap_or_default();
    super::set_mods(&names);
}

/// The screen `go` opens (nothing for Stay and Quit).
pub fn set_screen_of(go: &Go) {
    if let Some(line) = screen_line(go) {
        super::set_screen(line);
    }
}

/// The user-mode driver's version of the adapter `gpu` runs on (IDXGIAdapter::CheckInterfaceSupport of
/// IDXGIDevice).
fn umd_version(gpu: &Gpu) -> Option<i64> {
    use mvs_d3d::Dxgi::IDXGIDevice;
    use mvs_d3d::core::Interface;
    let dev = gpu.dev.cast::<IDXGIDevice>().ok()?;
    // SAFETY: a live DXGI device and its adapter; the GUID outlives the call.
    unsafe {
        let adapter = dev.GetAdapter().ok()?;
        adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()
    }
}

/// A driver version as Windows shows it: its four 16-bit parts, the highest first.
pub fn driver_line(v: i64) -> String {
    let v = v as u64;
    format!("{}.{}.{}.{}", v >> 48, (v >> 32) & 0xFFFF, (v >> 16) & 0xFFFF, v & 0xFFFF)
}

/// The window's size and mode.
pub fn window_line(size: [u32; 2], mode: WindowMode) -> String {
    let mode = match mode {
        WindowMode::Windowed => "windowed",
        WindowMode::WindowedFullscreen => "full screen",
    };
    format!("{}x{} {mode}", size[0], size[1])
}

/// The mods' line: off, or on and the paks' file names.
pub fn mods_line(names: &[String]) -> String {
    if names.is_empty() { "off".to_owned() } else { format!("on ({})", names.join(", ")) }
}

/// Windows' version line: `10.0.26300.7309 (25H2)`.
pub fn windows_line(major: u32, minor: u32, build: &str, ubr: Option<u32>, display: Option<&str>) -> String {
    let mut s = format!("Windows {major}.{minor}.{build}");
    if let Some(u) = ubr {
        s += &format!(".{u}");
    }
    if let Some(d) = display.filter(|d| !d.is_empty()) {
        s += &format!(" ({d})");
    }
    s
}

/// The system's line (Windows' version, read from the registry; on Linux `uname`'s), None when it cannot be read.
#[cfg(windows)]
pub fn system_line() -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{HSTRING, w};
    let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let read = |name: &str, flags: REG_ROUTINE_FLAGS, buf: &mut [u16]| -> Option<u32> {
        let mut size = u32::try_from(std::mem::size_of_val(buf)).ok()?;
        let name = HSTRING::from(name);
        // SAFETY: a buffer of `size` bytes the call writes into, its size given and written back.
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, key, &name, flags, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
        };
        r.is_ok().then_some(size)
    };
    let dword = |name: &str| {
        let mut b = [0u16; 2];
        read(name, RRF_RT_REG_DWORD, &mut b).map(|_| u32::from(b[0]) | (u32::from(b[1]) << 16))
    };
    let text = |name: &str| {
        let mut b = [0u16; 128];
        read(name, RRF_RT_REG_SZ, &mut b)?;
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        Some(String::from_utf16_lossy(&b[..n]))
    };
    let build = text("CurrentBuildNumber")?;
    let (major, minor) = (dword("CurrentMajorVersionNumber")?, dword("CurrentMinorVersionNumber")?);
    Some(windows_line(major, minor, &build, dword("UBR"), text("DisplayVersion").as_deref()))
}

#[cfg(not(windows))]
pub fn system_line() -> Option<String> {
    // SAFETY: uname fills the struct it is given; each field is a terminated string.
    unsafe {
        let mut u: libc::utsname = std::mem::zeroed();
        if libc::uname(&raw mut u) != 0 {
            return None;
        }
        let field = |f: &[libc::c_char]| std::ffi::CStr::from_ptr(f.as_ptr()).to_string_lossy().into_owned();
        Some(format!("{} {} {}", field(&u.sysname), field(&u.release), field(&u.machine)))
    }
}

/// The screen line of `go`: its name and, for a match, its kind, style, fighters and stage.
pub fn screen_line(go: &Go) -> Option<String> {
    Some(match go {
        Go::Stay | Go::Quit => return None,
        Go::Title => "title".to_owned(),
        Go::Menu(_) => "menus".to_owned(),
        Go::PreMatch(_) => "pre-match".to_owned(),
        Go::Load(start) => format!("loading {}", match_line(start)),
        Go::Watch(_) => "loading replay".to_owned(),
        Go::Match(start) => format!("match {}", match_line(start)),
        Go::Results(_) => "results".to_owned(),
    })
}

/// A match's kind, style, fighters and stage: `local play, 1v1, shaggy vs batman (bot), on M011`.
pub fn match_line(m: &MatchStart) -> String {
    let kind = match &m.kind {
        MatchKind::Default => "command line",
        MatchKind::Replay { .. } => "trace replay",
        MatchKind::Lab { .. } => "lab",
        MatchKind::Custom { .. } => "custom game",
        MatchKind::LocalPlay => "local play",
        MatchKind::Arcade => "arcade",
        MatchKind::Online { .. } => "online",
        MatchKind::Tutorial => "tutorial",
        MatchKind::Waves { .. } => "waves",
        MatchKind::Gauntlet => "gauntlet",
        MatchKind::Playback { .. } => "replay",
    };
    let style = match m.setup.team_style {
        TeamStyle::OneVsOne => "1v1",
        TeamStyle::TwoVsTwo => "2v2",
        TeamStyle::FreeForAll => "free for all",
    };
    let fighters: Vec<String> = m
        .setup
        .players
        .iter()
        .map(|p| {
            let key = p.character.as_deref().unwrap_or("default");
            if p.bot { format!("{key} (bot)") } else { key.to_owned() }
        })
        .collect();
    let stage = m.map.as_deref().unwrap_or(&m.stage);
    format!("({kind}, {style}, {}, on {stage})", fighters.join(" vs "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_read_as_windows_shows_them() {
        assert_eq!(driver_line(0x0020_0000_000F_17C6), "32.0.15.6086");
        assert_eq!(window_line([1920, 1080], WindowMode::WindowedFullscreen), "1920x1080 full screen");
        assert_eq!(mods_line(&[]), "off");
        assert_eq!(mods_line(&["a.pak".into(), "b.pak".into()]), "on (a.pak, b.pak)");
        assert_eq!(windows_line(10, 0, "26300", Some(7309), Some("25H2")), "Windows 10.0.26300.7309 (25H2)");
        assert_eq!(windows_line(10, 0, "19045", None, None), "Windows 10.0.19045");
    }

    #[test]
    fn a_match_line_names_its_kind_fighters_and_stage() {
        let mut m = MatchStart::default_match(1);
        m.kind = MatchKind::LocalPlay;
        m.setup.players[0].character = Some("shaggy".into());
        m.setup.players[1].bot = true;
        m.setup.players[1].character = Some("batman".into());
        m.map = Some("M011".into());
        let line = screen_line(&Go::Match(Box::new(m))).expect("a screen");
        assert!(line.starts_with("match (local play, "), "{line}");
        assert!(line.ends_with("shaggy vs batman (bot), on M011)"), "{line}");
        assert_eq!(screen_line(&Go::Title).as_deref(), Some("title"));
        assert_eq!(screen_line(&Go::Quit), None);
    }
}
