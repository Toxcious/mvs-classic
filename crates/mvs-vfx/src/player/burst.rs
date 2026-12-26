//! A package burst is one sprite emitter with one batch. Only its draw material comes from
//! an installed sprite. No module lists, distribution tables or shader references come from the package.

use super::{Attachment, IndexMap, Player, SystemId, SystemTemplate};
use crate::data::{EmitterData, parse_system};
use crate::template::EmitterTemplate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

mod particles;
pub use particles::{PackageParticles, Surface, particle_material, surface_material};

#[cfg(test)]
mod tests;

const MAX_SYSTEMS: usize = 512;
const MAX_LIVE: usize = 256;

/// A preview can outlive an edit to the package. Keep its aliases on
/// the mounted revision, separate from the level and the match.
#[derive(Debug)]
pub struct PreviewSystems {
    aliases: IndexMap<String, Arc<SystemTemplate>>,
    imports: IndexMap<String, Option<super::Loaded>>,
}

impl Player {
    pub fn into_preview_systems(self) -> PreviewSystems {
        PreviewSystems { aliases: self.bursts, imports: self.templates }
    }

    /// Look up the package notify on its own view. The level player
    /// still owns the live system, its draw order and the particle budget.
    pub fn spawn_preview(
        &mut self,
        preview: &PreviewSystems,
        alias: &str,
        at: &Attachment,
        params: &[(&str, f64)],
    ) -> Option<SystemId> {
        if self.live_packages >= MAX_LIVE {
            return None;
        }
        if alias.starts_with('$') {
            let t = preview.aliases.get(alias)?;
            return Some(self.attach_template(t.clone(), vec![None; t.emitters.len()], at, 1., params));
        }
        // Use the template verified by this preview's worker. Never resolve
        // an arbitrary name through the level player or its match bindings.
        let loaded = preview.imports.get(alias)?.as_ref()?;
        let previous = std::mem::replace(&mut self.spawn_package, true);
        let id = self.attach_template(loaded.t.clone(), loaded.sections.clone(), at, 1., params);
        self.spawn_package = previous;
        Some(id)
    }
}

fn white() -> [f64; 4] {
    [1.; 4]
}

/// One short burst, measured in seconds and centimetres. The material names an indexed
/// particle system whose first sprite supplies its material and draw context.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteBurst {
    pub material: String,
    pub count: u16,
    pub lifetime: f64,
    pub size: f64,
    #[serde(default)]
    pub velocity: [f64; 3],
    /// Independent variation either side of each velocity component, in cm/s.
    #[serde(default)]
    pub spread: f64,
    /// Linear RGBA. Alpha fades to zero over the particle's life.
    #[serde(default = "white")]
    pub color: [f64; 4],
}

pub(super) fn local(name: &str) -> bool {
    name.starts_with("$mod.") || name.starts_with("/UserModel/mod.")
}

impl SpriteBurst {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=128).contains(&self.material.len())
            || !self.material.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("burst material needs an indexed sprite system name".into());
        }
        if !(1..=64).contains(&self.count)
            || !(0.02..=3.).contains(&self.lifetime)
            || !(0.01..=512.).contains(&self.size)
            || !(0.0..=5000.).contains(&self.spread)
            || !self.velocity.iter().all(|v| (-5000.0..=5000.).contains(v))
            || !self.color.iter().all(|v| (0.0..=1.).contains(v))
        {
            return Err("burst count, lifetime, size, velocity, spread or color outside limits".into());
        }
        Ok(())
    }

    fn emitter(&self, material: &str) -> EmitterTemplate {
        // The same lookup tables the player samples for imported emitters. One sample for
        // a constant, two vectors at the same time for a range, two times for the alpha fade.
        let constant = |v: &[f64]| json!({"table":{"op":1,"n":1,"st":v.len(),"sub":0,"ts":0,"tb":0,"v":v}});
        let velocity = if self.spread == 0. {
            constant(&self.velocity)
        } else {
            let lo = self.velocity.map(|x| x - self.spread);
            let hi = self.velocity.map(|x| x + self.spread);
            let values = [lo, hi].concat();
            json!({"table":{"op":2,"n":1,"st":6,"sub":3,"ts":0,"tb":0,"v":values}})
        };
        let data = EmitterData {
            name: "burst".into(),
            mesh: None,
            legacy_spawning: None,
            index: None,
            modules: vec![
                json!({"type":"Required","Material":material,"EmitterLoops":1,"EmitterDuration":self.lifetime}),
                json!({"type":"Spawn","BurstScale":constant(&[1.]),"BurstList":[{"Time":0,"Count":self.count,"CountLow":-1}]}),
                json!({"type":"Lifetime","Lifetime":constant(&[self.lifetime])}),
                json!({"type":"Size","StartSize":constant(&[self.size;3])}),
                json!({"type":"Velocity","StartVelocity":velocity}),
                json!({"type":"ColorOverLife","ColorOverLife":constant(&self.color[..3]),
                    "AlphaOverLife":{"table":{"op":1,"n":2,"st":1,"sub":0,"ts":1,"tb":0,"v":[self.color[3],0]}}}),
            ],
        };
        EmitterTemplate::new(&data, None)
    }
}

fn sprite_material(e: &EmitterData) -> Option<&str> {
    fn ty(m: &Value) -> &str {
        m["type"].as_str().unwrap_or("")
    }
    if e.mesh.is_some() || e.modules.iter().any(|m| ty(m).starts_with("TypeData")) {
        return None;
    }
    e.modules.iter().find(|m| ty(m) == "Required")?["Material"].as_str()
}

// EmitterLoops only determines when spawning stops. A Lifetime module
// sampling zero leaves OneOverMaxLifetime zero, so a particle never ages.
pub(super) fn finite_lifetime(e: &EmitterTemplate) -> bool {
    e.lifetime.is_some()
        && e.mods.iter().all(|m| {
            let crate::template::Module::Lifetime { lifetime } = m else { return true };
            lifetime.curve.is_none()
                && lifetime.param.is_none()
                && lifetime.table.as_ref().is_some_and(|t| {
                    !t.v.is_empty() && t.v.iter().all(|x| (f64::from(f32::MIN_POSITIVE)..=600.).contains(x))
                })
        })
}

impl Player {
    /// An imported system used without a component to destroy it must
    /// exhaust its emitters and every particle must age on its own.
    pub fn package_one_shot(&mut self, system: &str) -> bool {
        self.template(system).is_some_and(|(t, _)| {
            !t.emitters.is_empty() && t.emitters.iter().all(|e| e.loops > 0. && finite_lifetime(e))
        })
    }

    fn available_burst(&self, path: &str) -> Result<String, String> {
        let (owner, name) = mvs_store::Cosmetics::split_path(path)
            .filter(|(_, s)| s.len() <= 64 && !s.contains('/'))
            .ok_or("invalid package burst path")?;
        let alias = format!("${owner}/{name}");
        if self.bursts.len() >= MAX_SYSTEMS * 2
            || [path, &alias].iter().any(|&s| self.bursts.contains_key(s) || self.locate(s).is_some())
        {
            return Err(format!("duplicate or excessive burst {alias}"));
        }
        Ok(alias)
    }

    /// Install one package's emitters together. Registration only appends
    /// new paths and aliases, so a failed load can undo all its additions.
    pub fn register_package<'a>(
        &mut self,
        particles: impl IntoIterator<Item = (&'a str, &'a PackageParticles)>,
        bursts: impl IntoIterator<Item = (&'a str, &'a SpriteBurst)>,
    ) -> Result<(), String> {
        fn error(field: &str, path: &str, why: &str) -> String {
            let name = path.rsplit('/').next().unwrap_or(path);
            format!("{field}.{name}: {why}")
        }
        let mark = self.bursts.len();
        let result = particles
            .into_iter()
            .try_for_each(|(path, def)| {
                self.register_particles(path, def).map_err(|why| error("particles", path, &why))
            })
            .and_then(|()| {
                bursts.into_iter().try_for_each(|(path, def)| {
                    self.register_burst(path, def).map_err(|why| error("bursts", path, &why))
                })
            });
        if result.is_err() {
            self.bursts.truncate(mark);
        }
        result
    }

    /// Register the revision-qualified template and its package-local event name together.
    pub fn register_burst(&mut self, path: &str, def: &SpriteBurst) -> Result<(), String> {
        def.validate()?;
        let alias = self.available_burst(path)?;
        let source = self.index.systems.get(&def.material).ok_or_else(|| format!("{alias}: unknown sprite system"))?;
        let entry = format!("{}{}", self.dir, source.path);
        let bytes = self.particles.bytes(&entry).map_err(|why| why.to_string())?;
        let system = parse_system(&entry, &bytes).map_err(|why| why.to_string())?;
        let material = system
            .system
            .emitters
            .iter()
            .find_map(sprite_material)
            .filter(|m| self.materials.has(m.split('?').next().unwrap_or("")))
            .ok_or_else(|| format!("{alias}: {} needs a sprite with a material", def.material))?;
        self.publish_burst(path, alias, vec![Arc::new(def.emitter(material))]);
        Ok(())
    }

    fn publish_burst(&mut self, path: &str, alias: String, emitters: Vec<Arc<EmitterTemplate>>) {
        let t = Arc::new(SystemTemplate {
            name: path.into(),
            emitters,
            fixed_box: None,
            warmup: 0.,
            warmup_rate: 0.,
            orient_z: false,
        });
        self.bursts.insert(path.into(), t.clone());
        self.bursts.insert(alias, t);
    }

    /// A reused level keeps the level's systems and drops the previous match's package bindings.
    pub fn clear_bursts(&mut self) {
        for k in (0..self.live.len()).rev() {
            if self.slots[self.live[k] as usize].sys.as_ref().is_some_and(|s| s.sys.package) {
                self.remove_live(k);
            }
        }
        self.bursts.clear();
    }

    pub(super) fn spawn_template(&mut self, system: &str) -> Option<(Arc<SystemTemplate>, Vec<Option<u32>>)> {
        if (self.spawn_package || local(system)) && self.live_packages >= MAX_LIVE {
            return None;
        }
        self.template(system)
    }
}
