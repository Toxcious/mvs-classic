//! (the port's own) The replays folder as the Replays screen lists it: each file's header read alone, newest first;
//! and what the screen asks (a replay deleted, the folder opened in the file manager).

use std::path::{Path, PathBuf};

use mvs_ui::menu::replays::{ReplayCmd, ReplayMode, ReplayResult, ReplayRow, ReplaysState};

use super::file::{EXT, Header, ReplayKind, kept_mark, read_header};

/// Read the directory and probe package availability on a loader thread. A delete
/// supersedes an unfinished listing, so a stale result cannot put the row back.
#[derive(Debug, Default)]
pub(crate) struct Pending(Option<mvs_load::Ticket<Vec<ReplayRow>>>);

impl Pending {
    pub(crate) fn serve(&mut self, state: &mut ReplaysState, data: &Path, wait: bool) {
        self.serve_with(state, data, wait, |folder, file| {
            let shown = match file {
                Some(f) => crate::launcher::setup_os::show_in_folder(f),
                None => crate::launcher::setup_os::open_folder(folder),
            };
            if let Err(e) = shown {
                eprintln!("mvs: replay: open {}: {e}", folder.display());
            }
        });
    }

    fn serve_with(
        &mut self,
        state: &mut ReplaysState,
        data: &Path,
        wait: bool,
        open: impl FnMut(&Path, Option<&Path>),
    ) {
        if !state.cmds.is_empty() && commands(state, data, open) {
            state.wanted = true;
            self.0 = None;
        }
        if state.wanted && self.0.is_none() {
            let folder = data.join(super::REPLAY_DIR);
            if super::record::Publishing::in_folder(&folder) {
                return;
            }
            let data = data.to_owned();
            self.0 = Some(mvs_load::spawn(move || entries_in(&folder, &data)));
        }
        if self.0.as_mut().is_some_and(|job| wait || job.is_ready())
            && let Some(job) = self.0.take()
        {
            let rows = job.wait().unwrap_or_else(|e| {
                eprintln!("mvs: replay list: {e}");
                state.watch_error = Some(mvs_ui::menu::custom_text::REPLAY_UNREADABLE.to_owned());
                Vec::new()
            });
            state.set_rows(rows);
        }
    }
}

fn commands(state: &mut ReplaysState, data: &Path, mut open: impl FnMut(&Path, Option<&Path>)) -> bool {
    let folder = data.join(super::REPLAY_DIR);
    let mut moved = false;
    for c in std::mem::take(&mut state.cmds) {
        match c {
            ReplayCmd::Delete { path } => {
                if let Err(e) = delete(Path::new(&path)) {
                    eprintln!("mvs: replay: {path}: delete: {e}");
                }
                moved = true;
            }
            ReplayCmd::OpenFolder { select } => {
                if let Err(e) = std::fs::create_dir_all(&folder) {
                    eprintln!("mvs: replay: {}: {e}", folder.display());
                }
                let file = select.as_deref().map(Path::new).filter(|f| f.is_file());
                open(&folder, file);
            }
        }
    }
    moved
}

/// The replays of `folder` as the screen's rows, newest first (by the header's date, then by name); a file whose
/// header does not read is a row of its own, greyed, its date from its name. None in a folder that is not there.
pub fn entries(folder: &Path) -> Vec<ReplayRow> {
    entries_in(folder, &mvs_settings::data_dir(None))
}

fn entries_in(folder: &Path, data: &Path) -> Vec<ReplayRow> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let paths: Vec<PathBuf> = dir
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == EXT) && p.is_file())
        .collect();
    let mut checked = super::deps::Availability::default();
    let mut rows: Vec<(String, ReplayRow)> = paths
        .into_iter()
        .map(|p| match read_header(&p) {
            Ok(h) => (h.date.clone(), row_in(&p, &h, data, &mut checked)),
            Err(e) => {
                eprintln!("mvs: replay: {}: {e}", p.display());
                let date = date_of_name(&p);
                (date.clone(), unread_row(&p, date))
            }
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.path.cmp(&a.1.path)));
    rows.into_iter().map(|(_, r)| r).collect()
}

/// A header's row.
pub fn row_of(path: &Path, h: &Header) -> ReplayRow {
    row_in(path, h, &mvs_settings::data_dir(None), &mut super::deps::Availability::default())
}

fn row_in(path: &Path, h: &Header, data: &Path, checked: &mut super::deps::Availability) -> ReplayRow {
    let map_gone = super::stage::retired(h);
    let mod_problem = checked.available(h, data).err();
    ReplayRow {
        path: path.to_string_lossy().into_owned(),
        date: local_date(&h.date),
        map: h.map.clone(),
        fighters: h.setup.players.iter().map(|p| p.character.clone().unwrap_or_default()).collect(),
        fighter_names: h
            .dependencies
            .fighters
            .iter()
            .take(h.inputs)
            .filter(|f| f.valid())
            .map(|f| (f.id.clone(), f.name.clone()))
            .collect(),
        mode: Some(mode_of(h.kind)),
        team_style: h.setup.team_style,
        ticks: h.ticks,
        result: result_of(h),
        winners: if h.ended { h.winners.clone() } else { Vec::new() },
        teams: teams_of(h),
        playable: !map_gone && mod_problem.is_none(),
        mod_problem,
        map_gone,
        version: h.version.clone(),
    }
}

/// The row of a file whose header does not read: greyed, its date `date` (the file name's, UTC).
fn unread_row(path: &Path, date: String) -> ReplayRow {
    ReplayRow {
        path: path.to_string_lossy().into_owned(),
        date: local_date(&date),
        map: None,
        fighters: Vec::new(),
        fighter_names: Vec::new(),
        mode: None,
        team_style: 0,
        ticks: 0,
        result: ReplayResult::Unknown,
        winners: Vec::new(),
        teams: Vec::new(),
        playable: false,
        mod_problem: None,
        map_gone: false,
        version: String::new(),
    }
}

/// Each slot's team as the match had it: the set-up's, else the slot's turn among the style's teams
/// (`mvs_sim::setup::player_team`).
fn teams_of(h: &Header) -> Vec<u32> {
    let players = &h.setup.players;
    let count = h.setup.team_count().max(1);
    players.iter().enumerate().map(|(i, p)| p.team.unwrap_or(u32::try_from(i).unwrap_or(0) % count)).collect()
}

fn mode_of(k: ReplayKind) -> ReplayMode {
    match k {
        ReplayKind::Versus => ReplayMode::Versus,
        ReplayKind::Custom => ReplayMode::Custom,
        ReplayKind::LocalPlay => ReplayMode::LocalPlay,
        ReplayKind::Online => ReplayMode::Online,
        ReplayKind::Watch => ReplayMode::Watch,
    }
}

/// How the match ended for the player who recorded it (a watched match: its first winner's name).
fn result_of(h: &Header) -> ReplayResult {
    if !h.ended {
        return ReplayResult::Unfinished;
    }
    let Some(&first) = h.winners.first() else { return ReplayResult::Draw };
    if h.kind == ReplayKind::Watch {
        return ReplayResult::Watched { winner: h.names.get(first).cloned().unwrap_or_default() };
    }
    if h.winners.contains(&h.me) { ReplayResult::Won } else { ReplayResult::Lost }
}

/// A file name's date (`2026-11-27_10-00-00_custom`) as the header's (`2026-11-27T10:00:00.000Z`); empty when the
/// name holds none.
fn date_of_name(path: &Path) -> String {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let b = name.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r).is_some_and(|s| s.iter().all(u8::is_ascii_digit));
    let shaped = b.len() >= 19
        && digits(0..4)
        && digits(5..7)
        && digits(8..10)
        && digits(11..13)
        && digits(14..16)
        && digits(17..19);
    if !shaped {
        return String::new();
    }
    format!("{}T{}:{}:{}.000Z", &name[0..10], &name[11..13], &name[14..16], &name[17..19])
}

/// A date and time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Civil {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// The header's UTC date (`2026-11-27T10:00:00.000Z`) read.
fn parse_iso(s: &str) -> Option<Civil> {
    let n = |r: std::ops::Range<usize>| s.get(r).and_then(|t| t.parse::<u16>().ok());
    let c = Civil {
        year: n(0..4)?,
        month: n(5..7)?,
        day: n(8..10)?,
        hour: n(11..13)?,
        minute: n(14..16)?,
        second: n(17..19)?,
    };
    let ok = (1..=12).contains(&c.month) && (1..=31).contains(&c.day) && c.hour < 24 && c.minute < 60 && c.second < 61;
    ok.then_some(c)
}

/// A UTC date (`2026-11-27T10:00:00.000Z`) in this machine's local time; the UTC time when the zone cannot be read.
pub(crate) fn local_civil(iso: &str) -> Option<Civil> {
    let utc = parse_iso(iso)?;
    Some(to_local(utc).unwrap_or(utc))
}

/// A date as the list shows it.
fn date_text(c: Civil) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}", c.year, c.month, c.day, c.hour, c.minute)
}

/// The header's UTC date in this machine's local time, as the list shows it; the UTC time when the zone cannot be
/// read, the text as it is when it does not read.
fn local_date(iso: &str) -> String {
    local_civil(iso).map_or_else(|| iso.to_owned(), date_text)
}

/// Windows: the zone's time of a UTC time, by the rules of that date (SystemTimeToTzSpecificLocalTime).
#[cfg(windows)]
fn to_local(c: Civil) -> Option<Civil> {
    use windows::Win32::Foundation::SYSTEMTIME;
    let utc = SYSTEMTIME {
        wYear: c.year,
        wMonth: c.month,
        wDay: c.day,
        wHour: c.hour,
        wMinute: c.minute,
        wSecond: c.second,
        ..SYSTEMTIME::default()
    };
    let mut local = SYSTEMTIME::default();
    // SAFETY: the call reads the first SYSTEMTIME and writes only the second, both live for it; no zone is passed (the
    // machine's own).
    unsafe { windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local) }
        .ok()?;
    Some(Civil {
        year: local.wYear,
        month: local.wMonth,
        day: local.wDay,
        hour: local.wHour,
        minute: local.wMinute,
        second: local.wSecond,
    })
}

/// Elsewhere: the zone's time of a UTC time by `localtime_r` (the zone `TZ` names, else `/etc/localtime`).
#[cfg(not(windows))]
fn to_local(c: Civil) -> Option<Civil> {
    // (days from civil: H. Hinnant's algorithm)
    let (y, m) = (i64::from(c.year) - i64::from(c.month <= 2), i64::from(c.month));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(c.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + i64::from(c.hour) * 3600 + i64::from(c.minute) * 60 + i64::from(c.second);
    let t = libc::time_t::try_from(secs).ok()?;
    // SAFETY: localtime_r reads the time_t and writes only the tm it is given, both live for the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&raw const t, &raw mut tm).is_null()).then_some(tm)
    }?;
    let f = |v: libc::c_int| u16::try_from(v).ok();
    Some(Civil {
        year: f(tm.tm_year + 1900)?,
        month: f(tm.tm_mon + 1)?,
        day: f(tm.tm_mday)?,
        hour: f(tm.tm_hour)?,
        minute: f(tm.tm_min)?,
        second: f(tm.tm_sec)?,
    })
}

/// Delete the replay and its old kept mark. Only Windows sends them to the Recycle Bin.
pub fn delete(path: &Path) -> std::io::Result<()> {
    delete_with(path, recycle)
}

/// The replay at `path` and an earlier version's kept mark (when there is one) handed to `remove`.
pub fn delete_with(path: &Path, mut remove: impl FnMut(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    remove(path)?;
    let mark = kept_mark(path);
    if mark.is_file() {
        remove(&mark)?;
    }
    Ok(())
}

/// Windows: the file to the Recycle Bin (SHFileOperationW, FO_DELETE with FOF_ALLOWUNDO), with no dialog.
#[cfg(windows)]
fn recycle(path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    // (the call wants a whole path, its list ended by two nulls)
    let full = std::path::absolute(path)?;
    let mut from: Vec<u16> = full.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        fFlags: u16::try_from(flags.0).expect("the delete's flags fit a u16"),
        ..SHFILEOPSTRUCTW::default()
    };
    // SAFETY: the struct and the name list it points to live for the call; no window and no progress title.
    let r = unsafe { SHFileOperationW(&raw mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(std::io::Error::other(format!("the Recycle Bin refused it ({r:#x})")));
    }
    Ok(())
}

/// The confirmation warns about permanent deletion on platforms without a trash handler.
#[cfg(not(windows))]
fn recycle(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::setup::{MatchPlayerWire, MatchSetupWire};

    fn serve_with(state: &mut ReplaysState, data: &Path, open: impl FnMut(&Path, Option<&Path>)) {
        Pending::default().serve_with(state, data, true, open);
    }

    fn header(date: &str, kind: ReplayKind) -> Header {
        let player = |c: &str, team: u32| MatchPlayerWire {
            character: Some(c.to_owned()),
            team: Some(team),
            ..MatchPlayerWire::default()
        };
        Header {
            format: super::super::file::BASE_FORMAT,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_version::VERSION.to_owned(),
            content: "c0".to_owned(),
            setup: MatchSetupWire {
                team_style: 0,
                players: vec![player("shaggy", 0), player("batman", 1)],
                ..MatchSetupWire::default()
            },
            spare_opponents: false,
            seed: 1,
            stage: "m006".to_owned(),
            map: Some("Map_Test".to_owned()),
            stage_package: None,
            dependencies: Default::default(),
            weather: mvs_protocol::weather::Weather::DEFAULT,
            kind,
            me: 0,
            inputs: 2,
            humans: vec![0],
            names: vec!["a".into(), "b".into()],
            date: date.to_owned(),
            ticks: 3725,
            ended: true,
            winners: vec![0],
        }
    }

    /// A replay file of `h` in `dir`: its header line alone (all the list reads).
    fn put(dir: &Path, name: &str, h: &Header) -> PathBuf {
        let path = dir.join(name);
        let mut line = serde_json::to_vec(h).unwrap();
        line.push(b'\n');
        std::fs::write(&path, line).unwrap();
        path
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mvs-replay-list-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_header_reads_as_its_row() {
        let dir = scratch("row");
        let p = put(&dir, "x.mvsreplay", &header("2026-11-27T10:00:00.000Z", ReplayKind::Custom));
        let rows = entries(&dir);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.path, p.to_string_lossy());
        assert_eq!(r.map.as_deref(), Some("Map_Test"));
        assert_eq!(r.fighters, ["shaggy", "batman"]);
        assert_eq!(r.mode, Some(ReplayMode::Custom));
        assert_eq!(r.ticks, 3725);
        assert_eq!(r.result, ReplayResult::Won);
        assert!(r.playable);
        // (local time: the shape alone, the zone is the machine's)
        assert_eq!(r.date.len(), 16, "{}", r.date);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_list_is_newest_first() {
        let dir = scratch("sort");
        put(&dir, "a.mvsreplay", &header("2026-11-25T10:00:00.000Z", ReplayKind::Versus));
        put(&dir, "b.mvsreplay", &header("2026-11-27T09:00:00.000Z", ReplayKind::Versus));
        put(&dir, "c.mvsreplay", &header("2026-11-26T23:59:59.000Z", ReplayKind::Versus));
        // (a header that does not read: its name's date)
        std::fs::write(dir.join("2026-11-26_12-00-00_versus.mvsreplay"), b"not a replay\n").unwrap();
        std::fs::write(dir.join("other.txt"), b"x").unwrap();
        let names: Vec<String> = entries(&dir)
            .iter()
            .map(|r| Path::new(&r.path).file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["b.mvsreplay", "c.mvsreplay", "2026-11-26_12-00-00_versus.mvsreplay", "a.mvsreplay"]);
        let unread = &entries(&dir)[2];
        assert_eq!(unread.result, ReplayResult::Unknown);
        assert!(!unread.playable);
        assert_eq!(unread.date.len(), 16, "{}", unread.date);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_rows_teams_are_the_setups_else_the_slots_turn() {
        let mut h = header("2026-11-27T10:00:00.000Z", ReplayKind::Versus);
        let p = Path::new("x.mvsreplay");
        assert_eq!(row_of(p, &h).teams, [0, 1]);
        // (a 2v2 of four with no teams set: the slots' turns; a Free For All of five: a team each)
        let one = MatchPlayerWire { team: None, ..h.setup.players[0].clone() };
        h.setup.team_style = mvs_protocol::setup::TWO_VS_TWO;
        h.setup.players = vec![one.clone(); 4];
        assert_eq!(row_of(p, &h).teams, [0, 1, 0, 1]);
        h.setup.team_style = mvs_protocol::setup::FREE_FOR_ALL;
        h.setup.players = vec![one; 5];
        assert_eq!(row_of(p, &h).teams, [0, 1, 2, 3, 4]);
    }

    /// Every replay that reads plays, whatever version made it, and its row names that version.
    #[test]
    fn another_versions_replay_plays_with_its_version() {
        let mut h = header("2026-11-27T10:00:00.000Z", ReplayKind::Versus);
        h.version = "0.0.0".into();
        h.protocol += 1;
        h.content = "other".into();
        let r = row_of(Path::new("x.mvsreplay"), &h);
        assert!(r.playable);
        assert_eq!(r.version, "0.0.0");
    }

    #[test]
    fn a_result_is_the_recorders() {
        let mut h = header("2026-11-27T10:00:00.000Z", ReplayKind::Versus);
        let p = Path::new("x.mvsreplay");
        h.winners = vec![1];
        assert_eq!(row_of(p, &h).result, ReplayResult::Lost);
        h.winners.clear();
        assert_eq!(row_of(p, &h).result, ReplayResult::Draw);
        h.ended = false;
        assert_eq!(row_of(p, &h).result, ReplayResult::Unfinished);
        h.ended = true;
        h.kind = ReplayKind::Watch;
        h.winners = vec![1];
        assert_eq!(row_of(p, &h).result, ReplayResult::Watched { winner: "b".into() });
    }

    #[test]
    fn opening_during_publication_waits_for_the_replay_only() {
        let data = scratch("writing");
        let folder = data.join(super::super::REPLAY_DIR);
        let writing = super::super::record::Publishing::begin(folder.clone());
        let mut s = ReplaysState { wanted: true, ..Default::default() };
        serve_with(&mut s, &data, |_, _| {});
        assert!(s.wanted, "a read before the rename would miss the replay");
        let file = super::super::file::ReplayFile {
            header: header("2026-11-27T10:00:00.000Z", ReplayKind::Custom),
            streams: vec![Default::default()],
            events: vec![],
            hashes: vec![],
        };
        let path = writing.publish(&file).unwrap();
        // An optional stage copy may still be running.
        serve_with(&mut s, &data, |_, _| {});
        assert!(!s.wanted);
        assert_eq!(s.rows.len(), 1);
        assert_eq!(s.rows[0].path, path.to_string_lossy());
        let failed = super::super::record::Publishing::begin(folder.clone());
        drop(failed);
        s.wanted = true;
        serve_with(&mut s, &data, |_, _| {});
        assert!(!s.wanted, "a failed worker cannot leave the list waiting");
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn open_folder_and_delete_go_through_the_list() {
        let dir = scratch("keep");
        let data = dir.join("data");
        let folder = data.join(super::super::REPLAY_DIR);
        // (the folder opened before any replay: made first)
        let mut s = ReplaysState::default();
        s.cmds.push(ReplayCmd::OpenFolder { select: None });
        let mut opened = Vec::new();
        serve_with(&mut s, &data, |f, file| opened.push((f.to_path_buf(), file.map(Path::to_path_buf))));
        assert_eq!(opened, [(folder.clone(), None)]);
        assert!(folder.is_dir());
        assert!(s.cmds.is_empty());
        let p = put(&folder, "x.mvsreplay", &header("2026-11-27T10:00:00.000Z", ReplayKind::Versus));
        // (an earlier version's kept mark: not a row of its own)
        std::fs::write(kept_mark(&p), b"").unwrap();
        s.wanted = true;
        serve_with(&mut s, &data, |_, _| {});
        assert_eq!(s.rows.len(), 1);
        // (a replay picked: shown selected; one gone since: the folder alone)
        let gone = folder.join("gone.mvsreplay");
        for select in [&p, &gone] {
            s.cmds.push(ReplayCmd::OpenFolder { select: Some(select.to_string_lossy().into_owned()) });
        }
        let mut opened = Vec::new();
        serve_with(&mut s, &data, |f, file| opened.push((f.to_path_buf(), file.map(Path::to_path_buf))));
        assert_eq!(opened, [(folder.clone(), Some(p.clone())), (folder.clone(), None)]);
        let v = s.version;
        // (the delete: through a remover of the test's, not the machine's Recycle Bin)
        let mut gone = Vec::new();
        delete_with(&p, |q| {
            gone.push(q.to_path_buf());
            std::fs::remove_file(q)
        })
        .unwrap();
        assert_eq!(gone, [p.clone(), kept_mark(&p)]);
        assert!(!p.exists() && !kept_mark(&p).exists());
        s.wanted = true;
        Pending::default().serve(&mut s, &data, true);
        assert!(s.rows.is_empty());
        assert_eq!(s.version, v + 1);
        // (a replay with no mark: the file alone)
        let q = put(&folder, "y.mvsreplay", &header("2026-11-27T10:00:00.000Z", ReplayKind::Versus));
        let mut n = 0;
        delete_with(&q, |r| {
            n += 1;
            std::fs::remove_file(r)
        })
        .unwrap();
        assert_eq!(n, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dates_read_and_show() {
        let c = parse_iso("2026-11-27T10:05:09.000Z").unwrap();
        assert_eq!(date_text(c), "2026-11-27 10:05");
        assert_eq!(parse_iso("2026-13-27T10:05:09.000Z"), None);
        assert_eq!(parse_iso("junk"), None);
        assert_eq!(local_date("junk"), "junk");
        assert_eq!(date_of_name(Path::new("2026-11-27_10-00-00_custom.mvsreplay")), "2026-11-27T10:00:00.000Z");
        assert_eq!(date_of_name(Path::new("x.mvsreplay")), "");
    }
}
