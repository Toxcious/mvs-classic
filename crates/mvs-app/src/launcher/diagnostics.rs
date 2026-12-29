//! The launcher's import failure and the details the player can copy. Log lines, file names and paths stay local.

use mvs_ui::launcher::import_view::{CountLine, GROUPS, ImportView, LogLevel, Say, Why};

use crate::import::WorkerStats;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Crash,
    Memory,
    Space,
    Access,
    Files,
    Overlap,
    Other,
}

/// The worker sends errors as text. Rust's OS error suffix survives translation of the OS message.
fn os_code(detail: &str) -> Option<i32> {
    let (number, rest) = detail.rsplit_once("(os error ")?.1.split_once(')')?;
    if rest.trim_matches(')').is_empty() { number.parse().ok() } else { None }
}

fn os_failure(code: i32) -> Option<Failure> {
    use std::io::{Error, ErrorKind};
    match Error::from_raw_os_error(code).kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Some(Failure::Space),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Some(Failure::Access),
        ErrorKind::OutOfMemory => Some(Failure::Memory),
        #[cfg(windows)]
        _ if matches!(code, 32 | 33) => Some(Failure::Access), // sharing or lock violation
        _ => None,
    }
}

/// A failed pack write's OS error is on the kind's earlier log line. The final event lists only the kinds.
fn error_code(view: &ImportView, say: &Say) -> Option<i32> {
    match say {
        Say::KindsNotBuilt { .. } => {
            view.log.iter().rev().filter(|line| line.level == LogLevel::Warn).find_map(|line| os_code(&line.text))
        }
        Say::Error { detail }
        | Say::KeyUnread { detail, .. }
        | Say::SetupUnwritten { detail, .. }
        | Say::ItemFailed { detail, .. }
        | Say::KindNotBuilt { detail, .. } => os_code(detail),
        _ => None,
    }
}

pub(super) fn run_failure(view: &ImportView, say: &Say, stats: WorkerStats) -> Failure {
    if let Some(reason) = error_code(view, say).and_then(os_failure) {
        return reason;
    }
    match say {
        Say::WorkerStopped { .. } if stats.allocation_failed => Failure::Memory,
        Say::WorkerStopped { .. } | Say::NoAnswer => Failure::Crash,
        Say::Unusable { why: Why::RootInsideBeta { .. } } => Failure::Overlap,
        Say::NoGameFiles { .. } | Say::NoBetaChosen | Say::Unusable { .. } | Say::KeyUnread { .. } => Failure::Files,
        Say::Error { detail } if detail.starts_with("setup: ") || detail.starts_with("pak ") => Failure::Files,
        _ => Failure::Other,
    }
}

fn activity(view: &ImportView) -> String {
    // Even an unexpected worker event can only contribute a known kind name.
    let known = |kind: &str| GROUPS.iter().flat_map(|g| g.kinds).copied().find(|&k| k == kind).unwrap_or("unknown");
    match &view.count {
        CountLine::None => format!("{:?}", view.now),
        CountLine::Check { done, total } => format!("check {done}/{total} bytes"),
        CountLine::Build { kind, done, total } => format!("build {} {done}/{total}", known(kind)),
        CountLine::Kind(kind) => known(kind).into(),
    }
}

pub(super) fn report(view: &ImportView, say: &Say, stats: WorkerStats) -> String {
    let version = mvs_version::launcher_version_line();
    let system = crate::crash::context::system_line().unwrap_or_else(|| std::env::consts::OS.into());
    let cpu = cpu_name().unwrap_or_else(|| std::env::consts::ARCH.into());
    let logical = std::thread::available_parallelism().map_or_else(|_| "?".into(), |n| n.to_string());
    let mib = |bytes: u64| if bytes == 0 { "?".to_string() } else { (bytes >> 20).to_string() };
    let total = mib(total_ram().unwrap_or_default());
    let (free, cap, peak) = (mib(stats.free), mib(stats.cap), mib(stats.peak));
    let threads = stats.threads;
    let last = activity(view);
    let reason = run_failure(view, say, stats);
    let mut text = format!(
        "{version}\n{system}\nCPU: {cpu} ({logical} logical)\nRAM (MiB): {total} total, {free} available at start\n\
         Import (MiB): {cap} limit, {peak} peak\nWorkers: {threads}\nLast progress: {last}\nFailure: {reason:?}"
    );
    if let Say::WorkerStopped { code: Some(code) } = say {
        text += &format!("\nExit: {code} (0x{code:08X})");
    } else if let Some(code) = error_code(view, say) {
        text += &format!("\nOS error: {code}");
    }
    text
}

/// The processor brand string, with no machine identifiers.
fn cpu_name() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            let mut bytes = Vec::with_capacity(48);
            for leaf in 0x8000_0002..=0x8000_0004 {
                let r = __cpuid(leaf);
                for part in [r.eax, r.ebx, r.ecx, r.edx] {
                    bytes.extend_from_slice(&part.to_le_bytes());
                }
            }
            let name = std::str::from_utf8(&bytes).ok()?.trim_matches('\0').trim();
            if !name.is_empty() && !name.contains(['\\', '/', ':']) && !name.contains(char::is_control) {
                return Some(name.to_string());
            }
        }
    }
    None
}

#[cfg(windows)]
fn total_ram() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut s = MEMORYSTATUSEX { dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).ok()?, ..Default::default() };
    // SAFETY: the OS writes to the supplied structure with its length set.
    unsafe { GlobalMemoryStatusEx(&mut s) }.ok()?;
    Some(s.ullTotalPhys)
}

#[cfg(not(windows))]
fn total_ram() -> Option<u64> {
    std::fs::read_to_string("/proc/meminfo").ok()?.lines().find_map(|line| {
        let kb = line.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()?;
        kb.checked_mul(1024)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_ui::launcher::import_view::ImportEvent;

    #[test]
    fn fast_fail_needs_allocation_evidence_and_diagnostics_omit_private_fields() {
        let path = r"C:\Users\private_name\beta";
        let mut view = ImportView::new(true, false, false, None, Some(path.into()), 0.0);
        view.count = CountLine::Build { kind: "banner".into(), done: 0, total: 64 };
        let say = Say::WorkerStopped { code: Some(-1073740791) };
        let mut stats =
            WorkerStats { free: 3 << 30, cap: 2560 << 20, peak: 2559 << 20, threads: 2, ..Default::default() };
        let text = report(&view, &say, stats);
        assert!(text.contains("0xC0000409") && text.contains("banner 0/64"));
        assert!(text.contains("2560 limit, 2559 peak") && text.contains("Workers: 2"));
        assert_eq!(run_failure(&view, &say, stats), Failure::Crash);
        stats.allocation_failed = true;
        assert_eq!(run_failure(&view, &say, stats), Failure::Memory);

        let error = Say::Error { detail: format!("{path}: private message") };
        view.event(&ImportEvent::Log { level: LogLevel::Warn, say: error.clone() });
        view.count = CountLine::Kind(path.into());
        let text = report(&view, &error, stats);
        assert!(!text.contains("private"));
    }

    #[test]
    fn failed_write_uses_the_os_code_even_with_a_localized_message() {
        let mut view = ImportView::new(true, false, false, None, None, 0.0);
        let full = if cfg!(windows) { 112 } else { 28 };
        let denied = if cfg!(windows) { 5 } else { 13 };
        let detail = format!("schijf vol (os error {full})");
        let say = Say::KindNotBuilt { kind: "mesh".into(), detail };
        view.event(&ImportEvent::Log { level: LogLevel::Warn, say });
        let end = Say::KindsNotBuilt { kinds: vec!["mesh".into()] };
        assert_eq!(run_failure(&view, &end, WorkerStats::default()), Failure::Space);
        let text = report(&view, &end, WorkerStats::default());
        assert!(text.contains(&format!("OS error: {full}")) && !text.contains("schijf vol"));
        let err = Say::SetupUnwritten { file: "setup.json".into(), detail: format!("setup: ((os error {denied}))") };
        assert_eq!(run_failure(&view, &err, WorkerStats::default()), Failure::Access);
    }
}
