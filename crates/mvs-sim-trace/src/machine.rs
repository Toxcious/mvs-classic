//! What a run takes of the machine: its priority, its default number of jobs and its peak memory.

/// One job's peak memory at most: the largest trace (bot-ffa-b, 18000 frames) run alone with `--jobs 1` peaks at
/// 1046 MB, the frames read held whole.
pub const JOB_BYTES: u64 = 1 << 30;

/// The process's own memory before its jobs (lab-picture, the smallest trace, peaks at 67 MB).
pub const BASE_BYTES: u64 = 100 << 20;

fn slot_jobs() -> Option<usize> {
    std::env::var("MVS_MAX_THREADS").ok()?.parse().ok().filter(|&n| n > 0)
}

/// A slot already has a share of the machine. Its CPU affinity may have narrowed
/// available_parallelism to that share, so only halve the standalone default.
pub fn default_jobs() -> usize {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    jobs(threads, slot_jobs(), physical_memory())
}

fn jobs(threads: usize, slot: Option<usize>, memory: Option<u64>) -> usize {
    let by_memory = memory
        .map_or(usize::MAX, |m| usize::try_from((m / 4).saturating_sub(BASE_BYTES) / JOB_BYTES).unwrap_or(usize::MAX));
    slot.unwrap_or(threads / 2).min(threads).min(by_memory).max(1)
}

/// An explicit standalone --jobs still overrides the default.
pub fn requested_jobs(n: usize) -> usize {
    if slot_jobs().is_some() { n.max(1).min(default_jobs()) } else { n.max(1) }
}

#[test]
fn trace_workers_respect_affinity_and_memory() {
    assert_eq!(jobs(16, None, None), 8);
    assert_eq!(jobs(16, Some(12), None), 12);
    assert_eq!(jobs(12, Some(12), None), 12);
    assert_eq!(jobs(6, Some(12), None), 6);
    assert_eq!(jobs(12, Some(3), None), 3);
    assert_eq!(jobs(12, Some(12), Some(4 * (BASE_BYTES + 7 * JOB_BYTES))), 7);
    assert_eq!(jobs(12, Some(1), Some(BASE_BYTES)), 1);
    assert_eq!(jobs(1, None, None), 1);
}

/// The machine's physical memory.
pub fn physical_memory() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut s = MEMORYSTATUSEX { dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).ok()?, ..Default::default() };
        // SAFETY: a MEMORYSTATUSEX with its length set, written by the call.
        if unsafe { GlobalMemoryStatusEx(&mut s) }.is_ok() {
            return Some(s.ullTotalPhys);
        }
        None
    }
    #[cfg(not(windows))]
    {
        let t = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb = t
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok())?;
        Some(kb * 1024)
    }
}

/// On Windows use the launcher's below-normal priority, or idle for standalone runs.
pub fn lower_priority() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, IDLE_PRIORITY_CLASS, SetPriorityClass,
        };
        let priority = if slot_jobs().is_some() { BELOW_NORMAL_PRIORITY_CLASS } else { IDLE_PRIORITY_CLASS };
        // SAFETY: the current process's pseudo handle, which needs no closing.
        let _ = unsafe { SetPriorityClass(GetCurrentProcess(), priority) };
    }
}

/// The process's peak working set, in bytes.
pub fn peak_memory() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).ok()?;
        // SAFETY: the current process's pseudo handle and a counters struct of the size given.
        if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) }.is_ok() {
            return u64::try_from(c.PeakWorkingSetSize).ok();
        }
        None
    }
    #[cfg(not(windows))]
    None
}
