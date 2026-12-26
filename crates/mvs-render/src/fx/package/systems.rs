//! Compile the package's complete list of particle references, including
//! animation and actor cues that the simulation can emit without a view.
use super::{BTreeMap, Fx, PackageEffects, Props, Value, asset};
use crate::fx::attach::{flag, text};
use mvs_data::{CharData, fighter::Notify};

#[derive(Default)]
pub(super) struct Systems {
    // True if even one use has no owner to shut it down.
    uses: BTreeMap<String, bool>,
    local: BTreeMap<String, String>,
    aliases: BTreeMap<String, String>,
}

impl Systems {
    fn names(effects: &PackageEffects, d: &CharData) -> Result<Self, String> {
        let mut out = Self::default();
        if !effects.bursts.is_empty() || !effects.particles.is_empty() {
            let draws = d
                .fighter
                .paths
                .meshes
                .values()
                .next()
                .and_then(|path| mvs_store::Cosmetics::draws_path(&d.key, path))
                .ok_or("effects.bursts: missing package model digest")?;
            let (prefix, _) = draws.rsplit_once('/').ok_or("effects.bursts: missing prefix")?;
            for name in effects.bursts.keys().chain(effects.particles.keys()) {
                let path = format!("{prefix}/{name}");
                out.local.insert(format!("${name}"), path.clone());
                out.aliases.insert(format!("${}/{name}", d.key), path);
            }
        }
        Ok(out)
    }

    pub(super) fn new(effects: &PackageEffects, d: &CharData) -> Result<Self, String> {
        let mut out = Self::names(effects, d)?;
        let f = &d.fighter;
        out.pawn(&f.pawn)?;
        if let Some(window) = f.buffs.as_ref().and_then(|b| b.get(&format!("@status.{}.#saved", d.key))) {
            out.cue(window, "appear_fx", true)?;
            out.cue(window, "vanish_fx", true)?;
        }
        // The shared drop's effects are the built-in item's own.
        for (class, body) in f.actors.iter().flatten() {
            if class.starts_with('@') {
                out.actor(&body.p)?;
            }
        }
        for (name, montage) in f.montages.iter().chain(f.actor_montages.iter().flatten()) {
            out.timeline(name, &montage.notifies)?;
        }
        for (name, notes) in d.def.seq_notifies.iter().chain(f.seq_notifies.iter().flatten()) {
            out.timeline(name, notes)?;
        }
        Ok(out)
    }

    fn record(&mut self, name: &str, one_shot: bool) {
        *self.uses.entry(name.to_owned()).or_default() |= one_shot;
    }

    // The local references in the effects block were checked by validate.
    pub(super) fn binding(&mut self, name: &str, one_shot: bool) -> String {
        let path = self.local.get(name).cloned().unwrap_or_else(|| name.into());
        self.record(&path, one_shot);
        path
    }

    // A hit event can lack its source fighter. Simulation data must name
    // the owner as well as the effect. Never resolve another package here.
    fn cue(&mut self, p: &Props, field: &str, one_shot: bool) -> Result<(), String> {
        let Some(name) = text(p, field).filter(|n| !n.is_empty() && *n != "None") else { return Ok(()) };
        if matches!(field, "OnHitEffectOverride" | "FinalHitEffectOverride")
            && let Some(imported) = name.strip_prefix(mvs_sim::package::IMPORTED_HIT)
        {
            asset(field, imported)?;
            self.record(imported, one_shot);
            return Ok(());
        }
        self.system(field, name, one_shot)
    }

    fn system(&mut self, field: &str, name: &str, one_shot: bool) -> Result<(), String> {
        if name.starts_with('$') {
            let path = self.aliases.get(name).ok_or_else(|| format!("{field}: unknown or foreign burst {name}"))?;
            *self.uses.entry(path.clone()).or_default() |= one_shot;
        } else {
            asset(field, name)?;
            self.record(name, one_shot);
        }
        Ok(())
    }

    fn actor(&mut self, p: &Props) -> Result<(), String> {
        for field in [
            "@collect_fx",
            "@timeout_fx",
            "@tether_shock_fx",
            "@tether_end_fx",
            "@fuse_fx",
            "DeathVFX",
            "FinalHitEffectOverride",
        ] {
            self.cue(p, field, true)?;
        }
        self.packets(p, &["HitBoxDamage", "HitDamage", "ProjectileClankHitbox"])?;
        for blast in p.get("@blasts").and_then(Value::as_arr).into_iter().flatten().filter_map(Value::as_obj) {
            self.packets(blast, &["hit"])?;
        }
        Ok(())
    }

    fn packets(&mut self, p: &Props, fields: &[&str]) -> Result<(), String> {
        for &packet in fields {
            if let Some(hit) = p.get(packet).and_then(Value::as_obj) {
                self.cue(hit, "OnHitEffectOverride", true)?;
            }
        }
        Ok(())
    }

    // The full simulation also keeps hit packets and [template, scale]
    // pairs in its typed decision components. All are unowned effects.
    fn pawn(&mut self, p: &Props) -> Result<(), String> {
        if let Some(cues) =
            p.get("@attachment").and_then(Value::as_obj).and_then(|a| a.get("cues")).and_then(Value::as_obj)
        {
            self.cue(cues, "effect", true)?;
        }
        let Some(rules) = p.get("@decisions").and_then(Value::as_obj) else { return Ok(()) };
        for family in ["pilot", "relay", "life", "tether", "strike", "hazard"] {
            let Some(roles) = rules.get(family).and_then(Value::as_obj) else { continue };
            for role in roles.values().filter_map(Value::as_obj) {
                self.packets(role, &["hit"])?;
                for key in ["collision", "impact"] {
                    if let Some(row) = role.get(key).and_then(Value::as_obj) {
                        self.packets(row, &["hit", "pull_hit"])?;
                    }
                }
                for (key, field) in [("reaction", "effect"), ("defeat", "effect"), ("feedback", "explosion")] {
                    let Some(row) = role.get(key).and_then(Value::as_obj) else { continue };
                    if let Some(name) =
                        row.get(field).and_then(Value::as_arr).and_then(|a| a.first()).and_then(Value::as_str)
                    {
                        self.system(field, name, true)?;
                    }
                }
            }
        }
        Ok(())
    }

    // Include repeated references and hit overrides. A hit event can lack
    // its source by the time the renderer receives it.
    fn timeline(&mut self, name: &str, notes: &[Notify]) -> Result<(), String> {
        let mut starts = Vec::new();
        for n in notes {
            self.note(n)?;
            if ["ParticleTeam0", "ParticleTeam1", "PSTemplate", "OnHitEffectOverride"]
                .iter()
                .any(|k| text(&n.p, k).is_some_and(|s| !s.is_empty() && s != "None"))
            {
                starts.push(n.t);
            }
        }
        Self::check_starts(name, starts)
    }

    fn preview_timeline(&mut self, name: &str, skin: &str, notes: &[Notify]) -> Result<(), String> {
        let mut starts = Vec::new();
        for n in notes {
            if n.cls.trim_end_matches("_C") != "AnimNotify_PlayVFX" {
                continue;
            }
            // Preview actors use the skin selection or team zero, irrespective of facing.
            if let Some(alias) = crate::fx::attach::play_vfx_particle(&n.p, skin, 0)
                && !alias.is_empty()
                && alias != "None"
            {
                let socket = text(&n.p, "SocketName").is_some_and(|s| !s.is_empty() && s != "None");
                let owned = socket && n.state && flag(&n.p, "KillOnNotifyEnd");
                self.system(name, &alias, !owned)?;
                starts.push(n.t);
            }
        }
        Self::check_starts(name, starts)
    }

    fn check_starts(name: &str, mut starts: Vec<f64>) -> Result<(), String> {
        const LIMIT: usize = 32;
        starts.sort_unstable_by(f64::total_cmp);
        if starts.windows(LIMIT + 1).any(|s| s[LIMIT] - s[0] <= crate::fx::STEP) {
            return Err(format!("{name}: more than {LIMIT} particle cues within one frame"));
        }
        Ok(())
    }

    fn note(&mut self, n: &Notify) -> Result<(), String> {
        let p = &n.p;
        let timed = matches!(n.cls.as_str(), "AnimNotifyState_TimedParticleEffect" | "AnimNotifyState_PlayTimedVFX");
        let owned = n.state
            && flag(p, "KillOnNotifyEnd")
            && text(p, "SocketName").is_some_and(|s| !s.is_empty() && s != "None");
        self.cue(p, "ParticleTeam0", !owned)?;
        self.cue(p, "ParticleTeam1", !owned)?;
        self.cue(p, "PSTemplate", !timed)?;
        self.cue(p, "OnHitEffectOverride", true)
    }

    pub(super) fn install(self, fx: &mut Fx, key: &str, effects: &PackageEffects) -> Result<(), String> {
        self.register(&mut fx.player, key, effects, false)?;
        fx.packages.systems.extend(self.uses.into_keys());
        Ok(())
    }

    fn register(
        &self,
        player: &mut mvs_vfx::Player,
        key: &str,
        effects: &PackageEffects,
        used_only: bool,
    ) -> Result<(), String> {
        if self.uses.len() > 256 {
            return Err(format!("{key}.effects: at most 256 systems"));
        }
        for (name, once) in &self.uses {
            // The player checks package materials and local meshes below.
            if name.starts_with('/') {
                continue;
            }
            if player.unported(name).is_some() || player.emitter_count(name).unwrap_or_default() == 0 {
                return Err(format!("{key}.effects: unavailable local particle system {name}"));
            }
            if *once && !player.package_one_shot(name) {
                return Err(format!("{key}.effects: {name} needs an end, cannot be a one-shot"));
            }
        }
        for (name, def) in &effects.particles {
            let path = &self.local[&format!("${name}")];
            if def.repeats() && self.uses.get(path) == Some(&true) {
                return Err(format!("{key}.effects: {name} needs an end, cannot be a one-shot"));
            }
        }
        let path = |name: &str| self.local[&format!("${name}")].as_str();
        let include = |name: &str| !used_only || self.uses.contains_key(path(name));
        player
            .register_package(
                effects.particles.iter().filter(|(k, _)| include(k)).map(|(name, def)| (path(name), def)),
                effects.bursts.iter().filter(|(k, _)| include(k)).map(|(name, def)| (path(name), def)),
            )
            .map_err(|why| format!("{key}.effects.{why}"))
    }
}

impl PackageEffects {
    /// Compile only the templates a preview or podium can play.
    /// The catalog shares them across skins of one mounted revision.
    pub fn preview_systems(
        &self,
        store: &mvs_store::Store,
        d: &CharData,
    ) -> Result<Option<std::sync::Arc<mvs_vfx::player::PreviewSystems>>, String> {
        let f = &d.fighter;
        let Some(skins) = &f.skins else { return Ok(None) };
        let mut systems = Systems::names(self, d)?;
        let base = skins.get(&f.skin.name);
        for skin in skins.values() {
            for name in [
                skin.preview_idle.as_ref().or_else(|| base?.preview_idle.as_ref()),
                skin.homescreen_idle.as_ref().or_else(|| base?.homescreen_idle.as_ref()),
                skin.victory_montage.as_ref().or_else(|| base?.victory_montage.as_ref()),
                skin.defeat_montage.as_ref().or_else(|| base?.defeat_montage.as_ref()),
            ]
            .into_iter()
            .flatten()
            {
                let montage = skin
                    .montages
                    .as_ref()
                    .and_then(|m| m.get(name))
                    .or_else(|| base?.montages.as_ref()?.get(name))
                    .or_else(|| f.montages.get(name));
                if let Some(m) = montage {
                    systems.preview_timeline(name, &skin.name, &m.notifies)?;
                }
            }
        }
        if systems.uses.is_empty() {
            return Ok(None);
        }
        let mut player = mvs_vfx::Player::new(store, 0).map_err(|e| e.to_string())?;
        systems.register(&mut player, &d.key, self, true)?;
        Ok(Some(std::sync::Arc::new(player.into_preview_systems())))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn note(class: &str, p: serde_json::Value) -> Notify {
        serde_json::from_value(json!({
            "cls":class, "t":0., "dur":0.1, "state":true, "tick":"Queued", "track":0, "p":p
        }))
        .unwrap()
    }

    #[test]
    fn preview_imports_are_checked_as_owned_or_one_shot_and_counted_per_frame() {
        let mut set = Systems::default();
        let owned = note(
            "AnimNotify_PlayVFX_C",
            json!({"ParticleTeam0":"A","ParticleTeam1":"B","SocketName":"Hand","KillOnNotifyEnd":true}),
        );
        set.preview_timeline("idle", "base", std::slice::from_ref(&owned)).unwrap();
        assert_eq!(set.uses.get("A"), Some(&false));
        assert!(!set.uses.contains_key("B"));
        let loose = note("AnimNotify_PlayVFX_C", json!({"ParticleTeam0":"A","KillOnNotifyEnd":true}));
        set.preview_timeline("idle", "base", &[loose]).unwrap();
        assert_eq!(set.uses.get("A"), Some(&true));
        assert!(set.preview_timeline("idle", "base", &vec![owned; 33]).is_err());
        let foreign = note("AnimNotify_PlayVFX_C", json!({"ParticleTeam0":"$mod.test.other/spark"}));
        assert!(set.preview_timeline("idle", "base", &[foreign]).is_err());
    }

    #[test]
    fn counts_repeated_effects_across_a_rolling_frame() {
        let mut set = Systems::default();
        for (class, p) in [
            ("AnimNotify_PlayVFX_C", json!({"ParticleTeam0":"A","SocketName":"Hand","KillOnNotifyEnd":true})),
            ("AnimNotify_PlaySingleShotVFX", json!({"PSTemplate":"A"})),
            ("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":"A"})),
        ] {
            let mut rows = vec![note(class, p); 2047];
            assert!(set.timeline("attack", &rows).is_err());
            rows.truncate(33);
            rows[0].t = 0.02;
            assert!(set.timeline("attack", &rows).is_ok());
            rows[1].t = 0.01;
            rows[2..].iter_mut().for_each(|n| n.t = 0.015);
            assert!(set.timeline("attack", &rows).is_err());
        }
    }

    #[test]
    fn looping_systems_need_an_owner_in_every_use() {
        let mut set = Systems::default();
        let owned = note(
            "AnimNotify_PlayVFX_C",
            json!({
                "ParticleTeam0":"A", "ParticleTeam1":"B", "SocketName":"Root", "KillOnNotifyEnd":true
            }),
        );
        set.note(&owned).unwrap();
        assert!(!set.uses["A"] && !set.uses["B"]);
        set.note(&note("AnimNotify_ConditionPlayVFX_C", json!({"ParticleTeam1":"B","KillOnNotifyEnd":true}))).unwrap();
        set.note(&note("AnimNotify_PlayVFX_C", json!({"ParticleTeam0":"A","SocketName":"Root"}))).unwrap();
        set.note(&note("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":"C"}))).unwrap();
        set.note(&owned).unwrap();
        assert!(set.uses["A"] && set.uses["B"] && set.uses["C"]);
        let actor = serde_json::from_value(json!({
            "HitBoxDamage": {"OnHitEffectOverride":"D"},
            "HitDamage": {"OnHitEffectOverride":"E"},
            "ProjectileClankHitbox": {"OnHitEffectOverride":"G"},
            "FinalHitEffectOverride":"F"
        }))
        .unwrap();
        set.actor(&actor).unwrap();
        assert!(set.uses["D"] && set.uses["E"] && set.uses["F"] && set.uses["G"]);
    }

    #[test]
    fn scripted_actor_feedback_and_nested_hits_have_no_loop_owner() {
        let mut set = Systems::default();
        let actor = serde_json::from_value(json!({
            "@tether_shock_fx":"Contact", "@tether_end_fx":"Recall", "@fuse_fx":"Fuse",
            "@blasts":[{"hit":{"OnHitEffectOverride":"Blast"}}]
        }))
        .unwrap();
        set.actor(&actor).unwrap();
        let pawn = serde_json::from_value(json!({
            "@attachment":{"cues":{"effect":"Ready"}},
            "@decisions":{
                "life":{"3":{"reaction":{"effect":["Hurt",1]},"defeat":{"effect":["Break",0.5]}}},
                "pilot":{"1":{"feedback":{"explosion":["Boom",1]},"collision":{"hit":{"OnHitEffectOverride":"Wall"}}}},
                "relay":{"2":{"feedback":{"explosion":["End",1]},"impact":{"hit":{"OnHitEffectOverride":"Crash"}}}},
                "tether":{"4":{"impact":{"hit":{"OnHitEffectOverride":"Aim"},"pull_hit":{"OnHitEffectOverride":"Pull"}}}}
            }
        })).unwrap();
        set.pawn(&pawn).unwrap();
        for key in [
            "Contact", "Recall", "Fuse", "Blast", "Ready", "Hurt", "Break", "Boom", "Wall", "End", "Crash", "Aim",
            "Pull",
        ] {
            assert_eq!(set.uses.get(key), Some(&true), "{key}");
        }
        let other = serde_json::from_value(json!({
            "@decisions":{"life":{"2":{"reaction":{"effect":["$mod.another/spark",1]}}}}
        }))
        .unwrap();
        assert!(set.pawn(&other).is_err());
    }

    #[test]
    fn hit_effects_cannot_reach_another_packages_burst() {
        let mut set = Systems::default();
        set.aliases.insert("$mod.test.mine/spark".into(), "/scoped".into());
        for bad in ["$mod.test.theirs/spark", "$spark", "/scoped"] {
            assert!(set.note(&note("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":bad}))).is_err());
        }
        set.note(&note("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":"$mod.test.mine/spark"}))).unwrap();
        set.note(&note("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":"@hit.Spark"}))).unwrap();
        assert!(set.uses["Spark"]);
        for bad in ["@hit.@hit.Spark", "@hit.$mod.test.mine/spark", "@hit./scoped"] {
            assert!(set.note(&note("AnimNotify_Hitframe_C", json!({"OnHitEffectOverride":bad}))).is_err());
        }
        assert!(set.uses["/scoped"]);
    }
}
