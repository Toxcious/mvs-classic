//! (the port's own) A match recorded as it plays: the inputs of its recorded slots tick by tick (a local match's) or
//! its online session's confirmed line, written to the data folder's replays at its end or its leave, off the frame.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use mvs_protocol::match_wire::WireInput;
use mvs_protocol::weather::Weather;
use mvs_sim::InputState;
use mvs_sim::setup::MatchSetup;
use mvs_sim::world::World;

use super::file::{HASH_EVERY, Header, ReplayFile, ReplayKind, Stream, TickEvent};
use crate::app::MatchKind;

/// The newest replays kept in the folder (those marked kept are never removed, nor counted).
pub const KEEP: usize = 30;

/// The World's state hash as the file holds it.
pub fn hash(w: &World) -> u32 {
    mvs_net::session::wire_hash(mvs_sim::state::hash_of(w))
}

/// What kind of replay a match of `kind` makes, None for one never recorded: the Lab (its menu writes the World
/// between ticks), a tutorial (its widgets do), a trace's or a replay's playback.
pub fn kind_of(kind: &MatchKind, spectating: bool) -> Option<ReplayKind> {
    match kind {
        MatchKind::Default => Some(ReplayKind::Versus),
        MatchKind::Custom { .. } => Some(ReplayKind::Custom),
        MatchKind::LocalPlay => Some(ReplayKind::LocalPlay),
        MatchKind::Arcade => Some(ReplayKind::Arcade),
        MatchKind::Waves { .. } => Some(ReplayKind::Waves),
        MatchKind::Online { .. } => Some(if spectating { ReplayKind::Watch } else { ReplayKind::Online }),
        MatchKind::Replay { .. } | MatchKind::Lab { .. } | MatchKind::Tutorial | MatchKind::Playback { .. } => None,
    }
}

/// An online session's state hashes as the recorder keeps them: every HASH_EVERY ticks and the last one made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hashes {
    pub kept: Vec<(u32, u32)>,
    pub last: Option<(u32, u32)>,
}

impl Hashes {
    /// The session's state hash after `ticks` confirmed ticks (Session::on_checksum).
    pub fn note(&mut self, ticks: u32, value: u32) {
        if ticks.is_multiple_of(HASH_EVERY) {
            self.kept.push((ticks, value));
        }
        self.last = Some((ticks, value));
    }
}

/// A session's hashes, shared with its checksum hook.
pub type SharedHashes = Rc<RefCell<Hashes>>;

/// A session's confirmed line as its hooks record it (`record_line`).
#[derive(Clone, Debug)]
pub struct LineHooks {
    pub ruled: crate::online::net_match::Recorded,
    pub hashes: SharedHashes,
}

impl LineHooks {
    /// The line so far.
    pub fn line(&self) -> Line {
        Line { ruled: self.ruled.borrow().clone(), hashes: self.hashes.borrow().clone() }
    }
}

/// The session's confirmed line recorded (Session::on_ruled, Session::on_checksum, which it takes).
pub fn record_line(session: &mut mvs_net::session::Session, slots: usize) -> LineHooks {
    let ruled = crate::online::net_match::record_ruled(session, slots);
    let hashes = SharedHashes::default();
    let h = hashes.clone();
    session.on_checksum(Box::new(move |ticks, value, _| h.borrow_mut().note(ticks, value)));
    LineHooks { ruled, hashes }
}

/// An online match's confirmed line: by slot, by tick from 0, the inputs it ran, and its state hashes.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub ruled: Vec<Vec<WireInput>>,
    pub hashes: Hashes,
}

/// What a recording begins with besides its World.
#[derive(Clone, Debug)]
pub struct Begin {
    pub kind: ReplayKind,
    /// The set-up the World was made of, its seed, the stage key it loaded, its map and the weather picked.
    pub setup: MatchSetup,
    pub seed: i32,
    pub stage: String,
    pub map: Option<String>,
    pub weather: Weather,
    pub me: usize,
    pub names: Vec<String>,
    /// The store's compatibility id (`online::glue::compat_id`).
    pub content: String,
    /// The data folder.
    pub data: PathBuf,
}

/// A match being recorded.
#[derive(Debug)]
pub struct Recorder {
    header: Header,
    streams: Vec<Stream>,
    events: Vec<(u32, TickEvent)>,
    hashes: Vec<(u32, u32)>,
    /// The ticks stepped.
    ticks: u32,
    /// Why the recording is no replay (a write between ticks it cannot hold): nothing is written.
    spoiled: Option<String>,
    folder: PathBuf,
}

impl Recorder {
    /// The recording of the match `b` on `world`, whose `bots` are the slots' controllers (a bot's input is thought
    /// again on playback; an online match's slots are all recorded, from its line). None, with the reason said, when
    /// a replay cannot hold its set-up.
    pub fn new(b: Begin, world: &World, bots: &[bool]) -> Option<Recorder> {
        // (an earlier match's replay is no longer the one its results keep)
        forget_last();
        let Some((setup, arcade, waves)) = super::file::wire_of(&b.setup) else {
            eprintln!("mvs: replay: this match's set-up is not one a replay holds: not recorded");
            return None;
        };
        let header = Header {
            format: super::file::FORMAT,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_release::VERSION.to_owned(),
            content: b.content,
            setup,
            arcade,
            waves,
            spare_opponents: b.setup.spare_opponents,
            seed: b.seed,
            stage: b.stage,
            map: b.map,
            weather: b.weather,
            kind: b.kind,
            me: b.me,
            // (a mode's match has one input, the local player's)
            inputs: if world.setup.mode.is_some() { 1 } else { world.players.len() },
            humans: Vec::new(),
            names: b.names,
            date: crate::import::serve::iso_utc(std::time::SystemTime::now()),
            ticks: 0,
            ended: false,
            winners: Vec::new(),
        };
        match super::file::setup_of(&header) {
            Ok(s) if s == b.setup => {}
            _ => {
                eprintln!("mvs: replay: this match's set-up does not read back from a replay: not recorded");
                return None;
            }
        }
        let mut header = header;
        header.humans = if b.kind.online() {
            (0..header.inputs).collect()
        } else {
            (0..header.inputs).filter(|&i| !bots.get(i).copied().unwrap_or(false)).collect()
        };
        Some(Recorder {
            streams: vec![Stream::default(); header.humans.len()],
            header,
            events: Vec::new(),
            hashes: Vec::new(),
            ticks: 0,
            spoiled: None,
            folder: b.data.join(super::REPLAY_DIR),
        })
    }

    /// A local tick stepped with `inputs` (every slot's, a bot's thought), `world` after it.
    pub fn push(&mut self, inputs: &[InputState], world: &World) {
        if inputs.len() != self.header.inputs {
            self.spoil(format!("a tick of {} inputs in a match of {}", inputs.len(), self.header.inputs));
            return;
        }
        for (s, &i) in self.streams.iter_mut().zip(&self.header.humans) {
            s.push(&inputs[i]);
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(HASH_EVERY) {
            self.hashes.push((self.ticks, hash(world)));
        }
    }

    /// A write to the World before the next tick's step. An online match's is not on its confirmed line (the
    /// session neither hears nor rolls it back): its recording is no replay.
    pub fn event(&mut self, e: TickEvent) {
        if self.header.kind.online() {
            self.spoil("a write to the World outside the session's line".to_owned());
            return;
        }
        self.events.push((self.ticks, e));
    }

    /// The recording is no replay: nothing is written.
    pub fn spoil(&mut self, why: String) {
        self.spoiled.get_or_insert(why);
    }

    /// The replay of the match as `world` ends it; `line` an online match's confirmed line (its inputs and hashes
    /// are the replay's, the World's own predicted ticks are not). None when it is no replay.
    pub fn finish(mut self, world: &World, line: Option<Line>) -> Option<ReplayFile> {
        if self.header.kind.online() {
            let Some(line) = line else {
                self.spoil("no confirmed line".to_owned());
                return self.done(world);
            };
            let ticks = line.ruled.iter().map(Vec::len).min().unwrap_or(0);
            let Ok(ticks) = u32::try_from(ticks) else {
                self.spoil("a line too long".to_owned());
                return self.done(world);
            };
            for (s, &i) in self.streams.iter_mut().zip(&self.header.humans) {
                *s = Stream::default();
                for &w in line.ruled.get(i).map_or(&[][..], |l| &l[..ticks as usize]) {
                    s.push_wire(w);
                }
            }
            self.ticks = ticks;
            self.hashes = line.hashes.kept.into_iter().filter(|h| h.0 <= ticks).collect();
            if let Some(last) = line.hashes.last.filter(|l| l.0 <= ticks && self.hashes.last() != Some(l)) {
                self.hashes.push(last);
            }
        } else {
            // (the end's hash: the World as left, past the last tick's events)
            if self.events.last().is_some_and(|e| e.0 == self.ticks) {
                self.hashes.retain(|h| h.0 != self.ticks);
            }
            if self.hashes.last().is_none_or(|h| h.0 != self.ticks) {
                self.hashes.push((self.ticks, hash(world)));
            }
        }
        self.done(world)
    }

    fn done(self, world: &World) -> Option<ReplayFile> {
        if let Some(why) = self.spoiled {
            eprintln!("mvs: replay: not written ({why})");
            return None;
        }
        if self.ticks == 0 {
            return None;
        }
        let mut header = self.header;
        header.ticks = self.ticks;
        header.ended = world.flow.match_over;
        header.winners = winners(world);
        Some(ReplayFile { header, streams: self.streams, events: self.events, hashes: self.hashes })
    }

    /// The folder the replay goes to.
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

/// The slots of the winning team, once the match is over.
fn winners(w: &World) -> Vec<usize> {
    if !w.flow.match_over {
        return Vec::new();
    }
    let team = w.flow.winning_team;
    w.players.iter().enumerate().filter(|&(_, &f)| w.fighter(f).team.team == team).map(|(i, _)| i).collect()
}

/// The writes begun and not joined.
static WRITES: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Where a replay's write stands.
#[derive(Debug)]
enum Written {
    /// Being written; `keep` the kept mark it takes once it is.
    Writing {
        keep: bool,
    },
    Done(PathBuf),
    Failed,
}

/// The replay last begun writing, for the results screen's Keep Replay: its path once written.
#[derive(Clone, Debug)]
pub struct LastReplay(Arc<Mutex<Written>>);

impl LastReplay {
    fn new() -> LastReplay {
        LastReplay(Arc::new(Mutex::new(Written::Writing { keep: false })))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Written> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The write's end: the path written (the kept mark asked meanwhile put on it), or none.
    fn written(&self, path: Option<&Path>) {
        let mut s = self.state();
        *s = match (&*s, path) {
            (Written::Writing { keep }, Some(p)) => {
                if *keep && let Err(e) = super::file::set_kept(p, true) {
                    eprintln!("mvs: replay: {}: kept: {e}", p.display());
                }
                Written::Done(p.to_path_buf())
            }
            _ => Written::Failed,
        };
    }

    /// The replay marked kept, or not (once written, if it is being written). False: it was not written.
    pub fn keep(&self, on: bool) -> bool {
        let mut s = self.state();
        match &mut *s {
            Written::Writing { keep } => {
                *keep = on;
                true
            }
            Written::Done(p) => match super::file::set_kept(p, on) {
                Ok(()) => true,
                Err(e) => {
                    eprintln!("mvs: replay: {}: kept: {e}", p.display());
                    false
                }
            },
            Written::Failed => false,
        }
    }

    /// The file written (None: not yet, or not at all).
    pub fn path(&self) -> Option<PathBuf> {
        match &*self.state() {
            Written::Done(p) => Some(p.clone()),
            _ => None,
        }
    }
}

/// The replay last begun writing, until the results screen takes it or another match begins.
static LAST: Mutex<Option<LastReplay>> = Mutex::new(None);

/// The replay of the match just played (the results screen's), taken.
pub fn take_last() -> Option<LastReplay> {
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// No replay is the last one any more (a match begins, the menus open).
pub fn forget_last() {
    LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
}

/// The replay written to `folder` on a thread of its own, then the folder pruned to the newest [`KEEP`]; it is the
/// last replay ([`take_last`]) meanwhile.
pub fn write(file: ReplayFile, folder: PathBuf) {
    let last = LastReplay::new();
    *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(last.clone());
    let ticket = last.clone();
    let spawned =
        std::thread::Builder::new().name("replay-write".to_owned()).spawn(move || match write_now(&file, &folder) {
            Ok(path) => {
                eprintln!("mvs: replay: {}", path.display());
                ticket.written(Some(&path));
            }
            Err(e) => {
                eprintln!("mvs: replay: in {}: {e}", folder.display());
                ticket.written(None);
            }
        });
    match spawned {
        Ok(h) => WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(h),
        Err(e) => {
            eprintln!("mvs: replay: no thread to write it: {e}");
            last.written(None);
        }
    }
}

/// Waits for every replay being written (the program's end).
pub fn settle() {
    let writes = std::mem::take(&mut *WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for h in writes {
        let _ = h.join();
    }
}

/// The file's name: its date (`2026-11-27T10:00:00.000Z` as `2026-11-27_10-00-00`) and kind.
fn name_of(h: &Header) -> String {
    let date: String = h
        .date
        .chars()
        .take(19)
        .map(|c| match c {
            'T' => '_',
            ':' => '-',
            c => c,
        })
        .collect();
    let kind = serde_json::to_value(h.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    format!("{date}_{kind}")
}

/// The replay written to `folder` (a new name, the file whole or not at all), then the folder pruned.
pub fn write_now(file: &ReplayFile, folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let base = name_of(&file.header);
    let mut path = folder.join(format!("{base}.{}", super::file::EXT));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{base}-{n}.{}", super::file::EXT));
        n += 1;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, file.to_bytes())?;
    std::fs::rename(&part, &path)?;
    prune(folder, KEEP)?;
    Ok(path)
}

/// The replays in `folder`, oldest first (by name: its date).
pub fn list(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == super::file::EXT) && p.is_file())
        .collect();
    out.sort();
    Ok(out)
}

/// Removes the oldest replays not marked kept past the newest `keep` of them.
pub fn prune(folder: &Path, keep: usize) -> std::io::Result<()> {
    let free: Vec<PathBuf> = list(folder)?.into_iter().filter(|p| !super::file::is_kept(p)).collect();
    for p in &free[..free.len().saturating_sub(keep)] {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_keeps_the_newest_and_the_kept() {
        let dir = std::env::temp_dir().join(format!("mvs-replay-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..6 {
            std::fs::write(dir.join(format!("2026-11-2{i}_00-00-00_custom.mvsreplay")), b"x").unwrap();
        }
        std::fs::write(dir.join("other.txt"), b"x").unwrap();
        let oldest = dir.join("2026-11-20_00-00-00_custom.mvsreplay");
        super::super::file::set_kept(&oldest, true).unwrap();
        prune(&dir, 3).unwrap();
        let left: Vec<String> =
            list(&dir).unwrap().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(
            left,
            [
                "2026-11-20_00-00-00_custom.mvsreplay",
                "2026-11-23_00-00-00_custom.mvsreplay",
                "2026-11-24_00-00-00_custom.mvsreplay",
                "2026-11-25_00-00-00_custom.mvsreplay",
            ]
        );
        assert!(dir.join("other.txt").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_last_replay_is_kept_before_or_after_its_write() {
        let dir = std::env::temp_dir().join(format!("mvs-replay-last-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mvsreplay");
        std::fs::write(&a, b"x").unwrap();
        // (asked while it is written: the mark goes on once it is)
        let t = LastReplay::new();
        assert!(t.keep(true));
        assert!(!super::super::file::is_kept(&a));
        t.written(Some(&a));
        assert!(super::super::file::is_kept(&a));
        assert_eq!(t.path(), Some(a.clone()));
        assert!(t.keep(false));
        assert!(!super::super::file::is_kept(&a));
        // (a write that failed keeps nothing)
        let f = LastReplay::new();
        f.written(None);
        assert!(!f.keep(true));
        assert_eq!(f.path(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
