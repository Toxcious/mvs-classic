//! Sample the same clip and triangle exclusions as the Lab, before camera
//! projection. Each run owns a cue history for its first player only.
use super::{Pose, Rig, Samples};
use mvs_sim::World;
use serde_json::{Value, json};

impl Rig {
    pub(in crate::packages) fn trial_pose(&self, w: &World, samples: &mut Samples) -> Value {
        let id = w.players[0];
        if w.fighter(id).life.dead != 0. {
            *samples = Samples::default();
            return json!({
                "clip":null, "clip_frame":null, "visible_meshes":[], "visible_triangles":0,
                "offset_bones":[], "sound_mask":0
            });
        }
        let p = self.pose(w, id);
        let mask = if self.bank.is_empty() { 0 } else { samples.take(0, w.flow.tick, &p) };
        self.trial_frame(&p, mask)
    }

    fn trial_frame(&self, p: &Pose<'_>, sound_mask: u16) -> Value {
        // A missing attack clip can resolve to a locomotion clip. Report
        // the actual selection, not the name of the requested montage.
        let clip = self.clips.iter().find_map(|(name, c)| std::ptr::eq(p.clip, c).then_some(name));
        let ranges: Vec<_> = self.visible(p).collect();
        let triangles: usize = ranges.iter().map(|r| r.len()).sum();
        let mut visible = Vec::new();
        // Meshes and ranges are both ordered by triangle. A part rule may
        // exclude only some triangles of a named mesh.
        let mut runs = ranges.iter().peekable();
        for mesh in &self.meshes {
            while runs.next_if(|r| r.end <= mesh.first).is_some() {}
            if runs.peek().is_some_and(|r| r.start < mesh.first + mesh.count) {
                visible.push(&mesh.name);
            }
        }
        let offsets: Vec<_> = p.clip.bone_offsets.iter().filter_map(|b| b.active_bone(p.frame)).collect();
        json!({
            "clip":clip, "clip_frame":p.frame, "visible_meshes":visible, "visible_triangles":triangles,
            "offset_bones":offsets, "sound_mask":sound_mask
        })
    }
}
