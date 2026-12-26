//! Model-space offsets belong to the displayed frame. Moving a prop after
//! skin matrix composition leaves its children and gameplay tracks alone.
use super::{Clip, Point};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoneOffset {
    bone: String,
    start: usize,
    end: usize,
    pub(super) offset: Point,
}

impl BoneOffset {
    pub(super) fn active_bone(&self, frame: usize) -> Option<&str> {
        (self.start..self.end).contains(&frame).then_some(&self.bone)
    }
}

impl Clip {
    pub(super) fn validate_offsets(&mut self, bones: &[String]) -> Result<(), String> {
        if self.bone_offsets.is_empty() {
            return Ok(());
        }
        let mut ends = vec![0; bones.len()];
        for item in &mut self.bone_offsets {
            let Some(index) = bones.iter().position(|name| *name == item.bone) else {
                return Err(format!("unknown offset bone {}", item.bone));
            };
            if item.start < ends[index] || item.start >= item.end || item.end > self.frames {
                return Err(format!("expected ordered, disjoint offset windows within the clip for {}", item.bone));
            }
            if !item.offset.iter().all(|v| v.abs() <= 10000.) {
                return Err(format!("offset for {} exceeds 10000 cm per axis", item.bone));
            }
            ends[index] = item.end;
        }
        Ok(())
    }
}
