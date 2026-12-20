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
        0xC000_0135 => "a DLL was not found",
        0xC000_0142 => "a DLL failed to start",
        0xC000_0374 => "heap corruption",
        0xC000_0409 => "stopped at once (an abort)",
        0xE06D_7363 => "a C++ exception",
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
    let mut path = dir.join(&name);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).txt"));
        n += 1;
    }
    save(&path, r)?;
    keep(data);
    Ok(path)
}

/// `r` written over the report at `path` (the launcher's additions to the game's report).
pub fn save(path: &Path, r: &Report) -> std::io::Result<()> {
    std::fs::write(path, mask(&r.to_text()))
}

/// The report at `path` read; None when it cannot be read or does not read as a report.
pub fn read(path: &Path) -> Option<Report> {
    Report::parse(&std::fs::read_to_string(path).ok()?)
}

/// The reports in data folder `data`, the newest first (by the time each file was last written).
pub fn list(data: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder(data)) else { return Vec::new() };
    let mut all: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), p))
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    all.into_iter().map(|(_, p)| p).collect()
}

/// The newest report written at `since` or later.
pub fn newest_since(data: &Path, since: SystemTime) -> Option<PathBuf> {
    let p = list(data).into_iter().next()?;
    let at = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
    (at >= since).then_some(p)
}

/// The reports past the newest [`KEPT`] deleted.
fn keep(data: &Path) {
    for old in list(data).into_iter().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// `text` with the player's user folder written as `%USERPROFILE%` and IP addresses masked.
pub fn mask(text: &str) -> String {
    // Not filled in yet: the text as it is.
    text.to_owned()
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
            log_tail: vec!["mvs: one".into(), String::new(), "mvs: two".into()],
        }
    }

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        let r = sample();
        assert_eq!(Report::parse(&r.to_text()), Some(r.clone()));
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
    }

    #[test]
    fn a_file_name_has_no_colon() {
        let n = file_name("2026-12-19T13:03:22.000Z");
        assert!(n.ends_with(".txt") && !n.contains(':'), "{n}");
    }
}
