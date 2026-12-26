//! A package can bind Cascade templates from the local store. The checked
//! transforms stay in the renderer. The sim's actor names already identify the
//! source package after an ally grant, a reflection or a rethrow.

use super::{Fx, IDENTITY, SystemId, V3};
use indexmap::IndexMap;
use mvs_data::{Props, Value, fighter::ActorDef};
use mvs_sim::{Event, World, names::Name};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod attachments;
mod indicators;
mod systems;
use systems::Systems;

/// Optional `effects` block in a fighter's presentation. Templates are short
/// names from the installed particles kind or `$name` from this block's bursts.
/// Location is in cm and angles in degrees.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageEffects {
    bursts: BTreeMap<String, mvs_vfx::SpriteBurst>,
    particles: BTreeMap<String, mvs_vfx::player::PackageParticles>,
    status: BTreeMap<String, Vec<Socket>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    indicators: Vec<indicators::Indicator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    satchel: Option<Vec<String>>,
    shots: BTreeMap<String, Trail>,
    throw: Option<Trail>,
    heavy: Option<Trail>,
    burst: Option<Trail>,
    activation: Option<Activation>,
    wave: Option<Wave>,
    pickup: Option<Glow>,
    rage: Option<Rage>,
    on_hit: Option<Grant>,
}

fn ones() -> V3 {
    [1.; 3]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Transform {
    #[serde(default)]
    location: V3,
    #[serde(default)]
    rotation: V3,
    #[serde(default = "ones")]
    scale: V3,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Trail {
    template: String,
    parent: Option<Transform>,
    effect: Transform,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Activation {
    template: String,
    scale: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Glow {
    template: String,
    parent: Transform,
    offset: V3,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Wave {
    stages: [String; 4],
    decal: Option<GroundMark>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct GroundMark {
    location: V3,
    extent: V3,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rage {
    eyes: Option<String>,
    #[serde(default = "ones")]
    eye_scale: V3,
    aura: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Socket {
    template: String,
    socket: String,
    #[serde(default = "ones")]
    scale: V3,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Grant {
    applied: Vec<Socket>,
    removed: Vec<Socket>,
}

fn check_vector(path: &str, v: V3, lo: f64, hi: f64) -> Result<(), String> {
    if v.iter().any(|x| !(lo..=hi).contains(x)) {
        return Err(format!("effects.{path}: expected three numbers in {lo}..{hi}"));
    }
    Ok(())
}

fn check_transform(path: &str, t: &Transform) -> Result<(), String> {
    check_vector(&format!("{path}.location"), t.location, -65535., 65535.)?;
    check_vector(&format!("{path}.rotation"), t.rotation, -3600., 3600.)?;
    check_vector(&format!("{path}.scale"), t.scale, 0.0001, 1000.)
}

fn asset(path: &str, name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 256
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(format!("effects.{path}: expected a local template or socket name"));
    }
    Ok(())
}

impl PackageEffects {
    fn template(&self, path: &str, name: &str) -> Result<(), String> {
        let Some(local) = name.strip_prefix('$') else { return asset(path, name) };
        if self.bursts.contains_key(local) || self.particles.contains_key(local) {
            Ok(())
        } else {
            Err(format!("effects.{path}: unknown burst or particle system {name}"))
        }
    }

    /// Validate every binding without opening the player's store.
    pub fn validate(&self) -> Result<(), String> {
        self.check_attachments()?;
        self.check_indicators()?;
        if self.bursts.len() > 32 {
            return Err("effects.bursts: expected at most 32 definitions".into());
        }
        for (name, def) in &self.bursts {
            if name.len() > 64 {
                return Err("effects.bursts: expected names of at most 64 bytes".into());
            }
            asset("bursts", name)?;
            def.validate().map_err(|why| format!("effects.bursts.{name}: {why}"))?;
        }
        for (role, trail) in [("throw", &self.throw), ("heavy", &self.heavy), ("burst", &self.burst)] {
            let Some(t) = trail else { continue };
            self.template(&format!("{role}.template"), &t.template)?;
            if let Some(parent) = &t.parent {
                check_transform(&format!("{role}.parent"), parent)?;
            }
            check_transform(&format!("{role}.effect"), &t.effect)?;
        }
        if let Some(a) = &self.activation {
            self.template("activation.template", &a.template)?;
            if !(0.0001..=1000.).contains(&a.scale) {
                return Err("effects.activation.scale: expected 0.0001..1000".into());
            }
        }
        if let Some(g) = &self.pickup {
            self.template("pickup.template", &g.template)?;
            check_transform("pickup.parent", &g.parent)?;
            check_vector("pickup.offset", g.offset, -65535., 65535.)?;
        }
        if let Some(w) = &self.wave {
            for (i, stage) in w.stages.iter().enumerate() {
                self.template(&format!("wave.stages[{i}]"), stage)?;
            }
            if let Some(d) = &w.decal {
                check_vector("wave.decal.location", d.location, -65535., 65535.)?;
                check_vector("wave.decal.extent", d.extent, 0.0001, 65535.)?;
            }
        }
        if let Some(r) = &self.rage {
            check_vector("rage.eye_scale", r.eye_scale, 0.0001, 1000.)?;
            if let Some(name) = &r.eyes {
                self.template("rage.eyes", name)?;
            }
            if let Some(name) = &r.aura {
                self.template("rage.aura", name)?;
            }
        }
        if let Some(g) = &self.on_hit {
            for (phase, rows) in [("applied", &g.applied), ("removed", &g.removed)] {
                if rows.len() > 8 {
                    return Err(format!("effects.on_hit.{phase}: at most eight attachments"));
                }
                for (i, row) in rows.iter().enumerate() {
                    let at = format!("on_hit.{phase}[{i}]");
                    self.template(&format!("{at}.template"), &row.template)?;
                    asset(&format!("{at}.socket"), &row.socket)?;
                    check_vector(&format!("{at}.scale"), row.scale, 0.0001, 1000.)?;
                }
            }
        }
        Ok(())
    }
}

// Keep the component tree local to this view. Only these two edges can
// reach attach_parent, which also handles the built-in projectiles.
fn vector(keys: [&str; 3], v: V3) -> Value {
    Value::Obj(keys.into_iter().zip(v).map(|(k, x)| (k.into(), Value::Num(x))).collect())
}

fn xyz(v: V3) -> Value {
    vector(["X", "Y", "Z"], v)
}

impl Transform {
    fn component(&self, parent: &str) -> Props {
        [
            ("AttachParent".into(), Value::Str(parent.into())),
            ("RelativeLocation".into(), xyz(self.location)),
            ("RelativeRotation".into(), vector(["Pitch", "Yaw", "Roll"], self.rotation)),
            ("RelativeScale3D".into(), xyz(self.scale)),
        ]
        .into()
    }
}

#[derive(Default)]
pub(super) struct Effects {
    pub(super) actors: IndexMap<String, Arc<ActorDef>>,
    pub(super) satchels: IndexMap<String, Vec<String>>,
    pub(super) rage: IndexMap<String, Props>,
    systems: BTreeSet<String>,
    grants: IndexMap<Name, Arc<Grant>>,
    local_grants: IndexMap<String, IndexMap<Name, Arc<Grant>>>,
    indicators: indicators::Indicators,
    live: IndexMap<(i32, Name), Vec<SystemId>>,
}

impl Effects {
    // Attribute each request to its source. Imported templates may also play
    // on stock fighters at the same time and must keep their usual limits.
    pub(super) fn requested(&self, w: &World, e: &Event) -> bool {
        if self.rage.is_empty() {
            return false;
        }
        match *e {
            Event::HitVfx { override_vfx: Some(name), .. } => {
                w.names.str(name).starts_with(mvs_sim::package::IMPORTED_HIT)
            }
            Event::ActorVfx { actor, n, on: true, .. } => {
                use mvs_sim::actors::{actor_montage::montage_of, classes::scripted_class, world_actor::actor_cls};
                // The creator's actor timeline survives reflection. A pawn
                // can have a montage of the same name with different cues.
                let Some(a) = super::shared::actor_vfx::actor_of(w, actor) else { return false };
                let Some(cls) = actor_cls(w, a) else { return false };
                let Some((_, _, key)) = scripted_class(w.names.str(cls)) else { return false };
                self.rage.contains_key(key)
                    && montage_of(&w.data, w, a, w.names.str(n.montage))
                        .and_then(|m| m.notifies.get(n.index as usize))
                        .is_some()
            }
            Event::NotifyVfx { fighter, n, on: true, .. } | Event::ParticleNotify { fighter, n, on: true, .. } => {
                let Some(f) = w.by_id(fighter) else { return false };
                let d = w.char_data(f);
                let clip = w.names.str(n.montage);
                if d.fighter.montages.contains_key(clip) || d.def.seq_notifies.contains_key(clip) {
                    return mvs_sim::package::has_simulation(d);
                }
                // Disguise and polymorph can read another fighter's timeline.
                mvs_sim::fighter::anim::montages::notify_owner_data(&w.data, w, f, n).pawn.contains_key("@simulation")
            }
            Event::ProjectileDeath { cls, .. } | Event::ShockwaveVfx { cls, .. } => {
                w.names.str(cls).split_once('#').is_some_and(|(_, key)| self.rage.contains_key(key))
            }
            Event::ItemFx { cls, .. } => w
                .names
                .str(cls)
                .strip_prefix("@status.")
                .and_then(|s| s.strip_suffix(".#saved"))
                .is_some_and(|key| self.rage.contains_key(key)),
            Event::RageVfx { fighter, on: true } => {
                w.by_id(fighter).is_some_and(|f| mvs_sim::package::has_simulation(w.char_data(f)))
            }
            _ => false,
        }
    }

    pub(super) fn warm(&self) -> Vec<&str> {
        self.systems.iter().map(String::as_str).collect()
    }
}

impl Fx {
    // A caller can use a simulation package without any presentation block.
    // Its hit effects, death cues and notifies still go through validation.
    pub(super) fn check_packages(&mut self, w: &World) -> crate::Result<()> {
        for (key, d) in &w.data.chars {
            if mvs_sim::package::has_simulation(d) && !self.packages.rage.contains_key(key) {
                self.set_package_effects(w, key, &PackageEffects::default())
                    .map_err(|why| crate::Error::Format { what: key.clone(), why })?;
            }
        }
        Ok(())
    }

    /// Install the match's bindings before warming or stepping the player.
    /// Validate through the same Cascade player that will run the templates.
    pub fn set_package_effects(&mut self, w: &World, key: &str, effects: &PackageEffects) -> Result<(), String> {
        effects.validate()?;
        let d = w.data.chars.get(key).ok_or_else(|| format!("effects: unknown fighter {key}"))?;
        if self.started || !mvs_data::is_package_key(key) || !mvs_sim::package::has_simulation(d) {
            return Err(format!("{key}.effects needs a full package before the first tick"));
        }
        let mut systems = Systems::new(effects, d)?;
        let mut actors = IndexMap::<String, Arc<ActorDef>>::new();
        let roles = ["@throw", "@heavy", "@burst", "@pickup", "@wave"];
        for role in roles.into_iter().chain(effects.shots.keys().map(String::as_str)) {
            let class = format!("{role}#{key}");
            let mut p = Props::new();
            let mut cs = Props::new();
            let trail = match role {
                "@throw" => effects.throw.as_ref(),
                "@heavy" => effects.heavy.as_ref(),
                "@burst" => effects.burst.as_ref(),
                _ => effects.shots.get(role),
            };
            if let Some(t) = trail {
                let parent = if let Some(parent) = &t.parent {
                    cs.insert("Parent".into(), Value::Obj(parent.component("Capsule")));
                    "Parent"
                } else {
                    "Capsule"
                };
                let mut component = t.effect.component(parent);
                component.insert("Template".into(), Value::Str(systems.binding(&t.template, false)));
                cs.insert("ParticleSystem".into(), Value::Obj(component));
            }
            if role == "@burst"
                && let Some(a) = &effects.activation
            {
                p.insert("Activate".into(), Value::Str(systems.binding(&a.template, false)));
                p.insert("ActivateScale".into(), Value::Num(a.scale));
            }
            if role == "@pickup"
                && let Some(g) = &effects.pickup
            {
                cs.insert("Parent".into(), Value::Obj(g.parent.component("Capsule")));
                cs.insert(
                    "Glow".into(),
                    Value::Obj(
                        [
                            ("Template".into(), Value::Str(systems.binding(&g.template, false))),
                            ("RelativeLocation".into(), xyz(g.offset)),
                        ]
                        .into(),
                    ),
                );
            }
            if role == "@wave"
                && let Some(wave) = &effects.wave
            {
                for (i, name) in wave.stages.iter().enumerate() {
                    p.insert(format!("Particle{i}"), Value::Str(systems.binding(name, true)));
                }
                if let Some(mark) = &wave.decal {
                    cs.insert(
                        "Decal".into(),
                        Value::Obj(
                            [
                                ("DecalMaterial".into(), Value::Str(super::chars::finn::DECAL_MAT.into())),
                                ("RelativeLocation".into(), xyz(mark.location)),
                                ("DecalSize".into(), xyz(mark.extent)),
                            ]
                            .into(),
                        ),
                    );
                }
            }
            let body = d.fighter.actors.as_ref().and_then(|a| a.get(&class));
            if p.is_empty() && cs.is_empty() {
                continue;
            }
            if body.is_none() {
                return Err(format!("{key}.effects: no {role} actor"));
            }
            actors.insert(class, Arc::new(ActorDef { p, components: cs, supers: None, ifaces: None }));
        }
        let mut rage = Props::new();
        if let Some(r) = &effects.rage {
            for (field, name) in [("RedEyes", &r.eyes), ("RedAura", &r.aura)] {
                if let Some(name) = name {
                    rage.insert(field.into(), Value::Str(systems.binding(name, false)));
                }
            }
            rage.insert("EyeVFXScale".into(), xyz(r.eye_scale));
        }
        // All socket effects need the same qualified draw set as the poser.
        let draws = super::FighterDraws::read_for(&self.fighter_pack, self.material_pack.clone(), d)
            .map_err(|why| format!("{key}.effects: {why}"))?;
        let mut grant = None;
        if let Some(mut g) = effects.on_hit.clone() {
            let cls = w
                .names
                .get(&format!("@status.{key}.#on_hit"))
                .ok_or_else(|| format!("{key}.effects.on_hit: missing grant"))?;
            for row in &mut g.applied {
                row.template = systems.binding(&row.template, false);
            }
            for row in &mut g.removed {
                row.template = systems.binding(&row.template, true);
            }
            grant = Some((cls, Arc::new(g)));
        }
        let satchel = effects.bind_satchel(d, &mut systems)?;
        let local = effects.bind_status(w, d, &mut systems)?;
        let indicators = effects.bind_indicators(w, key, &mut systems)?;
        systems.install(self, key, effects)?;
        self.packages.indicators.install(key, indicators);
        self.packages.satchels.extend(satchel);
        self.packages.grants.extend(grant);
        if !local.is_empty() {
            self.packages.local_grants.insert(key.into(), local);
        }
        self.draws.insert(key.to_owned(), Some(draws));
        self.packages.actors.extend(actors);
        self.packages.rage.insert(key.to_owned(), rage);
        Ok(())
    }

    // The effect follows the recipient's pose but is selected by the
    // grantor's qualified class. Two grants can coexist on the same ally.
    pub(super) fn place_grants(&mut self, w: &World, id: i32) {
        self.place_indicators(w, id);
        let Some(f) = w.by_id(id) else { return };
        let key = w.char_data(f).key.as_str();
        let global = self.packages.grants.len();
        let local = self.packages.local_grants.get(key).map_or(0, IndexMap::len);
        for i in 0..global + local {
            let (&class, g) = if i < global {
                self.packages.grants.get_index(i)
            } else {
                self.packages.local_grants[key].get_index(i - global)
            }
            .expect("a registered grant");
            let has = w.fighter(f).buffs.buffs.iter().any(|b| b.cls == class && b.frames > 0.);
            if self.packages.live.contains_key(&(id, class)) == has {
                continue;
            }
            let g = g.clone();
            let mut live = Vec::new();
            let rows = if has {
                &g.applied
            } else {
                for h in self.packages.live.shift_remove(&(id, class)).into_iter().flatten() {
                    self.player.kill(h);
                }
                &g.removed
            };
            let team = self.team(id);
            self.player.spawn_package = true;
            for row in rows {
                let scale = if has { row.scale } else { row.scale.map(|x| x / self.mesh_relative_scale(w, id)) };
                let h = if row.socket == "@capsule" {
                    let follow = super::Follow::CapsuleRel { id, rel: [0.; 3], scale };
                    self.spawn_follow(w, &row.template, follow, 1., &[("Team", team)])
                } else {
                    self.attach_socket(w, id, &row.template, &row.socket, [0.; 3], &IDENTITY, scale, &[("Team", team)])
                };
                if has {
                    live.extend(h);
                }
            }
            self.player.spawn_package = false;
            if has {
                self.packages.live.insert((id, class), live);
            }
        }
    }

    pub(super) fn clear_grants(&mut self, fighter: Option<i32>) {
        self.clear_indicators(fighter);
        for ((id, _), live) in &mut self.packages.live {
            if fighter.is_none_or(|f| f == *id) {
                for h in live.drain(..) {
                    self.player.kill(h);
                }
            }
        }
        if fighter.is_none() {
            self.packages.live.clear();
        }
    }
}

#[cfg(feature = "package-parity")]
mod reference;

#[cfg(test)]
mod tests;
