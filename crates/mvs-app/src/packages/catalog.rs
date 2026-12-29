//! Keep only validated headers in the picker. Decode siblings on the loader for the active slots.
use super::{Definition, Entry, Manifest, Plan, inspector, rig};
use mvs_fighter_format::author;
use mvs_sim::MatchSetup;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Debug)]
pub(super) struct Header {
    pub(super) base: Option<String>,
    pub(super) creator: String,
    pub(super) page: String,
    pub(super) roster: super::RosterDetails,
    pub(super) default_skin: super::SkinPictures,
    pub(super) costumes: Vec<super::Look>,
    pub(super) perks: Vec<super::Info>,
    pub(super) recommended: Option<Vec<String>>,
    pub(super) moves: Vec<super::Info>,
    pub(super) version: u32,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) file: PathBuf,
    paths: OnceLock<Result<author::Files, String>>,
    digest: [u8; 32],
    by_input: OnceLock<Vec<super::Info>>,
}

/// Use one parse, validation and digest path for admission and play. Art and sound
/// are loaded only for the selected slots, after the gameplay revision is known.
struct Gameplay {
    manifest: Manifest,
    source: String,
    definition: Definition,
    forms: usize,
    hash: Sha256,
    play: [u8; 32],
}

#[derive(Default, Debug)]
pub(super) struct Catalog {
    pub(super) rows: Vec<Header>,
    pub(super) warnings: Vec<String>,
    /// Index in warnings for a header that kept this ID out of the roster. Art warnings never block admission.
    pub(super) rejected: BTreeMap<String, usize>,
    pub(super) portraits: Arc<BTreeMap<String, Arc<mvs_ui::element::LabAtlas>>>,
}

/// Keep the same character restrictions on the wire and in the local picker.
fn plain(text: &str) -> bool {
    mvs_protocol::names::name_showable(text)
}

fn manifest(path: &Path, bytes: Vec<u8>) -> Result<(Manifest, Vec<u8>, Definition), String> {
    let at = |e: String| format!("{}: {e}", path.display());
    let mut m: Manifest = serde_json::from_slice(&bytes).map_err(|e| at(e.to_string()))?;
    if m.format != 2
        || m.version == 0
        || m.name.trim() != m.name
        || m.name.is_empty()
        || m.name.chars().count() > 24
        || !plain(&m.name)
    {
        return Err(at("invalid format, version or name".into()));
    }
    let valid = |id: &str| {
        !id.is_empty() && id.len() <= 80 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    };
    let r = &m.roster;
    if (!r.class.is_empty() && !valid(&r.class))
        || [&r.kind, &r.property].iter().any(|s| s.chars().count() > 40 || !plain(s))
        || !matches!(r.difficulty.as_deref(), None | Some("Low" | "Medium" | "High"))
        || r.background.is_some_and(|rgba| rgba.iter().any(|v| !(0.0..=1.0).contains(v)))
    {
        return Err(at("invalid roster details".into()));
    }
    if let Some(picks) = &m.recommended {
        if picks.len() > 4 || picks.iter().any(|id| !id.is_empty() && !valid(id)) {
            return Err(at("recommended needs up to four perk IDs".into()));
        }
        if let Some(id) = picks.first()
            && !id.is_empty()
            && !m.perks.iter().any(|p| &p.id == id)
        {
            return Err(at("recommended[0] must name a signature in perks".into()));
        }
        for (i, id) in picks.iter().enumerate().skip(2) {
            if !id.is_empty() && picks[1..i].contains(id) {
                return Err(at(format!("recommended[{i}] repeats a general perk")));
            }
        }
    }
    for (what, n) in [("perks", m.perks.len()), ("move_list", m.move_list.len())] {
        if n > 64 {
            return Err(at(format!("{n} {what}, at most 64")));
        }
    }
    let texts = [&m.creator, &m.page].into_iter().chain(m.costumes.iter().map(|c| &c.name));
    if !texts.chain(m.perks.iter().chain(&m.move_list).flat_map(|p| [&p.name, &p.description])).all(|t| plain(t)) {
        return Err(at("control characters in the creator, page, a name or a description".into()));
    }
    if m.creator.len() > 128
        || m.page.len() > mvs_protocol::fighters::MAX_PAGE
        || m.page.contains(char::is_whitespace)
        || (!m.page.is_empty() && !m.page.starts_with("https://"))
        || m.costumes.iter().any(|c| !valid(&c.id) || c.name.len() > 80)
        || skin_pictures(&m.default_skin, &m.costumes).any(|s| !valid(s))
        || m.perks.iter().chain(&m.move_list).any(|p| {
            !valid(&p.id) || (!p.icon.is_empty() && !valid(&p.icon)) || p.name.len() > 100 || p.description.len() > 2048
        })
    {
        return Err(at("invalid creator, page, costume, perk or move details".into()));
    }
    for skin in std::iter::once(&m.default_skin).chain(m.costumes.iter().map(|c| &c.pictures)) {
        if let Some(rarity) = &skin.rarity
            && !matches!(rarity.as_str(), "None" | "Common" | "Rare" | "Epic" | "Legendary")
        {
            return Err(at("unknown costume rarity".into()));
        }
    }
    // The full model allows 64 skins including the one added by the menu.
    let mut skins = BTreeSet::from(["default"]);
    if m.costumes.len() > 63 || m.costumes.iter().any(|c| !skins.insert(c.id.as_str())) {
        return Err(at("use at most 63 unique costume IDs, excluding default".into()));
    }
    let mut perks = BTreeSet::new();
    if m.perks.iter().any(|p| !perks.insert(&p.id)) {
        return Err(at("duplicate perk ID".into()));
    }
    // Each decoded picture is at most 256 KiB. Even 64 skins using all three
    // roles leave room for the roster portrait, moves and perk icons.
    if menu_pictures(&m.default_skin, &m.costumes, &m.perks, &m.move_list).len() > 256 {
        return Err(at("at most 256 distinct menu pictures including portrait".into()));
    }
    let definition = Definition::new(&m.id, m.profile).map_err(at)?;
    let definition = if let Some(variant) = &m.variant {
        if !mvs_protocol::roster::CHARACTERS.contains(&variant.base.as_str()) {
            return Err(at(format!("variant.base must name an imported roster fighter, got {}", variant.base)));
        }
        definition.with_variant(variant.clone()).map_err(at)?
    } else if m.simulation.is_some() {
        definition
    } else {
        definition.with_state(std::mem::take(&mut m.state), std::mem::take(&mut m.guards)).map_err(at)?
    };

    Ok((m, bytes, definition))
}

fn start_play(gameplay: &str, source: &str, variant: Option<(&str, u64, u32)>) -> Sha256 {
    let mut play = Sha256::new();
    if let Some((build, importer, numerics)) = variant {
        play.update(b"mvs-fighter:variant:1\0");
        play.update(build);
        play.update([0]);
        play.update(importer.to_le_bytes());
        play.update(numerics.to_le_bytes());
    }
    play.update(gameplay);
    play.update((source.len() as u64).to_le_bytes());
    play.update(source.as_bytes());
    play
}

fn hash_simulation(hash: &mut Sha256, play: &mut Sha256, json: &[u8], samples: &[u8]) {
    for digest in [hash, play] {
        digest.update(b"mvs-fighter:simulation:1\0");
        for bytes in [json, samples] {
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
    }
}

fn skin_pictures<'a>(default: &'a super::SkinPictures, costumes: &'a [super::Look]) -> impl Iterator<Item = &'a str> {
    std::iter::once(default)
        .chain(costumes.iter().map(|c| &c.pictures))
        .flat_map(super::SkinPictures::names)
        .filter(|s| !s.is_empty())
}

fn menu_pictures<'a>(
    default: &'a super::SkinPictures,
    costumes: &'a [super::Look],
    perks: &'a [super::Info],
    moves: &'a [super::Info],
) -> BTreeSet<&'a str> {
    perks
        .iter()
        .chain(moves)
        .map(|p| p.icon.as_str())
        .filter(|s| !s.is_empty())
        .chain(skin_pictures(default, costumes))
        .chain(["portrait"])
        .collect()
}

impl Header {
    pub(super) fn paths(&self) -> Result<&author::Files, String> {
        self.paths.get_or_init(|| author::Files::read(&self.file)).as_ref().map_err(Clone::clone)
    }
    pub(super) fn portrait(&self) -> Result<PathBuf, String> {
        self.paths()?.resolve(&self.file.with_extension("portrait.png"))
    }
    fn pictures(&self) -> BTreeSet<&str> {
        menu_pictures(&self.default_skin, &self.costumes, &self.perks, &self.moves)
    }
    pub(super) fn read(file: PathBuf) -> Result<Self, String> {
        let (m, bytes, _) = manifest(&file, author::header(&file)?)?;
        Ok(Self {
            base: m.variant.map(|v| v.base),
            creator: m.creator,
            page: m.page,
            roster: m.roster,
            default_skin: m.default_skin,
            costumes: m.costumes,
            perks: m.perks,
            recommended: m.recommended,
            moves: m.move_list,
            version: m.version,
            id: m.id,
            name: m.name,
            file,
            paths: OnceLock::new(),
            digest: Sha256::digest(bytes).into(),
            by_input: OnceLock::new(),
        })
    }

    /// The Move List: the fighter's own, else one made from its moves' inputs.
    pub(super) fn move_rows(&self) -> &[super::Info] {
        if self.moves.is_empty() {
            self.by_input.get_or_init(|| super::menu::by_input(&self.file))
        } else {
            &self.moves
        }
    }

    /// A variant's base and overrides live in its manifest. Its online hash
    /// also depends on the game's import and simulation versions, which can
    /// change between recording and playback with the same package installed.
    pub(super) fn replay_play(&self, entry: &Entry) -> [u8; 32] {
        if self.base.is_some() { self.digest } else { entry.play }
    }

    fn play_manifest(&self, bytes: &[u8]) -> Result<String, String> {
        let mut gameplay: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let fields = gameplay.as_object_mut().ok_or("invalid fighter")?;
        for key in [
            "name",
            "creator",
            "page",
            "version",
            "roster",
            "recommended",
            "default_skin",
            "costumes",
            "move_list",
            "rig",
            "presentation",
        ] {
            fields.remove(key);
        }
        fields.insert("perks".into(), serde_json::json!(self.perks.iter().map(|p| &p.id).collect::<Vec<_>>()));
        Ok(gameplay.to_string())
    }

    /// Early format 4 used the online hash with one importer and numerics 3 through 7.
    /// Only variants with a legacy pin need a second read of their manifest.
    pub(super) fn early_variant_play(&self, pin: &str) -> Result<bool, String> {
        let (bytes, source) = author::load(&self.file)?;
        if self.digest != <[u8; 32]>::from(Sha256::digest(&bytes)) {
            return Ok(false);
        }
        let gameplay = self.play_manifest(&bytes)?;
        let build = mvs_pak::setup::build_id().map_err(|why| why.to_string())?;
        Ok((3..=7).rev().any(|n| {
            let hash = start_play(&gameplay, &source, Some((&build, 1_212_780_478_003, n)));
            super::online::hex(&hash.finalize().into()) == pin
        }))
    }

    /// The digest [`Entry::play`] holds, without the model and the sounds.
    pub(super) fn play(&self) -> Result<[u8; 32], String> {
        self.gameplay().map(|g| g.play)
    }

    pub(super) fn load(&self, describe_moves: bool) -> Result<Entry, String> {
        self.load_slots(describe_moves, Vec::new())
    }

    fn gameplay(&self) -> Result<Gameplay, String> {
        let path = &self.file;
        let at = |e: String| format!("{}: {e}", path.file_name().unwrap().to_string_lossy());
        let current = author::Files::read(path).map_err(at)?;
        if let Some(known) = self.paths.get()
            && known.as_ref().ok() != Some(&current)
        {
            return Err(at("files.toml changed, reopen the Lab".into()));
        }
        let (header, source) = author::load(path).map_err(|e| format!("{}: {e}", self.id))?;
        let (mut m, bytes, definition) = manifest(path, header)?;
        if self.digest != <[u8; 32]>::from(Sha256::digest(&bytes)) {
            return Err(at("manifest changed, reopen the Lab".into()));
        }
        let gameplay = self.play_manifest(&bytes)?;
        let source = rig::bake_paths(path, source, m.profile.half_height)?;
        let mut play = if m.variant.is_some() {
            // Peers must also agree on the import format and variant rules.
            let build = mvs_pak::setup::build_id().map_err(|why| at(why.to_string()))?;
            let kind = mvs_import::kinds::kind(mvs_data::KIND).ok_or("missing gamedata importer")?;
            start_play(&gameplay, &source, Some((&build, kind.version(), mvs_sim::NUMERICS_VERSION)))
        } else {
            start_play(&gameplay, &source, None)
        };
        let mut hash = Sha256::new();
        hash.update(u64::try_from(bytes.len()).expect("bounded manifest").to_le_bytes());
        hash.update(&bytes);
        let definition = if m.simulation.is_some() {
            let err = |why: String| format!("{} {} simulation: {why}", m.id, path.display());
            let (document, samples) = author::simulation_source(path).map_err(err)?;
            let json = &document.bytes;
            hash_simulation(&mut hash, &mut play, json, &samples);
            let def = definition.with_simulation(json, &samples).map_err(|why| err(document.explain(&why)))?;
            for (i, perk) in m.perks.iter().enumerate() {
                if !def.has_perk(&perk.id) {
                    return Err(err(format!("perks[{i}].id {} is missing from simulation.json status.perks", perk.id)));
                }
            }
            def
        } else {
            definition
        };
        // Full scripts bind existing attack montages. Short moves instead populate
        // the script's move table as they compile.
        let forms = m.script.as_ref().map_or(0, |s| s.form_count());
        let definition = if let Some(config) = m.script.take() {
            let code = author::script(path).map_err(|why| format!("{} {why}", m.id))?;
            let err = |why: String| format!("{} fighter.wasm: {why}", m.id);
            mvs_fighter_format::check_names(path, &code, &m.bindings).map_err(err)?;
            let def = definition.with_script(config, &code).map_err(err)?;
            let len = (code.len() as u64).to_le_bytes();
            hash.update(len);
            hash.update(&code);
            // Preserve the short format's original byte stream.
            if m.simulation.is_some() {
                play.update(len);
            }
            play.update(&code);
            def
        } else {
            definition
        };
        definition.validate_script_inputs().map_err(at)?;
        let definition = if m.moves {
            let err = |why: String| format!("{} {} moves: {}", m.id, path.display(), placed(&source, &why));
            hash.update(source.as_bytes());
            definition.with_moves(&source).map_err(err)?
        } else {
            definition
        };
        Ok(Gameplay { manifest: m, source, definition, forms, hash, play: play.finalize().into() })
    }

    /// Check every costume for installation and fighter-check. Keep the default
    /// model and revision for trials, but include all models in the visual digest.
    pub(super) fn check_all(&self) -> Result<Entry, String> {
        self.load_models(true, Vec::new(), true)
    }

    pub(super) fn load_slots(&self, describe_moves: bool, slots: Vec<Option<String>>) -> Result<Entry, String> {
        self.load_models(describe_moves, slots, false)
    }

    /// Bind each slot to its costume. Unrelated slots use the first pick of
    /// this fighter so they never cause another model to load.
    pub(super) fn slots(&self, setup: &MatchSetup) -> Option<Vec<Option<String>>> {
        let first = setup.players.iter().find(|p| p.character.as_ref() == Some(&self.id))?;
        let slots: Vec<_> = setup
            .players
            .iter()
            .map(|p| {
                let p = if p.character.as_ref() == Some(&self.id) { p } else { first };
                p.skin.as_ref().filter(|s| self.costumes.iter().any(|c| &c.id == *s)).cloned()
            })
            .collect();
        Some(if slots.iter().all(Option::is_none) { Vec::new() } else { slots })
    }

    fn load_models(
        &self,
        describe_moves: bool,
        slots: Vec<Option<String>>,
        check_costumes: bool,
    ) -> Result<Entry, String> {
        let path = &self.file;
        let at = |e: String| format!("{}: {e}", path.file_name().unwrap().to_string_lossy());
        let Gameplay { manifest: m, source, definition, forms, mut hash, play } = self.gameplay()?;
        let mut looks = BTreeMap::new();
        let mut visual = Sha256::new();
        let mut pictures = BTreeMap::new();
        let mut left = super::portrait::PICTURES;
        let files = self.paths().map_err(at)?;
        for name in files.names() {
            files.resolve(&path.with_file_name(name)).map_err(at)?;
        }
        let mut picture = |key: &str, visual: &mut Sha256| -> Result<Option<Arc<mvs_ui::element::LabAtlas>>, String> {
            let png = files.resolve(&path.with_extension(format!("{key}.png"))).map_err(at)?;
            if fs::symlink_metadata(&png).is_ok_and(|m| m.is_file() && m.len() <= 512 * 1024) {
                let mut bytes = Vec::new();
                fs::File::open(png)
                    .and_then(|f| f.take(512 * 1024 + 1).read_to_end(&mut bytes))
                    .map_err(|e| at(e.to_string()))?;
                if bytes.len() > 512 * 1024 {
                    return Err(at(format!("{key}.png changed while loading")));
                }
                // A broken optional icon still gets the picker's fallback. A
                // required HUD picture must have decoded below.
                visual.update(key.as_bytes());
                visual.update(Sha256::digest(&bytes));
                let Some(image) = super::portrait::decode(&bytes).ok() else { return Ok(None) };
                left = left.checked_sub(image.byte_len()).ok_or("the fighter's pictures exceed 16 MiB once decoded")?;
                return Ok(Some(Arc::new(image)));
            }
            Ok(None)
        };
        let menu_pictures = self.pictures();
        for &key in &menu_pictures {
            if let Some(image) = picture(key, &mut visual)? {
                pictures.insert(key.to_owned(), image);
            }
        }
        let costume = |id: &str, moves: &mvs_sim::package::debug::Moves, visual: &mut Sha256| {
            let alt = path.with_file_name(format!("fighter.{id}.toml"));
            visual.update(id.as_bytes());
            rig::load(&alt, moves, forms, visual).map_err(at)
        };
        let mut debug_moves = None;
        let mut rig = None;
        if m.simulation.is_some() && describe_moves {
            debug_moves = Some(Arc::new(definition.simulation_moves()));
        }
        if m.moves && (describe_moves || m.rig) {
            let err = |why: String| format!("{} {} moves: {}", m.id, path.display(), placed(&source, &why));
            let moves = mvs_sim::package::debug::describe(&source).map_err(err)?;
            if m.rig {
                if slots.is_empty() || slots.iter().any(Option::is_none) {
                    rig = Some(rig::load(path, &moves, forms, &mut visual).map_err(at)?);
                }
                for id in slots.iter().flatten() {
                    if !looks.contains_key(id) {
                        looks.insert(id.clone(), costume(id, &moves, &mut visual)?);
                    }
                }
            }
            if describe_moves {
                debug_moves = Some(Arc::new(moves));
            }
        }
        if m.rig && rig.is_none() && looks.is_empty() {
            return Err(at("rig requires moves".into()));
        }
        let presentation = if m.presentation.is_some() {
            let document = author::presentation_source(path).map_err(at)?;
            let bytes = &document.bytes;
            visual.update(b"mvs-fighter:presentation:1\0");
            visual.update((bytes.len() as u64).to_le_bytes());
            visual.update(bytes);
            let (record, source) = super::presentation::Presentation::parse(path, bytes, &m.costumes, &mut visual)
                .map_err(|why| at(document.explain(&why)))?;
            // HUD-only pictures need no matching menu row. Load them only
            // after validating the presentation and only for selected fighters.
            for icon in record.hud.pictures() {
                if !menu_pictures.contains(icon)
                    && !pictures.contains_key(icon)
                    && let Some(image) = picture(icon, &mut visual)?
                {
                    pictures.insert(icon.to_owned(), image);
                }
                if !pictures.contains_key(icon) {
                    return Err(at(format!("presentation.json: unknown HUD picture {icon}")));
                }
            }
            Some((record, source))
        } else {
            None
        };
        let selected: [u8; 32] = visual.clone().finalize().into();
        hash.update(selected);
        let visual = if check_costumes && rig.is_some() && !m.costumes.is_empty() {
            // Short-form models can each be large. Release one before decoding the next.
            let moves = debug_moves.as_deref().expect("check_all requests move descriptions");
            for look in &m.costumes {
                costume(&look.id, moves, &mut visual)?;
            }
            visual.finalize().into()
        } else {
            selected
        };
        let digest = hash.finalize().into();
        let presentation = if let Some((mut record, source)) = presentation {
            record.compile(source, &m.id, &digest).map_err(at)?;
            Some(Arc::new(record))
        } else {
            None
        };
        Ok(Entry {
            play,
            visual,
            pictures,
            slots,
            looks,
            file: path.to_owned(),
            id: m.id,
            name: m.name,
            definition,
            presentation,
            rig,
            debug_moves,
            digest,
        })
    }
}

/// A TOML error in the expanded moves, told by the move and its part: the expanded text's line is not one of the
/// creator's files. Any other error stays as it is.
fn placed(source: &str, why: &str) -> String {
    let Some((_, at)) = why.split_once("TOML parse error at line ") else { return why.into() };
    let line = at.split(',').next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let reason: Vec<&str> = at.lines().skip_while(|l| !l.contains(" | ") || !l.contains('^')).skip(1).collect();
    let before: Vec<&str> = source.lines().take(line).collect();
    let Some((start, kind)) = before.iter().enumerate().rev().find_map(|(i, l)| {
        let kind = [("[[moves]]", "move"), ("[[helpers]]", "helper"), ("[[timelines]]", "timeline")];
        kind.into_iter().find(|(header, _)| l == header).map(|(_, kind)| (i, kind))
    }) else {
        return reason.join(" ");
    };
    let own = source.lines().skip(start + 1).take_while(|l| !l.starts_with('['));
    let name = own.filter_map(|l| l.strip_prefix("name = ")).next().map_or_else(
        || (before.iter().filter(|l| **l == before[start]).count()).to_string(),
        |n| n.trim_matches('"').to_owned(),
    );
    let part = before[start + 1..].iter().rev().find(|l| l.starts_with('['));
    let part =
        part.and_then(|l| l.trim_matches(['[', ']']).split_once('.')).map_or(String::new(), |(_, p)| format!(", {p}"));
    format!("{kind} {name}{part}: {}", reason.join(" "))
}

/// The id a broken fighter gives itself, read from its first `id =` line.
fn named_id(file: &Path) -> Option<String> {
    if !fs::symlink_metadata(file).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut text = Vec::new();
    fs::File::open(file).and_then(|f| f.take(64 << 10).read_to_end(&mut text)).ok()?;
    let text = String::from_utf8_lossy(&text);
    let value = text.lines().find_map(|l| l.trim_start().strip_prefix("id")?.trim_start().strip_prefix('='))?;
    Some(value.trim_start().trim_start_matches(['"', '\'']).split(['"', '\'']).next()?.to_owned())
}

impl Catalog {
    /// The fighters in `root` and their pictures. With `on`, only those the player turned on: the others are neither
    /// listed, nor their pictures decoded, nor their faults told.
    pub(super) fn scan(root: &Path, on: Option<&BTreeSet<String>>) -> Result<Self, String> {
        let mut result = Self::headers(root, on, on.is_some())?;
        result.read_pictures(512 << 20)?;
        Ok(result)
    }

    pub(super) fn headers(root: &Path, on: Option<&BTreeSet<String>>, installed: bool) -> Result<Self, String> {
        let files = super::library::manifests(root, installed)?;
        let wanted = |id: &str| on.is_none_or(|on| on.contains(id));
        let mut result = Self::default();
        if installed && on.is_none() && fs::symlink_metadata(root.join("fighter.toml")).is_ok() {
            result.warnings.push(format!("Move {} into its own folder.", root.join("fighter.toml").display()));
        }
        let mut pending = BTreeMap::new();
        let mut duplicates = BTreeSet::new();
        for file in files {
            if file.extension().is_some_and(|s| s == "json") {
                if on.is_none() {
                    result.warnings.push(format!(
                        "{}: JSON format 1 is no longer supported, use fighter.toml format 2",
                        file.display()
                    ));
                }
                continue;
            }
            let mixed = file.parent().is_some_and(|p| mvs_pak::mods::manifest_kind(p) != Some("fighter"));
            let header =
                if mixed { Err("Keep each mod in its own folder.".to_owned()) } else { Header::read(file.clone()) };
            match header {
                Err(e) => {
                    // (the launcher names a fighter's folder by its id)
                    let folder = file.parent().and_then(Path::file_name).and_then(|n| n.to_str());
                    let id = named_id(&file)
                        .filter(|id| wanted(id))
                        .or_else(|| folder.filter(|id| wanted(id)).map(str::to_owned));
                    if let Some(id) = id {
                        if mixed {
                            duplicates.insert(id.clone());
                        }
                        result.rejected.insert(id, result.warnings.len());
                        result.warnings.push(format!("{}: {e}", file.display()).chars().take(1024).collect());
                    }
                }
                Ok(row) if !wanted(&row.id) => {}
                Ok(row) => {
                    let id = row.id.clone();
                    if let Some(previous) = pending.insert(id.clone(), row) {
                        result.rejected.insert(id.clone(), result.warnings.len());
                        result.warnings.push(format!(
                            "{} and {}: duplicate id {id}",
                            previous.file.display(),
                            pending[&id].file.display()
                        ));
                        duplicates.insert(id);
                    }
                }
            }
        }
        for id in duplicates {
            pending.remove(&id);
        }
        result.rows.extend(pending.into_values());
        Ok(result)
    }

    #[cfg(test)]
    pub(super) fn scan_with_picture_budget(root: &Path, remaining: usize) -> Result<Self, String> {
        let mut catalog = Self::headers(root, None, false)?;
        catalog.read_pictures(remaining)?;
        Ok(catalog)
    }

    fn read_pictures(&mut self, mut remaining: usize) -> Result<(), String> {
        let mut budgets = vec![super::portrait::PICTURES; self.rows.len()];
        // All 512 roster tiles together fit in 128 MiB. Load these before
        // any optional art, so large wardrobes cannot hide other fighters.
        let portraits = Arc::make_mut(&mut self.portraits);
        for (row, left) in self.rows.iter().zip(&mut budgets) {
            match row.portrait().and_then(|path| super::portrait::read_png(&path, left)) {
                Ok(Some(image)) => {
                    remaining = remaining.checked_sub(image.byte_len()).ok_or("roster portrait budget exceeded")?;
                    portraits.insert(row.id.clone(), Arc::new(image));
                }
                Ok(None) => {}
                Err(reason) => self.warnings.push(format!(
                    "{}: {reason}",
                    row.file.with_extension("portrait.png").file_name().unwrap().to_string_lossy()
                )),
            }
        }
        for (row, left) in self.rows.iter().zip(&mut budgets) {
            let Ok(files) = row.paths() else { continue };
            for icon in row.pictures() {
                if icon == "portrait" {
                    continue;
                }
                match files
                    .resolve(&row.file.with_extension(format!("{icon}.png")))
                    .and_then(|path| super::portrait::read_png(&path, left))
                {
                    Ok(Some(image)) => {
                        let Some(left) = remaining.checked_sub(image.byte_len()) else {
                            self.warnings.push(format!("{}: menu picture budget exhausted", row.id));
                            break;
                        };
                        remaining = left;
                        portraits.insert(format!("{}#{icon}", row.id), Arc::new(image));
                    }
                    Ok(None) => {}
                    Err(e) => self.warnings.push(format!("{} {icon}: {e}", row.id)),
                }
            }
        }
        Ok(())
    }

    pub(super) fn strict(root: &Path) -> Result<Self, String> {
        let index = Self::scan(root, None)?;
        if let Some(e) = index.warnings.first() {
            return Err(e.clone());
        }
        Ok(index)
    }
}

/// Live and recorded matches enforce the same limits as each fighter loads.
pub(super) struct Selection {
    active: Vec<Arc<Entry>>,
    tracks: usize,
    presentations: usize,
}

impl Selection {
    pub(super) fn new() -> Self {
        Self { active: Vec::new(), tracks: mvs_sim::package::MAX_TRACK_BYTES, presentations: 512usize << 20 }
    }

    pub(super) fn push(&mut self, entry: Arc<Entry>) -> Result<(), String> {
        self.tracks =
            self.tracks.checked_sub(entry.definition.track_bytes()).ok_or("selected fighter tracks exceed 128 MiB")?;
        if let Some(p) = &entry.presentation {
            self.presentations =
                self.presentations.checked_sub(p.owned_bytes).ok_or("selected fighter presentations exceed 512 MiB")?;
        }
        self.active.push(entry);
        Ok(())
    }

    pub(super) fn finish(self, catalog: Arc<Catalog>, setup: &MatchSetup) -> Result<Plan, String> {
        let selected = Plan(self.active.into(), catalog);
        selected.validate(setup)?;
        Ok(selected)
    }
}

impl Plan {
    pub(crate) fn portraits(&self) -> Arc<BTreeMap<String, Arc<mvs_ui::element::LabAtlas>>> {
        if !self.active() {
            return self.1.portraits.clone();
        }
        // Keep the picker's other fighters. A selected fighter may have
        // gained or lost a picture since the catalog was scanned.
        let mut out = (*self.1.portraits).clone();
        out.retain(|key, _| !self.contains(key.split_once('#').map_or(key.as_str(), |(id, _)| id)));
        for e in self.0.iter() {
            for (name, image) in &e.pictures {
                let key = if name == "portrait" { e.id.clone() } else { format!("{}#{name}", e.id) };
                out.insert(key, image.clone());
            }
        }
        Arc::new(out)
    }
    pub(crate) fn warnings(&self) -> &[String] {
        &self.1.warnings
    }

    pub(crate) fn select(&self, setup: &MatchSetup) -> Result<Self, String> {
        let mut active = Selection::new();
        for row in &self.1.rows {
            if let Some(slots) = row.slots(setup) {
                // A full presentation pins all costumes together. Only short rigs
                // load distinct sibling files for a change in the selected slots.
                let entry =
                    match self.0.iter().find(|e| e.id == row.id && (e.presentation.is_some() || e.slots == slots)) {
                        Some(e) => Arc::clone(e),
                        None => Arc::new(row.load_slots(inspector::enabled(), slots)?),
                    };
                active.push(entry)?;
            }
        }
        active.finish(self.1.clone(), setup)
    }
}

#[test]
fn menu_rows_reject_duplicate_ids_and_bound_distinct_pictures() {
    let valid = |art: serde_json::Value| {
        let mut row = serde_json::json!({"format":2, "version":1, "id":"mod.test.art", "name":"Test","simulation":1});
        row.as_object_mut().unwrap().extend(art.as_object().unwrap().clone());
        manifest(Path::new("fighter.toml"), row.to_string().into_bytes()).is_ok()
    };
    let costume = serde_json::json!({"id":"red","name":"Red"});
    let perk = serde_json::json!({"id":"Jump","name":"Jump","description":""});
    assert!(!valid(serde_json::json!({"costumes":[costume,costume]})));
    assert!(!valid(serde_json::json!({"costumes":[{"id":"default","name":"Red"}]})));
    assert!(!valid(serde_json::json!({"perks":[perk,perk]})));
    let mut skins = (1..=63)
        .map(|id| {
            serde_json::json!({
                "id":format!("skin{id}"),"name":"Skin","icon":format!("face{id}"),
                "thumb":format!("full{id}"),"local_play_portrait":format!("slot{id}")
            })
        })
        .collect::<Vec<_>>();
    // 189 costume pictures, one roster portrait, two base and 64 move icons.
    let moves = (1..=64)
        .map(|id| {
            serde_json::json!({
                "id":format!("attack{id}"),"name":"Move","description":"","icon":format!("move{id}")
            })
        })
        .collect::<Vec<_>>();
    let mut base = serde_json::json!({"icon":"base","thumb":"thumbnail"});
    assert!(valid(serde_json::json!({"costumes":skins,"move_list":moves,"default_skin":base})));
    base["local_play_portrait"] = "another".into();
    assert!(!valid(serde_json::json!({"costumes":skins,"move_list":moves,"default_skin":base})));
    skins.push(costume);
    assert!(!valid(serde_json::json!({"costumes":skins})));
}

#[test]
fn all_skin_images_are_sibling_names_and_never_paths() {
    let header = |art: serde_json::Value| {
        let mut row = serde_json::json!({"format":2, "version":1, "id":"mod.test.art", "name":"Test","simulation":1});
        row.as_object_mut().unwrap().extend(art.as_object().unwrap().clone());
        manifest(Path::new("fighter.toml"), row.to_string().into_bytes())
    };
    let (m, _, _) = header(serde_json::json!({
        "default_skin":{"icon":"base"},
        "costumes":[{"id":"a","name":"A","icon":"blue","local_play_portrait":"seat","thumb":"full","rarity":"Legendary"}]
    }))
    .unwrap();
    assert_eq!(skin_pictures(&m.default_skin, &m.costumes).collect::<Vec<_>>(), ["base", "blue", "full", "seat"]);
    for field in ["icon", "thumb", "local_play_portrait", "unknown", "rarity"] {
        let name = if field == "unknown" { "picture" } else { "../outside" };
        assert!(header(serde_json::json!({"default_skin":{(field):name}})).is_err());
        assert!(header(serde_json::json!({"costumes":[{"id":"a","name":"A",(field):name}]})).is_err());
    }
}

#[test]
fn both_digests_pin_each_simulation_file_and_its_boundary() {
    let revisions = |json: &[u8], samples: &[u8]| {
        let mut revisions = Sha256::new();
        let mut play = Sha256::new();
        revisions.update(b"manifest");
        play.update(b"gameplay");
        hash_simulation(&mut revisions, &mut play, json, samples);
        [revisions.finalize(), play.finalize()]
    };
    let base = revisions(b"{}", b" abcd");
    for changed in [revisions(b"[]", b" abcd"), revisions(b"{}", b" abce"), revisions(b"{} ", b"abcd")] {
        assert_ne!(base[0], changed[0]);
        assert_ne!(base[1], changed[1]);
    }
}
