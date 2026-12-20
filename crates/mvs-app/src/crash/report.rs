//! A crash report: its fields, its text (what the player reads and copies) and that text read back, its file's name
//! and the folder's keeping rule.

use super::{KEPT, Program, Reason, folder};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One crash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub program: Program,
    /// `mvs_version::version_line()` of the program that crashed.
    pub version: String,
    /// When it crashed, UTC ISO 8601 (`crate::import::serve::iso_utc`).
    pub at: String,
    pub kind: Kind,
    /// The error: a panic's thread, message and place, a run error's text, an exception's address; empty when the
    /// launcher wrote the report from the exit code alone.
    pub error: String,
    /// The backtrace of a panic; empty when there is none.
    pub backtrace: String,
    /// The PC and the run, a line each: Windows, the GPU and its driver, the display, mods, online, the screen.
    pub context: Vec<String>,
    /// Mods were on.
    pub mods_on: bool,
    /// How the process ended; the launcher fills it in (None while the game writes).
    pub ended: Option<Ended>,
    /// The game went on after this report (a panic it survived, the process then ended cleanly): no crash to tell.
    pub went_on: bool,
    /// The last lines of the run's log ([`super::LOG_TAIL`] at most); the launcher fills them in.
    pub log_tail: Vec<String>,
}

/// What the crash was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A Rust panic.
    Panic,
    /// The run ended on an error; `store` when it is the store's (`mvs_app::Error::Store`).
    RunError { store: bool },
    /// The graphics device was lost.
    DeviceLost,
    /// An exception nothing handled: its NTSTATUS code and where, as a module's file name and an offset in it.
    Exception { code: u32, module: String, offset: u64 },
    /// Only the process's end is known (the launcher wrote the report from it).
    Ended,
}

/// How a process ended, when not cleanly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// An exit code (on Windows an NTSTATUS for an exception or a fast fail).
    Code(u32),
    /// A signal (Linux).
    Signal(i32),
}

impl Ended {
    /// How `status` ended; None for a clean exit.
    pub fn from_status(status: std::process::ExitStatus) -> Option<Ended> {
        if status.success() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(s) = status.signal() {
                return Some(Ended::Signal(s));
            }
        }
        // (an NTSTATUS reads as a negative i32)
        status.code().map(|c| Ended::Code(c as u32))
    }

    /// A crash, not a quit, a failed start or a kill: an exception or fast fail, a panic (101), a lost device (3)
    /// or a crash signal. Code 1 is a run error (which writes its own report) or a kill (Task Manager).
    pub fn is_crash(self) -> bool {
        match self {
            // (a kill through Process.Kill, Ctrl+C or the console closed: not crashes)
            Ended::Code(KILLED | CONSOLE_CLOSED) => false,
            Ended::Code(c) => c >= 0xC000_0000 || c == 0x8000_0003 || c == 0xE06D_7363 || c == 101 || c == 3,
            Ended::Signal(s) => matches!(s, 4 | 6 | 7 | 8 | 11),
        }
    }

    /// Its line in a report: `exit code 101 (a panic)`, `0xC0000005 (access violation)`, `signal 11 (segmentation
    /// fault)`.
    pub fn text(self) -> String {
        match self {
            Ended::Code(c) if c >= 0x8000_0000 => match code_name(c) {
                Some(n) => format!("0x{c:08X} ({n})"),
                None => format!("0x{c:08X}"),
            },
            Ended::Code(c) => match code_name(c) {
                Some(n) => format!("exit code {c} ({n})"),
                None => format!("exit code {c}"),
            },
            Ended::Signal(s) => match signal_name(s) {
                Some(n) => format!("signal {s} ({n})"),
                None => format!("signal {s}"),
            },
        }
    }

    /// [`Ended::text`] read back.
    pub fn parse(s: &str) -> Option<Ended> {
        let first = s.split(" (").next()?.trim();
        if let Some(hex) = first.strip_prefix("0x") {
            u32::from_str_radix(hex, 16).ok().map(Ended::Code)
        } else if let Some(n) = first.strip_prefix("exit code ") {
            n.parse().ok().map(Ended::Code)
        } else if let Some(n) = first.strip_prefix("signal ") {
            n.parse().ok().map(Ended::Signal)
        } else {
            None
        }
    }
}

/// The exit code of a process ended through `Process.Kill` (and by Task Manager on some systems).
const KILLED: u32 = 0xFFFF_FFFF;
/// STATUS_CONTROL_C_EXIT: Ctrl+C, or the console the process ran in closed.
const CONSOLE_CLOSED: u32 = 0xC000_013A;

/// The plain name of an exit code or an NTSTATUS the game can end with.
pub fn code_name(c: u32) -> Option<&'static str> {
    Some(match c {
        3 => "the graphics device was lost",
        101 => "a panic",
        0x8000_0003 => "breakpoint",
        0xC000_0005 => "access violation",
        0xC000_0017 => "out of memory",
        0xC000_001D => "illegal instruction",
        0xC000_0094 => "integer divide by zero",
        0xC000_00FD => "stack overflow",
        0xC000_012D => "out of virtual memory",
        0xC000_013A => "closed from its console",
        0xC000_0135 => "a DLL was not found",
        0xC000_0142 => "a DLL failed to start",
        0xC000_0374 => "heap corruption",
        0xC000_0409 => "stopped at once (an abort)",
        0xE06D_7363 => "a C++ exception",
        0xFFFF_FFFF => "killed",
        _ => return None,
    })
}

/// The plain name of a crash signal.
fn signal_name(s: i32) -> Option<&'static str> {
    Some(match s {
        4 => "illegal instruction",
        6 => "abort",
        7 => "bus error",
        8 => "arithmetic error",
        9 => "killed",
        11 => "segmentation fault",
        15 => "terminated",
        _ => return None,
    })
}

impl Kind {
    /// Its line in a report.
    fn text(&self) -> String {
        match self {
            Kind::Panic => "panic".into(),
            Kind::RunError { store: false } => "run error".into(),
            Kind::RunError { store: true } => "store error".into(),
            Kind::DeviceLost => "graphics device lost".into(),
            Kind::Exception { code, module, offset } => format!("exception 0x{code:08X} in {module}+0x{offset:x}"),
            Kind::Ended => "ended".into(),
        }
    }

    /// [`Kind::text`] read back.
    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "panic" => Kind::Panic,
            "run error" => Kind::RunError { store: false },
            "store error" => Kind::RunError { store: true },
            "graphics device lost" => Kind::DeviceLost,
            "ended" => Kind::Ended,
            _ => {
                let rest = s.strip_prefix("exception 0x")?;
                let (code, place) = rest.split_once(" in ")?;
                let (module, offset) = place.rsplit_once("+0x")?;
                Kind::Exception {
                    code: u32::from_str_radix(code, 16).ok()?,
                    module: module.to_owned(),
                    offset: u64::from_str_radix(offset, 16).ok()?,
                }
            }
        })
    }
}

/// The sections after the header, each under a line `== <name> ==`.
const CONTEXT: &str = "context";
const ERROR: &str = "error";
const BACKTRACE: &str = "backtrace";
const LOG: &str = "last log lines";

impl Report {
    /// Why it crashed, in the player's words' terms.
    pub fn reason(&self) -> Reason {
        super::reason::pick(self)
    }

    /// The report as the player reads it: the reason's sentence first, then a header of `key: value` lines, then the
    /// sections. LF line ends.
    pub fn to_text(&self) -> String {
        let mut t = format!("{} {}\n\n", mvs_ui::launcher::words::CRASH_HEAD, self.reason().text());
        let local = local_time(&self.at).unwrap_or_default();
        t += &format!("program: {}\n", self.program.name());
        t += &format!("version: {}\n", self.version);
        t += &format!("time: {local} ({})\n", self.at);
        t += &format!("kind: {}\n", self.kind.text());
        if let Some(e) = self.ended {
            t += &format!("ended: {}\n", e.text());
        }
        if self.went_on {
            t += "went on: yes\n";
        }
        t += &format!("mods: {}\n", if self.mods_on { "on" } else { "off" });
        let lines = |t: &mut String, name: &str, body: &str| {
            if !body.is_empty() {
                *t += &format!("\n== {name} ==\n{}\n", body.trim_end_matches('\n'));
            }
        };
        lines(&mut t, CONTEXT, &self.context.join("\n"));
        lines(&mut t, ERROR, &self.error);
        lines(&mut t, BACKTRACE, &self.backtrace);
        lines(&mut t, LOG, &self.log_tail.join("\n"));
        t
    }

    /// A report's text read back ([`Report::to_text`]); None when its header does not read.
    pub fn parse(text: &str) -> Option<Report> {
        let mut r = Report {
            program: Program::Game,
            version: String::new(),
            at: String::new(),
            kind: Kind::Ended,
            error: String::new(),
            backtrace: String::new(),
            context: Vec::new(),
            mods_on: false,
            ended: None,
            went_on: false,
            log_tail: Vec::new(),
        };
        let mut lines = text.lines().skip_while(|l| !l.is_empty()).skip(1).peekable();
        let (mut program, mut kind) = (false, false);
        while let Some(l) = lines.next_if(|l| !l.is_empty()) {
            let (key, value) = l.split_once(": ")?;
            match key {
                "program" => {
                    r.program = Program::from_name(value)?;
                    program = true;
                }
                "version" => r.version = value.to_owned(),
                "time" => r.at = value.rsplit_once(" (")?.1.strip_suffix(')')?.to_owned(),
                "kind" => {
                    r.kind = Kind::parse(value)?;
                    kind = true;
                }
                "ended" => r.ended = Some(Ended::parse(value)?),
                "went on" => r.went_on = value == "yes",
                "mods" => r.mods_on = value == "on",
                _ => {}
            }
        }
        if !(program && kind) {
            return None;
        }
        let mut section: Option<&str> = None;
        let mut body: Vec<&str> = Vec::new();
        let put = |name: Option<&str>, body: &mut Vec<&str>, r: &mut Report| {
            // (each section ends with the blank line before the next)
            while body.last().is_some_and(|l| l.is_empty()) {
                body.pop();
            }
            match name {
                Some(CONTEXT) => r.context = body.iter().map(|l| (*l).to_owned()).collect(),
                Some(ERROR) => r.error = body.join("\n"),
                Some(BACKTRACE) => r.backtrace = body.join("\n"),
                Some(LOG) => r.log_tail = body.iter().map(|l| (*l).to_owned()).collect(),
                _ => {}
            }
            body.clear();
        };
        for l in lines {
            if let Some(name) = l.strip_prefix("== ").and_then(|l| l.strip_suffix(" ==")) {
                put(section, &mut body, &mut r);
                section = Some(name);
            } else {
                body.push(l);
            }
        }
        put(section, &mut body, &mut r);
        Some(r)
    }
}

/// `at` (UTC ISO 8601) in this PC's local time, `2026-12-19 14:03:22`.
fn local_time(at: &str) -> Option<String> {
    let c = crate::replay::list::local_civil(at)?;
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", c.year, c.month, c.day, c.hour, c.minute, c.second))
}

/// The report file's name for a crash at `at`: its local time, `2026-12-19 14-03-22.txt` (Windows refuses a colon).
pub fn file_name(at: &str) -> String {
    let t = local_time(at).unwrap_or_else(|| at.get(0..19).unwrap_or("crash").replace('T', " "));
    format!("{}.txt", t.replace(':', "-"))
}

/// `r` written as a new report in data folder `data` (a name of its own, ` (2)` after the time when one is taken),
/// and the reports past [`KEPT`] deleted, the oldest first. The text goes through [`mask`].
pub fn write(data: &Path, r: &Report) -> std::io::Result<PathBuf> {
    let dir = folder(data);
    std::fs::create_dir_all(&dir)?;
    let name = file_name(&r.at);
    let stem = name.trim_end_matches(".txt");
    let text = mask(&r.to_text());
    let mut path = dir.join(&name);
    let mut n = 2;
    loop {
        // (created only when the name is free: another writer cannot take it between a look and the write)
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("{stem} ({n}).txt"));
                n += 1;
            }
            Err(e) => return Err(e),
        }
    }
    keep(&dir);
    Ok(path)
}

/// `r` written over the report at `path` (the launcher's additions to the game's report), and the reports past
/// [`KEPT`] deleted (a report the game's filter wrote counts from here).
pub fn save(path: &Path, r: &Report) -> std::io::Result<()> {
    std::fs::write(path, mask(&r.to_text()))?;
    if let Some(dir) = path.parent() {
        keep(dir);
    }
    Ok(())
}

/// The report at `path` read; None when it cannot be read or does not read as a report.
pub fn read(path: &Path) -> Option<Report> {
    Report::parse(&std::fs::read_to_string(path).ok()?)
}

/// The reports in data folder `data`, the newest first (by the time each file was last written).
pub fn list(data: &Path) -> Vec<PathBuf> {
    list_in(&folder(data))
}

/// The reports in the reports' folder `dir`, the newest first.
fn list_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut all: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), p))
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    all.into_iter().map(|(_, p)| p).collect()
}

/// The newest game report written at `since` or later that the game did not go on after (a launcher's report, or a
/// panic the game survived, is not it).
pub fn newest_since(data: &Path, since: SystemTime) -> Option<PathBuf> {
    for p in list(data) {
        let at = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
        if at < since {
            return None;
        }
        if read(&p).is_some_and(|r| r.program == Program::Game && !r.went_on) {
            return Some(p);
        }
    }
    None
}

/// The reports past the newest [`KEPT`] in folder `dir` deleted.
fn keep(dir: &Path) {
    for old in list_in(dir).into_iter().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// `text` with the player's user folder written as `%USERPROFILE%` and IP addresses masked.
pub fn mask(text: &str) -> String {
    let profile = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok();
    let short = profile.as_deref().and_then(short_path);
    let profiles: Vec<&str> = profile.iter().chain(short.iter()).map(String::as_str).collect();
    mask_with(text, &profiles)
}

/// The 8.3 short form of the folder `path` (`C:\Users\SAMUEL~1`), which Windows hands some programs in place of the
/// long one, when it differs from it.
#[cfg(windows)]
fn short_path(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let long: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: `long` is NUL-terminated and outlives the call; the buffer's length is passed with it.
    let n = unsafe { GetShortPathNameW(windows::core::PCWSTR(long.as_ptr()), Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let short = String::from_utf16(&buf[..n]).ok()?;
    (!short.eq_ignore_ascii_case(path)).then_some(short)
}

/// No short names off Windows.
#[cfg(not(windows))]
fn short_path(_: &str) -> Option<String> {
    None
}

/// [`mask`] with the user folder in each of its forms `profiles`: the folder in any case of its letters and with
/// either slash; an IPv4 address other than 127.0.0.1 as `x.x.x.x`; a bracketed IPv6 address other than `[::1]` as
/// `[x]`, and one written bare as `x::x`.
fn mask_with(text: &str, profiles: &[&str]) -> String {
    // (a folder too short to be a user's, `/` for root's HOME, is left alone)
    let profiles: Vec<Vec<char>> = profiles
        .iter()
        .map(|p| p.trim_end_matches(['/', '\\']).chars().collect::<Vec<char>>())
        .filter(|p| p.len() >= 3)
        .collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let rest = &chars[i..];
        if let Some(n) = profiles.iter().find_map(|p| profile_at(rest, p)) {
            out += "%USERPROFILE%";
            i += n;
        } else if let Some(n) = ipv4_at(&chars, i) {
            out += "x.x.x.x";
            i += n;
        } else if let Some(n) = ipv6_at(rest) {
            out += "[x]";
            i += n;
        } else if let Some(n) = bare_ipv6_at(&chars, i) {
            out += "x::x";
            i += n;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// The user folder `profile` at the start of `s`, ended there (not the start of a longer name): its length.
fn profile_at(s: &[char], profile: &[char]) -> Option<usize> {
    if profile.is_empty() {
        return None;
    }
    let slash = |c: char| c == '/' || c == '\\';
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let mut at = 0;
    for &b in profile {
        let a = *s.get(at)?;
        if slash(b) {
            if !slash(a) {
                return None;
            }
            at += 1;
            // (a path printed with `{:?}` doubles its backslashes)
            if a == '\\' && s.get(at) == Some(&'\\') {
                at += 1;
            }
        } else if same(a, b) {
            at += 1;
        } else {
            return None;
        }
    }
    let ends = s.get(at).is_none_or(|&c| !(c.is_alphanumeric() || c == '_' || c == '-'));
    ends.then_some(at)
}

/// An IPv4 address (other than 127.0.0.1) starting at `chars[i]`, not inside a longer run of digits and dots: its
/// length.
fn ipv4_at(chars: &[char], i: usize) -> Option<usize> {
    let part = |c: char| c.is_ascii_digit() || c == '.';
    if i > 0 && (part(chars[i - 1]) || chars[i - 1].is_alphanumeric()) {
        return None;
    }
    let mut end = i;
    let mut groups = 0;
    loop {
        let start = end;
        while end < chars.len() && chars[end].is_ascii_digit() && end - start < 4 {
            end += 1;
        }
        let digits: String = chars[start..end].iter().collect();
        if digits.is_empty() || digits.len() > 3 || digits.parse::<u32>().ok()? > 255 {
            return None;
        }
        groups += 1;
        if groups == 4 {
            break;
        }
        if chars.get(end) != Some(&'.') {
            return None;
        }
        end += 1;
    }
    // (a fifth group or more digits: a version or a longer number, not an address)
    let next_digit = |k: usize| chars.get(k).is_some_and(char::is_ascii_digit);
    if next_digit(end) || (chars.get(end) == Some(&'.') && next_digit(end + 1)) {
        return None;
    }
    let text: String = chars[i..end].iter().collect();
    (text != "127.0.0.1").then_some(end - i)
}

/// A bracketed IPv6 address (other than `[::1]`), its zone id (`%eth0`) included, at the start of `s`: its length.
fn ipv6_at(s: &[char]) -> Option<usize> {
    if s.first() != Some(&'[') {
        return None;
    }
    let close = s.iter().take(64).position(|&c| c == ']')?;
    let inner = &s[1..close];
    let (addr, zone) = match inner.iter().position(|&c| c == '%') {
        Some(p) => (&inner[..p], &inner[p + 1..]),
        None => (inner, &[][..]),
    };
    let fits = addr.iter().all(|&c| v6_part(c)) && zone.iter().all(|&c| c.is_ascii_alphanumeric());
    let colons = addr.iter().filter(|&&c| c == ':').count();
    let loopback = addr.iter().collect::<String>() == "::1";
    (fits && colons >= 2 && !loopback).then_some(close + 1)
}

/// A character an IPv6 address is written with (hex digits, colons, the dots of an IPv4 tail).
fn v6_part(c: char) -> bool {
    c.is_ascii_hexdigit() || c == ':' || c == '.'
}

/// An IPv6 address written without brackets (other than `::1`), its zone id included, starting at `chars[i]`: its
/// length. Only a whole word that has `::` or all eight groups, each part at most four hex digits or a dotted IPv4
/// tail: a time (`13:03:22`), a MAC address and a Rust path (`mvs_app::crash`) are left alone.
fn bare_ipv6_at(chars: &[char], i: usize) -> Option<usize> {
    // (`>` too: a backtrace's `<T as Add>::add` is a path)
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '%' | '>');
    if !v6_part(chars[i]) || (i > 0 && word(chars[i - 1])) {
        return None;
    }
    let mut end = i;
    while end < chars.len() && v6_part(chars[end]) {
        end += 1;
    }
    let addr: String = chars[i..end].iter().collect();
    let addr = addr.trim_end_matches('.');
    end = i + addr.chars().count();
    let colons = addr.matches(':').count();
    let parts: Vec<&str> = addr.split(':').collect();
    let last = parts.len() - 1;
    let part_fits = |(k, p): (usize, &&str)| {
        (p.len() <= 4 && p.chars().all(|c| c.is_ascii_hexdigit()))
            || (k == last
                && p.split('.').count() == 4
                && p.split('.').all(|d| !d.is_empty() && d.len() <= 3 && d.chars().all(|c| c.is_ascii_digit())))
    };
    let fits = colons >= 2
        && ((addr.matches("::").count() == 1 && !addr.contains(":::")) || colons == 7)
        && addr.chars().any(|c| c.is_ascii_hexdigit())
        && parts.iter().enumerate().all(part_fits)
        && addr != "::1";
    if !fits {
        return None;
    }
    // (a zone id: `%` and a name or number)
    if chars.get(end) == Some(&'%') {
        let zone = chars[end + 1..].iter().take_while(|c| c.is_ascii_alphanumeric()).count();
        if zone > 0 {
            end += 1 + zone;
        }
    }
    let ends = chars.get(end).is_none_or(|&c| !(c.is_alphanumeric() || c == '_'));
    ends.then_some(end - i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        Report {
            program: Program::Game,
            version: "mvs 0.3.1".into(),
            at: "2026-12-19T13:03:22.000Z".into(),
            kind: Kind::Exception { code: 0xC000_0005, module: "nvwgf2umx.dll".into(), offset: 0x1a_2b3c },
            error: "thread main: access violation at nvwgf2umx.dll+0x1a2b3c".into(),
            backtrace: String::new(),
            context: vec!["windows: 10.0.26300".into(), "screen: match".into()],
            mods_on: true,
            ended: Some(Ended::Code(0xC000_0005)),
            went_on: false,
            log_tail: vec!["mvs: one".into(), String::new(), "mvs: two".into()],
        }
    }

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        let r = sample();
        assert_eq!(Report::parse(&r.to_text()), Some(r.clone()));
        let on = Report { went_on: true, ..r.clone() };
        assert!(on.to_text().contains("\nwent on: yes\n"));
        assert_eq!(Report::parse(&on.to_text()), Some(on));
        let bare = Report { ended: None, context: Vec::new(), log_tail: Vec::new(), kind: Kind::Panic, ..r };
        assert_eq!(Report::parse(&bare.to_text()), Some(bare));
    }

    #[test]
    fn an_end_reads_back_and_says_whether_it_is_a_crash() {
        for e in
            [Ended::Code(101), Ended::Code(1), Ended::Code(0xC000_0409), Ended::Code(0xC123_4567), Ended::Signal(11)]
        {
            assert_eq!(Ended::parse(&e.text()), Some(e));
        }
        assert!(Ended::Code(0xC000_00FD).is_crash());
        assert!(Ended::Code(101).is_crash());
        assert!(!Ended::Code(1).is_crash());
        assert!(!Ended::Signal(9).is_crash());
        // a kill and a Ctrl+C or a closed console are not crashes, and read back by name
        for c in [0xFFFF_FFFF, 0xC000_013A] {
            assert!(!Ended::Code(c).is_crash());
            assert_eq!(Ended::parse(&Ended::Code(c).text()), Some(Ended::Code(c)));
        }
        assert_eq!(Ended::Code(0xFFFF_FFFF).text(), "0xFFFFFFFF (killed)");
        assert_eq!(Ended::Code(0xC000_013A).text(), "0xC000013A (closed from its console)");
    }

    #[test]
    fn the_user_folder_is_masked_in_any_case_and_with_either_slash() {
        let p = &[r"C:\Users\Sam"][..];
        let t = r"at c:\users\SAM\mvs\data and C:/Users/Sam/x.txt, C:\Users\Sam. C:\Users\Samuel\y";
        assert_eq!(
            mask_with(t, p),
            r"at %USERPROFILE%\mvs\data and %USERPROFILE%/x.txt, %USERPROFILE%. C:\Users\Samuel\y"
        );
        // (a path printed with `{:?}` has its backslashes doubled)
        assert_eq!(mask_with(r"at C:\\Users\\Sam\\x and C:\\users\\sam", p), r"at %USERPROFILE%\\x and %USERPROFILE%");
        assert_eq!(mask_with(r"C:\\Users\\Samuel\\y", p), r"C:\\Users\\Samuel\\y");
        assert_eq!(mask_with("/home/al/.local", &["/home/al/"]), "%USERPROFILE%/.local");
        assert_eq!(mask_with("/home", &["/"]), "/home");
        // (the folder's 8.3 short name, as Windows hands it to some programs)
        let both = &[r"C:\Users\Samuel Jones", r"C:\Users\SAMUEL~1"][..];
        assert_eq!(
            mask_with(r"temp C:\Users\SAMUEL~1\AppData\Local\Temp, home C:\Users\Samuel Jones\mvs", both),
            r"temp %USERPROFILE%\AppData\Local\Temp, home %USERPROFILE%\mvs"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_short_name_of_a_folder_is_found() {
        let Ok(profile) = std::env::var("USERPROFILE") else { return };
        // (a short name exists only on a volume that makes them, and differs only for a long or spaced name)
        if let Some(short) = short_path(&profile) {
            assert!(short.contains('~'), "{short}");
        }
        assert_eq!(short_path(r"C:\no such folder of mvs"), None);
    }

    #[test]
    fn addresses_are_masked_but_the_loopback() {
        let t = "relay 51.83.1.20:7777, lan 192.168.0.12, local 127.0.0.1:9000, driver 32.0.15.6094, v 1.2.3.4.5";
        assert_eq!(
            mask_with(t, &[]),
            "relay x.x.x.x:7777, lan x.x.x.x, local 127.0.0.1:9000, driver 32.0.15.6094, v 1.2.3.4.5"
        );
        let t = "peer [2a01:4f8:c0c:1::1]:7777, me [::1]:80, list [1, 2], [fe80::1%12], [fe80::1%eth0]";
        assert_eq!(mask_with(t, &[]), "peer [x]:7777, me [::1]:80, list [1, 2], [x], [x]");
        let t = "peer 2a01:4f8:c0c:1::1, fe80::1%eth0 up, me ::1, mapped ::ffff:10.0.0.1. \
                 full 2001:db8:0:0:1:0:0:1; at 13:03:22.000Z, mac aa:bb:cc:dd:ee:ff, in mvs_app::crash::report, <T>::add";
        assert_eq!(
            mask_with(t, &[]),
            "peer x::x, x::x up, me ::1, mapped x::x. \
             full x::x; at 13:03:22.000Z, mac aa:bb:cc:dd:ee:ff, in mvs_app::crash::report, <T>::add"
        );
    }

    #[test]
    fn a_file_name_has_no_colon() {
        let n = file_name("2026-12-19T13:03:22.000Z");
        assert!(n.ends_with(".txt") && !n.contains(':'), "{n}");
    }
}
