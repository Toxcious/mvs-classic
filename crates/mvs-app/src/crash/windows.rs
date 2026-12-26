//! The game's report of an exception nothing handles (an access violation in a driver or in our code): written from
//! an unhandled-exception filter, out of parts made ahead while the game ran, since the heap may be what broke.
//! A stack overflow reaches it too (Rust's own handler prints its line and lets the exception go on, with a stack
//! guarantee left for this). An abort and a failed allocation end in a fast fail no filter sees: the launcher reports
//! those.

use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, NTSTATUS, SYSTEMTIME, UNICODE_STRING};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FlushFileBuffers, WriteFile,
};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER, SetUnhandledExceptionFilter,
};
use windows::Win32::System::Memory::{MEM_IMAGE, MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};
use windows::core::PCWSTR;

use super::reason::{Reason, is_driver};
use super::report::{code_name, mask};

/// The filter's return that lets the exception go on to the default handler: the process ends with its code.
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
/// An access violation, whose record says what it read or wrote.
const ACCESS_VIOLATION: u32 = 0xC000_0005;

/// The reports' folder, UTF-16, no terminator.
static DIR: OnceLock<Vec<u16>> = OnceLock::new();
/// The filter that was there before ours, called after it.
static PREVIOUS: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();
/// The report's fixed parts, made again at each change of the context; the filter takes them with `try_lock`.
static PARTS: Mutex<Option<Parts>> = Mutex::new(None);
/// A report is being written: a second exception (nested or on another thread) writes none.
static BUSY: AtomicBool = AtomicBool::new(false);

/// What the report says that is known before the crash.
struct Parts {
    /// The first line and the blank after it, for an exception in a driver's module and for one elsewhere.
    head_driver: Vec<u8>,
    head_other: Vec<u8>,
    /// `program:` and `version:`.
    header: Vec<u8>,
    /// `mods:` and the context section.
    tail: Vec<u8>,
}

/// The filter set, the reports' folder kept for it.
pub fn install(data: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let _ = DIR.set(super::folder(data).as_os_str().encode_wide().collect());
    prepare(&[], false);
    // SAFETY: the filter is a function of the right type, which lives as long as the program.
    let previous = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    let _ = PREVIOUS.set(previous);
}

/// The fixed parts made from the context's `lines` and whether mods are on.
pub fn prepare(lines: &[String], mods_on: bool) {
    let head = |r: Reason| format!("{} {}\n\n", mvs_ui::launcher::words::CRASH_HEAD, r.text()).into_bytes();
    let mut tail = format!("mods: {}\n", if mods_on { "on" } else { "off" });
    if !lines.is_empty() {
        tail += &format!("\n== context ==\n{}\n", lines.join("\n"));
    }
    let parts = Parts {
        head_driver: head(Reason::Driver),
        head_other: head(if mods_on { Reason::Mods } else { Reason::Bug }),
        header: format!("program: game\nversion: {}\n", mvs_version::version_line()).into_bytes(),
        tail: mask(&tail).into_bytes(),
    };
    *PARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(parts);
}

/// What the report starts with when the fixed parts cannot be taken (a thread was making them as the exception came):
/// the reason's line and the blank after it, as [`Report::to_text`]'s first paragraph, then `program:`.
fn fallback_head(b: &mut impl std::fmt::Write) {
    let _ = write!(b, "{} {}\n\nprogram: game\n", mvs_ui::launcher::words::CRASH_HEAD, Reason::Bug.text());
}

/// A text of at most N bytes on the stack (what does not fit is cut).
struct Buf<const N: usize> {
    b: [u8; N],
    n: usize,
}

impl<const N: usize> Buf<N> {
    fn new() -> Self {
        Buf { b: [0; N], n: 0 }
    }

    fn bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

impl<const N: usize> std::fmt::Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let take = s.len().min(N - self.n);
        self.b[self.n..self.n + take].copy_from_slice(&s.as_bytes()[..take]);
        self.n += take;
        if take < s.len() { Err(std::fmt::Error) } else { Ok(()) }
    }
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryVirtualMemory(
        process: HANDLE,
        address: *const c_void,
        class: i32,
        out: *mut c_void,
        len: usize,
        written: *mut usize,
    ) -> NTSTATUS;
}

/// MEMORY_INFORMATION_CLASS MemoryMappedFilenameInformation: a UNICODE_STRING, its text after it.
const MAPPED_FILE_NAME: i32 = 2;

/// The module that holds `address`: its file name (UTF-8 into `name`) and its base; None in no module.
// (the memory manager is asked, not the loader: the loader's calls take its lock, which the thread that faulted or
// another one may hold for good, and the filter would never end)
fn module_of(address: usize, name: &mut Buf<128>) -> Option<usize> {
    let mut region = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: the address is only looked up; the answer goes into a struct of the size given.
    let n = unsafe { VirtualQuery(Some(address as *const c_void), &raw mut region, size_of_val(&region)) };
    if n == 0 || region.Type != MEM_IMAGE {
        return None;
    }
    // (u64s: the UNICODE_STRING at the start is read in place)
    let mut out = [0u64; 256];
    // SAFETY: a buffer of its own length, aligned for the UNICODE_STRING written at its start.
    let status = unsafe {
        NtQueryVirtualMemory(
            GetCurrentProcess(),
            region.AllocationBase,
            MAPPED_FILE_NAME,
            out.as_mut_ptr().cast(),
            size_of_val(&out),
            std::ptr::null_mut(),
        )
    };
    if status.is_ok() {
        // SAFETY: on success the buffer starts with a UNICODE_STRING whose text lies in the same buffer.
        let path = unsafe {
            let s = &*out.as_ptr().cast::<UNICODE_STRING>();
            std::slice::from_raw_parts(s.Buffer.0.cast_const(), usize::from(s.Length) / 2)
        };
        let file = path.rsplit(|&c| c == u16::from(b'\\')).next().unwrap_or(path);
        for c in char::decode_utf16(file.iter().copied()) {
            let _ = name.write_char(c.unwrap_or('?'));
        }
    } else {
        let _ = name.write_str("?");
    }
    Some(region.AllocationBase as usize)
}

/// `t` as `2026-12-19 14:03:22`, with `sep` between the time's parts.
fn civil(b: &mut impl std::fmt::Write, t: &SYSTEMTIME, sep: char) {
    let _ = write!(
        b,
        "{:04}-{:02}-{:02} {:02}{sep}{:02}{sep}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
}

/// The unhandled-exception filter: a report written as far as it can be, then the exception left to end the process.
unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !BUSY.swap(true, Ordering::SeqCst) {
        // (the last lines, a stack overflow's included, reach the log before the process ends)
        super::stderr::drain();
        // SAFETY: the pointers the system hands a filter, live for its call.
        if let Some(rec) = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) } {
            write_report(rec);
        }
    }
    match PREVIOUS.get().copied().flatten() {
        // SAFETY: the filter that was set before ours, called as the system would have.
        Some(previous) => unsafe { previous(info) },
        None => EXCEPTION_CONTINUE_SEARCH,
    }
}

/// The report of the exception `rec`, written to a new file in the reports' folder with no allocation.
fn write_report(rec: &windows::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD) {
    let Some(dir) = DIR.get() else { return };
    let code = rec.ExceptionCode.0 as u32;
    let address = rec.ExceptionAddress as usize;
    let mut module = Buf::<128>::new();
    let offset = match module_of(address, &mut module) {
        Some(base) => address - base,
        None => {
            let _ = module.write_str("?");
            address
        }
    };
    let module = std::str::from_utf8(module.bytes()).unwrap_or("?");
    // SAFETY: plain reads of the clock.
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };

    // The file: `<dir>\2026-12-19 14-03-22.txt`, ` (n)` after the time when it is taken.
    let mut name = Buf::<64>::new();
    civil(&mut name, &local, '-');
    let mut path = [0u16; 1024];
    if dir.len() + 80 > path.len() {
        return;
    }
    path[..dir.len()].copy_from_slice(dir);
    path[dir.len()] = 0;
    // SAFETY: a terminated path in a buffer that outlives the call; a folder already there is no harm.
    let _ = unsafe { CreateDirectoryW(PCWSTR(path.as_ptr()), None) };
    path[dir.len()] = u16::from(b'\\');
    let mut file = None;
    for n in 1..20 {
        let mut stem = Buf::<80>::new();
        let _ = stem.write_str(std::str::from_utf8(name.bytes()).unwrap_or("crash"));
        if n > 1 {
            let _ = write!(stem, " ({n})");
        }
        let _ = stem.write_str(".txt");
        let mut end = dir.len() + 1;
        for &b in stem.bytes() {
            path[end] = u16::from(b);
            end += 1;
        }
        path[end] = 0;
        // SAFETY: a terminated path; the handle is closed below.
        let h = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_READ,
                None,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        if let Ok(h) = h {
            file = Some(h);
            break;
        }
    }
    let Some(file) = file else { return };
    let put = |bytes: &[u8]| {
        // SAFETY: an open handle and a slice the call only reads.
        let _ = unsafe { WriteFile(file, Some(bytes), None, None) };
    };

    let parts = PARTS.try_lock().ok();
    let parts = parts.as_ref().and_then(|p| p.as_ref());
    if let Some(p) = parts {
        put(if is_driver(module) { &p.head_driver } else { &p.head_other });
        put(&p.header);
    } else {
        let mut b = Buf::<512>::new();
        fallback_head(&mut b);
        put(b.bytes());
    }
    let mut b = Buf::<512>::new();
    let _ = b.write_str("time: ");
    civil(&mut b, &local, ':');
    let _ = writeln!(
        b,
        " ({:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z)",
        utc.wYear, utc.wMonth, utc.wDay, utc.wHour, utc.wMinute, utc.wSecond, utc.wMilliseconds
    );
    let _ = writeln!(b, "kind: exception 0x{code:08X} in {module}+0x{offset:x}");
    put(b.bytes());
    match parts {
        Some(p) => put(&p.tail),
        None => put(b"mods: off\n"),
    }

    let mut b = Buf::<512>::new();
    // (no thread name: `std::thread::current` may allocate)
    // SAFETY: a plain read of this thread's id.
    let thread = unsafe { GetCurrentThreadId() };
    let _ = write!(b, "\n== error ==\nthread {thread}: exception 0x{code:08X}");
    if let Some(n) = code_name(code) {
        let _ = write!(b, " ({n})");
    }
    let _ = write!(b, " at {module}+0x{offset:x}");
    if code == ACCESS_VIOLATION && rec.NumberParameters >= 2 {
        let what = match rec.ExceptionInformation[0] {
            0 => "reading",
            1 => "writing",
            _ => "running",
        };
        let _ = write!(b, ", {what} 0x{:x}", rec.ExceptionInformation[1]);
    }
    let _ = b.write_str("\n");
    put(b.bytes());
    // SAFETY: the handle opened above, flushed and closed once.
    unsafe {
        let _ = FlushFileBuffers(file);
        let _ = CloseHandle(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crash::{Kind, Program, Report};

    #[test]
    fn an_address_gives_its_module() {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        // SAFETY: the loader's lookups of this program and of a DLL every process has.
        let (own, kernel, sleep) = unsafe {
            let kernel = GetModuleHandleW(windows::core::w!("kernel32.dll")).unwrap();
            let sleep = GetProcAddress(kernel, windows::core::s!("Sleep")).unwrap();
            (GetModuleHandleW(None).unwrap(), kernel, sleep)
        };
        let mut name = Buf::<128>::new();
        let here = an_address_gives_its_module as *const () as usize;
        assert_eq!(module_of(here, &mut name), Some(own.0 as usize));
        let exe = std::env::current_exe().unwrap();
        assert_eq!(std::str::from_utf8(name.bytes()).unwrap(), exe.file_name().unwrap().to_str().unwrap());
        let mut name = Buf::<128>::new();
        assert_eq!(module_of(sleep as usize, &mut name), Some(kernel.0 as usize));
        assert!(name.bytes().eq_ignore_ascii_case(b"kernel32.dll"));
        // (no module: the null page, the stack)
        let local = 0u8;
        for a in [0x10, &raw const local as usize] {
            assert_eq!(module_of(a, &mut Buf::new()), None);
        }
    }

    #[test]
    fn the_fallback_head_reads_as_a_report() {
        let mut b = Buf::<512>::new();
        fallback_head(&mut b);
        let text = format!("{}time: 2026-12-19 14:03:22 (2026-12-19T13:03:22.000Z)\nkind: ended\nmods: off\n", {
            String::from_utf8(b.bytes().to_vec()).unwrap()
        });
        let r = Report::parse(&text).expect("reads");
        assert_eq!((r.program, r.kind, r.at.as_str()), (Program::Game, Kind::Ended, "2026-12-19T13:03:22.000Z"));
        assert!(text.starts_with(mvs_ui::launcher::words::CRASH_HEAD));
    }
}
