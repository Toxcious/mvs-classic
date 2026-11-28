//! (the port's own) The `.mvsreplay` file: one JSON header line (the build it plays on, the match's set-up, seed and
//! stage, who played it, its date, length and result), then the inputs: per recorded input a run-length stream of the
//! wire's form of `InputState`, the tick events, and a state hash every HASH_EVERY ticks and at the end.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use mvs_protocol::match_wire::{INPUT_BYTES, WireInput};
use mvs_protocol::setup::{InputPrefsWire, MatchPlayerWire, MatchRulesWire, MatchSetupWire, WheelWire};
use mvs_protocol::weather::Weather;
use mvs_sim::InputState;
use mvs_sim::setup::{ArcadeRound, InputPrefs, MatchMode, MatchSetup, TeamStyle, WavesVariant};
use serde::{Deserialize, Serialize};

/// The file's format; a file of another is refused. 2: a Gauntlet run's header field and choice events.
pub const FORMAT: u32 = 2;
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
    Arcade,
    Waves,
    /// (the port's own) A Gauntlet run: its draft choices are in the file's tick events.
    Gauntlet,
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

/// UMatchConfig's arcade round of a set-up (MatchSetup's `arcade`, which the wire has not).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArcadeWire {
    pub difficulty: u8,
    pub stage: u8,
}

/// A Waves run's mode (MatchSetup's `mode`, which the wire has not): its variant and the cast it drew.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WavesWire {
    pub endless: bool,
    pub cast: Vec<String>,
}

/// A Gauntlet run's mode (MatchSetup's `mode`, which the wire has not): the cast it drew.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GauntletWire {
    pub cast: Vec<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arcade: Option<ArcadeWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waves: Option<WavesWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauntlet: Option<GauntletWire>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spare_opponents: bool,
    pub seed: i32,
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<String>,
    /// (an earlier version's single pick reads as its time and sky, so its replay still lists, greyed)
    #[serde(default, deserialize_with = "mvs_protocol::weather::old_or_new")]
    pub weather: Weather,
    pub kind: ReplayKind,
    /// The player who recorded it (a watcher's: the player count).
    pub me: usize,
    /// The length of each tick's input list (the players, or one for a mode's match) and the indexes of it recorded:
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
    /// A Gauntlet run's draft or shop choice (`mvs_sim::modes::gauntlet::choose`).
    Gauntlet(mvs_sim::modes::gauntlet::Choice),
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
    #[error("a replay of another format ({0}; this game reads {FORMAT})")]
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

/// The header of the first line's JSON, once its format is this one.
fn header_of(line: &[u8]) -> Result<Header, ReplayError> {
    let v: serde_json::Value =
        serde_json::from_slice(line).map_err(|e| ReplayError::NotReplay(format!("its first line: {e}")))?;
    let format =
        v.get("format").and_then(serde_json::Value::as_u64).ok_or(ReplayError::NotReplay("no format".into()))?;
    if format != u64::from(FORMAT) {
        return Err(ReplayError::Format(u32::try_from(format).unwrap_or(u32::MAX)));
    }
    serde_json::from_value(v).map_err(|e| ReplayError::Bad(format!("its header: {e}")))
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
                TickEvent::Gauntlet(c) => {
                    out.push(2);
                    out.extend_from_slice(&c.to_bytes());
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
        let header = header_of(&bytes[..nl])?;
        let mut b = Bytes { b: &bytes[nl + 1..] };
        if b.take(MAGIC.len())? != MAGIC {
            return Err(ReplayError::Bad("no inputs' part".into()));
        }
        if header.humans.iter().any(|&h| h >= header.inputs) {
            return Err(ReplayError::Bad("a recorded input past the input list".into()));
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
                2 => {
                    let bytes = b.take(2)?;
                    let choice = mvs_sim::modes::gauntlet::Choice::of_bytes([bytes[0], bytes[1]])
                        .ok_or_else(|| ReplayError::Bad(format!("a Gauntlet choice of bytes {bytes:?}")))?;
                    TickEvent::Gauntlet(choice)
                }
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
                mvs_release::VERSION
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

/// What a replay's header holds of a set-up: the wire's form and what the wire has not. None for a set-up a replay
/// does not hold (a tutorial's mode, a float the wire's integers cannot say): `setup_of` must give it back whole,
/// which the recorder checks.
#[allow(clippy::type_complexity, reason = "the header's parts a set-up splits into")]
pub fn wire_of(
    s: &MatchSetup,
) -> Option<(MatchSetupWire, Option<ArcadeWire>, Option<WavesWire>, Option<GauntletWire>)> {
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
    let (waves, gauntlet) = match &s.mode {
        None => (None, None),
        Some(MatchMode::Waves { variant, cast }) => {
            (Some(WavesWire { endless: *variant == WavesVariant::Endless, cast: cast.clone() }), None)
        }
        Some(MatchMode::Gauntlet { cast }) => (None, Some(GauntletWire { cast: cast.clone() })),
        Some(MatchMode::Tutorial { .. }) => return None,
    };
    let team_style = match s.team_style {
        TeamStyle::OneVsOne => mvs_protocol::setup::ONE_VS_ONE,
        TeamStyle::TwoVsTwo => mvs_protocol::setup::TWO_VS_TWO,
        TeamStyle::FreeForAll => mvs_protocol::setup::FREE_FOR_ALL,
    };
    let wire = MatchSetupWire {
        team_style,
        players,
        rules,
        flow: Some(s.flow),
        allow_hazards: Some(s.allow_hazards),
        local_play: Some(s.local_play),
        mutators: list(&s.mutators),
        wheel,
        spectators: Vec::new(),
    };
    let arcade = s.arcade.map(|a| ArcadeWire { difficulty: a.difficulty, stage: a.stage });
    Some((wire, arcade, waves, gauntlet))
}

/// The set-up a header holds ([`wire_of`]'s inverse).
pub fn setup_of(h: &Header) -> Result<MatchSetup, String> {
    let mut s = crate::online::glue::setup_of_wire(&h.setup)?;
    s.arcade = h.arcade.map(|a| ArcadeRound { difficulty: a.difficulty, stage: a.stage });
    s.mode = h
        .waves
        .as_ref()
        .map(|w| MatchMode::Waves {
            variant: if w.endless { WavesVariant::Endless } else { WavesVariant::RingOuts100 },
            cast: w.cast.clone(),
        })
        .or_else(|| h.gauntlet.as_ref().map(|g| MatchMode::Gauntlet { cast: g.cast.clone() }));
    s.spare_opponents = h.spare_opponents;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::setup::{MatchPlayer, Rules, Wheel};

    fn header() -> Header {
        Header {
            format: FORMAT,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_release::VERSION.to_owned(),
            content: "c0".to_owned(),
            setup: MatchSetupWire::default(),
            arcade: None,
            waves: None,
            gauntlet: None,
            spare_opponents: false,
            seed: -7,
            stage: "m006".to_owned(),
            map: Some("Map_Test".to_owned()),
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
        assert_eq!(ReplayFile::from_bytes(&bytes), Ok(f.clone()));
        let dir = std::env::temp_dir().join(format!("mvs-replay-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mvsreplay");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(read_header(&path), Ok(f.header.clone()));
        assert_eq!(ReplayFile::read(&path), Ok(f));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A Gauntlet run's choices are tick events: each kind of choice reads back, in order, beside a win-loss event;
    /// bytes no choice writes do not read.
    #[test]
    fn a_gauntlet_replays_choices_read_back_in_order() {
        use mvs_sim::modes::gauntlet::Choice;
        let mut f = file();
        f.header.kind = ReplayKind::Gauntlet;
        f.events = vec![
            (1, TickEvent::Gauntlet(Choice::Pick(2))),
            (1, TickEvent::Gauntlet(Choice::Reroll)),
            (3, TickEvent::Gauntlet(Choice::Banish(0))),
            (3, TickEvent::WinLoss { team: 0 }),
            (4, TickEvent::Gauntlet(Choice::Skip)),
            (4, TickEvent::Gauntlet(Choice::Buy(4))),
            (5, TickEvent::Gauntlet(Choice::Continue)),
        ];
        let bytes = f.to_bytes();
        assert_eq!(ReplayFile::from_bytes(&bytes), Ok(f.clone()));
        // (the header's kind is the file's own word)
        let header_end = bytes.iter().position(|&b| b == b'\n').unwrap();
        assert!(String::from_utf8_lossy(&bytes[..header_end]).contains("\"gauntlet\""));
        // (a choice of bytes no run writes)
        let mut bad = f.clone();
        bad.events = vec![(1, TickEvent::Gauntlet(Choice::Pick(2)))];
        let mut bytes = bad.to_bytes();
        let at = bytes.windows(2).rposition(|w| w == [0, 2]).expect("the choice's bytes");
        bytes[at] = 9;
        assert!(matches!(ReplayFile::from_bytes(&bytes), Err(ReplayError::Bad(_))));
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
            arcade: Some(ArcadeRound { difficulty: 2, stage: 3 }),
            mode: Some(MatchMode::Waves { variant: WavesVariant::Endless, cast: vec!["jake".into()] }),
            wheel: Some(Wheel::of(vec!["Mutator_Giant".into()])),
            spare_opponents: true,
        };
        let (setup, arcade, waves, gauntlet) = wire_of(&s).expect("a replay holds it");
        let h = Header { setup, arcade, waves, gauntlet, spare_opponents: true, ..header() };
        let text = serde_json::to_string(&h).unwrap();
        let back: Header = serde_json::from_str(&text).unwrap();
        assert_eq!(setup_of(&back), Ok(s.clone()));
        // (a Gauntlet run's set-up reads back whole from its header, its cast the wire's)
        let mut run = s.clone();
        run.mode = Some(MatchMode::Gauntlet { cast: vec!["jake".into(), "batman".into()] });
        let (setup, arcade, waves, gauntlet) = wire_of(&run).expect("a replay holds a Gauntlet run");
        assert!(waves.is_none() && gauntlet.is_some());
        let h =
            Header { setup, arcade, waves, gauntlet, spare_opponents: true, kind: ReplayKind::Gauntlet, ..header() };
        let back: Header = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(setup_of(&back), Ok(run));
        // (a difficulty the wire's integer cannot say: not held)
        let mut odd = s;
        odd.players[1].difficulty = Some(2.5);
        assert!(wire_of(&odd).is_none());
    }
}
