//! The full simulation source is exclusive with the short move compiler.
//! Both build the same immutable per-character tables before binding.
pub(crate) mod actions;
pub(crate) mod body_motion;
pub(crate) mod capture;
pub(crate) mod child;
#[cfg(feature = "package-parity")]
mod companion;
pub(crate) mod decisions;
pub(crate) mod empower;
pub(crate) mod entities;
pub(crate) mod equipment;
pub(crate) mod follow;
pub(crate) mod hazard;
pub(crate) mod items;
pub(crate) mod life;
pub(crate) mod payload;
pub(crate) mod pilot;
pub(crate) mod probes;
pub(crate) mod relay;
pub(crate) mod rescue;
mod spread;
pub(crate) mod steering;
pub(crate) mod strike;
pub(crate) mod supply;
pub(crate) mod tether;
pub(crate) mod travel;
pub(crate) mod volley;
#[cfg(feature = "package-parity")]
pub use companion::companion_source;
#[cfg(feature = "package-parity")]
pub use decisions::{companion_guest, companion_header};
mod flight;
pub(crate) mod geometry;
mod graph;
#[cfg(test)]
mod guide;
pub(crate) mod hooks;
mod keys;
pub use keys::check_package_json;
pub(crate) mod layers;
mod mesh_events;
mod motion;
pub(crate) mod objects;
mod overlay;
mod parts;
pub(super) mod predicates;
mod settings;
mod slot_inputs;
pub(crate) mod status;
mod timeline;
mod voice;

use super::Definition;
use mvs_data::CharData;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Simulation {
    geometry: geometry::Geometry,
    motion: motion::Motion,
    timeline: timeline::Timeline,
    graph: graph::Graph,
    voice: voice::Voice,
    parts: parts::Parts,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    items: Vec<items::Pickup>,
    objects: objects::Objects,
    status: status::Status,
    actions: actions::Actions,
    hooks: hooks::Hooks,
    #[serde(default)]
    layers: layers::Layers,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlay: Option<overlay::Overlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachment: Option<equipment::Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    capture: Option<capture::Capture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decisions: Option<decisions::Rules>,
    #[serde(skip_serializing_if = "Option::is_none")]
    travel: Option<travel::Travel>,
}

/// Whether this fighter uses the full simulation format.
pub fn active(d: &CharData) -> bool {
    d.fighter.pawn.contains_key("@simulation")
}

fn actor(name: &str) -> bool {
    crate::actors::classes::scripted_role(name).is_some()
        || matches!(name, "@throw" | "@heavy" | "@wave" | "@burst" | "@pickup" | "@satchel")
}
fn condition(name: &str) -> bool {
    predicates::valid(name)
        || matches!(
            name,
            "@attached"
                | "@holding"
                | "@detached"
                | "@equipped"
                | "@hidden"
                | "@accelerated"
                | "@empowered"
                | "@unempowered"
                | "AirSpecialLimitCondition_C"
                | "PlayerInAirCondition_C"
                | "PlayerOnGroundCondition_C"
                | "RageCondition_C"
                | "AllyNotWithinRangeCondition_C"
                | "CurrentAttackHitCondition_C"
                | "CurrentAttackNotHitCondition_C"
                | "ChargeOver50Percent_C"
                | "ChargeUnder50Percent_C"
                | "NotRagedCondition_C"
                | "ReachedAlly_C"
        )
}

// Keep the request's origin on the name even after a projectile changes
// owners or disappears. Local bursts already carry their package key.
fn bind_hit_effects(p: &mut mvs_data::Props) {
    use mvs_data::Value;
    for (field, v) in p {
        match v {
            Value::Str(name)
                if matches!(field.as_str(), "OnHitEffectOverride" | "FinalHitEffectOverride")
                    && !name.is_empty()
                    && name != "None"
                    && !name.starts_with('$') =>
            {
                name.insert_str(0, super::IMPORTED_HIT);
            }
            Value::Obj(child) => bind_hit_effects(child),
            Value::Arr(rows) => {
                for row in rows {
                    if let Value::Obj(child) = row {
                        bind_hit_effects(child);
                    }
                }
            }
            _ => {}
        }
    }
}

#[test]
fn hit_bindings_distinguish_imports_from_scoped_bursts() {
    use serde_json::json;
    let mut p = serde_json::from_value(json!({
        "FinalHitEffectOverride":"Spark",
        "DeathVFX":"Spark",
        "HitDamage":{"OnHitEffectOverride":"$mod.test.mine/spark"},
        "@blasts":[{"hit":{"OnHitEffectOverride":"Smoke"}}]
    }))
    .unwrap();
    bind_hit_effects(&mut p);
    let p = serde_json::to_value(p).unwrap();
    assert_eq!(p["FinalHitEffectOverride"], "@hit.Spark");
    assert_eq!(p["DeathVFX"], "Spark");
    assert_eq!(p["HitDamage"]["OnHitEffectOverride"], "$mod.test.mine/spark");
    assert_eq!(p["@blasts"][0]["hit"]["OnHitEffectOverride"], "@hit.Smoke");
}

impl Definition {
    /// Selectors are compiled with the simulation before the optional guest is known.
    /// Check them at catalog load and on direct calls to lab_world.
    pub fn validate_script_inputs(&self) -> Result<(), String> {
        let words = self.1.as_ref().map_or(0, |binding| binding.words);
        graph::check_words(&self.0, words)?;
        predicates::check_words(&self.0, words)?;
        decisions::check(
            &self.0,
            self.1.as_ref().is_some_and(|b| {
                b.program.listens(mvs_script::Phase::Actor { kind: 1, role: 0, slot: 0, generation: 0 })
            }),
        )
    }

    pub fn with_simulation(mut self, json: &[u8], samples: &[u8]) -> Result<Self, String> {
        if self.1.is_some()
            || self.2.is_some()
            || self.3.is_some()
            || self.0.fighter.pawn.contains_key(super::slots::KEY)
            || super::guards::configured(&self.0)
            || !self.0.fighter.montages.is_empty()
        {
            return Err("simulation requires an independent package without short moves, state or script".into());
        }
        if json.len() > 12 << 20 || samples.len() > geometry::MAX_BYTES {
            return Err("simulation.json exceeds 12 MiB or samples.bin exceeds 112 MiB".into());
        }
        keys::check(json)?;
        let mut de = serde_json::Deserializer::from_slice(json);
        let source: Simulation =
            serde_path_to_error::deserialize(&mut de).map_err(|why| format!("simulation.json: {why}"))?;
        de.end().map_err(|why| format!("simulation.json: {why}"))?;
        let d = Arc::make_mut(&mut self.0);
        source.geometry.install(d, samples)?;
        source.motion.install(d)?;
        source.status.install(d)?;
        items::install(d, source.items)?;
        source.objects.install(d)?;
        source.timeline.install(d)?;
        travel::install(source.travel, d)?;
        objects::validate_spawners(d)?;
        motion::validate_links(d)?;
        source.graph.install(d)?;
        if let Some(overlay) = source.overlay {
            overlay.install(d)?;
        }
        source.parts.install(d)?;
        source.voice.install(d)?;
        capture::install(source.capture, d)?;
        status::validate_links(d)?;

        source.actions.install(d)?;
        source.hooks.install(d)?;
        source.layers.install(d)?;
        if let Some(a) = source.attachment {
            a.install(d)?;
        }
        if let Some(r) = source.decisions {
            r.install(d)?;
        }
        let f = &mut d.fighter;
        if let Some(mvs_data::Value::Obj(rules)) = f.pawn.get_mut("@decisions") {
            bind_hit_effects(rules);
        }
        for (_, body) in f.actors.iter_mut().flatten() {
            bind_hit_effects(&mut body.p);
        }
        for (_, m) in f.montages.iter_mut().chain(f.actor_montages.iter_mut().flatten()) {
            for n in &mut m.notifies {
                bind_hit_effects(&mut n.p);
            }
        }
        for (_, notes) in d.def.seq_notifies.iter_mut().chain(f.seq_notifies.iter_mut().flatten()) {
            for n in notes {
                bind_hit_effects(&mut n.p);
            }
        }
        Ok(self)
    }
}

/// Developer-only projection. The comparison reads this back from disk through
/// the same author and package loaders as the catalog.
#[cfg(feature = "package-parity")]
pub fn reference_source(d: &CharData) -> (Vec<u8>, Vec<u8>) {
    let simulation = Simulation {
        geometry: geometry::Geometry::project(d),
        motion: motion::Motion::project(d),
        timeline: timeline::Timeline::project(d),
        graph: graph::Graph::project(d),
        voice: voice::Voice::project(d),
        parts: parts::Parts::project(d),
        items: Vec::new(),
        objects: objects::Objects::project(d),
        status: status::Status::project(d),
        actions: actions::Actions::project(d),
        hooks: hooks::Hooks::project(d),
        layers: layers::Layers::project(),
        overlay: None,
        attachment: None,
        capture: None,
        decisions: None,
        travel: None,
    };
    let mut json = serde_json::to_string(&simulation).unwrap();
    // Translate complete string tokens only, including keys of the local tables.
    for (from, to) in [
        ("ShaggySandwichProjectile_C", "@throw"),
        ("ShaggyRageSandwichProjectile_C", "@heavy"),
        ("ShaggyShockwaveActor_C", "@wave"),
        ("Shaggy_AllyTeleportBurst_C", "@burst"),
        ("ScoobySnackBox_C", "@pickup"),
        ("Buff_ShaggyRageSandwichSize_C", "@size"),
        ("Buff_ScoobySnack_C", "@on_hit"),
        ("Buff_Shaggy_ExtraHungry_C", "@fast_charge"),
        ("Buff_Shaggy_DyingRage_C", "@threshold"),
        ("RockEquippedCondition_C", "@equipped"),
        ("IsExtraHungryPerk_C", "@accelerated"),
        ("ShaggyShirtNotEquippedCondition_C", "@hidden"),
    ] {
        json = json.replace(&format!("{from:?}"), &format!("{to:?}"));
    }
    (json.into_bytes(), d.box_data.0.iter().flat_map(|x| x.to_le_bytes()).collect())
}
