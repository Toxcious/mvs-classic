//! Components on local projectiles and socket attachments controlled by
//! local buff lifetimes. An unqualified buff belongs to its own fighter.

use super::{Arc, Grant, IndexMap, Name, PackageEffects, Systems, World, asset, check_transform, check_vector};
use mvs_data::CharData;

impl PackageEffects {
    /// Mesh attachments need a matching draw as well as a simulation class.
    pub fn validate_for(&self, actors: &mvs_view::presentation::Actors) -> Result<(), String> {
        self.validate()?;
        if self.satchel.is_some() && !actors.contains_role("@satchel") {
            return Err("effects.satchel requires view.actors.@satchel".into());
        }
        Ok(())
    }

    pub(super) fn bind_satchel(
        &self,
        d: &CharData,
        systems: &mut Systems,
    ) -> Result<Option<(String, Vec<String>)>, String> {
        let Some(rows) = &self.satchel else { return Ok(None) };
        let class = format!("@satchel#{}", d.key);
        if !d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(&class)) {
            return Err(format!("{}.effects.satchel: no @satchel actor", d.key));
        }
        Ok(Some((class, rows.iter().map(|name| systems.binding(name, false)).collect())))
    }

    pub(super) fn check_attachments(&self) -> Result<(), String> {
        if self.particles.len() + self.bursts.len() > 64 {
            return Err("effects: at most 64 local systems including bursts".into());
        }
        for (name, def) in &self.particles {
            asset("particles", name)?;
            if name.len() > 64 || self.bursts.contains_key(name) {
                return Err(format!("effects.particles: long or duplicate name {name}"));
            }
            def.validate().map_err(|why| format!("effects.particles.{name}: {why}"))?;
        }
        if let Some(rows) = &self.satchel {
            if !(1..=8).contains(&rows.len()) {
                return Err("effects.satchel: expected 1..8 mesh attachments".into());
            }
            for (i, name) in rows.iter().enumerate() {
                self.template(&format!("satchel[{i}]"), name)?;
            }
        }
        for (role, trail) in &self.shots {
            if !matches!(mvs_sim::actors::classes::scripted_role(role), Some(("@shot", _))) {
                return Err(format!("effects.shots: invalid projectile role {role}"));
            }
            let at = format!("shots.{role}");
            self.template(&format!("{at}.template"), &trail.template)?;
            if let Some(parent) = &trail.parent {
                check_transform(&format!("{at}.parent"), parent)?;
            }
            check_transform(&format!("{at}.effect"), &trail.effect)?;
        }
        if self.status.len() > 8 {
            return Err("effects.status: at most eight local buffs".into());
        }
        for (role, rows) in &self.status {
            if !role.starts_with('@') || !(1..=8).contains(&rows.len()) {
                return Err(format!("effects.status.{role}: expected a local buff with 1..8 attachments"));
            }
            asset("status", &role[1..])?;
            for (i, row) in rows.iter().enumerate() {
                let at = format!("status.{role}[{i}]");
                self.template(&format!("{at}.template"), &row.template)?;
                if row.socket != "@capsule" {
                    asset(&format!("{at}.socket"), &row.socket)?;
                }
                check_vector(&format!("{at}.scale"), row.scale, 0.0001, 1000.)?;
            }
        }
        Ok(())
    }

    pub(super) fn bind_status(
        &self,
        w: &World,
        d: &CharData,
        systems: &mut Systems,
    ) -> Result<IndexMap<Name, Arc<Grant>>, String> {
        let mut grants = IndexMap::new();
        for (role, rows) in &self.status {
            let at = format!("{}.effects.status.{role}", d.key);
            let cls = w
                .names
                .get(role)
                .filter(|_| d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(role)))
                .ok_or_else(|| format!("{at}: missing local buff"))?;
            let mut applied = rows.clone();
            for row in &mut applied {
                if row.socket != "@capsule" && !d.fighter.skeleton.sockets.contains_key(&row.socket) {
                    return Err(format!("{at}: unknown socket {}", row.socket));
                }
                row.template = systems.binding(&row.template, false);
            }
            grants.insert(cls, Arc::new(Grant { applied, removed: vec![] }));
        }
        Ok(grants)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn satchel_effects_require_the_matching_draw_and_class() {
        let parse = |v| serde_json::from_value::<PackageEffects>(v).unwrap();
        let effects = parse(json!({"satchel":["aura","timer"]}));
        assert!(effects.validate_for(&Default::default()).is_err());
        let draws = serde_json::from_value(json!({"@satchel":{"draw":"item"}})).unwrap();
        effects.validate_for(&draws).unwrap();
        let def = mvs_sim::package::Definition::new("mod.test.explosive", Default::default()).unwrap();
        let mut d = (**def.data()).clone();
        let body: mvs_data::fighter::ActorDef = serde_json::from_value(json!({"p":{}})).unwrap();
        d.fighter.actors = Some([("@satchel#mod.test.other".into(), body.clone())].into());
        let mut systems = Systems::default();
        assert!(effects.bind_satchel(&d, &mut systems).is_err());
        let class = "@satchel#mod.test.explosive";
        d.fighter.actors.as_mut().unwrap().insert(class.into(), body);
        let (key, rows) = effects.bind_satchel(&d, &mut systems).unwrap().unwrap();
        assert_eq!(key, class);
        assert_eq!(rows, ["aura", "timer"]);
        for rows in [json!([]), json!(vec!["aura"; 9]), json!(["$foreign"]), json!(["bad/name"])] {
            assert!(parse(json!({"satchel":rows})).validate().is_err());
        }
    }

    #[test]
    fn checks_custom_components_and_local_particle_names() {
        let trail = json!({"template":"$dust","effect":{"location":[0,1,2]}});
        let socket = json!({"template":"$dust","socket":"@capsule"});
        let mut doc = json!({
            "status":{"@guard":[socket.clone()]},
            "shots":{"@shot:0":trail.clone()},
            "particles":{"dust":{"emitters":[{
                "material":"sample","duration":1,"rate":2,"lifetime":{"values":[0.5]},
                "color":{"values":[1,1,1]},"size":{"values":[1,1,1]},"alpha":{"values":[1]}
            }]}}
        });
        let parse = |v| serde_json::from_value::<PackageEffects>(v).unwrap().validate();
        parse(doc.clone()).unwrap();
        for (field, invalid) in [
            ("shots", json!({"@body:0":trail})),
            ("shots", json!({"@shot:1#mod.a.b":trail})),
            ("status", json!({"@status.mod.other.#on_hit":[socket]})),
            ("status", json!({"@guard":[{"template":"$dust","socket":"@other"}]})),
            ("particles", json!({})),
        ] {
            let mut bad = doc.clone();
            bad[field] = invalid;
            assert!(parse(bad).is_err());
        }
        doc["bursts"] = json!({"dust":{"material":"sample","count":1,"lifetime":1,"size":1}});
        assert!(parse(doc).is_err());
    }
}
