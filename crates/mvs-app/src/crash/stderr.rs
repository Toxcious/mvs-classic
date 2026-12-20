//! The game's stderr when it is a file (the launcher's run log, a terminal's `2> file`): a pipe put in its place and
//! copied to the file by a thread of the game's own, which drops what the file does not take. std's `eprintln!` panics
//! on a failed write ("failed printing to stderr"), so a full data drive or a pulled removable one would close the
//! game; a write to the pipe does not fail while the thread reads it. A console, a pipe or no stderr at all is left
//! as it is.
//!
//! What is still in the pipe when the process ends is lost: the panic hook, the exception filter and the end of
//! `main` wait for it to drain first ([`drain`], at most [`DRAIN_MOST`]). A fast fail (an abort, a failed
//! allocation) runs none of them: it loses what the thread had not copied yet, at most the pipe's buffer (64 KB), in
//! practice the line or two printed in the last moment.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The longest [`drain`] waits for the copy thread.
pub const DRAIN_MOST: Duration = Duration::from_millis(200);

/// What the copy thread is doing, read by [`drain`] without a lock.
#[derive(Debug, Default)]
pub struct Flow {
    /// It holds bytes it read and has not written (or dropped) yet.
    busy: AtomicBool,
    /// The chunks it has copied or dropped.
    chunks: AtomicU64,
}

/// The copy thread's flow; [`drain`] reads it.
static FLOW: Flow = Flow { busy: AtomicBool::new(false), chunks: AtomicU64::new(0) };
/// The pipe's read end, for its count of waiting bytes: a raw handle or fd, 0 while there is none.
static READ_END: AtomicU64 = AtomicU64::new(0);

/// Puts the pipe in stderr's place when stderr is a file (the module's note). Called once, first thing in the game's
/// run; a set-up that fails keeps the file as stderr and says so on it.
pub fn take_over() {
    match os::take_over() {
        Ok(_) => {}
        Err(e) => eprintln!("mvs: stderr stays the log file, writes to it may close the game: {e}"),
    }
}

/// Waits, at most [`DRAIN_MOST`], until the copy thread has written all that is in the pipe; no wait when there is
/// no pipe. Allocates nothing and takes no lock: the exception filter calls it.
pub fn drain() {
    let read = READ_END.load(Ordering::Acquire);
    if read == 0 {
        return;
    }
    let until = Instant::now() + DRAIN_MOST;
    // (drained: nothing waiting and the thread idle, seen twice with the chunk count unchanged, since the thread may
    // be between its read and its `busy` mark at the first look)
    let idle = || os::waiting(read) == Some(0) && !os::in_hand() && !FLOW.busy.load(Ordering::Acquire);
    while Instant::now() < until {
        let seen = FLOW.chunks.load(Ordering::Acquire);
        if idle() {
            std::thread::sleep(Duration::from_millis(2));
            if idle() && FLOW.chunks.load(Ordering::Acquire) == seen {
                return;
            }
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Copies `from` to `to` until `from` ends (its writers closed) or fails: a write that fails drops that chunk and the
/// reads go on, so the pipe never fills; once a write works again, a line says how much was lost first.
pub fn copy(mut from: impl Read, mut to: impl Write, flow: &Flow) {
    let mut buf = vec![0u8; 8 * 1024];
    let mut lost: u64 = 0;
    let mut why = String::new();
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        flow.busy.store(true, Ordering::Release);
        if lost > 0 {
            let note = format!("mvs: {lost} bytes of this log were lost: {why}\n");
            if to.write_all(note.as_bytes()).is_ok() {
                lost = 0;
            }
        }
        if lost > 0 {
            lost += n as u64;
        } else if let Err(e) = to.write_all(&buf[..n]).and_then(|()| to.flush()) {
            why = e.to_string();
            lost = n as u64;
        }
        flow.chunks.fetch_add(1, Ordering::Release);
        flow.busy.store(false, Ordering::Release);
    }
}

/// [`copy`], then `back` however it ended (the pipe closed, a read that failed, a panic): with no thread reading
/// it, the pipe would fill and every `eprintln!` after would wait for good, so stderr is given back to the file.
pub fn serve(from: impl Read, mut to: impl Write, flow: &Flow, back: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| copy(from, &mut to, flow)));
    back();
}

/// The copy thread started on the pipe's read end `from`, writing to the old stderr `to`.
fn start(from: impl Read + Send + 'static, to: impl Write + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("stderr copy".into())
        .spawn(move || serve(from, to, &FLOW, os::give_back))
        .map(drop)
}

#[cfg(windows)]
mod os {
    use std::fs::File;
    use std::mem::ManuallyDrop;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::sync::atomic::Ordering;

    use std::sync::atomic::AtomicU64;

    use windows::Win32::Foundation::{
        CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE,
        FILE_TYPE_DISK, GetFileType, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile,
    };
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, SetStdHandle};
    use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::core::PCWSTR;

    /// The pipe's buffer.
    const BUFFER: u32 = 64 * 1024;
    /// The old stderr's handle, given back when the copy thread ends (`give_back`); 0 before the set-up.
    static OLD: AtomicU64 = AtomicU64::new(0);
    /// The reads' manual-reset event: set from a read's end until the next read starts, so a set event is bytes in
    /// the thread's hands that `PeekNamedPipe` no longer counts (a write goes straight into a pending read).
    static EVENT: AtomicU64 = AtomicU64::new(0);

    /// The old stderr, a file handle the process holds for its life: the copy thread writes to it and never closes it
    /// (the C runtime's own stderr may still write to it).
    struct Old(ManuallyDrop<File>);

    impl std::io::Write for Old {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.write(b)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }

    /// The pipe's read end, opened for overlapped reads: a synchronous handle runs one call at a time, so
    /// `PeekNamedPipe` would wait behind the thread's pending read until the next write. Raw values: a handle is not
    /// `Send`.
    struct Reader {
        pipe: isize,
        event: isize,
    }

    impl std::io::Read for Reader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            // (a zero-length write ends a read with 0 bytes: not the pipe's end, which is ERROR_BROKEN_PIPE)
            loop {
                match self.read_once(buf)? {
                    Some(0) => {}
                    Some(n) => return Ok(n),
                    None => return Ok(0),
                }
            }
        }
    }

    impl Reader {
        /// One overlapped read: Some(bytes), None at the pipe's end.
        fn read_once(&mut self, buf: &mut [u8]) -> std::io::Result<Option<usize>> {
            let pipe = HANDLE(self.pipe as RawHandle);
            let mut ov = OVERLAPPED { hEvent: HANDLE(self.event as RawHandle), ..Default::default() };
            let len = buf.len().min(BUFFER as usize);
            let broken = |e: &windows::core::Error| e.code() == ERROR_BROKEN_PIPE.to_hresult();
            // SAFETY: the read end and its event, open for the thread's life; `buf` and `ov` outlive the read, which
            // is waited on below before either goes.
            match unsafe { ReadFile(pipe, Some(&mut buf[..len]), None, Some(&raw mut ov)) } {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) if broken(&e) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
            let mut n = 0u32;
            // SAFETY: waits for the read started above on the same handle and OVERLAPPED.
            match unsafe { GetOverlappedResult(pipe, &raw const ov, &raw mut n, true) } {
                Ok(()) => Ok(Some(n as usize)),
                Err(e) if broken(&e) => Ok(None),
                Err(e) => Err(e.into()),
            }
        }
    }

    /// A named pipe of this process's (std's anonymous pipe is synchronous: `Reader`), its write end set as stderr.
    /// std's stderr looks the handle up at each write (`GetStdHandle` in its `sys/stdio/windows.rs` `write`), so
    /// setting it is enough. Ok(false): stderr is no file.
    pub fn take_over() -> std::io::Result<bool> {
        // SAFETY: reads this process's standard handle.
        let Ok(old) = (unsafe { GetStdHandle(STD_ERROR_HANDLE) }) else { return Ok(false) };
        // SAFETY: asks the type of a handle that is open (a standard handle that is not invalid or null).
        if old.is_invalid() || old.0.is_null() || unsafe { GetFileType(old) } != FILE_TYPE_DISK {
            return Ok(false);
        }
        let name: Vec<u16> = format!(r"\\.\pipe\mvs-stderr-{}", std::process::id()).encode_utf16().chain([0]).collect();
        let open = PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: a terminated name; the handle lives for the process's life (the thread's reads).
        let server = unsafe { CreateNamedPipeW(PCWSTR(name.as_ptr()), open, mode, 1, 0, BUFFER, 0, None) };
        if server.is_invalid() {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: an unnamed manual-reset event for the reads.
        let event = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
            Ok(e) => e,
            Err(e) => {
                // SAFETY: the pipe made above, used by nothing else.
                let _ = unsafe { CloseHandle(server) };
                return Err(e.into());
            }
        };
        // (the client's open connects the pipe: no ConnectNamedPipe needed)
        // SAFETY: the pipe's terminated name; a plain synchronous write end, as std's stderr writes it.
        let client = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        };
        let client = match client {
            Ok(c) => c,
            Err(e) => {
                // SAFETY: the handles made above, used by nothing else.
                unsafe {
                    let _ = CloseHandle(server);
                    let _ = CloseHandle(event);
                }
                return Err(e.into());
            }
        };
        // SAFETY: the standard handle is open for the process's life; the File is never dropped (Old).
        let file = Old(ManuallyDrop::new(unsafe { File::from_raw_handle(old.0 as RawHandle) }));
        let reader = Reader { pipe: server.0 as isize, event: event.0 as isize };
        OLD.store(old.0 as u64, Ordering::Release);
        EVENT.store(event.0 as u64, Ordering::Release);
        if let Err(e) = super::start(reader, file) {
            // SAFETY: as above; the thread never started.
            unsafe {
                let _ = CloseHandle(client);
                let _ = CloseHandle(server);
                let _ = CloseHandle(event);
            }
            return Err(e);
        }
        super::READ_END.store(server.0 as u64, Ordering::Release);
        // SAFETY: the pipe's write end, left open for the process's life as its standard handle.
        if let Err(e) = unsafe { SetStdHandle(STD_ERROR_HANDLE, client) } {
            super::READ_END.store(0, Ordering::Release);
            // (the thread's read ends on the closed pipe and it stops; the old stderr stays open)
            // SAFETY: the write end made above, used by nothing else.
            let _ = unsafe { CloseHandle(client) };
            return Err(e.into());
        }
        Ok(true)
    }

    /// The copy thread ended: the old stderr set again, the pipe no longer drained.
    pub fn give_back() {
        super::READ_END.store(0, Ordering::Release);
        let old = OLD.load(Ordering::Acquire);
        if old != 0 {
            // SAFETY: the old stderr, open for the process's life (Old never closes it).
            let _ = unsafe { SetStdHandle(STD_ERROR_HANDLE, HANDLE(old as RawHandle)) };
        }
    }

    /// The thread holds bytes of a read that ended (its event set) and may not have written them yet.
    pub fn in_hand() -> bool {
        let event = EVENT.load(Ordering::Acquire);
        // SAFETY: the reads' event, open for the process's life; a wait of no time only reads its state.
        event != 0 && unsafe { WaitForSingleObject(HANDLE(event as RawHandle), 0) } == WAIT_OBJECT_0
    }

    /// The bytes waiting in the pipe whose read end is `read`; None when it cannot be asked.
    pub fn waiting(read: u64) -> Option<u32> {
        let mut n = 0u32;
        // SAFETY: the read end, open for the process's life; only the count is written. An overlapped handle: the
        // call does not wait behind the thread's read.
        unsafe { PeekNamedPipe(HANDLE(read as RawHandle), None, 0, None, Some(&raw mut n), None) }.ok()?;
        Some(n)
    }
}

#[cfg(not(windows))]
mod os {
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::sync::atomic::{AtomicI32, Ordering};

    /// The copy of the old fd 2 the thread writes to, put back on fd 2 when it ends (`give_back`); -1 before.
    static OLD: AtomicI32 = AtomicI32::new(-1);

    /// fd 2 duplicated for the thread, the pipe's write end put on fd 2. Ok(false): stderr is no file.
    pub fn take_over() -> std::io::Result<bool> {
        // SAFETY: a stat of fd 2 into a struct of its own.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::fstat(libc::STDERR_FILENO, &raw mut st) } != 0 || st.st_mode & libc::S_IFMT != libc::S_IFREG {
            return Ok(false);
        }
        let (r, w) = std::io::pipe()?;
        let read = r.as_raw_fd();
        // SAFETY: a copy of fd 2, closed on exec so the game's children do not hold the log.
        let old = unsafe { libc::fcntl(libc::STDERR_FILENO, libc::F_DUPFD_CLOEXEC, 3) };
        if old < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the copy is this File's alone.
        let file = unsafe { File::from_raw_fd(old) };
        OLD.store(old, Ordering::Release);
        super::start(r, file)?;
        super::READ_END.store(u64::try_from(read).unwrap_or(0), Ordering::Release);
        // SAFETY: puts the write end on fd 2 (the copy there is inherited by children); `w` closes its own fd after.
        if unsafe { libc::dup2(w.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
            super::READ_END.store(0, Ordering::Release);
            return Err(std::io::Error::last_os_error());
        }
        Ok(true)
    }

    /// The copy thread ended: the old file put back on fd 2 (before the thread's File closes its copy), the pipe no
    /// longer drained.
    pub fn give_back() {
        super::READ_END.store(0, Ordering::Release);
        let old = OLD.load(Ordering::Acquire);
        if old >= 0 {
            // SAFETY: the copy of the old fd 2, still open (the thread's File closes it after this).
            let _ = unsafe { libc::dup2(old, libc::STDERR_FILENO) };
        }
    }

    /// The thread holds no bytes the drain cannot see: a read takes them from the pipe's count only when it returns,
    /// which `busy` covers.
    pub fn in_hand() -> bool {
        false
    }

    /// The bytes waiting in the pipe whose read end is `read`; None when it cannot be asked.
    pub fn waiting(read: u64) -> Option<u32> {
        let fd = i32::try_from(read).ok()?;
        let mut n: libc::c_int = 0;
        // SAFETY: the read end, open for the process's life; only the count is written.
        (unsafe { libc::ioctl(fd, libc::FIONREAD, &raw mut n) } == 0).then(|| u32::try_from(n).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that hands out its chunks one read at a time.
    struct Chunks(Vec<&'static [u8]>);

    impl Read for Chunks {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            let c = self.0.remove(0);
            b[..c.len()].copy_from_slice(c);
            Ok(c.len())
        }
    }

    /// A file whose first `fails` writes fail, as a full drive's.
    struct Full {
        fails: usize,
        got: Vec<u8>,
    }

    impl Write for Full {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if b.is_empty() {
                return Ok(0);
            }
            if self.fails > 0 {
                self.fails -= 1;
                return Err(std::io::Error::other("disk full"));
            }
            self.got.extend_from_slice(b);
            Ok(b.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_write_drops_its_chunk_and_the_reads_go_on() {
        let from = Chunks(vec![b"one\n", b"two\n", b"three\n", b"four\n"]);
        let flow = Flow::default();
        let mut to = Full { fails: 2, got: Vec::new() };
        copy(from, &mut to, &flow);
        // (the first two chunks lost, then a line of how much, then the rest)
        let text = String::from_utf8(to.got).unwrap();
        assert_eq!(text, "mvs: 8 bytes of this log were lost: disk full\nthree\nfour\n");
        assert_eq!(flow.chunks.load(Ordering::Relaxed), 4);
        assert!(!flow.busy.load(Ordering::Relaxed));
    }

    #[test]
    fn a_file_that_never_takes_a_write_still_has_every_chunk_read() {
        let from = Chunks(vec![b"a\n"; 100]);
        let flow = Flow::default();
        copy(from, Full { fails: usize::MAX, got: Vec::new() }, &flow);
        assert_eq!(flow.chunks.load(Ordering::Relaxed), 100);
    }

    /// A pipe read end that fails, as a thread's read that cannot go on.
    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("read failed"))
        }
    }

    /// A pipe read end whose read panics.
    struct Panics;

    impl Read for Panics {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("a read that panics (a test)")
        }
    }

    #[test]
    fn stderr_is_given_back_however_the_copy_ends() {
        let flow = Flow::default();
        let back = AtomicU64::new(0);
        let give_back = || {
            back.fetch_add(1, Ordering::Relaxed);
        };
        serve(Chunks(vec![b"last\n"]), Vec::new(), &flow, give_back);
        serve(Broken, Vec::new(), &flow, give_back);
        serve(Panics, Vec::new(), &flow, give_back);
        assert_eq!(back.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn a_pipe_is_drained_by_the_thread() {
        let (r, mut w) = std::io::pipe().unwrap();
        let flow: &'static Flow = Box::leak(Box::default());
        let (tx, rx) = std::sync::mpsc::channel();
        struct Send(std::sync::mpsc::Sender<Vec<u8>>);
        impl Write for Send {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                let _ = self.0.send(b.to_vec());
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let t = std::thread::spawn(move || copy(r, Send(tx), flow));
        // (more than a pipe's buffer: the writer would block if the thread stopped reading)
        let line = [b'x'; 1000];
        for _ in 0..200 {
            w.write_all(&line).unwrap();
        }
        drop(w);
        t.join().unwrap();
        assert_eq!(rx.try_iter().map(|c| c.len()).sum::<usize>(), 200_000);
    }
}
