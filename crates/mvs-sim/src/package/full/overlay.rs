//! A two-track mask on the simulation skeleton. The slot walk evaluates the
//! base. The other branch has its own timed list, stepped after montage update.

#[cfg(test)]
mod tests;

use super::{motion, slot_inputs};
use crate::{
    Real, World,
    chars::CharState,
    consts::DELTA_SECONDS,
    fighter::{
        FighterId,
        anim::{
            SlotBlend, masked,
            slot_blend::{slot_blend_reset, step_list},
        },
        common::warn_text,
        control::char_data_in,
    },
};
use mvs_data::{
    CharData, Props, Value,
    boxes::SkelIndex,
    def::{AnimSet, SetExtra},
    fighter::{Montage, SlotGraph, SlotGraphNode as Node},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const KEY: &str = "@overlay";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Overlay {
    node: String,
    mask: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fallback_idle: Vec<String>,
}

// The graph compiler already checked all indices, bounded the expanded
// walk, and rejected cycles. Each of the overlay nodes needs one parent.
fn links(g: &SlotGraph, id: i32) -> usize {
    g.nodes
        .iter()
        .map(|n| match n {
            Node::Slot { src, .. } => usize::from(*src == id),
            Node::Two { a, b, .. } => usize::from(*a == id) + usize::from(*b == id),
            Node::Bool { poses, .. } | Node::Other { poses, .. } => poses.iter().filter(|&&i| i == id).count(),
            _ => 0,
        })
        .sum()
}

fn node(g: &SlotGraph, id: i32) -> &Node {
    &g.nodes[usize::try_from(id).expect("checked graph index")]
}

struct Binding<'a> {
    slots: [&'a str; 2],
    covers: Vec<&'a str>,
    base: i32,
}

fn bind<'a>(d: &'a CharData, name: &str) -> Result<Binding<'a>, String> {
    let Some(inputs) = d.fighter.pawn.get("@slot_inputs").and_then(Value::as_obj) else {
        return Err("overlay requires graph.slots".into());
    };
    let g = &d.fighter.slot_holds.graph;
    let Some((id, Node::Bool { poses, input: Some(input), .. })) =
        g.nodes.iter().enumerate().find(|(_, n)| matches!(n, Node::Bool { node, .. } if node == name))
    else {
        return Err(format!("overlay.node {name} needs a bool with an input"));
    };
    let id = i32::try_from(id).expect("bounded graph index");
    if links(g, id) != 1 || matches!(inputs.get(input).and_then(Value::as_str), None | Some("true" | "false")) {
        return Err(format!("overlay.node {name} needs one parent and a variable input"));
    }

    // The mask applies to the whole base pose. A conditional branch above
    // it, or a full-body track hiding it, would need another blend weight.
    let mut covers = Vec::new();
    let mut i = g.root;
    let base = loop {
        match node(g, i) {
            Node::Slot { slot, src, .. } => {
                covers.push(slot.as_str());
                i = *src;
            }
            Node::Other { kind, poses, .. } if kind == "AnimNode_ApplyAdditive" => i = poses[0],
            Node::Other { kind, poses, .. } if kind == "AnimNode_LayeredBoneBlend" && poses[1] == id => break poses[0],
            _ => return Err(format!("overlay.node {name} needs the second pose of a top-level LayeredBoneBlend")),
        }
    };
    let child = |index| match node(g, index) {
        Node::Slot { slot, src, .. }
            if *src == base
                && links(g, index) == 1
                && g.nodes.iter().filter(|n| matches!(n, Node::Slot { slot: s, .. } if s == slot)).count() == 1 =>
        {
            Ok(slot.as_str())
        }
        _ => Err(format!("overlay.node {name} needs two distinct unshared slots over the layer base")),
    };
    Ok(Binding { slots: [child(poses[0])?, child(poses[1])?], covers, base })
}

fn affects_shapes(sk: &SkelIndex, mask: &[i32]) -> bool {
    sk.shape_bone.iter().chain([&sk.com]).any(|&bone| {
        let mut b = bone;
        while let Ok(i) = usize::try_from(b) {
            if mask.contains(&b) {
                return true;
            }
            b = sk.parents[i];
        }
        false
    })
}

fn track(m: &Montage, slot: &str) -> bool {
    m.slots.iter().any(|s| s.slot == slot && s.additive != Some(true) && !s.segments.is_empty())
}

// Consider both sides of every blend. If a slot lacks a usable track the
// walk may mix in the current locomotion clip, even at full montage weight.
fn reaches_motion(g: &SlotGraph, m: &Montage, i: i32) -> bool {
    let reaches = |j| reaches_motion(g, m, j);
    match node(g, i) {
        Node::Src { .. } => true,
        Node::Slot { slot, src, .. } => !track(m, slot) && reaches(*src),
        Node::Bool { poses, .. } => poses.iter().copied().any(reaches),
        Node::Two { a, b, .. } => reaches(*a) || reaches(*b),
        Node::Other { poses, .. } => reaches(poses[0]),
        _ => unreachable!("checked slot graph"),
    }
}

fn sample(sk: &SkelIndex, clip: &str) -> Result<(), String> {
    if !sk.clips.contains_key(clip) {
        return Err(format!("overlay requires geometry.skel clip {clip}"));
    }
    Ok(())
}

fn motion_samples(sk: &SkelIndex, a: &AnimSet, x: &SetExtra) -> Result<(), String> {
    // mix_poses takes loco_anim itself. A composite name has no local track.
    for clip in [
        &a.idle,
        &a.idle_land,
        &a.crouch,
        &a.crouch_land,
        &a.run,
        &a.run_stop,
        &a.run_stop2,
        &a.run_land,
        &a.crouch_in,
        &a.crouch_out,
        &a.wall_enter,
        &a.wall_idle,
        &a.fall,
        &a.fast_fall,
        &a.jump1,
        &a.jump2,
        &a.hr_front,
        &a.hr_back,
        &a.recover,
        &a.fly_back,
        &a.fly_forward,
        &a.fly_back_intro,
        &a.fly_forward_intro,
        &a.wall_bounce_back,
        &a.wall_bounce_front,
        &a.floor_bounce_back,
        &a.floor_bounce_front,
    ]
    .into_iter()
    .chain(&a.hr_n)
    .flatten()
    {
        sample(sk, clip)?;
    }
    if let Some(h) = &a.hover {
        sample(sk, &h.enter)?;
        sample(sk, &h.looping)?;
    }
    if let Some(c) = &x.crouch_run {
        sample(sk, &c.anim)?;
        for clip in c.into.iter().chain(&c.out_of) {
            sample(sk, clip)?;
        }
    }
    if let Some(e) = &x.edge_idle {
        for clip in [&e.idle, &e.crouch, &e.land] {
            sample(sk, clip)?;
        }
    }
    Ok(())
}

impl Overlay {
    #[cfg(feature = "package-parity")]
    pub(super) fn project(node: &str, mask: &str, fallback_idle: Vec<String>) -> Self {
        Self { node: node.into(), mask: mask.into(), fallback_idle }
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        let b = bind(d, &self.node)?;
        let sk = d.boxes.skel.as_ref().ok_or("overlay requires geometry.skel")?;
        if !sk.masks.get(&self.mask).is_some_and(|mask| affects_shapes(sk, mask)) {
            return Err(format!("overlay.mask {} needs a mask affecting a shape or center", self.mask));
        }
        let mut found = false;
        let mut locomotion = false;
        for m in d.fighter.montages.values() {
            if !m.slots.iter().any(|s| b.slots.contains(&s.slot.as_str())) {
                continue;
            }
            if !b.slots.iter().all(|slot| track(m, slot)) || b.covers.iter().any(|slot| track(m, slot)) {
                return Err(format!("overlay needs both non-additive tracks and an uncovered base in {}", m.name));
            }
            for s in &m.slots {
                if s.additive != Some(true) {
                    for segment in &s.segments {
                        sample(sk, &segment.anim)?;
                    }
                }
            }
            found = true;
            locomotion |= reaches_motion(&d.fighter.slot_holds.graph, m, b.base);
        }
        if !found {
            return Err("overlay needs a montage with both mask tracks".into());
        }
        let mut missing = BTreeSet::new();
        if locomotion {
            motion_samples(sk, &d.def.anim, &d.def_extra.anim)?;
            for clip in [&d.def.anim.alt_enter, &d.def.anim.alt_loop].into_iter().flatten() {
                sample(sk, clip)?;
            }
            for (key, a) in d.def.anim_sets.iter().flatten() {
                let timing = d
                    .def_extra
                    .anim_sets
                    .as_ref()
                    .and_then(|sets| sets.get(key))
                    .ok_or("overlay needs timing for the alternate set")?;
                motion_samples(sk, a, timing)?;
                for clip in [&a.alt_enter, &a.alt_loop].into_iter().flatten() {
                    if !sk.clips.contains_key(clip) {
                        missing.insert(clip);
                    }
                }
            }
        }
        if missing.len() != self.fallback_idle.len() || missing != self.fallback_idle.iter().collect() {
            return Err(format!(
                "overlay.fallback_idle must list exactly the unsampled alternate idle clips {missing:?}"
            ));
        }
        let config: Props = [
            ("node".into(), Value::Str(self.node)),
            ("mask".into(), Value::Str(self.mask)),
            ("first".into(), Value::Str(b.slots[0].into())),
            ("second".into(), Value::Str(b.slots[1].into())),
            ("idle".into(), Value::Arr(self.fallback_idle.into_iter().map(Value::Str).collect())),
        ]
        .into();
        d.fighter.pawn.insert(KEY.into(), Value::Obj(config));
        Ok(())
    }
}

pub(super) fn initial(d: &CharData) -> Option<Box<SlotBlend>> {
    d.fighter.pawn.contains_key(KEY).then(Default::default)
}

pub(super) fn match_reset(w: &mut World, f: FighterId) {
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs
        && let Some(s) = &mut v.overlay
    {
        slot_blend_reset(s);
    }
}

pub(super) fn anim_update(w: &mut World, f: FighterId, dilation: Real, pre: bool) {
    if pre {
        motion::anim_update(w, f, dilation, true);
        return;
    }
    if !matches!(&w.fighter(f).cs, CharState::Package(v) if v.overlay.is_some()) {
        return;
    }
    let data = w.data.clone();
    let d = char_data_in(&data, w, f);
    let key = d.fighter.pawn[KEY].as_obj().expect("checked overlay")["node"].as_str().expect("node");
    let Some(n @ Node::Bool { input: Some(input), .. }) =
        d.fighter.slot_holds.graph.nodes.iter().find(|n| matches!(n, Node::Bool { node, .. } if node == key))
    else {
        unreachable!("checked overlay node")
    };
    let on = slot_inputs::slot_input(w, f, w.lit(input)) != 0.;
    if let CharState::Package(v) = &mut w.fighter_mut(f).cs
        && let Some(s) = &mut v.overlay
    {
        step_list(s, 0, n, on, DELTA_SECONDS * dilation);
    }
}

pub(super) fn pose(w: &World, f: FighterId, out: &mut [f32]) -> bool {
    let CharState::Package(v) = &w.fighter(f).cs else { return false };
    let Some(s) = &v.overlay else { return false };
    let cfg = w.char_data(f).fighter.pawn[KEY].as_obj().expect("checked overlay");
    let text = |k: &str| cfg[k].as_str().expect("checked string");
    let weight = s.w.first().copied().unwrap_or(0.);
    let mix = &v.mix.as_ref().expect("overlay requires graph.slots").slot_mix;
    match masked::pose(w, f, out, [text("first"), text("second")], text("mask"), weight, mix) {
        Ok(posed) => posed,
        Err(masked::Missing::Clip { name, .. })
            if cfg["idle"].as_arr().expect("idle clips").iter().any(|s| s.as_str() == Some(name.as_str())) =>
        {
            false
        }
        Err(e) => {
            warn_text(w, &format!("{}: overlay missing {e:?}", w.names.str(w.fighter(f).ch)));
            false
        }
    }
}
