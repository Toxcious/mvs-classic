//! A conditional slot tree uses the same slot walk as imported characters.
//! Keep node indices and the hold flags' order. The package supplies no class.

mod stages;
#[cfg(test)]
mod tests;

use super::name;
use crate::fighter::anim::slot_blend::ZERO_W;
use mvs_data::{
    CharData, Props, Value,
    fighter::{MachineFlags, Map, SlotGraph, SlotGraphNode as Node, SlotHoldNode},
};
use serde::{Deserialize, Serialize};
use stages::Branch;
use std::collections::{BTreeMap, BTreeSet};

const INPUTS: &str = "@slot_inputs";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slots {
    nodes: Vec<SlotHoldNode>,
    graph: SlotGraph,
    layer: Map<MachineFlags>,
    inputs: Map<String>,
    /// These tracks dispatch their sequence notifies without replacing the
    /// locomotion pose. They have no node in the graph or hold stage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    passthrough: Vec<String>,
}

fn selector(d: &CharData, s: &str) -> bool {
    match s {
        "actor_aim" | "actor_aim_inverse" | "actor_control" | "actor_mirror" => true,
        "moving" | "falling" | "axis_x" | "axis_y" | "mirror_x" | "mirror_y" | "true" | "false" => true,
        _ => {
            if let Some(tag) = s.strip_prefix("visible:") {
                // SetSubMeshVisibility always looks up the lowercase name.
                return tag.to_lowercase() == tag && d.def.sub_meshes.iter().any(|t| t == tag);
            }
            s.strip_prefix("word:").is_some_and(|i| i.parse::<usize>().is_ok_and(|n| n < 1024 && n.to_string() == i))
        }
    }
}

// The script is attached after the simulation. Check its actual extent at bind.
pub(super) fn check_words(d: &CharData, words: usize) -> Result<(), String> {
    let Some(inputs) = d.fighter.pawn.get(INPUTS).and_then(Value::as_obj) else { return Ok(()) };
    for (name, value) in inputs {
        if let Some(i) = value.as_str().and_then(|s| s.strip_prefix("word:"))
            && !i.parse::<usize>().is_ok_and(|n| n < words)
        {
            return Err(format!("graph.slots.inputs.{name} needs script word {i}, only {words} available"));
        }
    }
    Ok(())
}

impl Slots {
    // A bound input replaces the serialized default, even when it is constant.
    fn constant(&self, input: Option<&str>, default: f32) -> Option<f32> {
        let Some(key) = input else { return Some(default) };
        match self.inputs.get(key)?.as_str() {
            "true" => Some(1.),
            "false" => Some(0.),
            _ => None,
        }
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project(d: &CharData, inputs: Map<String>) -> Self {
        let h = &d.fighter.slot_holds;
        assert!(h.machines.is_empty(), "local slot state machines are unsupported");
        Self { nodes: h.nodes.clone(), graph: h.graph.clone(), layer: h.layer.clone(), inputs, passthrough: Vec::new() }
    }

    fn layers(&self, d: &CharData) -> Result<(), String> {
        // Only these two flags vary in fighter::anim::update. The entry states
        // and the other restart rules are the shared locomotion player's.
        let base = &d.fighter.slot_holds.layer;
        if base.len() != self.layer.len() {
            return Err("graph.slots.layer requires every base machine".into());
        }
        for (key, b) in base {
            if !self.layer.get(key).is_some_and(|m| {
                m.entry == b.entry
                    && (key == "AirState" || m.reinit == b.reinit)
                    && (key == "MovementAndHitReact" || m.skip_first == b.skip_first)
            }) {
                return Err(format!("graph.slots.layer.{key} missing or unsupported machine flags"));
            }
        }
        Ok(())
    }

    fn checked(&self, d: &CharData, stages: &[Vec<String>]) -> Result<Props, String> {
        if !(1..=128).contains(&self.graph.nodes.len())
            || !(1..=128).contains(&self.nodes.len())
            || self.graph.cached.is_some()
        {
            return Err("graph.slots expects 1..128 graph nodes and slot flags, without cached poses".into());
        }
        self.layers(d)?;
        let mut flags = BTreeMap::new();
        let mut bits = BTreeMap::new();
        for (i, h) in self.nodes.iter().enumerate() {
            if !name(&h.slot) || !name(&h.node) || flags.insert(h.node.as_str(), h).is_some() {
                return Err(format!("graph.slots.nodes[{i}] invalid slot or duplicate node"));
            }
            bits.entry(h.slot.as_str()).or_insert(1u128 << i);
        }
        let mut names = BTreeSet::new();
        let mut needed = BTreeSet::<&str>::new();
        let mut inputs = Props::new();
        let mut tree = Vec::new();
        let child = |i: i32| {
            usize::try_from(i)
                .ok()
                .filter(|&j| j < self.graph.nodes.len())
                .ok_or_else(|| format!("graph.slots.graph invalid node index {i}"))
        };
        for (i, n) in self.graph.nodes.iter().enumerate() {
            let (id, branch) = match n {
                Node::Slot { node, slot, src } => {
                    let Some(h) = flags.remove(node.as_str()).filter(|h| h.slot == *slot) else {
                        return Err(format!("graph.slots.graph.nodes[{i}] missing matching slot flags for {node}"));
                    };
                    (node, Branch::Slot(child(*src)?, if h.always { 0 } else { bits[slot.as_str()] }))
                }
                Node::Src { node, kind }
                    if matches!(kind.as_str(), "AnimNode_LinkedAnimLayer" | "AnimNode_LinkedAnimGraph") =>
                {
                    (node, Branch::Source)
                }
                Node::Two { node, input, ty, alpha, a, b, scale_bias: None }
                    if ty == "Float" && (0.0..=1.0).contains(alpha) =>
                {
                    needed.extend(input.as_deref());
                    let (a, b) = (child(*a)?, child(*b)?);
                    // Same float32 thresholds as slot_blend::parts_walk.
                    let branch = match self.constant(input.as_deref(), crate::math::narrow(*alpha)) {
                        Some(x) if x <= ZERO_W => Branch::Fixed(a, b),
                        Some(x) if x >= 1. - ZERO_W => Branch::Fixed(b, a),
                        _ => Branch::Blend(a, b),
                    };
                    (node, branch)
                }
                Node::Bool { node, input, value, blend, poses, opts: None }
                    if poses.len() == 2 && blend.len() == 2 && blend.iter().all(|t| (0.0..=60.).contains(t)) =>
                {
                    needed.extend(input.as_deref());
                    let (on, off) = (child(poses[0])?, child(poses[1])?);
                    let branch = match self.constant(input.as_deref(), if *value { 1. } else { 0. }) {
                        Some(0.) => Branch::Fixed(off, on),
                        Some(_) => Branch::Fixed(on, off),
                        None => Branch::Blend(on, off),
                    };
                    (node, branch)
                }
                // The walk takes the base only. Preserve the other branch for
                // layer consumers and the importer's structural hold analysis.
                Node::Other { node, kind, poses }
                    if matches!(kind.as_str(), "AnimNode_ApplyAdditive" | "AnimNode_LayeredBoneBlend")
                        && poses.len() == 2 =>
                {
                    inputs.insert(node.clone(), Value::Str("false".into()));
                    (node, Branch::Base(child(poses[0])?, child(poses[1])?))
                }
                Node::Other { node, kind, poses } if kind == "AnimNode_SequencePlayer" && poses.is_empty() => {
                    (node, Branch::Sequence)
                }
                _ => return Err(format!("graph.slots.graph.nodes[{i}] unsupported node or blend settings")),
            };
            if !name(id) || !names.insert(id) {
                return Err(format!("graph.slots.graph.nodes[{i}] invalid or duplicate node name {id}"));
            }
            tree.push(branch);
        }
        if !flags.is_empty() {
            return Err("graph.slots.nodes has flags with no matching slot".into());
        }
        for (id, s) in &self.inputs {
            if !name(id) || !needed.remove(id.as_str()) || inputs.contains_key(id) || !selector(d, s) {
                return Err(format!("graph.slots.inputs.{id} unused or invalid selector {s}"));
            }
            inputs.insert(id.clone(), Value::Str(s.clone()));
        }
        if let Some(missing) = needed.first() {
            return Err(format!("graph.slots.inputs missing selector for {missing}"));
        }
        let active = stages::check(&tree, child(self.graph.root)?, stages, &bits)?;
        let visible: BTreeSet<_> = self
            .graph
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| match n {
                Node::Slot { slot, .. } if active & (1u128 << i) != 0 => Some(slot.as_str()),
                _ => None,
            })
            .collect();
        if self.passthrough.len() > 128 {
            return Err("graph.slots.passthrough exceeds 128 slots".into());
        }
        let mut passthrough = BTreeMap::new();
        for (i, key) in self.passthrough.iter().enumerate() {
            if !name(key) || bits.contains_key(key.as_str()) || passthrough.insert(key.as_str(), false).is_some() {
                return Err(format!("graph.slots.passthrough[{i}] invalid, repeated or posed slot {key}"));
            }
        }
        for m in d.fighter.montages.values() {
            let mut needs_pose = false;
            let mut has_pose = false;
            for s in &m.slots {
                if let Some(used) = passthrough.get_mut(s.slot.as_str()) {
                    // slot_notifies_pass accepts tracks without a slot node.
                    // graph_slots evaluates the remaining nodes as usual.
                    *used |= !s.segments.is_empty();
                    continue;
                }
                if !bits.contains_key(s.slot.as_str()) {
                    return Err(format!("graph.slots missing slot {} of {}", s.slot, m.name));
                }
                if !s.segments.is_empty() && s.additive != Some(true) {
                    needs_pose = true;
                    has_pose |= visible.contains(s.slot.as_str());
                }
            }
            if needs_pose && !has_pose {
                return Err(format!("graph.slots places every track of {} outside the base walk", m.name));
            }
        }
        if let Some((key, _)) = passthrough.into_iter().find(|(_, used)| !used) {
            return Err(format!("graph.slots.passthrough unused slot {key}"));
        }
        Ok(inputs)
    }

    pub(super) fn install(self, d: &mut CharData, stages: &[Vec<String>]) -> Result<(), String> {
        let inputs = self.checked(d, stages)?;
        let h = &mut d.fighter.slot_holds;
        h.nodes = self.nodes;
        h.graph = self.graph;
        h.layer = self.layer;
        d.fighter.pawn.insert(INPUTS.into(), Value::Obj(inputs));
        Ok(())
    }
}
