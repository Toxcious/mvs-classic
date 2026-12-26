//! Ordered attacks and their animation timelines. Resolve names against this package
//! before installing any rows, including names used only by cancels or sequence notifies.

mod activations;
mod dense;
mod expansion;

use super::{
    mesh_events::MeshEvents,
    settings::{AIMER, POINT, SCALED_HIT, WINDOW},
};
use mvs_data::{
    CharData, Value,
    fighter::{AttackEntry, Branch, BranchGroup, Map, Montage, Notify, NotifyTick},
    value::from_value,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TABLES: [&str; 4] = ["AttacksNormalGround", "AttacksNormalAir", "AttacksSpecialGround", "AttacksSpecialAir"];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Timeline {
    // Keep the pawn's original field ordering and absent vs null members. Check every
    // entry with the very decoder used by control::evade::pawn_table before installing it.
    normal_ground: Vec<Value>,
    normal_air: Vec<Value>,
    special_ground: Vec<Value>,
    special_air: Vec<Value>,
    montages: Map<Montage>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    actor_montages: Map<Montage>,
    branch_groups: Map<BranchGroup>,
    sequences: Map<Vec<Notify>>,
    #[serde(default, skip_serializing_if = "MeshEvents::is_empty")]
    mesh_events: MeshEvents,
    // MontagePlayer::next_start treats a named end with no matching section as a stop.
    // Such an end must be declared, so a misspelled successor cannot silently stop a move.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    end_labels: Map<Vec<String>>,
}

fn name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

fn has_section(m: &Montage, key: &str) -> bool {
    m.sections.iter().any(|s| mvs_anim::montage::same_name(&s.name, key))
}

fn named_end<'a>(m: &Montage, next: Option<&'a str>) -> Option<&'a str> {
    next.filter(|k| *k != "None" && !has_section(m, k))
}

// fighter/traces.rs activates the FullBody KnockBack sphere even when
// combat/phases.rs finds no hit shape. A reflection window can also name
// off-plane hit components. Require each plain tag to exist, but never
// substitute its shape for a missing 2D component.
fn trace_only(n: &Notify, tags: &[Value], counts: &BTreeMap<String, usize>, use_2d: bool) -> bool {
    if !tags.iter().any(|tag| tag.as_str() == Some("FullBody")) {
        return false;
    }
    if tags.len() == 1 {
        return true;
    }
    use_2d
        && n.cls == "AnimNotify_Hitframe_C"
        && n.p.get("ReflectProjectiles") == Some(&Value::Bool(true))
        && !["Damage", "BaseKnockBack", "KnockBackScaling"].iter().any(|key| n.p.contains_key(*key))
        && tags.iter().all(|tag| {
            tag.as_str().is_some_and(|s| s == "FullBody" || (s != "None" && counts.contains_key(&s.to_lowercase())))
        })
}

// A graph sequence dispatches instants and state begin/end from its own queue.
// Montage polling, branch points and montage ownership are unavailable there.
fn sequence_handler(class: &str) -> bool {
    matches!(
        class,
        "AnimNotify_Hitframe_C"
            | SCALED_HIT
            | "@ignore_offset"
            | "AnimNotify_ApplyBuff_C"
            | "AnimNotify_SetSubmeshVisibility_C"
            | "AnimNotify_CameraShake_C"
            | "AnimNotify_ControllerRumble_C"
            | "Ak_Continuous_C"
            | "Ak_OneShot_C"
            | "Ak_OneShotWithCondition_C"
            | "Ak_SurfaceEffect_C"
            | "Ak_VO_C"
            | "Ak_VO_Effort_C"
            | "Ak_VO_Effort_Continuous_C"
            | "AnimNotify_PlayParticleEffect"
            | "AnimNotify_PlaySingleShotVFX"
            | "AnimNotify_PlayVFX_C"
            | "AnimNotify_ConditionPlayVFX_C"
            | "AnimNotifyState_PlayTimedVFX"
            | "AnimNotifyState_TimedParticleEffect"
    )
}

impl Timeline {
    #[cfg(feature = "package-parity")]
    pub(super) fn project(d: &CharData) -> Self {
        let f = &d.fighter;
        let [normal_ground, normal_air, special_ground, special_air] =
            TABLES.map(|table| f.pawn[table].as_arr().expect("attack table").to_vec());
        let sequences = f.seq_notifies.clone().unwrap_or_default();
        assert_eq!(serde_json::to_vec(&sequences).unwrap(), serde_json::to_vec(&d.def.seq_notifies).unwrap());
        let mut end_labels = Map::new();
        for (key, m) in &f.montages {
            let labels: BTreeSet<_> = m.sections.iter().filter_map(|s| named_end(m, s.next.as_deref())).collect();
            if !labels.is_empty() {
                end_labels.insert(key.clone(), labels.into_iter().map(str::to_owned).collect());
            }
        }
        Self {
            normal_ground,
            normal_air,
            special_ground,
            special_air,
            montages: f.montages.clone(),
            actor_montages: f.actor_montages.clone().unwrap_or_default(),
            branch_groups: f.branch_groups.clone(),
            sequences,
            mesh_events: MeshEvents::project(d),
            end_labels,
        }
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        // The branch manager walks nested groups recursively with a visited set.
        // Cap the whole graph to bound both stack depth and per-window expansion.
        if self.branch_groups.len() > 64 || self.montages.is_empty() || self.montages.len() > 512 {
            return Err("timeline needs 1..512 montages and at most 64 branch_groups".into());
        }
        for key in self.end_labels.keys() {
            if !self.actor_montages.contains_key(key) {
                self.target("end_labels", key)?;
            }
        }
        let mut branches = 0;
        for (key, group) in &self.branch_groups {
            let path = format!("branch_groups.{key}");
            if !name(key) || group.branch_groups.as_ref().is_some_and(|g| g.len() > 64) {
                return Err(format!("{path}: invalid name or too many nested groups"));
            }
            for entry in group.branch_groups.iter().flatten() {
                self.group(&path, entry)?;
            }
            for (i, row) in group.branches.iter().flatten().enumerate() {
                branches += 1;
                if branches > 1024 {
                    return Err(format!("{path}.Branches[{i}] exceeds 1024 total branch group entries"));
                }
                self.branch(d, &format!("{path}.Branches[{i}]"), row)?;
            }
        }
        for (key, m) in &self.montages {
            self.montage(d, key, m)?;
            expansion::check(key, m, &self.branch_groups)?;
            activations::check(key, m)?;
        }
        self.check_actor_montages(d)?;
        for (key, entries) in &self.sequences {
            let path = format!("sequences.{key}");
            let clip = d.boxes.anims.get(key).ok_or_else(|| format!("{path}: unknown clip"))?;
            self.notifies(d, &path, entries, clip.length, None)?;
        }
        // Count each component the sampler can select, once per tag. KnockBack
        // components are WorldStatic bodies, excluded from combat/phases.rs.
        let mut counts = BTreeMap::new();
        let knock_back = crate::fighter::common::knock_back_shapes(d);
        let mut full_body_trace = false;
        for s in &d.boxes.shapes {
            if s.kind != mvs_data::boxes::BoxKind::Hit {
                continue;
            }
            if knock_back.contains(&s.name) {
                full_body_trace |= s.is_box != Some(true) && s.tags.iter().any(|tag| tag.to_lowercase() == "fullbody");
                continue;
            }
            for tag in &s.tags {
                *counts.entry(tag.to_lowercase()).or_insert(0usize) += 1;
            }
        }
        let lists = self.montages.iter().map(|(key, m)| (key, &m.notifies)).chain(self.sequences.iter());
        // All montage layers write one friction map on the pawn. Reusing
        // a key replaces a factor. Only factors above one can increase
        // the product. Limit these to 16^8 even if all layers overlap.
        let mut friction_keys = BTreeSet::new();
        let mut increases = BTreeSet::new();
        for (key, list) in lists {
            for (i, n) in list.iter().enumerate() {
                let path = format!("{key}.notifies[{i}] ({})", n.cls);
                super::status::check_grants(d, &path, &n.p)?;
                if n.cls == "AnimNotify_SetGroundFriction_C" {
                    let name = n.p.get("Modify Name").and_then(Value::as_str).unwrap_or("None");
                    friction_keys.insert(name);
                    if friction_keys.len() > 64 {
                        return Err(format!(
                            "{path}.p.Modify Name: at most 64 distinct friction modifiers per fighter"
                        ));
                    }
                    if n.p.get("Friction Mult").and_then(Value::as_f64).is_some_and(|v| v > 1.) {
                        increases.insert(name);
                        if increases.len() > 8 {
                            return Err(format!(
                                "{path}.p.Modify Name: at most 8 distinct friction increases per fighter"
                            ));
                        }
                    }
                }
                if n.cls == "AnimNotify_Equip_C"
                    && n.p
                        .get("MeshTag")
                        .and_then(Value::as_str)
                        .is_none_or(|s| !d.def.sub_meshes.contains(&s.to_lowercase()))
                {
                    return Err(format!("{path}.p.MeshTag: expected a declared equipment tag"));
                }
                if n.cls == "AnimNotify_SetSubmeshVisibility_C"
                    && n.p
                        .get("SubmeshTag")
                        .and_then(Value::as_str)
                        .is_none_or(|tag| !d.def.sub_meshes.contains(&tag.to_lowercase()))
                {
                    return Err(format!("{path}.p.SubmeshTag: expected a declared mesh"));
                }
                if let Some(tags) = n.p.get("HitBoxTags").and_then(Value::as_arr) {
                    let mut seen = BTreeSet::new();
                    let mut resolved = 0;
                    for (index, tag) in tags.iter().filter_map(Value::as_str).enumerate() {
                        if !seen.insert(tag.to_lowercase()) {
                            return Err(format!("{path}.HitBoxTags: duplicate {tag}"));
                        }
                        // GetHitBoxes tests FullBody and None before case folding.
                        // A 2D lookup never retries the plain tag.
                        let count = if d.def.use_2d && tag != "FullBody" {
                            counts.get(&format!("{tag}2D").to_lowercase())
                        } else if tag == "None" {
                            None
                        } else {
                            counts.get(&tag.to_lowercase())
                        };
                        if n.cls == SCALED_HIT && count.is_none() {
                            return Err(format!("{path}.p.HitBoxTags[{index}]: no hit shape for {tag}"));
                        }
                        resolved += count.copied().unwrap_or(0);
                    }
                    if resolved == 0 && full_body_trace && trace_only(n, tags, &counts, d.def.use_2d) {
                        continue;
                    }
                    if !(1..=1024).contains(&resolved) {
                        return Err(format!("{path}.HitBoxTags: expected 1..1024 hit shapes, got {resolved}"));
                    }
                }
            }
        }
        let tables = [&self.normal_ground, &self.normal_air, &self.special_ground, &self.special_air];
        for (button, (table, rows)) in TABLES.into_iter().zip(tables).enumerate() {
            if rows.len() > 512 {
                return Err(format!("{table}: more than 512 rows"));
            }
            for (i, value) in rows.iter().enumerate() {
                let path = format!("{table}[{i}]");
                let row: AttackEntry = from_value(value.clone()).map_err(|why| format!("{path}.{why}"))?;
                let path = format!("{path} ({})", row.attack_montage);
                self.target(&format!("{path}.AttackMontage"), &row.attack_montage)?;
                if row.required_button_input != i32::from(button >= 2) {
                    return Err(format!("{path}.RequiredButtonInput disagrees with table"));
                }
                if !(0..=4).contains(&row.required_direction_input) {
                    return Err(format!("{path}.RequiredDirectionInput must be in 0..4"));
                }
                check_guards(d, &path, row.ability_slot, &row.conditions)?;
            }
        }
        let rows = [self.normal_ground, self.normal_air, self.special_ground, self.special_air];
        for (table, entries) in TABLES.into_iter().zip(rows) {
            d.fighter.pawn.insert(table.into(), Value::Arr(entries));
        }
        d.fighter.montages = self.montages;
        d.fighter.actor_montages = (!self.actor_montages.is_empty()).then_some(self.actor_montages);
        d.fighter.branch_groups = self.branch_groups;
        d.def.seq_notifies.clone_from(&self.sequences);
        d.fighter.seq_notifies = Some(self.sequences);
        self.mesh_events.install(d)?;
        Ok(())
    }

    fn target(&self, path: &str, key: &str) -> Result<(), String> {
        if !self.montages.contains_key(key) {
            return Err(format!("{path}: unknown montage {key}"));
        }
        Ok(())
    }

    fn group(&self, path: &str, key: &str) -> Result<(), String> {
        if !self.branch_groups.contains_key(key) {
            return Err(format!("{path}.BranchGroups: unknown group {key}"));
        }
        Ok(())
    }

    fn branch(&self, d: &CharData, path: &str, row: &Branch) -> Result<(), String> {
        expansion::metadata(path, row)?;
        self.target(&format!("{path}.Attack"), &row.attack)?;
        if !matches!(
            row.button.as_str(),
            "EActionButton::AB_None" | "EActionButton::AB_HeavyAttack" | "EActionButton::AB_SpecialAttack"
        ) {
            return Err(format!("{path}.Button: unknown input {}", row.button));
        }
        if !matches!(
            row.direction.strip_prefix("EActionDirection::AD_"),
            Some(
                "Default"
                    | "Neutral"
                    | "Back"
                    | "Forward"
                    | "Up"
                    | "Down"
                    | "ForwardUp"
                    | "ForwardDown"
                    | "BackUp"
                    | "BackDown"
            )
        ) {
            return Err(format!("{path}.Direction: unknown direction {}", row.direction));
        }
        check_guards(d, path, row.ability_slot, &row.conditions)
    }

    fn montage(&self, d: &CharData, key: &str, m: &Montage) -> Result<(), String> {
        if !name(key) || key.starts_with('@') || self.sequences.contains_key(key) || key != m.name {
            return Err(format!("montages.{key}.name must match its key"));
        }
        if !(0.0001..=600.).contains(&m.length) || !(0.0001..=1000.).contains(&m.rate_scale) {
            return Err(format!("{key}.length or rateScale outside positive clock range"));
        }
        if !(0.0..=600.).contains(&m.blend_in)
            || !(0.0..=600.).contains(&m.blend_out)
            || !(m.blend_out_trigger_time == -1. || (0.0..=600.).contains(&m.blend_out_trigger_time))
            || !matches!(m.blend_out_option.as_deref(), None | Some("Linear" | "Cubic" | "CircularOut"))
        {
            return Err(format!("{key}: invalid blendIn, blendOut, blendOutTriggerTime or blendOutOption"));
        }
        if !m.skin_slot_notifies.is_empty() || m.group.as_deref().is_some_and(|g| !name(g)) {
            return Err(format!("{key}: unsupported skinSlotNotifies or invalid group"));
        }
        if m.sections.is_empty() || m.sections.len() > 256 || m.sections[0].t != 0. {
            return Err(format!("{key}.sections needs 1..256 sections starting at zero"));
        }
        let declared = self.end_labels.get(key).map_or(&[][..], Vec::as_slice);
        let mut ends = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut time = -1.;
        for (i, section) in m.sections.iter().enumerate() {
            if !name(&section.name) || section.name == "None" || !seen.insert(section.name.to_lowercase()) {
                return Err(format!("{key}.sections[{i}].name is invalid or repeated"));
            }
            let start = crate::math::narrow(section.t);
            if !(start > time && start < crate::math::narrow(m.length)) {
                return Err(format!("{key}.sections[{i}].t must increase within the montage"));
            }
            time = start;
            if let Some(end) = named_end(m, section.next.as_deref()) {
                if !name(end) || !declared.iter().any(|v| v == end) {
                    return Err(format!("{key}.sections[{i}].next: unknown section {end}"));
                }
                ends.insert(end);
            }
        }
        if ends.len() != declared.len() {
            return Err(format!("end_labels.{key}: repeated or unused end label"));
        }
        if !(1..=32).contains(&m.slots.len()) {
            return Err(format!("{key}.slots needs 1..32 tracks"));
        }
        let mut loops = 0.;
        let mut slots = BTreeSet::new();
        for (i, slot) in m.slots.iter().enumerate() {
            let path = format!("{key}.slots[{i}]");
            if !name(&slot.slot) || !slots.insert(&slot.slot) {
                return Err(format!("{path}.slot is invalid or repeated"));
            }
            if slot.segments.is_empty() || slot.segments.len() > 512 || slot.empty_segments.is_some() {
                return Err(format!("{path}.segments needs 1..512 nonempty segments"));
            }
            let mut last = -1.;
            for (j, seg) in slot.segments.iter().enumerate() {
                let path = format!("{path}.segments[{j}]");
                loops += seg.loops;
                if loops > 1024. {
                    return Err(format!("{path}.loops exceeds 1024 total per montage"));
                }
                let clip =
                    d.boxes.anims.get(&seg.anim).ok_or_else(|| format!("{path}.anim: unknown clip {}", seg.anim))?;
                if seg.anim_type != "AnimSequence" {
                    return Err(format!("{path}.animType expected AnimSequence"));
                }
                if !(seg.start > last && seg.start >= 0. && seg.start <= m.length) {
                    return Err(format!("{path}.start must increase within the montage"));
                }
                last = seg.start;
                // seg_time also supports a backward span. Both endpoints must address the clip.
                if ![seg.a0, seg.a1].iter().all(|t| (0.0..=clip.length).contains(t)) {
                    return Err(format!("{path}.a0 or a1 outside {}", seg.anim));
                }
                if !(0.0001..=1000.).contains(&seg.rate)
                    || !(1.0..=65535.).contains(&seg.loops)
                    || seg.loops.fract() != 0.
                {
                    return Err(format!("{path}.rate must be positive and loops a positive integer"));
                }
            }
        }
        self.notifies(d, key, &m.notifies, m.length, Some(m))
    }

    fn notifies(
        &self,
        d: &CharData,
        key: &str,
        entries: &[Notify],
        length: f64,
        montage: Option<&Montage>,
    ) -> Result<(), String> {
        dense::check(key, entries, montage)?;
        let mut last = -1.;
        let mut markers = 0;
        for (i, n) in entries.iter().enumerate() {
            let path = format!("{key}.notifies[{i}] ({})", n.cls);
            // A trigger offset can precede the start. State ends past the last frame
            // are legal and run through the normal interrupted-state cleanup.
            if !(-1.0..=length).contains(&n.t) || n.t < last {
                return Err(format!("{path}.t outside the timeline or out of order"));
            }
            last = n.t;
            // The queued range test opens a zero-width cancel window for
            // the one step crossing its trigger. Branch points cannot do this.
            let crossing = n.state && n.cls == "AnimNotify_BranchWindow_C" && n.tick == NotifyTick::Queued;
            if !(0.0..=600.).contains(&n.dur) || n.state != (n.dur > 0. || crossing) || !(0..=65535).contains(&n.track)
            {
                return Err(format!("{path}: invalid dur, state or track"));
            }
            if n.inst.as_deref().is_some_and(|s| !name(s)) {
                return Err(format!("{path}.inst invalid"));
            }
            match (&n.seq, &n.slot, montage) {
                (None, None, _) => {}
                (Some(seq), Some(slot), Some(m))
                    if m.slots.iter().any(|s| s.slot == *slot && s.segments.iter().any(|seg| seg.anim == *seq)) => {}
                _ => return Err(format!("{path}: seq and slot must refer to the same track")),
            }
            super::settings::check(&path, n)?;
            if matches!(n.cls.as_str(), POINT | WINDOW) {
                markers += if n.state { 2 } else { 1 };
                if markers > 32 {
                    return Err(format!("{path}: more than 32 marker events on one montage"));
                }
            }
            if montage.is_none() {
                if !sequence_handler(&n.cls) {
                    return Err(format!("{path}.cls: unsupported sequence notify"));
                }
                if n.tick != NotifyTick::Queued {
                    return Err(format!("{path}.tick: sequence notify must be Queued"));
                }
            }
            for field in ["ActorClass", "SpawnedActorClass"] {
                if let Some(key) = n.p.get(field).and_then(Value::as_str)
                    && !(field == "SpawnedActorClass" && key == AIMER)
                    && !d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(key))
                {
                    return Err(format!("{path}.{field}: undeclared actor {key}"));
                }
            }
            for field in ["JumpToSection", "MontageSectionOveride", "OnCompleteMontageSectionOverride"] {
                if let Some(section) = n.p.get(field).and_then(Value::as_str)
                    && !montage.is_some_and(|m| has_section(m, section))
                {
                    return Err(format!("{path}.{field}: unknown section {section}"));
                }
            }
            for field in ["BranchGroups", "BranchesToExclude", "Branches"] {
                let Some(values) = n.p.get(field) else { continue };
                let rows = values.as_arr().ok_or_else(|| format!("{path}.{field}: expected list"))?;
                if rows.len() > 256 {
                    return Err(format!("{path}.{field}: more than 256 entries"));
                }
                for (j, value) in rows.iter().enumerate() {
                    let at = format!("{path}.{field}[{j}]");
                    if field == "Branches" {
                        let row: Branch = from_value(value.clone()).map_err(|e| format!("{at}.{e}"))?;
                        self.branch(d, &at, &row)?;
                    } else if !value.is_null() {
                        let label = value.as_str().ok_or_else(|| format!("{at}: expected name"))?;
                        if field == "BranchGroups" {
                            self.group(&path, label)?;
                        } else {
                            self.target(&at, label)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn check_guards(d: &CharData, path: &str, slot: Option<i32>, guards: &[Option<String>]) -> Result<(), String> {
    if let Some(slot) = slot
        && slot != -1
        && usize::try_from(slot).map_or(true, |s| s >= d.def.abilities.len())
    {
        return Err(format!("{path}.AbilitySlot: unknown ability {slot}"));
    }
    if guards.len() > 64 {
        return Err(format!("{path}.Conditions exceeds 64 entries"));
    }
    for (i, guard) in guards.iter().enumerate() {
        if let Some(class) = guard
            && !super::condition(class)
        {
            return Err(format!("{path}.Conditions[{i}]: unknown condition {class}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    mod activations;
    mod dense;
    mod expansion;
    mod friction;
    mod scales;

    use super::*;

    fn body() -> CharData {
        crate::package::body("mod.test.clock", Default::default())
    }

    fn one() -> Timeline {
        serde_json::from_str(
            r#"{
          "normal_ground":[{"RequiredButtonInput":0,"RequiredDirectionInput":4,
            "AttackMontage":"Palm","Conditions":[null],"AllowPreAttackRotation":false}],
          "normal_air":[],"special_ground":[],"special_air":[],
          "montages":{"Palm":{
            "name":"Palm","length":1,"blendIn":0,"blendOut":0.1,"autoBlendOut":true,
            "blendOutTriggerTime":-1,"rateScale":1,
            "sections":[{"name":"Begin","t":0,"next":"Finish"},{"name":"Finish","t":0.5,"next":"None"}],
            "slots":[{"slot":"FullBody","segments":[{"anim":"PackageBody","animType":"AnimSequence",
              "start":0,"a0":1,"a1":0,"rate":1,"loops":1}]}],
            "notifies":[]
          }},
          "branch_groups":{},"sequences":{}
        }"#,
        )
        .unwrap()
    }

    fn state(class: &str) -> Notify {
        Notify {
            cls: class.into(),
            inst: None,
            t: 0.,
            dur: 0.1,
            state: true,
            tick: NotifyTick::Queued,
            track: 0,
            seq: None,
            slot: None,
            p: Default::default(),
        }
    }

    fn hit(tags: &[&str]) -> Notify {
        let mut n = state("AnimNotify_Hitframe_C");
        n.p = serde_json::from_value(serde_json::json!({"HitBoxTags":tags})).unwrap();
        n
    }

    fn install_hit(d: &mut CharData, tags: &[&str]) -> Result<(), String> {
        let mut t = one();
        t.montages["Palm"].notifies.push(hit(tags));
        t.install(d)
    }

    fn with_hit_shape(tags: &[&str]) -> CharData {
        let mut d = body();
        let mut shape = d.boxes.shapes[0].clone();
        shape.name = "Palm".into();
        shape.kind = mvs_data::boxes::BoxKind::Hit;
        shape.tags = tags.iter().map(|s| (*s).into()).collect();
        d.boxes.shapes.push(shape);
        d
    }

    #[test]
    fn hit_tags_need_a_real_hit_shape_and_use_case_insensitive_names() {
        for (tags, why) in [(vec!["Hand"], "got 0"), (vec!["Hand", "HAND"], "duplicate")] {
            let e = install_hit(&mut body(), &tags).unwrap_err();
            assert!(e.contains("Palm.notifies[0]") && e.contains(why), "{e}");
        }
    }

    #[test]
    fn hit_tags_select_the_same_form_as_the_sampler() {
        let mut d = with_hit_shape(&["Hand", "Kick2D", "FullBody", "None", "None2D"]);
        d.def.use_2d = false;
        install_hit(&mut d, &["hAND", "Absent"]).unwrap();
        assert!(install_hit(&mut d, &["Kick", "None"]).unwrap_err().contains("got 0"));
        d.def.use_2d = true;
        assert!(install_hit(&mut d, &["Hand", "fullbody"]).unwrap_err().contains("got 0"));
        install_hit(&mut d, &["Hand", "kICK"]).unwrap();
        install_hit(&mut d, &["None"]).unwrap();
        install_hit(&mut d, &["FullBody"]).unwrap();
    }

    #[test]
    fn count_only_the_selected_colliders_across_all_tags() {
        let mut d = with_hit_shape(&["Hand", "Hand2D", "Foot2D"]);
        let shape = d.boxes.shapes.pop().unwrap();
        d.boxes.shapes.extend(std::iter::repeat_n(shape, 1024));
        d.def.use_2d = true;
        install_hit(&mut d, &["Hand"]).unwrap();
        assert!(install_hit(&mut d, &["Hand", "Foot"]).unwrap_err().contains("got 2048"));
    }

    #[test]
    fn knock_back_shapes_only_suffice_for_a_full_body_trace() {
        let mut d = with_hit_shape(&["Fist2D", "FullBody"]);
        d.def.use_2d = true;
        d.def_extra.knock_back_shapes.push("Palm".into());
        assert!(install_hit(&mut d, &["Fist"]).unwrap_err().contains("got 0"));
        assert!(install_hit(&mut d, &["Fist", "FullBody"]).unwrap_err().contains("got 0"));
        install_hit(&mut d, &["FullBody"]).unwrap();
        d.boxes.shapes[1].is_box = Some(true);
        assert!(install_hit(&mut d, &["FullBody"]).unwrap_err().contains("got 0"));
        d.boxes.shapes[0].name = "Strike".into();
        d.boxes.shapes[0].kind = mvs_data::boxes::BoxKind::Hit;
        d.boxes.shapes[0].tags = vec!["Arm2D".into()];
        install_hit(&mut d, &["Fist", "Arm"]).unwrap();
    }

    #[test]
    fn trace_only_reflection_keeps_plain_tags_without_enabling_their_shapes() {
        let mut d = with_hit_shape(&["FullBody"]);
        d.def.use_2d = true;
        d.def_extra.knock_back_shapes.push("Palm".into());
        let mut shape = d.boxes.shapes[1].clone();
        shape.name = "Guard".into();
        shape.tags = vec!["Shield".into()];
        d.boxes.shapes.push(shape);
        let reflect = |tags: &[&str]| {
            let mut n = hit(tags);
            n.p.insert("ReflectProjectiles".into(), Value::Bool(true));
            n
        };
        let install = |mut d: CharData, n: Notify| {
            let mut t = one();
            t.montages["Palm"].notifies.push(n);
            t.install(&mut d)?;
            Ok::<_, String>(d)
        };
        let tags = &["Shield", "FullBody"];
        let installed = install(d.clone(), reflect(tags)).unwrap();
        let row = &installed.fighter.montages["Palm"].notifies[0];
        assert_eq!(row.p["HitBoxTags"], reflect(tags).p["HitBoxTags"]);
        assert_eq!(installed.boxes.shapes.last().unwrap().tags, ["Shield"]);
        let mut damage = reflect(tags);
        damage.p.insert("Damage".into(), Value::Num(1.));
        for n in [hit(tags), reflect(&["Unknown", "FullBody"]), reflect(&["Shield"]), damage] {
            assert!(install(d.clone(), n).unwrap_err().contains("got 0"));
        }
        d.boxes.shapes[1].is_box = Some(true);
        assert!(install(d, reflect(tags)).unwrap_err().contains("got 0"));
    }

    #[test]
    fn sequence_queue_excludes_montage_polls_and_branch_points() {
        let mut t = one();
        let mut d = with_hit_shape(&["FullBody"]);
        let block = state("AnimNotify_BlockFastFall_C");
        t.montages["Palm"].notifies.push(block.clone());
        let mut rumble = state("AnimNotify_ControllerRumble_C");
        rumble.p.insert("ControllerRumble".into(), Value::Str("SmallForceFeedbackRumbleEffect".into()));
        let mut conditional = rumble.clone();
        conditional.cls = "AnimNotify_ConditionalControllerRumble_C".into();
        conditional.p.insert("Conditions".into(), Value::Arr(vec![Value::Str("PlayerInAirCondition_C".into())]));
        t.montages["Palm"].notifies.push(conditional.clone());
        let mut branch = rumble.clone();
        branch.tick = NotifyTick::BranchingPoint;
        for (n, why) in
            [(block, "unsupported sequence notify"), (conditional, "unsupported sequence notify"), (branch, ".tick")]
        {
            let mut bad = one();
            bad.sequences.insert("PackageBody".into(), vec![n]);
            let e = bad.install(&mut d).unwrap_err();
            assert!(e.contains("sequences.PackageBody.notifies[0]") && e.contains(why), "{e}");
        }
        t.sequences.insert("PackageBody".into(), vec![hit(&["FullBody"]), rumble]);
        t.install(&mut d).unwrap();
        assert_eq!(d.def.seq_notifies["PackageBody"].len(), 2);
    }

    #[test]
    fn a_blend_requires_distinct_selected_tracks_on_every_split_montage() {
        let layers = || serde_json::from_str::<super::super::layers::Layers>(r#"{"ground_air_blend":0.1}"#).unwrap();
        let mut d = body();
        let mut t = one();
        let slots = &mut t.montages["Palm"].slots;
        slots[0].slot = "Ground".into();
        let mut air = slots[0].clone();
        air.slot = "Air".into();
        slots.push(air);
        t.install(&mut d).unwrap();
        layers().install(&mut d).unwrap();
        let mut other = d.fighter.montages["Palm"].clone();
        other.name = "Other".into();
        other.slots.truncate(1);
        other.slots[0].slot = "GroundAir".into();
        d.fighter.montages.insert(other.name.clone(), other);
        let why = layers().install(&mut d).unwrap_err();
        assert!(why.contains("ground_air_blend") && why.contains("Other"), "{why}");
    }

    #[test]
    fn preserve_null_guards_and_reversed_clips() {
        let mut d = body();
        one().install(&mut d).unwrap();
        let table: Vec<AttackEntry> = from_value(d.fighter.pawn[TABLES[0]].clone()).unwrap();
        assert_eq!(table[0].conditions, [None]);
        let s = &d.fighter.montages["Palm"].slots[0].segments[0];
        assert_eq!((s.a0, s.a1), (1., 0.));
    }

    #[test]
    fn dangling_section_group_or_clip_fails_before_install() {
        let mut d = body();
        let mut t = one();
        t.montages["Palm"].sections[0].next = Some("Missing".into());
        assert!(t.install(&mut d).unwrap_err().contains("Palm.sections[0].next"));
        let mut t = one();
        t.branch_groups
            .insert("Ground".into(), BranchGroup { branch_groups: Some(vec!["Lost".into()]), branches: None });
        assert!(t.install(&mut d).unwrap_err().contains("Ground.BranchGroups"));
        let mut t = one();
        t.montages["Palm"].slots[0].segments[0].anim = "Lost".into();
        assert!(t.install(&mut d).unwrap_err().contains("Palm.slots[0].segments[0].anim"));
        assert!(!d.fighter.montages.contains_key("Palm"));
    }
}
