//! Lab Tools files carry validated commands, package identities and recorded inputs. No paths or snapshots.
use super::{Checkpoint, Edit, MAX_EDITS, MAX_STEPS, Tracks, words};
use crate::{replay::deps::FighterRef, run::MatchLoop};
use mvs_net::codec::{decode as input, encode};
use mvs_protocol::names::name_showable;
use mvs_sim::sandbox::{self, Command, SpawnKind};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use std::{
    fmt, fs,
    io::{Read, Write},
    marker::PhantomData,
    path::Path,
};

pub(super) const FORMAT: u32 = 1;
pub(super) const MAX_BYTES: usize = 4 * 1024 * 1024;
// A lower bound on the disk cost of a block, including its keys. Use it before cloning
// large rooms so even an exact recording of repeated replacements stays bounded.
pub(super) const BLOCK_BUDGET: usize = MAX_BYTES / br#"{"x":0,"y":0,"w":0,"h":0}"#.len();
const MAX_SETUP: usize = 4096;
const MAX_TRACKS: usize = 8;
const MAX_TRACK_LEN: usize = 3600;
const MAX_PLAYERS: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scenario<C = Command> {
    // First so listing ten slots need only read their first few bytes.
    pub name: String,
    #[serde(default)]
    pub icon: usize,
    pub format: u32,
    pub game: String,
    pub needs: Requirements,
    pub seed: i32,
    #[serde(deserialize_with = "bounded::<_, _, MAX_SETUP>")]
    pub setup: Vec<C>,
    pub checkpoint: Option<Checkpoint<C>>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_TRACKS>")]
    pub tracks: Tracks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Requirements {
    pub stage: String,
    pub stage_revision: Option<String>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_PLAYERS>")]
    pub fighters: Vec<String>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_PLAYERS>")]
    pub packages: Vec<FighterRef>,
}

impl Requirements {
    pub fn capture(m: &MatchLoop) -> Result<Self, String> {
        let w = &m.world;
        // A Lab drill may not silently turn on a custom rule from a package.
        if w.custom_rules.is_active() {
            return Err(words::REVISION.into());
        }
        let stage = &w.data.stage;
        let stage_revision = mvs_stage::package::for_stage(stage).map(|p| p.digest.clone());
        let stage = if stage.name.starts_with(mvs_stage::CUSTOM_PREFIX) {
            stage.name.clone()
        } else {
            w.data.stage_key.clone()
        };
        let fighters = w
            .players
            .iter()
            .map(|&f| {
                #[cfg(feature = "custom-fighters")]
                {
                    let key = mvs_sim::package::roster_key(w, f);
                    if mvs_data::is_package_key(key) {
                        return key.to_owned();
                    }
                }
                w.names.str(w.fighter(f).base_ch).to_owned()
            })
            .collect::<Vec<_>>();
        #[cfg(feature = "custom-fighters")]
        let packages = {
            let mut original = (*w.setup).clone();
            for (p, key) in original.players.iter_mut().zip(&fighters) {
                p.character = Some(key.clone());
            }
            crate::packages::replay::pins(&m.packages, &original)?
        };
        #[cfg(not(feature = "custom-fighters"))]
        let packages = Vec::new();
        Ok(Self { stage, stage_revision, fighters, packages })
    }

    pub fn check(&self, m: &MatchLoop) -> Result<(), String> {
        let active = Self::capture(m)?;
        if active.stage != self.stage || active.fighters != self.fighters {
            return Err(words::requires(&self.stage, &self.fighters));
        }
        if *self != active {
            return Err(words::REVISION.into());
        }
        Ok(())
    }
}

/// A byte limit alone allows millions of empty arrays in a short file.
pub(super) fn bounded<'de, D, T, const LIMIT: usize>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Entries<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Entries<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a list of at most {LIMIT} entries")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut entries = Vec::new();
            while let Some(entry) = seq.next_element()? {
                if entries.len() == LIMIT {
                    return Err(A::Error::custom(words::INVALID));
                }
                entries.push(entry);
            }
            Ok(entries)
        }
    }
    d.deserialize_seq(Entries::<T, LIMIT>(PhantomData))
}

fn plain(s: &str) -> bool {
    !s.contains(['/', '\\', ':']) && name_showable(s)
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= 32 && plain(s)
}

fn id(s: &str) -> bool {
    s.len() <= 160 && plain(s)
}

fn check_command(cmd: &Command) -> Result<(), String> {
    let ok = match cmd {
        Command::Spawn(spawn) | Command::Stream(spawn, ..) => match &spawn.kind {
            SpawnKind::Bot(s) | SpawnKind::Item(s) | SpawnKind::Projectile(s) => id(s),
        },
        Command::Effect(_, effect) => id(&effect.key),
        Command::Perk(_, perk) => id(&perk.key),
        Command::Mutator(s, _) | Command::UnderdogDraw(_, s) => id(s),
        Command::Spin(s) => id(s.strip_prefix("next:").unwrap_or(s)),
        // A reset starts a new journal. A file cannot reset the host.
        Command::Reset => false,
        _ => true,
    };
    if !ok {
        return Err(words::INVALID.into());
    }
    sandbox::validate(cmd)
}

impl Scenario {
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT || self.game != mvs_version::VERSION {
            return Err(words::VERSION.into());
        }
        if !valid_name(&self.name) {
            return Err(words::NAME.into());
        }
        let needs = &self.needs;
        if self.icon >= words::ICONS.len()
            || needs.stage.is_empty()
            || !id(&needs.stage)
            || needs.stage_revision.as_ref().is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
            || !(1..=MAX_PLAYERS).contains(&needs.fighters.len())
            || needs.fighters.iter().any(|s| s.is_empty() || !id(s))
            || needs.packages.len() > needs.fighters.len()
            // Display names can contain punctuation. Package IDs alone identify files.
            || needs.packages.iter().any(|package| !package.valid())
            || self.setup.len() > MAX_SETUP
            || self.tracks.len() > MAX_TRACKS
            || self.tracks.iter().any(|track| track.len() > MAX_TRACK_LEN)
        {
            return Err(words::INVALID.into());
        }
        for (i, command) in self.setup.iter().enumerate() {
            // A settings file describes one finished layout. Only exact playback may clear or
            // replace it and continue editing fighters, with the simulation checking each edit.
            if let Command::Build(blocks) = command
                && (blocks.is_empty() || i + 1 != self.setup.len())
            {
                return Err(words::INVALID.into());
            }
            check_command(command)?;
        }
        let steps = if let Some(checkpoint) = &self.checkpoint {
            let slots = needs.fighters.len();
            let frames = checkpoint.steps.len() / slots;
            if frames > MAX_STEPS || !checkpoint.steps.len().is_multiple_of(slots) || checkpoint.edits.len() > MAX_EDITS
            {
                return Err(words::INVALID.into());
            }
            let mut previous = 0;
            for Edit { tick, command } in &checkpoint.edits {
                if *tick < previous || *tick > frames {
                    return Err(words::INVALID.into());
                }
                check_command(command)?;
                previous = *tick;
            }
            checkpoint.steps.as_slice()
        } else {
            &[]
        };
        for wire in steps.iter().chain(self.tracks.iter().flatten()) {
            let frame = input(wire);
            if frame.taunt.is_some_and(|t| t > 3)
                || frame.force_dir.is_some_and(|d| d > 4)
                || frame.other_force_dir.is_some_and(|d| d > 4)
                || encode(&frame) != *wire
            {
                return Err(words::INVALID.into());
            }
        }
        Ok(())
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Scenario, String> {
    if bytes.len() > MAX_BYTES {
        return Err(words::LARGE.into());
    }
    let mut file: Scenario = serde_json::from_slice(bytes).or_else(|_| migrate(bytes)).map_err(|_| words::INVALID)?;
    file.validate()?;
    super::restore_order(&mut file.setup);
    Ok(file)
}

// The old editor wrote PauseRules(false) even in presets with no triggers. Discard that marker
// without losing a usable checkpoint. Any other removed command makes exact playback unsafe.
// Borrow each command from the bounded file so an obsolete payload never allocates a JSON tree.
fn migrate(bytes: &[u8]) -> serde_json::Result<Scenario> {
    use serde::de::IgnoredAny;
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    enum Removed {
        AddRule(IgnoredAny),
        UpdateRule(IgnoredAny),
        RemoveRule(IgnoredAny),
        TestRule(IgnoredAny),
        PauseRules(bool),
    }

    let old: Scenario<&RawValue> = serde_json::from_slice(bytes)?;
    let mut setup = Vec::new();
    let mut exact = true;
    for raw in old.setup {
        if let Ok(cmd) = serde_json::from_str(raw.get()) {
            setup.push(cmd);
        } else {
            exact &= matches!(serde_json::from_str(raw.get())?, Removed::PauseRules(false));
        }
    }
    let mut checkpoint = None;
    if let Some(c) = old.checkpoint {
        let mut edits = Vec::new();
        for edit in c.edits {
            if let Ok(command) = serde_json::from_str(edit.command.get()) {
                edits.push(Edit { tick: edit.tick, command });
            } else {
                serde_json::from_str::<Removed>(edit.command.get())?;
                exact = false;
            }
        }
        checkpoint = exact.then_some(Checkpoint { root: c.root, end: c.end, steps: c.steps, edits });
    }
    Ok(Scenario {
        name: old.name,
        icon: old.icon,
        format: old.format,
        game: old.game,
        needs: old.needs,
        seed: old.seed,
        setup,
        checkpoint,
        tracks: old.tracks,
    })
}

fn regular(path: &Path) -> Option<fs::File> {
    let dir = path.parent()?;
    if !dir.symlink_metadata().ok()?.is_dir() || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    fs::File::open(path).ok()
}

pub(super) fn title(path: &Path) -> Option<(String, usize)> {
    let mut prefix = Vec::new();
    regular(path)?.take(512).read_to_end(&mut prefix).ok()?;
    let name = prefix.strip_prefix(b"{\"name\":")?;
    let mut header = serde_json::Deserializer::from_slice(name).into_iter::<String>();
    let title = header.next()?.ok()?;
    let icon = name[header.byte_offset()..]
        .strip_prefix(b",\"icon\":")
        .and_then(|bytes| usize::deserialize(&mut serde_json::Deserializer::from_slice(bytes)).ok())
        .filter(|&i| i < words::ICONS.len())
        .unwrap_or_default();
    valid_name(&title).then_some((title, icon))
}

pub(super) fn read(path: &Path) -> Result<Scenario, String> {
    let mut bytes = Vec::new();
    regular(path)
        .ok_or(words::MISSING)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| words::MISSING)?;
    decode(&bytes)
}

pub(super) fn save(path: &Path, scenario: &Scenario) -> Result<(), String> {
    scenario.validate()?;
    // Bound encoding too. A large layout can appear in both the final room and the edit log.
    let mut buffer = vec![0; MAX_BYTES];
    let mut remaining = buffer.as_mut_slice();
    serde_json::to_writer(&mut remaining, scenario).map_err(|e| {
        if !e.is_io() {
            words::INVALID
        } else if scenario.checkpoint.is_some() {
            words::CHECKPOINT_LARGE
        } else {
            words::LARGE
        }
    })?;
    let used = MAX_BYTES - remaining.len();
    let bytes = &buffer[..used];
    // Reject data our reader cannot recover before touching the previous save.
    decode(bytes)?;
    replace(path, bytes)
}

fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or(words::FAILED)?;
    fs::create_dir_all(dir).map_err(|_| words::FAILED)?;
    if !dir.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        return Err(words::FAILED.into());
    }
    let pending = path.with_extension(format!("{}.part", std::process::id()));
    let mut file = fs::File::create_new(&pending).map_err(|_| words::FAILED)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if result.and_then(|_| fs::rename(&pending, path)).is_err() {
        let _ = fs::remove_file(pending);
        return Err(words::FAILED.into());
    }
    Ok(())
}
