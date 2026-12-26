//! A finite collection of package emitters. Only the player creates Cascade
//! modules. A package selects a compatible draw material from the local import.

use super::{Arc, Deserialize, EmitterData, EmitterTemplate, Player, Serialize, Value, json, parse_system};
use mvs_store::Cosmetics;

mod curves;
mod motion;
mod sheet;
mod spacing;
mod surface;
use curves::{Curve, Parameter};
pub use sheet::particle_material;
pub use surface::{Surface, surface_material};

#[cfg(test)]
pub(super) mod tests;

/// Measured in cm and seconds, with angles in turns.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackageParticles {
    emitters: Vec<Emitter>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    at: f64,
    count: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    low: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Alignment {
    #[default]
    Square,
    Rectangle,
    Velocity,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    Depth,
    Distance,
    Oldest,
    Newest,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Emitter {
    material: String,
    #[serde(default)]
    index: u16,
    mesh: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    simple_mesh: bool,
    sheet: Option<sheet::Sheet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    textures: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    surface: Option<Surface>,
    #[serde(skip_serializing_if = "Option::is_none")]
    orientation: Option<Curve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    motion: Option<motion::Motion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spacing: Option<spacing::Spacing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kill_on_deactivate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kill_on_completed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sort: Option<Sort>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    legacy_time: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    legacy_spawn: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    delay_once: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    world_velocity: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera_spawn_only: Option<bool>,
    #[serde(default)]
    ribbon: bool,
    #[serde(default)]
    local: bool,
    #[serde(default)]
    alignment: Alignment,
    duration: f64,
    #[serde(default)]
    delay: f64,
    #[serde(default)]
    repeat: bool,
    #[serde(default)]
    rate: f64,
    #[serde(default)]
    batches: Vec<Batch>,
    lifetime: Curve,
    size: Curve,
    color: Curve,
    alpha: Curve,
    #[serde(skip_serializing_if = "Option::is_none")]
    team_alpha: Option<[f64; 4]>,
    position: Option<Curve>,
    velocity: Option<Curve>,
    rotation: Option<Curve>,
    spin: Option<Curve>,
    size_scale: Option<Curve>,
    color_scale: Option<Curve>,
    alpha_scale: Option<Curve>,
    camera_offset: Option<Curve>,
    #[serde(default)]
    parameters: Vec<Parameter>,
}

impl PackageParticles {
    /// Check structure and maximum simultaneous particles without opening the store.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=16).contains(&self.emitters.len()) {
            return Err("expected 1..16 emitters".into());
        }
        let mut budget = 0.;
        let mut mesh_budget = 0.;
        for (i, e) in self.emitters.iter().enumerate() {
            let count = e.validate().map_err(|why| format!("emitters[{i}]: {why}"))?;
            if let Some(source) = e.spacing.as_ref().and_then(|s| s.source)
                && (source >= i || self.emitters[source].ribbon)
            {
                return Err(format!("emitters[{i}]: expected an earlier non-ribbon source"));
            }
            budget += count;
            if e.mesh.is_some() {
                mesh_budget += if e.simple_mesh { count * (3. / 8.) } else { count };
            }
        }
        if budget > 192. || mesh_budget > 24. {
            return Err("particle budget exceeds 192 per system or 24 mesh units".into());
        }
        Ok(())
    }

    /// A looping emitter must have a component that will stop it.
    pub fn repeats(&self) -> bool {
        self.emitters.iter().any(|e| e.repeat)
    }
}

impl Emitter {
    fn validate(&self) -> Result<f64, String> {
        if !(1..=128).contains(&self.material.len())
            || !self.material.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("expected a local particle system name for material".into());
        }
        if let Some(mesh) = &self.mesh
            && !mesh.strip_prefix("$asset/").is_some_and(|s| Cosmetics::valid_alias("mesh", s))
        {
            return Err("expected a $asset/ mesh".into());
        }
        if self.simple_mesh && self.mesh.is_none() {
            return Err("simple_mesh requires a mesh".into());
        }
        if self.world_velocity && self.velocity.is_none() {
            return Err("world_velocity requires velocity".into());
        }
        // The player advances time and wraps the emitter before it checks
        // bursts. Leave a full tick for the last batch to be sampled.
        let latest = self.duration - 1. / 60.;
        if !(0.02..=10.).contains(&self.duration)
            || !(0.0..=3.).contains(&self.delay)
            || !(0.0..=128.).contains(&self.rate)
            || self.batches.len() > 16
            || self.batches.iter().any(|b| !(0.0..=latest).contains(&b.at) || !(1..=64).contains(&b.count))
            || self.batches.iter().any(|b| b.low.is_some_and(|low| low > b.count))
            || self.batches.iter().map(|b| u32::from(b.count)).sum::<u32>() > 64
            || self.batches.windows(2).any(|p| p[0].at > p[1].at)
            || (self.batches.is_empty() && self.rate == 0. && self.spacing.is_none())
        {
            return Err("invalid duration, delay, rate or batch schedule".into());
        }
        if self.ribbon
            && (self.mesh.is_some()
                || self.local
                || !self.batches.is_empty()
                || (self.rate < 1. && self.spacing.is_none()))
        {
            return Err("a ribbon needs a world-space rate or spacing, no mesh or batches".into());
        }
        if let Some(spacing) = &self.spacing {
            if self.mesh.is_some() {
                return Err("spacing requires a sprite or ribbon".into());
            }
            spacing.check(self.ribbon)?;
        }
        if let Some(orientation) = &self.orientation {
            if self.mesh.is_none() {
                return Err("orientation requires a mesh".into());
            }
            orientation.check("orientation", 3, -3600., 3600.)?;
        }
        if let Some(motion) = &self.motion {
            motion.check(self.sheet.is_some())?;
        }
        sheet::check_slots(&self.textures, self.sheet.is_some())?;
        if let Some(surface) = self.surface {
            if self.sheet.is_some() {
                return Err("surface and sheet cannot be combined".into());
            }
            surface.check(self.mesh.is_some(), self.ribbon, &self.textures)?;
        }
        if let Some(sheet) = &self.sheet {
            if self.ribbon || self.mesh.is_some() {
                return Err("a sprite sheet requires a sprite emitter".into());
            }
            sheet.check()?;
        }
        let axes = if self.mesh.is_some() { 3 } else { 1 };
        self.lifetime.check("lifetime", 1, 0.01, 10.)?;
        self.size.check("size", 3, 0., 2048.)?;
        self.color.check("color", 3, 0., 512.)?;
        self.alpha.check("alpha", 1, 0., 512.)?;
        if let Some([lo, hi, a, b]) = self.team_alpha
            && (!self.alpha.single()
                || !(0.0..=1.).contains(&lo)
                || !(0.0..=1.).contains(&hi)
                || hi - lo < 0.0001
                || !(0.0..=512.).contains(&a)
                || !(0.0..=512.).contains(&b))
        {
            return Err("team_alpha needs a constant alpha, increasing team inputs and two outputs".into());
        }
        for (field, curve, width, max) in [
            ("position", &self.position, 3, 8192.),
            ("velocity", &self.velocity, 3, 8192.),
            ("rotation", &self.rotation, axes, 256.),
            ("spin", &self.spin, axes, 256.),
            ("size_scale", &self.size_scale, 3, 64.),
            ("color_scale", &self.color_scale, 3, 512.),
            ("alpha_scale", &self.alpha_scale, 1, 512.),
            ("camera_offset", &self.camera_offset, 1, 1024.),
        ] {
            if let Some(c) = curve {
                c.check(field, width, -max, max)?;
            }
        }
        if self.parameters.len() > 4 {
            return Err("expected at most four dynamic parameters".into());
        }
        for p in &self.parameters {
            p.check()?;
        }
        // One batch can straddle the end of each cycle. Count a full
        // cycle of overlap and include an extra tick of rate spawning.
        let life = self.lifetime.maximum();
        let cycles = if self.repeat { 1. + life / self.duration } else { 1. };
        let duration = if self.repeat { life } else { self.duration };
        let count = self.batches.iter().map(|b| f64::from(b.count)).sum::<f64>();
        if self.spacing.is_some() {
            // Movement can fill the entire allowance in one tick, even at rate zero.
            return Ok(spacing::LIMIT as f64);
        }
        Ok(count * cycles.ceil() + (self.rate * (duration + 1. / 60.)).ceil())
    }

    fn modules(&self, material: &str) -> EmitterData {
        let batches: Vec<_> = self
            .batches
            .iter()
            .map(|b| json!({"Time":b.at,"Count":b.count,"CountLow":b.low.map_or(-1, i32::from)}))
            .collect();
        let align = match self.alignment {
            Alignment::Square => "PSA_Square",
            Alignment::Rectangle => "PSA_Rectangle",
            Alignment::Velocity => "PSA_Velocity",
        };
        let mut alpha = self.alpha.table(1);
        if let Some([lo, hi, a, b]) = self.team_alpha {
            alpha["param"] = json!({"ParameterName":"Team","Constant":self.alpha.maximum(),
                "MinInput":lo,"MaxInput":hi,"MinOutput":a,"MaxOutput":b});
        }
        let sort = match self.sort {
            None => "PSORTMODE_None",
            Some(Sort::Depth) => "PSORTMODE_ViewProjDepth",
            Some(Sort::Distance) => "PSORTMODE_DistanceToView",
            Some(Sort::Oldest) => "PSORTMODE_Age_OldestFirst",
            Some(Sort::Newest) => "PSORTMODE_Age_NewestFirst",
        };
        let mut modules = vec![
            json!({"type":"Required","Material":material,"EmitterLoops":u8::from(!self.repeat),
                "EmitterDuration":self.duration,"EmitterDelay":self.delay,"bUseLegacyEmitterTime":self.legacy_time,
                "bDelayFirstLoopOnly":self.delay_once,"SortMode":sort,
                "bUseLocalSpace":self.local,"ScreenAlignment":align,
                "bKillOnDeactivate":self.kill_on_deactivate.unwrap_or(self.repeat),
                "bKillOnCompleted":self.kill_on_completed.unwrap_or(false)}),
            json!({"type":"Spawn","Rate":Curve::constant(&[self.rate]),"RateScale":Curve::constant(&[1.]),
                "BurstScale":Curve::constant(&[1.]),"BurstList":batches}),
            json!({"type":"Lifetime","Lifetime":self.lifetime.table(1)}),
            json!({"type":"Size","StartSize":self.size.table(3)}),
            json!({"type":"Color","StartColor":self.color.table(3),"StartAlpha":alpha}),
        ];
        if let Some(sheet) = &self.sheet {
            sheet.apply(&mut modules);
        }
        let mesh = self.mesh.is_some();
        if let Some(c) = &self.orientation {
            modules.push(json!({"type":"TypeDataMesh","RollPitchYawRange":c.table(3)}));
        }
        if self.ribbon || self.spacing.is_some() {
            // Disable distance subdivision. A package can move the emitter
            // arbitrarily far in one tick, including across a teleport.
            spacing::apply(&mut modules, self.spacing.as_ref(), self.ribbon);
        }
        let axes = if mesh { 3 } else { 1 };
        if let Some(p) = &self.position {
            modules.push(json!({"type":"Location","StartLocation":p.table(3)}));
        }
        if let Some(v) = &self.velocity {
            modules.push(json!({"type":"Velocity","StartVelocity":v.table(3),"bInWorldSpace":self.world_velocity}));
        }
        if let Some(r) = &self.rotation {
            let ty = if mesh { "MeshRotation" } else { "Rotation" };
            modules.push(json!({"type":ty,"StartRotation":r.table(axes)}));
        }
        if let Some(s) = &self.spin {
            let ty = if mesh { "MeshRotationRate" } else { "RotationRate" };
            modules.push(json!({"type":ty,"StartRotationRate":s.table(axes)}));
        }
        if let Some(motion) = &self.motion {
            motion.apply_size(&mut modules);
        }
        if let Some(s) = &self.size_scale {
            modules.push(json!({"type":"SizeMultiplyLife","LifeMultiplier":s.table(3)}));
        }
        if self.color_scale.is_some() || self.alpha_scale.is_some() {
            let color = self.color_scale.as_ref().map_or_else(|| Curve::constant(&[1.; 3]), |c| c.table(3));
            let alpha = self.alpha_scale.as_ref().map_or_else(|| Curve::constant(&[1.]), |c| c.table(1));
            modules.push(json!({"type":"ColorScaleOverLife","ColorScaleOverLife":color,"AlphaScaleOverLife":alpha}));
        }
        if let Some(c) = &self.camera_offset {
            modules.push(json!({"type":"CameraOffset","CameraOffset":c.table(1),
                "bSpawnTimeOnly":self.camera_spawn_only.unwrap_or(true)}));
        }
        if !self.parameters.is_empty() {
            let params: Vec<_> = self.parameters.iter().map(Parameter::value).collect();
            modules.push(json!({"type":"ParameterDynamic","DynamicParams":params}));
        }
        if let Some(motion) = &self.motion {
            motion.apply(&mut modules);
        }
        EmitterData {
            name: "package".into(),
            mesh: None,
            legacy_spawning: Some(self.legacy_spawn),
            index: None,
            modules,
        }
    }
}

impl Player {
    /// All references resolve against this match. The local name and the
    /// revision-qualified path both identify the same emitter collection.
    pub fn register_particles(&mut self, path: &str, def: &PackageParticles) -> Result<(), String> {
        def.validate()?;
        let alias = self.available_burst(path)?;
        let (prefix, _) = path.rsplit_once('/').ok_or("invalid particle path")?;
        let mut emitters = Vec::new();
        for (i, e) in def.emitters.iter().enumerate() {
            let mut t = self.package_emitter(prefix, e).map_err(|why| format!("{alias}.emitters[{i}]: {why}"))?;
            t.name = format!("package{i}");
            t.package_limit = e.spacing.as_ref().map(|_| spacing::LIMIT);
            emitters.push(Arc::new(t));
        }
        self.publish_burst(path, alias, emitters);
        Ok(())
    }

    fn package_emitter(&self, prefix: &str, e: &Emitter) -> Result<EmitterTemplate, String> {
        let source = self.index.systems.get(&e.material).ok_or_else(|| format!("unknown system {}", e.material))?;
        let entry = format!("{}{}", self.dir, source.path);
        let bytes = self.particles.bytes(&entry).map_err(|why| why.to_string())?;
        let system = parse_system(&entry, &bytes).map_err(|why| why.to_string())?;
        let imported = system.system.emitters.get(usize::from(e.index)).ok_or("missing material emitter")?;
        let material = if e.ribbon {
            imported
                .modules
                .iter()
                .find(|m| m["type"] == "TypeDataRibbon")
                .and_then(|_| imported.modules.iter().find(|m| m["type"] == "Required"))
                .and_then(|m| m["Material"].as_str())
        } else if e.mesh.is_some() {
            imported
                .mesh
                .as_ref()
                .and_then(|_| imported.modules.iter().find(|m| m["type"] == "Required"))
                .and_then(|m| m["Material"].as_str())
        } else {
            super::sprite_material(imported)
        }
        .filter(|m| self.materials.has(m.split('?').next().unwrap_or("")))
        .ok_or("expected an installed emitter with the same draw kind")?;
        let mesh = e
            .mesh
            .as_ref()
            .map(|name| {
                let path = format!("{prefix}/{}", &name["$asset/".len()..]);
                let data = self.meshes.bytes(&path).map_err(|why| why.to_string())?;
                let extent = static_mesh(&path, &data, e.simple_mesh)?;
                Ok::<_, String>((Arc::<str>::from(path), extent))
            })
            .transpose()?;
        let material = if let Some(surface) = e.surface {
            std::borrow::Cow::Owned(surface.bind(self, prefix, material, &e.textures)?)
        } else {
            sheet::bind(self, prefix, material, e.sheet.as_ref(), &e.textures)?
        };
        Ok(EmitterTemplate::new(&e.modules(&material), mesh))
    }
}

fn static_mesh(path: &str, bytes: &[u8], simple: bool) -> Result<[f64; 3], String> {
    let extent = crate::data::mesh_extent(path, bytes).map_err(|why| why.to_string())?;
    // mesh_extent already checked the container header and its length.
    let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    #[derive(Deserialize)]
    struct Mesh {
        skeleton: Option<serde::de::IgnoredAny>,
        lods: Vec<Lod>,
    }
    #[derive(Deserialize)]
    struct Lod {
        vertices: usize,
        sections: Vec<Section>,
    }
    #[derive(Deserialize)]
    struct Section {
        count: u32,
    }
    let h: Mesh = serde_json::from_slice(&bytes[8..8 + len]).map_err(|e| e.to_string())?;
    let (vertices, sections, indices) = if simple { (16, 1, 48) } else { (2048, 4, 12_288) };
    if h.skeleton.is_some()
        || !h.lods.first().is_some_and(|lod| {
            (1..=vertices).contains(&lod.vertices)
                && (1..=sections).contains(&lod.sections.len())
                && lod.sections.iter().map(|s| u64::from(s.count)).sum::<u64>() <= indices
        })
    {
        return Err(format!("{path}: expected a small static mesh"));
    }
    Ok(extent)
}
