//! Tom_and_Jerry_AnimBP's rocket arms under the sim's shapes:
//! AnimGraphNode_LayeredBoneBlend under Slot OverrideSlot (the class data: BasePose the aim tree, BlendPoses[0]
//! BlendListByBool_1, LayerSetup[0].BranchFilters tom_un_L_clav / tom_un_R_clav with BlendDepth 0, BlendWeights [1]
//! unbound, bMeshSpaceRotationBlend / bMeshSpaceScaleBlend false): the two clavicles and every bone under them take
//! the layer whole, in local space. The layer is BlendListByBool_1 (bActiveValue <- RocketControlBool,
//! BPI_SetControlBool @16129; BlendTime [0.1, 0.1]) over Slot ControlL (true) / Slot ControlR (false), each over the
//! aim tree. Only Tom_and_Jerry_Rocket_Ground_Montage has ControlL / ControlR tracks. The slot walk
//! (`fighter::anim` graph_slots) takes the node's base alone (aim.rs `slot_input`); this file steps the list (sim
//! state: `TomAndJerryAnim::arms`, which the view reads for the drawn arms) and lays the layer over the shapes' pose
//! (CharHooks.pose), on the bones the boxes bind keeps for the shapes (the skeleton's mask `arms`).
//!
//! The shapes' pose while a ControlL / ControlR track is shown: the aim tree as the slot walk mixed it (the fighter's
//! anim / anim time, then `TomAndJerryPawnState::slot_mix` in order, each pose = lerp(pose, mix, w), here as local
//! transforms: BlendTwoPosesTogether's kernels), the arms' bones from the list's two slot poses mixed by child 0's
//! weight, then the shapes placed on it (`write_shapes`). The hit rotation is null with a montage shown.
//! Deviation: the slot poses are the montage's tracks whole, its blend-in and blend-out weight aside, as every
//! character's shown montage under the shapes (`sample_boxes` without a slot_source hook); the view mixes them over
//! the aim tree by the montage's weight.
//! Deviation: the aim mix of the shapes' other bones is the local-space blend here and the box tracks' lerp outside
//! the rocket's tracks (`sample_boxes`' slot mix).

use super::state::{tj, tj_w};
use crate::Real;
use crate::consts::DELTA_SECONDS;
use crate::fighter::FighterId;
use crate::fighter::anim::masked::{self, Missing};
use crate::fighter::anim::slot_blend::step_list;
use crate::fighter::common::warn_text;
use crate::fighter::control::char_data_in;
use crate::world::World;
use mvs_data::fighter::{SlotGraph, SlotGraphNode};

/// The layer's BlendListByBool node in the data's slot graph.
pub const ARMS_LIST: &str = "AnimGraphNode_BlendListByBool_1";
/// BlendPose[0] / [1] of the list.
pub const ARMS_SLOTS: [&str; 2] = ["ControlL", "ControlR"];
const MASK: &str = "arms";

/// BlendListByBool_1 of the data's slot graph: its node index and the node, none (with a warning) when the graph lacks
/// it or its two poses are not the Slots ControlL / ControlR.
fn arms_list(w: &World, f: FighterId) -> Option<&SlotGraphNode> {
    let found = arms_node(&char_data_in(&w.data, w, f).fighter.slot_holds.graph);
    if found.is_some() {
        return found;
    }
    warn_text(
        w,
        &format!(
            "Tom and Jerry arms: the data's slot graph has no {ARMS_LIST} over {} / {}: the rocket arms are not posed",
            ARMS_SLOTS[0], ARMS_SLOTS[1]
        ),
    );
    None
}

/// The graph's first BlendListByBool_1 when its two poses are the Slots ControlL / ControlR (no warning).
pub fn arms_node(g: &SlotGraph) -> Option<&SlotGraphNode> {
    let found = g.nodes.iter().find(|n| matches!(n, SlotGraphNode::Bool { node, .. } if node == ARMS_LIST));
    let ok = found.is_some_and(|n| match n {
        SlotGraphNode::Bool { poses, .. } => {
            poses.len() == 2
                && poses.iter().enumerate().all(|(i, &c)| {
                    usize::try_from(c)
                        .ok()
                        .and_then(|c| g.nodes.get(c))
                        .is_some_and(|s| matches!(s, SlotGraphNode::Slot { slot, .. } if slot == ARMS_SLOTS[i]))
                })
        }
        _ => false,
    });
    if ok { found } else { None }
}

/// `armsUpdate` (CharHooks.animUpdate after the montage update; a live pawn: the layer's weight is 1, so the list is
/// updated each update): BlendListByBool_1's FAlphaBlend by the instance's delta, the hit pause's dilation in it. The
/// list's state sits at index 0 of `TomAndJerryAnim::arms`. Called by pawn.rs's hooks.
pub fn arms_update(w: &mut World, f: FighterId, dilation: Real) {
    let data = w.data.clone();
    let g = &char_data_in(&data, w, f).fighter.slot_holds.graph;
    let Some(n) = g.nodes.iter().find(|n| matches!(n, SlotGraphNode::Bool { node, .. } if node == ARMS_LIST)) else {
        // (the check of `arms_list`, with its warning)
        arms_list(w, f);
        return;
    };
    if arms_list(w, f).is_none() {
        return;
    }
    let a = &mut tj_w(w, f).anim;
    let on = a.rocket_control;
    step_list(&mut a.arms, 0, n, on, DELTA_SECONDS * dilation);
}

/// `armsLeftWeight`: ControlL's (child 0's) weight in the list as last updated.
pub fn arms_left_weight(w: &World, f: FighterId) -> Real {
    tj(w, f).anim.arms.w.first().copied().unwrap_or(0.0)
}

/// `armShapes` (CharHooks.pose): `s` holds the fighter's anim's box tracks at its anim time. The layer over the shapes'
/// pose; false (`s` as it is) unless the shown montage has a ControlL or ControlR track. Called by pawn.rs's hooks.
pub fn arm_shapes(w: &World, f: FighterId, s: &mut [f32]) -> bool {
    let mix = &tj(w, f).pawn.slot_mix.slot_mix;
    match masked::pose(w, f, s, ARMS_SLOTS, MASK, arms_left_weight(w, f), mix) {
        Ok(posed) => return posed,
        Err(Missing::Skeleton) => warn_text(
            w,
            "Tom and Jerry arms: the box index has no skel block (the skeleton of the boxes bind): the arm shapes keep the aim tree",
        ),
        Err(Missing::Mask) => warn_text(
            w,
            &format!(
                "Tom and Jerry arms: the box index has no skel block with the mask {MASK}: the arm shapes keep the aim tree"
            ),
        ),
        Err(Missing::Clip { name, montage }) => warn_text(
            w,
            &format!(
                "Tom and Jerry arms: clip not in the skel block: {name} (the box index's skel nav): the arm shapes of {montage} keep the aim tree"
            ),
        ),
    }
    false
}
