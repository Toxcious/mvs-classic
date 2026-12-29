//! (the port's own) A match recorded as it plays: the inputs of its recorded slots tick by tick (a local match's) or
//! its online session's confirmed line, written to the data folder's replays at its end or its leave, off the frame.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::thread::JoinHandle;

use mvs_protocol::match_wire::WireInput;
use mvs_protocol::weather::Weather;
use mvs_sim::InputState;
use mvs_sim::setup::MatchSetup;
use mvs_sim::world::World;

use super::file::{HASH_EVERY, Header, ReplayFile, ReplayKind, Stream, TickEvent};
use crate::app::MatchKind;

/// The World's state hash as the file holds it.
pub fn hash(w: &World) -> u32 {
    mvs_net::session::wire_hash(mvs_sim::state::hash_of(w))
}

/// What kind of replay a match of `kind` makes, None for one never recorded: the solo modes (an arcade round, a
/// Waves run, a Gauntlet run), the Lab, a tutorial, a trace's or a replay's playback.
pub fn kind_of(kind: &MatchKind, spectating: bool, own_layout: bool) -> Option<ReplayKind> {
    // A developer layout has no approved package identity to replay.
    if own_layout {
        return None;
    }
    match kind {
        MatchKind::Default => Some(ReplayKind::Versus),
        MatchKind::Custom { .. } => Some(ReplayKind::Custom),
        MatchKind::LocalPlay => Some(ReplayKind::LocalPlay),
        MatchKind::Online { .. } => Some(if spectating { ReplayKind::Watch } else { ReplayKind::Online }),
        MatchKind::Arcade
        | MatchKind::Waves { .. }
        | MatchKind::Gauntlet
        | MatchKind::Replay { .. }
        | MatchKind::Lab { .. }
        | MatchKind::Tutorial
        | MatchKind::Playback { .. } => None,
    }
}

#[test]
fn a_preview_layout_never_writes_a_replay() {
    for (kind, spectator, expected) in [
        (MatchKind::Default, false, ReplayKind::Versus),
        (MatchKind::LocalPlay, false, ReplayKind::LocalPlay),
        (MatchKind::Online { net: None }, false, ReplayKind::Online),
        (MatchKind::Online { net: None }, true, ReplayKind::Watch),
    ] {
        assert_eq!(kind_of(&kind, spectator, true), None);
        assert_eq!(kind_of(&kind, spectator, false), Some(expected));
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
    /// An unavailable dependency can still be replayed from the live match's kept Worlds.
    persist: bool,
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
    /// The recording of the match `b` on `world`: every slot's input (a bot's as it thought it; an online match's
    /// from its line). None, with the reason said, when a replay cannot hold its set-up.
    pub fn new(b: Begin, world: &World) -> Option<Recorder> {
        Self::for_match(
            b,
            world,
            #[cfg(feature = "custom-fighters")]
            None,
        )
    }

    pub(crate) fn for_match(
        b: Begin,
        world: &World,
        #[cfg(feature = "custom-fighters")] plan: Option<&crate::packages::Plan>,
    ) -> Option<Recorder> {
        let Some(setup) = super::file::wire_of(&b.setup) else {
            eprintln!("mvs: replay: this match's set-up is not one a replay holds: not recorded");
            return None;
        };
        let stage_package = b.map.as_deref().and_then(super::stage::StageRevision::active);
        let captured = super::deps::Dependencies::capture(
            &b,
            world,
            #[cfg(feature = "custom-fighters")]
            plan,
        );
        let (dependencies, problem) = match captured {
            Ok(deps) => (deps, None),
            Err(reason) => (Default::default(), Some(reason)),
        };
        let header = Header {
            format: if !dependencies.is_empty() {
                super::file::FORMAT
            } else if stage_package.is_some() {
                super::file::STAGE_FORMAT
            } else {
                super::file::BASE_FORMAT
            },
            dependencies,
            stage_package,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_version::VERSION.to_owned(),
            content: b.content,
            setup,
            spare_opponents: b.setup.spare_opponents,
            seed: b.seed,
            stage: b.stage,
            map: b.map,
            weather: b.weather,
            kind: b.kind,
            me: b.me,
            inputs: world.players.len(),
            humans: Vec::new(),
            names: b.names,
            date: crate::import::serve::iso_utc(std::time::SystemTime::now()),
            ticks: 0,
            ended: false,
            winners: Vec::new(),
        };
        let problem = problem
            .or_else(|| super::deps::validate(&header).err())
            .or_else(|| super::stage::check(&header, false, Some(&b.data)).err());
        if let Some(why) = &problem {
            eprintln!("mvs: replay: highlights only ({why})");
        }
        match super::file::setup_of(&header) {
            Ok(s) if s == b.setup && header.slots_valid() => {}
            _ => {
                eprintln!("mvs: replay: this match's set-up does not read back from a replay: not recorded");
                return None;
            }
        }
        let mut header = header;
        header.humans = (0..header.inputs).collect();
        Some(Recorder {
            persist: problem.is_none(),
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
    pub fn finish(self, world: &World, line: Option<Line>) -> Option<ReplayFile> {
        if !self.persist {
            return None;
        }
        self.finish_for_highlights(world, line)
    }

    /// Highlights start from a kept World. They can still use the input stream
    /// when a recording could not identify a mod to restore at tick zero.
    pub(crate) fn finish_for_highlights(mut self, world: &World, line: Option<Line>) -> Option<ReplayFile> {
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
        if self.ticks == 0 || world.script_failed() {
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

    pub(crate) fn persists(&self) -> bool {
        self.persist
    }

    /// The ticks recorded so far.
    pub fn ticks(&self) -> u32 {
        self.ticks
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

/// Replay files and their local snapshots finish before this process closes.
pub(crate) fn join_on_exit(handle: JoinHandle<()>) {
    WRITES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(handle);
}

/// The browser can open on the frame after a match. Keep its directory read
/// pending through the file rename, without waiting for any large mod copies.
static PUBLISHING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub(super) struct Publishing(PathBuf);

impl Publishing {
    pub(super) fn begin(folder: PathBuf) -> Self {
        PUBLISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(folder.clone());
        Self(folder)
    }

    pub(super) fn in_folder(folder: &Path) -> bool {
        PUBLISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|p| p == folder)
    }

    pub(super) fn publish(self, file: &ReplayFile) -> std::io::Result<PathBuf> {
        write_now(file, &self.0)
    }
}

impl Drop for Publishing {
    fn drop(&mut self) {
        // Also runs when spawning the writer fails.
        let mut pending = PUBLISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(i) = pending.iter().position(|p| p == &self.0) {
            pending.swap_remove(i);
        }
    }
}

/// The replay written to `folder` on a thread of its own. Every replay stays: the player clears the folder.
pub fn write(file: ReplayFile, folder: PathBuf) {
    let stage = file.header.map.as_deref().and_then(mvs_stage::package::find).and_then(|p| p.resident());
    let writing = Publishing::begin(folder.clone());
    let spawned = std::thread::Builder::new().name("replay-write".to_owned()).spawn(move || {
        match writing.publish(&file) {
            Ok(path) => eprintln!("mvs: replay: {}", path.display()),
            Err(e) => {
                eprintln!("mvs: replay: in {}: {e}", folder.display());
                return;
            }
        }
        if let Some(data) = folder.parent()
            && let Err(e) = super::stage::remember(data, &file.header, stage.as_deref())
        {
            eprintln!("mvs: replay: stage copy unavailable ({e})");
        }
    });
    match spawned {
        Ok(h) => join_on_exit(h),
        Err(e) => eprintln!("mvs: replay: no thread to write it: {e}"),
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
            '0'..='9' => c,
            ':' | '-' => '-',
            _ => '_',
        })
        .collect();
    let kind = serde_json::to_value(h.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    format!("{date}_{kind}")
}

/// The replay written to `folder` (a new name, the file whole or not at all).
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
    Ok(path)
}
