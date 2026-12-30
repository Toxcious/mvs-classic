//! (the port's own) The `.mvsreplay` file: one JSON header line (the build it plays on, the match's set-up, seed and
//! stage, who played it, its date, length and result), then the inputs: per recorded input a run-length stream of the
//! wire's form of `InputState`, the tick events, and a state hash every HASH_EVERY ticks and at the end.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use mvs_protocol::match_wire::{INPUT_BYTES, WireInput};
use mvs_protocol::setup::{InputPrefsWire, MatchPlayerWire, MatchRulesWire, MatchSetupWire, WheelWire};
use mvs_protocol::weather::Weather;
use mvs_sim::InputState;
use mvs_sim::setup::{InputPrefs, MatchSetup, TeamStyle};
use serde::{Deserialize, Serialize};

/// Recordings without external dependencies still use the original format.
pub const BASE_FORMAT: u32 = 2;
/// A downloaded stage needs a reader that checks its revisions before playback.
pub const STAGE_FORMAT: u32 = 3;
/// A selected package fighter or rule needs its own revision and setup checks.
pub const FORMAT: u32 = 4;
/// The file's extension.
pub const EXT: &str = "mvsreplay";
/// Ticks between two state hashes (10 s of the match).
pub const HASH_EVERY: u32 = 600;
/// What follows the header line: the inputs' part starts with it and ends with END.
const MAGIC: &[u8; 4] = b"MVSR";
const END: &[u8; 4] = b"END!";
/// The longest header line read (a match of eight players' set-up is a few KB).
const HEADER_MAX: u64 = 1 << 20;

/// What kind of match a replay is of (the menu's mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplayKind {
    /// The command line's match, or an online lobby's match played on this game alone.
    Versus,
    Custom,
    LocalPlay,
    /// An online match this game played in.
    Online,
    /// An online match this game watched.
    Watch,
}

impl ReplayKind {
    /// The match ran on an online session's confirmed line: its bots thought as the session's do.
    pub fn online(self) -> bool {
        matches!(self, ReplayKind::Online | ReplayKind::Watch)
    }
}

/// The header line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub format: u32,
    /// The game it was made on: the wire's PROTOCOL and the game's version (said, not checked), and the match code
    /// and data's id (`online::glue::replay_id`; an earlier version's file holds its `compat_id`). A replay plays on
    /// any version; under another id it may play differently from the recording.
    pub protocol: u32,
    pub version: String,
    pub content: String,
    /// The match: its set-up as the World was made of it, what the wire's form has not, the World's seed, the stage
    /// key the World loaded, the map (a custom map's layout is the map's) and the weather it was shown with.
    pub setup: MatchSetupWire,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spare_opponents: bool,
    pub seed: i32,
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<String>,
    /// External stages need a verified local copy. Included maps retain their historical aliases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_package: Option<super::stage::StageRevision>,
    /// Just the selected fighters and active rules, independent of other library switches.
    #[serde(default, skip_serializing_if = "super::deps::Dependencies::is_empty")]
    pub dependencies: super::deps::Dependencies,
    /// (an earlier version's single pick reads as its time and sky, so its replay still lists, greyed)
    #[serde(default, deserialize_with = "mvs_protocol::weather::old_or_new")]
    pub weather: Weather,
    pub kind: ReplayKind,
    /// The player who recorded it (a watcher's: the player count).
    pub me: usize,
    /// The length of each tick's input list (the players) and the indexes of it recorded:
    /// every one (a bot's input as it thought it, so a later version's bots do not change the match); an earlier
    /// version's file holds the humans' alone, its bots' inputs thought again on playback.
    pub inputs: usize,
    pub humans: Vec<usize>,
    /// Each player's shown name ('' none).
    pub names: Vec<String>,
    /// When it was played (UTC, ISO 8601), its length in ticks, whether it reached its end and the winners' slots.
    pub date: String,
    pub ticks: u32,
    pub ended: bool,
    pub winners: Vec<usize>,
}

impl Header {
    /// A replay can omit old bot streams. It cannot change the number of input slots or
    /// index a player or team outside the available slots.
    pub(super) fn slots_valid(&self) -> bool {
        let capacity = mvs_sim::setup::MAX_PLAYERS;
        (1..=capacity).contains(&self.inputs)
            && self.setup.physics.valid()
            && self.inputs == self.setup.players.len()
            && self.me <= self.inputs
            && self.humans.len() <= self.inputs
            && self.humans.iter().enumerate().all(|(i, slot)| *slot < self.inputs && !self.humans[..i].contains(slot))
            && self.setup.players.iter().all(|p| p.team.is_none_or(|t| (t as usize) < capacity))
    }
}

/// A run of ticks with one input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub ticks: u32,
    pub input: WireInput,
}

/// A recorded input's stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    pub runs: Vec<Run>,
}

impl Stream {
    /// One more tick of `input`.
    pub fn push(&mut self, input: &InputState) {
        self.push_wire(mvs_net::codec::encode(input));
    }

    /// One more tick of `input` in the wire's form.
    pub fn push_wire(&mut self, input: WireInput) {
        match self.runs.last_mut() {
            Some(r) if r.input == input && r.ticks < u32::MAX => r.ticks += 1,
            _ => self.runs.push(Run { ticks: 1, input }),
        }
    }

    /// The ticks it holds.
    pub fn ticks(&self) -> u64 {
        self.runs.iter().map(|r| u64::from(r.ticks)).sum()
    }
}

/// A write to the World between two ticks that is part of the match: applied before the step of its tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickEvent {
    /// (dev) An input script's `win`: HandleWinLoss for this team.
    WinLoss { team: i32 },
}

/// A replay: its header and its inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayFile {
    pub header: Header,
    /// By recorded input (the header's `humans`, in order).
    pub streams: Vec<Stream>,
    /// By tick: the events applied before that tick's step, in order.
    pub events: Vec<(u32, TickEvent)>,
    /// (ticks stepped, `mvs_net::session::wire_hash` of `mvs_sim::state::hash_of`), in order.
    pub hashes: Vec<(u32, u32)>,
}

/// Why a file is no replay this build reads.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReplayError {
    #[error("{0}")]
    Io(String),
    #[error("not a replay: {0}")]
    NotReplay(String),
    #[error("a replay of another format ({0}; this game reads {BASE_FORMAT} to {FORMAT})")]
    Format(u32),
    #[error("the replay is cut short")]
    Cut,
    #[error("the replay does not read: {0}")]
    Bad(String),
}

impl From<std::io::Error> for ReplayError {
    fn from(e: std::io::Error) -> ReplayError {
        ReplayError::Io(e.to_string())
    }
}

/// The header of the first line's JSON. All formats share the input stream.
fn header_of(line: &[u8]) -> Result<Header, ReplayError> {
    let v: serde_json::Value =
        serde_json::from_slice(line).map_err(|e| ReplayError::NotReplay(format!("its first line: {e}")))?;
    let format =
        v.get("format").and_then(serde_json::Value::as_u64).ok_or(ReplayError::NotReplay("no format".into()))?;
    if !(u64::from(BASE_FORMAT)..=u64::from(FORMAT)).contains(&format) {
        return Err(ReplayError::Format(u32::try_from(format).unwrap_or(u32::MAX)));
    }
    let h: Header = serde_json::from_value(v).map_err(|e| ReplayError::Bad(format!("its header: {e}")))?;
    if !h.slots_valid() {
        return Err(ReplayError::Bad("invalid replay slots".into()));
    }
    Ok(h)
}

/// The header of the file at `path` alone (the replays list's).
pub fn read_header(path: &Path) -> Result<Header, ReplayError> {
    let mut r = BufReader::new(std::fs::File::open(path)?).take(HEADER_MAX);
    let mut line = Vec::new();
    r.read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err(if line.is_empty() { ReplayError::NotReplay("empty".into()) } else { ReplayError::Cut });
    }
    header_of(&line)
}

/// A little-endian reader of the inputs' part.
struct Bytes<'a> {
    b: &'a [u8],
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReplayError> {
        if self.b.len() < n {
            return Err(ReplayError::Cut);
        }
        let (a, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(a)
    }

    fn u32(&mut self) -> Result<u32, ReplayError> {
        let a = self.take(4)?;
        Ok(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
    }

    fn i32(&mut self) -> Result<i32, ReplayError> {
        Ok(self.u32()?.cast_signed())
    }

    fn u8(&mut self) -> Result<u8, ReplayError> {
        Ok(self.take(1)?[0])
    }

    /// A count of at least `size` bytes each, no more than what is left.
    fn count(&mut self, size: usize) -> Result<usize, ReplayError> {
        let n = usize::try_from(self.u32()?).map_err(|_| ReplayError::Bad("a count".into()))?;
        if n.saturating_mul(size) > self.b.len() {
            return Err(ReplayError::Cut);
        }
        Ok(n)
    }
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A count as the file's u32.
fn count_of(n: usize) -> u32 {
    u32::try_from(n).expect("a replay's count fits a u32")
}

impl ReplayFile {
    /// The file's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = serde_json::to_vec(&self.header).expect("a header writes");
        out.push(b'\n');
        out.extend_from_slice(MAGIC);
        for s in &self.streams {
            put_u32(&mut out, count_of(s.runs.len()));
            for r in &s.runs {
                put_u32(&mut out, r.ticks);
                out.extend_from_slice(&r.input);
            }
        }
        put_u32(&mut out, count_of(self.events.len()));
        for &(tick, e) in &self.events {
            put_u32(&mut out, tick);
            match e {
                TickEvent::WinLoss { team } => {
                    out.push(1);
                    out.extend_from_slice(&team.to_le_bytes());
                }
            }
        }
        put_u32(&mut out, count_of(self.hashes.len()));
        for &(tick, h) in &self.hashes {
            put_u32(&mut out, tick);
            put_u32(&mut out, h);
        }
        out.extend_from_slice(END);
        out
    }

    /// The replay of a file's bytes: its streams each as long as the header says, its hashes and events within it.
    pub fn from_bytes(bytes: &[u8]) -> Result<ReplayFile, ReplayError> {
        let nl = bytes.iter().position(|&b| b == b'\n').ok_or(if bytes.is_empty() {
            ReplayError::NotReplay("empty".into())
        } else {
            ReplayError::Cut
        })?;
        if nl >= HEADER_MAX as usize {
            return Err(ReplayError::Bad("oversized header".into()));
        }
        let header = header_of(&bytes[..nl])?;
        let mut b = Bytes { b: &bytes[nl + 1..] };
        if b.take(MAGIC.len())? != MAGIC {
            return Err(ReplayError::Bad("no inputs' part".into()));
        }
        let mut streams = Vec::with_capacity(header.humans.len());
        for _ in &header.humans {
            let n = b.count(4 + INPUT_BYTES)?;
            let mut s = Stream { runs: Vec::with_capacity(n) };
            for _ in 0..n {
                let ticks = b.u32()?;
                let input: WireInput = b.take(INPUT_BYTES)?.try_into().expect("INPUT_BYTES taken");
                if ticks == 0 {
                    return Err(ReplayError::Bad("a run of no tick".into()));
                }
                s.runs.push(Run { ticks, input });
            }
            if s.ticks() != u64::from(header.ticks) {
                return Err(ReplayError::Bad(format!(
                    "a stream of {} ticks in a replay of {}",
                    s.ticks(),
                    header.ticks
                )));
            }
            streams.push(s);
        }
        let n = b.count(7)?;
        let mut events = Vec::with_capacity(n);
        for _ in 0..n {
            let tick = b.u32()?;
            let e = match b.u8()? {
                1 => TickEvent::WinLoss { team: b.i32()? },
                k => return Err(ReplayError::Bad(format!("a tick event of kind {k}"))),
            };
            events.push((tick, e));
        }
        let n = b.count(8)?;
        let mut hashes = Vec::with_capacity(n);
        for _ in 0..n {
            hashes.push((b.u32()?, b.u32()?));
        }
        if b.take(END.len())? != END {
            return Err(ReplayError::Bad("no end".into()));
        }
        if !b.b.is_empty() {
            return Err(ReplayError::Bad("bytes past its end".into()));
        }
        let in_order = |t: &[u32]| t.windows(2).all(|w| w[0] <= w[1]) && t.last().is_none_or(|&l| l <= header.ticks);
        let event_ticks: Vec<u32> = events.iter().map(|e| e.0).collect();
        let hash_ticks: Vec<u32> = hashes.iter().map(|h| h.0).collect();
        if !in_order(&event_ticks) || !in_order(&hash_ticks) {
            return Err(ReplayError::Bad("events or hashes out of order".into()));
        }
        Ok(ReplayFile { header, streams, events, hashes })
    }

    /// The replay at `path`.
    pub fn read(path: &Path) -> Result<ReplayFile, ReplayError> {
        ReplayFile::from_bytes(&std::fs::read(path)?)
    }

    /// Why it may play differently from the recording on this game (`content` the open store's
    /// `online::glue::replay_id`): None when its match code and data are this game's.
    pub fn other_build(&self, content: &str) -> Option<String> {
        let h = &self.header;
        (h.content != content).then(|| {
            format!(
                "made on version {} with other match code or data ({}; this game {} {content}): it may play \
                 differently",
                h.version,
                h.content,
                mvs_version::VERSION
            )
        })
    }
}

/// The empty sidecar an earlier version wrote beside a replay it kept from its pruning (none is written now: every
/// replay stays). The list ignores it; a delete takes it with its replay.
pub fn kept_mark(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".kept");
    PathBuf::from(s)
}

/// A whole number of a set-up's float (a difficulty, a rule) as the wire's integer; None when it is not one.
fn whole<T: TryFrom<i64>>(v: mvs_sim::Real) -> Option<T> {
    let f = f64::from(v);
    if f.fract() != 0.0 || f.abs() > 1e9 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "a whole number within 1e9")]
    T::try_from(f as i64).ok()
}

/// A player's fight-read preferences as the wire's: only the values off their defaults.
fn prefs_wire(p: &InputPrefs) -> Option<InputPrefsWire> {
    let d = InputPrefs::default();
    let w = InputPrefsWire {
        fastfall: (p.fastfall != d.fastfall).then_some(p.fastfall),
        double_crouch_jump_down: (p.double_crouch_jump_down != d.double_crouch_jump_down)
            .then_some(p.double_crouch_jump_down),
        ignore_right_stick_diagonals: (p.ignore_right_stick_diagonals != d.ignore_right_stick_diagonals)
            .then_some(p.ignore_right_stick_diagonals),
        swapped_ground: (p.swapped_ground != d.swapped_ground).then_some(p.swapped_ground),
        swapped_air: (p.swapped_air != d.swapped_air).then_some(p.swapped_air),
        input_buffer_cap: (p.input_buffer_cap != d.input_buffer_cap).then_some(u32::from(p.input_buffer_cap)),
        input_buffer_hold: (p.input_buffer_hold != d.input_buffer_hold).then_some(p.input_buffer_hold),
        attack_picks_up_items: (p.attack_picks_up_items != d.attack_picks_up_items).then_some(p.attack_picks_up_items),
    };
    (w != InputPrefsWire::default()).then_some(w)
}

/// A set-up in the wire's form, as a replay's header holds it. None for a set-up a replay does not hold (a mode's
/// run or an arcade round, which are not recorded; a float the wire's integers cannot say): `setup_of` must give
/// it back whole, which the recorder checks.
pub fn wire_of(s: &MatchSetup) -> Option<MatchSetupWire> {
    // (the Lab's every-KO zoom is not a custom game's: no recorded match has it)
    if s.mode.is_some() || s.arcade.is_some() || s.ko_zoom == mvs_sim::setup::KoZoomRule::EveryKo {
        return None;
    }
    let list = |v: &[String]| (!v.is_empty()).then(|| v.to_vec());
    let mut players = Vec::with_capacity(s.players.len());
    for p in &s.players {
        players.push(MatchPlayerWire {
            bot: p.bot,
            difficulty: match p.difficulty {
                Some(d) => Some(whole(d)?),
                None => None,
            },
            character: p.character.clone(),
            team: p.team.map(u32::from),
            start: p.start.map(u32::from),
            starting_damage: p.starting_damage.map(f64::from),
            perks: list(&p.perks),
            taunts: list(&p.taunts),
            ring_out: p.ring_out.clone(),
            banner: p.banner.clone(),
            skin: p.skin.clone(),
            input: prefs_wire(&p.input),
        });
    }
    let rules = match &s.rules {
        Some(r) => Some(MatchRulesWire {
            knockouts_to_win: whole(r.knockouts_to_win)?,
            duration: whole(r.duration)?,
            stocks: r.stocks.then_some(true),
        }),
        None => None,
    };
    let wheel = match &s.wheel {
        Some(w) => Some(WheelWire {
            pool: w.pool.clone(),
            seconds: whole(w.seconds)?,
            warn: whole(w.warn)?,
            chaos: (w.chaos != mvs_mutators::ChaosRate::Normal).then(|| w.chaos.key().to_owned()),
            two: w.two,
        }),
        None => None,
    };
    let team_style = match s.team_style {
        TeamStyle::OneVsOne => mvs_protocol::setup::ONE_VS_ONE,
        TeamStyle::TwoVsTwo => mvs_protocol::setup::TWO_VS_TWO,
        TeamStyle::FreeForAll => mvs_protocol::setup::FREE_FOR_ALL,
    };
    Some(MatchSetupWire {
        team_style,
        players,
        rules,
        flow: Some(s.flow),
        allow_hazards: Some(s.allow_hazards),
        local_play: Some(s.local_play),
        mutators: list(&s.mutators),
        wheel,
        parry: s.parry,
        teams: s.teams.map(u32::from),
        friendly_fire: s.friendly_fire,
        ko_zoom: s.ko_zoom == mvs_sim::setup::KoZoomRule::FinalKo,
        dodge: mvs_ui::menu::lobby::wire_dodge(s.dodge),
        physics: s.physics,
        spectators: Vec::new(),
    })
}

/// The set-up a header holds ([`wire_of`]'s inverse).
pub fn setup_of(h: &Header) -> Result<MatchSetup, String> {
    let mut s = crate::online::glue::setup_of_wire(&h.setup)?;
    s.spare_opponents = h.spare_opponents;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::setup::{ArcadeRound, MatchMode, MatchPlayer, Rules, WavesVariant, Wheel};

    fn header() -> Header {
        Header {
            format: BASE_FORMAT,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_version::VERSION.to_owned(),
            content: "c0".to_owned(),
            setup: MatchSetupWire { players: vec![MatchPlayerWire::default(); 3], ..Default::default() },
            spare_opponents: false,
            seed: -7,
            stage: "m006".to_owned(),
            map: Some("Map_Test".to_owned()),
            stage_package: None,
            dependencies: Default::default(),
            weather: Weather::DEFAULT,
            kind: ReplayKind::Custom,
            me: 0,
            inputs: 3,
            humans: vec![0, 2],
            names: vec!["a".into(), String::new(), "c".into()],
            date: "2026-11-27T10:00:00.000Z".to_owned(),
            ticks: 5,
            ended: true,
            winners: vec![2],
        }
    }

    fn file() -> ReplayFile {
        let mut a = Stream::default();
        let mut c = Stream::default();
        for t in 0..5 {
            a.push(&InputState { attack: t >= 3, ..InputState::default() });
            c.push(&InputState { x: mvs_sim::math::real(-1.0), jump: t == 1, ..InputState::default() });
        }
        ReplayFile {
            header: header(),
            streams: vec![a, c],
            events: vec![(4, TickEvent::WinLoss { team: 1 })],
            hashes: vec![(5, 0xdead_beef)],
        }
    }

    #[test]
    fn a_replay_reads_back_whole() {
        let f = file();
        assert_eq!(f.streams[0].runs.len(), 2, "a held input is one run");
        assert_eq!(f.streams[1].runs.len(), 3);
        let bytes = f.to_bytes();
        let line = std::str::from_utf8(bytes.split(|b| *b == b'\n').next().unwrap()).unwrap();
        assert!(!line.contains("dependencies"), "ordinary recordings keep format 2");
        assert_eq!(ReplayFile::from_bytes(&bytes), Ok(f.clone()));
        let dir = std::env::temp_dir().join(format!("mvs-replay-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mvsreplay");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(read_header(&path), Ok(f.header.clone()));
        assert_eq!(ReplayFile::read(&path), Ok(f));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_replay_keeps_one_or_both_attack_directions() {
        use mvs_sim::input::{AttackBtn, Btn, NO_INPUT, Order};
        let mut f = file();
        // The original 22-byte read. Up Attack, a new Special press, then release Attack.
        let mut original = [0; 22];
        original[..6].copy_from_slice(&[0x30, 0x48, 0x41, 0x30, 0x80, 0x10]);
        let mut order =
            Order { btns: [Some(Btn::Attack), Some(Btn::Special), None, None, None], len: 2, ..Order::default() };
        order.repress(AttackBtn::Special);
        let first = InputState {
            attack: true,
            special: true,
            force_press: Some(AttackBtn::Attack),
            force_dir: Some(0),
            force: true,
            force_release: Some(AttackBtn::Attack),
            order: Some(order),
            ..NO_INPUT
        };
        f.header.protocol = 42;
        f.streams[0].runs[0].input = original;
        let old = ReplayFile::from_bytes(&f.to_bytes()).unwrap();
        assert_eq!(mvs_net::codec::decode(&old.streams[0].runs[0].input), first);
        assert_eq!(mvs_net::codec::encode(&first), original);

        // A later read keeps the travel direction even when both buttons have a direction of their own.
        let mut both = InputState { x: 1., force_release: None, ..first };
        both.set_press_dir(AttackBtn::Special, 3, false);
        both.order.as_mut().unwrap().repress(AttackBtn::Attack);
        let mut up = NO_INPUT;
        up.release(AttackBtn::Special);
        up.release(AttackBtn::Attack);
        let mut f = file();
        f.streams[0] = Stream::default();
        for i in [first, both, both, up, NO_INPUT] {
            f.streams[0].push(&i);
        }
        let new = ReplayFile::from_bytes(&f.to_bytes()).unwrap();
        let runs = &new.streams[0].runs;
        assert_eq!(runs.len(), 4);
        assert_eq!(runs[1].ticks, 2);
        assert_eq!(mvs_net::codec::decode(&runs[1].input), both);
        assert_eq!(mvs_net::codec::decode(&runs[2].input), up);
    }

    #[test]
    fn only_the_last_recording_releases_a_revision() {
        use crate::mod_cache::{Session, lookup, remember_bytes};
        use mvs_protocol::agreement::RuleRef;
        let data = std::env::temp_dir().join(format!("mvs-replay-retain-{}", std::process::id()));
        std::fs::create_dir(&data).unwrap();
        let dir = data.join(crate::replay::REPLAY_DIR);
        std::fs::create_dir(&dir).unwrap();
        let key = "a".repeat(64);
        let mut f = file();
        f.header.format = FORMAT;
        f.header.dependencies.rules.push(RuleRef { id: "hold".into(), revision: key.clone(), settings: vec![] });
        let saved = || lookup(&data, "rule", "hold", &key).is_some();
        remember_bytes(&data, "rule", "hold", &key, &[("mode.toml", b"active")]).unwrap();
        let other = "b".repeat(64);
        remember_bytes(&data, "rule", "hold", &other, &[("mode.toml", b"other")]).unwrap();
        let first = super::super::record::write_now(&f, &dir).unwrap();
        let second = super::super::record::write_now(&f, &dir).unwrap();
        std::fs::remove_file(first).unwrap();
        Session::start(&data).unwrap().finish();
        assert!(saved());
        assert_eq!(lookup(&data, "rule", "hold", &other), None);
        std::fs::remove_file(second).unwrap();
        Session::start(&data).unwrap().finish();
        assert!(!saved());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn package_requirements_round_trip_and_are_checked_before_resolution() {
        use super::super::deps::FighterRef;
        use mvs_protocol::agreement::RuleRef;
        let mut f = file();
        f.header.format = FORMAT;
        let mut setup = crate::run::default_setup();
        let id = "mod.local.first";
        setup.players[0].character = Some(id.into());
        f.header.setup = wire_of(&setup).unwrap();
        f.header.inputs = 2;
        f.header.humans = vec![0, 1];
        f.header.winners = vec![1];
        assert_eq!(setup_of(&f.header).unwrap(), setup);
        f.header.dependencies.fighters.push(FighterRef {
            id: id.into(),
            name: "First".into(),
            version: 1,
            play: "1".repeat(64),
            visual: "2".repeat(64),
            revision: "3".repeat(64),
        });
        f.header.dependencies.rules.push(RuleRef {
            id: "hold".into(),
            revision: "4".repeat(64),
            settings: vec![45, 1],
        });
        assert_eq!(ReplayFile::from_bytes(&f.to_bytes()), Ok(f.clone()));
        assert!(super::super::deps::validate(&f.header).is_ok());
        let mut other = f.clone();
        other.header.inputs = 3;
        assert!(ReplayFile::from_bytes(&other.to_bytes()).is_err());
        other.header.inputs = 2;
        other.header.humans = vec![0, 0];
        assert!(ReplayFile::from_bytes(&other.to_bytes()).is_err());
        other.header.humans = vec![0, 1];
        other.header.setup.players[0].team = Some(255);
        assert!(ReplayFile::from_bytes(&other.to_bytes()).is_err());
        for bad in [BASE_FORMAT, STAGE_FORMAT] {
            let mut other = f.clone();
            other.header.format = bad;
            assert!(super::super::deps::validate(&other.header).is_err());
        }
        let mut other = f.clone();
        other.header.dependencies.fighters[0].revision = "../inject".into();
        assert!(super::super::deps::validate(&other.header).is_err());
        let mut other = f.clone();
        other.header.dependencies.rules[0].id = "../../elsewhere".into();
        assert!(super::super::deps::validate(&other.header).is_err());
        let mut other = f.clone();
        other.header.dependencies.fighters.clear();
        assert!(super::super::deps::validate(&other.header).is_err());
        f.header.setup.players[0].character = Some("shaggy".into());
        assert!(super::super::deps::validate(&f.header).is_err(), "unselected mod");
    }

    #[test]
    fn watch_and_the_browser_explain_the_same_missing_requirement() {
        use super::super::{REPLAY_DIR, deps::FighterRef, list, play};
        use mvs_protocol::agreement::RuleRef;
        use mvs_ui::menu::{custom_text, replays::ReplaysState};
        let data = std::env::temp_dir().join(format!("mvs-replay-missing-{}", std::process::id()));
        let folder = data.join(REPLAY_DIR);
        std::fs::create_dir_all(&folder).unwrap();
        let expected = |file: &ReplayFile, message: &str| {
            let path = folder.join("round.mvsreplay");
            std::fs::write(&path, file.to_bytes()).unwrap();
            let mut rows = ReplaysState { wanted: true, ..Default::default() };
            list::Pending::default().serve(&mut rows, &data, true);
            assert_eq!(rows.rows.len(), 1);
            assert_eq!(rows.rows[0].mod_problem.as_ref().unwrap().message(), message);
            assert!(!rows.rows[0].playable);
            assert_eq!(play::for_menu(&path, "c0", &data).unwrap_err(), message);
        };
        let mut f = file();
        f.header.format = FORMAT;
        f.header.setup = wire_of(&crate::run::default_setup()).unwrap();
        f.header.inputs = 2;
        f.header.humans = vec![0, 1];
        f.header.winners.clear();
        let digest = "d".repeat(64);
        f.header.dependencies.rules.push(RuleRef { id: "storm".into(), revision: digest.clone(), settings: vec![] });
        expected(&f, &custom_text::replay_rule_missing("storm", &digest));
        f.header.dependencies.rules.clear();
        let id = "mod.local.river";
        f.header.setup.players[0].character = Some(id.into());
        f.header.dependencies.fighters.push(FighterRef {
            id: id.into(),
            name: "River".into(),
            version: 1,
            play: "1".repeat(64),
            visual: "2".repeat(64),
            revision: digest.clone(),
        });
        #[cfg(feature = "custom-fighters")]
        expected(&f, &custom_text::replay_fighter_missing(id, &digest));
        #[cfg(not(feature = "custom-fighters"))]
        expected(&f, custom_text::REPLAY_FIGHTERS_UNSUPPORTED);
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_cut_replay_is_refused() {
        let bytes = file().to_bytes();
        for n in [1, 40, bytes.len() / 2, bytes.len() - 5, bytes.len() - 1] {
            let e = ReplayFile::from_bytes(&bytes[..n]).expect_err("cut");
            assert!(matches!(e, ReplayError::Cut | ReplayError::NotReplay(_)), "{n}: {e}");
        }
        let mut more = bytes.clone();
        more.push(0);
        assert!(matches!(ReplayFile::from_bytes(&more), Err(ReplayError::Bad(_))));
        // (a stream shorter than the header's length)
        let mut f = file();
        f.header.ticks = 6;
        assert!(matches!(ReplayFile::from_bytes(&f.to_bytes()), Err(ReplayError::Bad(_))));
    }

    /// Another format does not read; another version or protocol is no matter, other match code or data a note.
    #[test]
    fn another_format_is_refused_another_build_noted() {
        let mut f = file();
        f.header.format = FORMAT + 1;
        assert_eq!(ReplayFile::from_bytes(&f.to_bytes()), Err(ReplayError::Format(FORMAT + 1)));
        let f = file();
        assert_eq!(f.other_build("c0"), None);
        assert!(f.other_build("c1").is_some());
        let mut g = f.clone();
        g.header.version = "0.0.0".into();
        g.header.protocol += 1;
        assert_eq!(g.other_build("c0"), None);
    }

    #[test]
    fn a_set_up_reads_back_from_its_wire() {
        let p = |c: &str| MatchPlayer {
            character: Some(c.to_owned()),
            perks: vec!["P_A".into()],
            team: Some(1),
            start: Some(2),
            starting_damage: Some(30.0),
            skin: Some("Skin_X".into()),
            ring_out: Some("ROV_Y".into()),
            input: InputPrefs { fastfall: 1, input_buffer_cap: 12, ..InputPrefs::default() },
            ..MatchPlayer::default()
        };
        let mut bot = p("batman");
        bot.bot = true;
        bot.difficulty = Some(3.0);
        let s = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: vec![p("shaggy"), bot],
            rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: true }),
            flow: true,
            allow_hazards: false,
            local_play: true,
            mutators: vec!["Mutator_Giant".into()],
            arcade: None,
            mode: None,
            wheel: Some(Wheel::of(vec!["Mutator_Giant".into()])),
            spare_opponents: true,
            parry: true,
            teams: None,
            friendly_fire: true,
            ko_zoom: mvs_sim::setup::KoZoomRule::FinalKo,
            dodge: mvs_sim::setup::DodgeRules { count: 6, recharge: 0, on_hits: true, steady: true },
            physics: {
                let p = mvs_mutators::Physics { knockback: 150, instant_cooldowns: true, ..Default::default() };
                p.with_scope(6, 1, mvs_mutators::Physics { weight: 75, ..p })
            },
        };
        let setup = wire_of(&s).expect("a replay holds it");
        let h = Header { setup, inputs: 2, humans: vec![0], spare_opponents: true, ..header() };
        let text = serde_json::to_string(&h).unwrap();
        let back: Header = serde_json::from_str(&text).unwrap();
        assert_eq!(setup_of(&back), Ok(s.clone()));
        assert!(back.slots_valid());
        let mut corrupt = back;
        corrupt.setup.physics.respawn_delay = 255;
        assert!(!corrupt.slots_valid());
        assert!(setup_of(&corrupt).is_err());
        // (the solo modes are not recorded: a Waves run, a Gauntlet run, an arcade round)
        let mut run = s.clone();
        run.mode = Some(MatchMode::Waves { variant: WavesVariant::Endless, cast: vec!["jake".into()] });
        assert!(wire_of(&run).is_none());
        run.mode = Some(MatchMode::Gauntlet { cast: vec!["jake".into(), "batman".into()] });
        assert!(wire_of(&run).is_none());
        let mut round = s.clone();
        round.arcade = Some(ArcadeRound { difficulty: 2, stage: 3 });
        assert!(wire_of(&round).is_none());
        // (a difficulty the wire's integer cannot say: not held)
        let mut odd = s;
        odd.players[1].difficulty = Some(2.5);
        assert!(wire_of(&odd).is_none());
    }
}
