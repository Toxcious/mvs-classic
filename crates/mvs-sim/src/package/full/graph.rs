//! The base layer with montage slots, two carried poses, attachment points and taunts.
//! A hold stage names all slots that must be occupied to freeze locomotion.
//! A conditional slot tree also supplies the graph walk for partial stages.

mod slots;

use mvs_data::{
    CharData, Value,
    fighter::{Map, Montage, Skeleton, SlotHoldNode, Socket, TauntEntry, VirtualBone},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Graph {
    hold_stages: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slots: Option<slots::Slots>,
    dash_stop_blend: bool,
    carried_above: Option<String>,
    carried_below: Option<String>,
    intro: Option<String>,
    dance: Option<String>,
    // Order selects the default taunt. Do not rely on the reader's object order.
    taunts: Vec<(String, TauntEntry)>,
    attachments: Attachments,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachments {
    sockets: Map<Socket>,
    // Endpoints are real bones. Their animated transforms are already baked.
    virtual_bones: Map<[String; 2]>,
    mirror: Map<String>,
    flip: Map<String>,
    mirror_node: Option<bool>,
}

fn name(s: &str) -> bool {
    (1..=256).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

impl Attachments {
    fn checked(self, conditional: bool) -> Result<Skeleton, String> {
        if self.sockets.len() > 1024
            || self.virtual_bones.len() > 1024
            || self.mirror.len() > 4096
            || self.flip.len() > 4096
        {
            return Err("graph.attachments exceeds 1024 sockets, 1024 virtual bones or 4096 mirror/flip entries".into());
        }
        for (bone, axis) in &self.flip {
            if !name(bone) || !matches!(axis.as_str(), "X" | "Y" | "Z" | "XYZ" | "None") {
                return Err(format!("graph.attachments.flip.{bone} invalid bone or axis"));
            }
        }
        for (bone, twin) in &self.mirror {
            if !name(bone) || self.mirror.get(twin) != Some(bone) {
                return Err(format!("graph.attachments.mirror.{bone} expected reciprocal pair"));
            }
        }
        // A virtual bone can have its own flip axis and a virtual mirror.
        // Neither one makes it a physical endpoint for another virtual bone.
        let mut bones = Map::new();
        for (key, [source, target]) in &self.virtual_bones {
            if !name(key)
                || (!conditional && (self.flip.contains_key(key) || self.mirror.contains_key(key)))
                || self.mirror.get(key).is_some_and(|twin| !self.virtual_bones.contains_key(twin))
                || [source, target].iter().any(|b| {
                    self.virtual_bones.contains_key(*b)
                        || (!self.flip.contains_key(*b) && !self.mirror.contains_key(*b))
                })
            {
                return Err(format!(
                    "graph.attachments.virtual_bones.{key} invalid name, mirror or physical endpoints"
                ));
            }
            bones.insert(
                key.clone(),
                VirtualBone { source: source.clone(), target: target.clone(), modify: None, constraint: None },
            );
        }
        for (key, s) in &self.sockets {
            if !name(key)
                || !(self.flip.contains_key(&s.bone)
                    || self.mirror.contains_key(&s.bone)
                    || bones.contains_key(&s.bone))
            {
                return Err(format!("graph.attachments.sockets.{key}.bone unknown attachment or bone"));
            }
            for (field, xyz) in [("loc", s.loc), ("rot", s.rot), ("scale", s.scale)] {
                if xyz.into_iter().any(|x| !(-65535.0..=65535.0).contains(&x)) {
                    return Err(format!("graph.attachments.sockets.{key}.{field} outside -65535..65535"));
                }
            }
        }
        Ok(Skeleton {
            sockets: self.sockets,
            mirror: self.mirror,
            mirror_axis: None,
            mirror_node: self.mirror_node,
            flip: (!self.flip.is_empty()).then_some(self.flip),
            virtual_bones: (!bones.is_empty()).then_some(bones),
        })
    }
}

// FAnimNode_Slot::Update_AnyThread (1424945f0), as in the gamedata importer.
// An additive track cannot hold its source.
fn install_stages(stages: &[Vec<String>], montages: &mut Map<Montage>, nodes: &[SlotHoldNode]) -> Result<(), String> {
    if stages.len() > 64 || stages.iter().map(Vec::len).sum::<usize>() > 256 {
        return Err("graph.hold_stages exceeds 64 stages or 256 slot references".into());
    }
    // A real graph can have a slot with no tracks. It passes its source through.
    let slots: BTreeSet<_> = if nodes.is_empty() {
        montages.values().flat_map(|m| m.slots.iter().map(|s| s.slot.as_str())).collect()
    } else {
        nodes.iter().map(|n| n.slot.as_str()).collect()
    };
    for (i, stage) in stages.iter().enumerate() {
        if stage.is_empty() {
            return Err(format!("graph.hold_stages[{i}] is empty"));
        }
        for (j, slot) in stage.iter().enumerate() {
            if !slots.contains(slot.as_str()) || stage[..j].contains(slot) {
                return Err(format!("graph.hold_stages[{i}][{j}] unknown or duplicate slot {slot}"));
            }
        }
    }
    drop(slots);
    for (key, m) in montages {
        let hold = stages.iter().any(|stage| {
            stage.iter().all(|slot| {
                m.slots.iter().any(|s| s.slot == *slot && !s.segments.is_empty() && s.additive != Some(true))
            })
        });
        if m.holds_source.is_some_and(|explicit| explicit != hold) {
            return Err(format!("montages.{key}.holdsSource conflicts with graph.hold_stages"));
        }
        m.holds_source = hold.then_some(true);
    }
    Ok(())
}

impl Graph {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        let skeleton = self.attachments.checked(self.slots.is_some())?;
        if let Some(slots) = self.slots {
            slots.install(d, &self.hold_stages)?;
        }
        let f = &mut d.fighter;
        install_stages(&self.hold_stages, &mut f.montages, &f.slot_holds.nodes)?;
        f.slot_holds.stages = self.hold_stages;
        f.skeleton = skeleton;

        // DashDance reads the raw anim set while the locomotion player reads the
        // compiled definition. Use the same checked base speed for both.
        let speed = d.def.anim.run_base_speed;
        if !(0.001..=65535.).contains(&speed) {
            return Err("motion.anim.runBaseSpeed outside 0.001..65535".into());
        }
        f.anim_set.insert("RunBaseSpeed".into(), Value::Num(speed));
        f.anim_set.insert("DashStopBlend".into(), Value::Bool(self.dash_stop_blend));
        for (field, clip) in [("CarriedAbove", self.carried_above), ("CarriedBelow", self.carried_below)] {
            if let Some(clip) = clip {
                if !d.boxes.anims.contains_key(&clip) {
                    return Err(format!("graph.{field} unknown clip {clip}"));
                }
                f.anim_set.insert(field.into(), Value::Str(clip));
            }
        }
        let montage = |field: &str, key: &str| {
            if f.montages.contains_key(key) { Ok(()) } else { Err(format!("graph.{field} unknown montage {key}")) }
        };
        if let Some(key) = &self.intro {
            montage("intro", key)?;
        }
        if let Some(key) = &self.dance {
            montage("dance", key)?;
        }
        f.skin.intro_montage = self.intro;
        f.dance_montage = self.dance.map(Some);

        if self.taunts.len() > 256 {
            return Err("graph.taunts exceeds 256 entries".into());
        }
        let mut table = Map::new();
        for (i, (key, entry)) in self.taunts.into_iter().enumerate() {
            let path = format!("taunts[{i}]");
            if !name(&key) || key.starts_with("@mod.") || table.contains_key(&key) || !name(&entry.slug) {
                return Err(format!("graph.{path} invalid or duplicate key or slug"));
            }
            if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&entry.priority) || entry.priority.fract() != 0. {
                return Err(format!("graph.{path}.priority expected a signed integer"));
            }
            if let Some(m) = &entry.montage {
                montage(&path, m)?;
            } else if entry.sticker.is_none() {
                return Err(format!("graph.{path} needs a montage or sticker"));
            }
            if let Some(s) = &entry.sticker
                && (!name(&s.ps) || s.scale.iter().any(|x| !(-65535.0..=65535.0).contains(x)))
            {
                return Err(format!("graph.{path}.sticker invalid event or scale"));
            }
            conditions(&path, &entry.conds)?;
            table.insert(key, entry);
        }
        for (i, taunt) in d.def.taunts.iter().enumerate() {
            let path = format!("default_taunts[{i}]");
            montage(&path, &taunt.montage)?;
            conditions(&path, &taunt.conds)?;
        }
        f.taunts.clone_from(&d.def.taunts);
        f.taunt_table = (!table.is_empty()).then_some(table);
        Ok(())
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project_with_slots(d: &CharData, inputs: Map<String>) -> Self {
        Self { slots: Some(slots::Slots::project(d, inputs)), ..Self::project(d) }
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project(d: &CharData) -> Self {
        let f = &d.fighter;
        let sk = &f.skeleton;
        let clip = |field: &str| f.anim_set.get(field).and_then(Value::as_str).map(str::to_owned);
        Self {
            hold_stages: f.slot_holds.stages.clone(),
            slots: None,
            dash_stop_blend: f.anim_set.get("DashStopBlend").and_then(Value::as_bool) != Some(false),
            carried_above: clip("CarriedAbove"),
            carried_below: clip("CarriedBelow"),
            intro: f
                .skin
                .intro_montage
                .clone()
                .or_else(|| f.pawn.get("IntroAnimation").and_then(Value::as_str).map(str::to_owned)),
            dance: f.dance_montage.clone().flatten(),
            taunts: f.taunt_table.clone().unwrap_or_default().into_iter().collect(),
            attachments: Attachments {
                sockets: sk.sockets.clone(),
                virtual_bones: sk
                    .virtual_bones
                    .iter()
                    .flatten()
                    .map(|(key, b)| (key.clone(), [b.source.clone(), b.target.clone()]))
                    .collect(),
                mirror: sk.mirror.clone(),
                flip: sk.flip.clone().unwrap_or_default(),
                mirror_node: sk.mirror_node,
            },
        }
    }
}

pub(super) fn check_words(d: &CharData, words: usize) -> Result<(), String> {
    slots::check_words(d, words)
}

fn conditions(path: &str, items: &[String]) -> Result<(), String> {
    if items.len() > 64 {
        return Err(format!("graph.{path}.conds exceeds 64 conditions"));
    }
    for (i, c) in items.iter().enumerate() {
        if !super::condition(c) {
            return Err(format!("graph.{path}.conds[{i}] unknown condition {c}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_stages_require_declared_slots() {
        let mut m = Map::new();
        assert!(install_stages(&[vec![]], &mut m, &[]).is_err());
        assert!(install_stages(&[vec!["absent".into()]], &mut m, &[]).is_err());
    }

    #[test]
    fn hold_requires_non_additive_tracks_for_the_whole_stage() {
        let m: Montage = serde_json::from_str(
            r#"{
          "name":"Step","length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,
          "blendOutTriggerTime":0,"rateScale":1,"sections":[],"notifies":[],
          "slots":[{"slot":"Body","segments":[
             {"anim":"Move","animType":"Sequence","start":0,"a0":0,"a1":1,"rate":1,"loops":1}
          ]}]
        }"#,
        )
        .unwrap();
        let mut moves: Map<_> = [("Step".into(), m)].into();
        let stages = [vec!["Body".into()]];
        install_stages(&stages, &mut moves, &[]).unwrap();
        assert_eq!(moves["Step"].holds_source, Some(true));
        moves["Step"].slots[0].additive = Some(true);
        assert!(install_stages(&stages, &mut moves, &[]).is_err());
        moves["Step"].holds_source = None;
        install_stages(&stages, &mut moves, &[]).unwrap();
        assert_eq!(moves["Step"].holds_source, None);
    }

    #[test]
    fn virtual_bones_must_terminate_and_mirror_pairs_must_agree() {
        let empty = || Attachments {
            sockets: Map::new(),
            virtual_bones: Map::new(),
            mirror: Map::new(),
            flip: Map::new(),
            mirror_node: None,
        };
        let mut a = empty();
        a.virtual_bones.insert("loop".into(), ["loop".into(), "loop".into()]);
        assert!(a.checked(false).is_err());
        let mut b = empty();
        b.mirror.insert("left".into(), "right".into());
        assert!(b.checked(false).is_err());
        let mut c = empty();
        c.mirror.insert("left".into(), "right".into());
        c.mirror.insert("right".into(), "left".into());
        c.checked(false).unwrap();
        let mut d = empty();
        d.flip.insert("loop".into(), "Y".into());
        d.virtual_bones.insert("loop".into(), ["loop".into(), "loop".into()]);
        assert!(d.checked(true).is_err());
    }
}
