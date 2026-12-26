//! Offline Lab only. Read one bounded, flat directory, never paths supplied by a manifest.
//! Keep the validated definitions and the identity of their exact bytes together.
pub(crate) mod inspector;
use crate::app::{MatchKind, Shell};
use mvs_sim::{MatchSetup, package::Definition};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    id: String,
    version: u32,
    name: String,
    #[serde(default)]
    guards: Vec<mvs_sim::package::Guard>,
    #[serde(default)]
    state: Vec<mvs_sim::package::Slot>,
    #[serde(default)]
    moves: bool,
    #[serde(flatten)]
    profile: mvs_sim::package::Profile,
    #[serde(default)]
    requires: Vec<Dependency>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    id: String,
    version: u32,
}

#[derive(Clone, Debug)]
struct Entry {
    id: String,
    name: String,
    file: std::path::PathBuf,
    definition: Definition,
    debug_moves: Option<Arc<mvs_sim::package::debug::Moves>>,
    digest: [u8; 32],
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan(Arc<[Entry]>);

impl PartialEq for Plan {
    fn eq(&self, other: &Self) -> bool {
        self.0.iter().map(|e| e.digest).eq(other.0.iter().map(|e| e.digest))
    }
}

pub(crate) fn offline(sh: &Shell) -> bool {
    !sh.online.as_ref().is_some_and(|h| h.borrow().lab_queue().is_some())
}

impl Plan {
    fn read(root: &Path) -> Result<Self, String> {
        let mut files = Vec::new();
        for file in fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))? {
            let entry = file.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path.extension().is_none_or(|s| s != "json") {
                continue;
            }
            // Bound total catalog memory before parsing contents.
            if files.len() >= 512 {
                return Err("at most 512 package files".into());
            }
            let label = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if !entry.file_type().is_ok_and(|t| t.is_file())
                || label.is_empty()
                || label.len() > 80
                || !label.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
            {
                return Err(format!("invalid package path {}", path.display()));
            }
            files.push(path);
        }
        files.sort();
        let mut pending = BTreeMap::new();
        for path in files {
            let at = |e: String| format!("{}: {e}", path.display());
            let mut bytes = Vec::new();
            fs::File::open(&path)
                .and_then(|f| f.take(1_048_577).read_to_end(&mut bytes))
                .map_err(|e| at(e.to_string()))?;
            if bytes.len() > 1_048_576 {
                return Err(at("manifest exceeds 1 MiB".into()));
            }
            let m: Manifest = serde_json::from_slice(&bytes).map_err(|e| at(e.to_string()))?;
            if m.format != 1
                || m.version == 0
                || m.name.trim() != m.name
                || m.name.is_empty()
                || m.name.chars().count() > 24
                || m.name.chars().any(char::is_control)
            {
                return Err(at("invalid format, version or name".into()));
            }
            let definition =
                Definition::new(&m.id, m.profile).and_then(|d| d.with_state(m.state, m.guards)).map_err(at)?;
            let mut hash = Sha256::new();
            hash.update(u64::try_from(bytes.len()).expect("bounded manifest").to_le_bytes());
            hash.update(&bytes);
            let mut debug_moves = None;
            let definition = if m.moves {
                let script = path.with_extension("toml");
                let err = |why: String| format!("{} {} moves: {why}", m.id, script.display());
                if !fs::symlink_metadata(&script).is_ok_and(|v| v.is_file()) {
                    return Err(err("expected a regular file".into()));
                }
                let mut source = String::new();
                fs::File::open(&script)
                    .and_then(|f| f.take(1_048_577).read_to_string(&mut source))
                    .map_err(|why| err(why.to_string()))?;
                hash.update(source.as_bytes());
                let def = definition.with_moves(&source).map_err(err)?;
                if inspector::enabled() {
                    debug_moves = Some(Arc::new(mvs_sim::package::debug::describe(&source).map_err(err)?));
                }
                def
            } else {
                definition
            };
            let mut seen = BTreeSet::new();
            for dep in &m.requires {
                if !mvs_data::is_package_key(&dep.id) || !seen.insert(&dep.id) {
                    return Err(at(format!("invalid or repeated requirement {}", dep.id)));
                }
            }
            let entry = Entry {
                file: path.clone(),
                id: m.id.clone(),
                name: m.name,
                definition,
                debug_moves,
                digest: hash.finalize().into(),
            };
            if pending.insert(m.id.clone(), (entry, m.version, m.requires)).is_some() {
                return Err(at(format!("duplicate id {}", m.id)));
            }
        }
        for (id, (_, _, deps)) in &pending {
            for dep in deps {
                if !pending.get(&dep.id).is_some_and(|(_, v, _)| *v == dep.version) {
                    return Err(format!("{id} requires {} version {}", dep.id, dep.version));
                }
            }
        }
        let mut ordered = Vec::new();
        while !pending.is_empty() {
            let Some(key) = pending
                .iter()
                .find(|(_, (_, _, deps))| deps.iter().all(|d| !pending.contains_key(&d.id)))
                .map(|(k, _)| k.clone())
            else {
                return Err(format!("dependency cycle among {:?}", pending.keys()));
            };
            ordered.push(pending.remove(&key).unwrap().0);
        }
        Ok(Self(ordered.into()))
    }

    fn installed() -> Result<Self, String> {
        std::env::var_os("MVS_LAB_FIGHTERS").map_or_else(|| Ok(Self::default()), |p| Self::read(Path::new(&p)))
    }

    pub fn for_start(sh: &Shell, kind: &MatchKind, setup: &MatchSetup) -> Result<Self, String> {
        let picked = setup.players.iter().any(|p| p.character.as_deref().is_some_and(mvs_data::is_package_key));
        if !matches!(kind, MatchKind::Lab { .. }) || !offline(sh) {
            if picked {
                return Err("package fighters require the offline Lab".into());
            }
            return Ok(Self::default());
        }
        let plan = match Self::installed() {
            Ok(plan) => plan,
            Err(e) if !picked => {
                eprintln!("Lab fighters: {e}");
                return Ok(Self::default());
            }
            Err(e) => return Err(e),
        };
        plan.validate(setup)?;
        Ok(plan)
    }

    fn validate(&self, setup: &MatchSetup) -> Result<(), String> {
        for p in &setup.players {
            if let Some(k) = p.character.as_deref().filter(|k| mvs_data::is_package_key(k))
                && (p.bot || !self.contains(k))
            {
                return Err(format!("{k} needs an installed package and a human Lab slot"));
            }
        }
        Ok(())
    }
    pub fn contains(&self, k: &str) -> bool {
        self.0.iter().any(|e| e.id == k)
    }
    pub fn definitions(
        &self,
        setup: &MatchSetup,
        store: &mvs_store::Store,
        data: &mut mvs_data::GameData,
    ) -> Result<Vec<Definition>, String> {
        if !setup.players.iter().any(|p| p.character.as_deref().is_some_and(|k| self.contains(k))) {
            return Ok(Vec::new());
        }
        let base = store.base();
        let path = mvs_data::path::BUFF_DEFAULTS;
        if base.kind(mvs_data::KIND).map_err(|why| why.to_string())?.has(path) {
            data.buff_defaults = Some(mvs_data::shared(&base, path).map_err(|why| why.to_string())?);
        }
        let sources = self
            .0
            .iter()
            .any(|e| e.definition.needs_contacts())
            .then(|| mvs_data::ContactSources::read(&base))
            .transpose()
            .map_err(|e| e.to_string())?;
        self.0
            .iter()
            .map(|e| {
                let mut definition = e.definition.clone();
                if let Some(s) = &sources {
                    definition
                        .resolve_contacts(data, s)
                        .map_err(|why| format!("{} {}: {why}", e.id, e.file.with_extension("toml").display()))?;
                }
                definition.validate_buffs(data).map_err(|why| format!("{} {}: {why}", e.id, e.file.display()))?;
                definition
                    .validate_effects(data)
                    .map_err(|why| format!("{} {}: {why}", e.id, e.file.with_extension("toml").display()))?;
                Ok(definition)
            })
            .collect()
    }
    pub fn roster(&self) -> Vec<mvs_ui::bundle::RosterEntry> {
        self.0
            .iter()
            .map(|e| mvs_ui::bundle::RosterEntry {
                slug: e.id.clone(),
                fighter: Some(e.id.clone()),
                display_name: e.name.clone(),
                portrait: e.id.clone(),
                difficulty: "Medium".into(),
                ..Default::default()
            })
            .collect()
    }
}

pub fn draw(w: &mvs_sim::World, poser: &mvs_view::ViewPoser, c: &mut mvs_ui::canvas::Canvas<'_>, alpha: f32) {
    use mvs_sim::fighter;
    for &id in &w.players {
        let f = w.fighter(id);
        let key = w.names.str(f.ch);
        if f.life.dead != 0.0 || !mvs_data::is_package_key(key) {
            continue;
        }
        let b = &f.body;
        let Some(point) = poser.hud_point(w, id, alpha) else { continue };
        let (x, y) = (point.x, point.y);
        let Some(center) = c.to(x, y, 0.0) else { continue };
        let scale =
            [c.px(x, y, 0.0, f64::from(fighter::cap_radius(w, id))) / 40., c.px(x, y, 0.0, point.mesh_scale) / 90.];
        let stride = (f64::from(w.flow.tick) * 0.32).sin() * f64::from(b.vx.abs()).min(600.) / 90.;
        mvs_ui::lab_body::draw(c, key, center, scale, f64::from(b.facing_dir), stride, fighter::in_hitstun(w, id));
    }
    draw_shots(w, c, f64::from(alpha));
}

/// The packages' own shots and waves. A `pulses` wave has no ball: its contacts are elsewhere than the actor.
fn draw_shots(w: &mvs_sim::World, c: &mut mvs_ui::canvas::Canvas<'_>, alpha: f64) {
    use mvs_sim::actors::{ProjectileClass, projectile as pj};
    let mut shapes = Vec::new();
    for (_, p) in w.actors.projectiles.iter() {
        let Some(owner) = p.owner.filter(|_| p.class == ProjectileClass::Authored && !p.dead) else { continue };
        if pj::class_p(w, p).contains_key("pulses") {
            continue;
        }
        let back = |prev: f32, now: f32| f64::from(prev - now) * (1. - alpha);
        let (dx, dy) = (back(p.prev_x, p.x), back(p.prev_y, p.y));
        shapes.clear();
        pj::hit_shapes(w, p, &mut shapes);
        for s in &shapes {
            let (x, y) = (f64::from(s.x) + dx, f64::from(s.y) + dy);
            let Some(center) = c.to(x, y, 0.) else { continue };
            let radius = c.px(x, y, 0., f64::from(s.r));
            mvs_ui::lab_body::shot(c, w.names.str(w.fighter(owner).ch), center, radius);
        }
    }
}

#[cfg(test)]
mod tests;
