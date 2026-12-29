//! Use the same clip sampler, skin matrices, geometry pass and stencil as
//! the imported fighters. Keep presentation out of the deterministic world.
use super::{Model, Plan, Pose, Rig};
use mvs_sim::World;
use mvs_view::{
    FighterPose, MeshPose, ViewPoser,
    anim::sample_clip,
    ghost::Ghost,
    math::{Mat4, compose, mul, rows3x4, to_ue},
};

impl Model {
    pub(in crate::packages::rig) fn bone_count(&self) -> usize {
        self.rig.names.len()
    }
    pub(in crate::packages::rig) fn burst_pose(&self, p: &Pose<'_>) -> Vec<[f64; 12]> {
        let (s, c) = self.yaw.sin_cos();
        self.sample(p)
            .into_iter()
            .map(|m| {
                // GLB local X,Y,Z become UE X,Z,Y. Rotate into the side view.
                let mut out = [0.; 12];
                for (i, col) in [0, 8, 4, 12].into_iter().enumerate() {
                    out[i] = s * m[col] - c * m[col + 1];
                    out[4 + i] = m[col + 2];
                    out[8 + i] = c * m[col] + s * m[col + 1];
                }
                out
            })
            .collect()
    }

    pub(super) fn sample(&self, p: &Pose<'_>) -> Vec<Mat4> {
        let index = p.clip.index;
        let mut out = self.mesh.rest.clone();
        let mut clips = self.clips.lock().unwrap_or_else(|e| e.into_inner());
        sample_clip(&mut clips, index, &self.rig, &self.mesh.rest, p.frame as f64 / 60., &mut out, -1);
        drop(clips);
        let mut world = Vec::with_capacity(out.n);
        let sk = self.mesh.skeleton.as_ref().expect("checked GLB skeleton");
        for (i, &parent) in sk.parents.iter().enumerate() {
            let v = |p: &[f32]| [0, 1, 2].map(|j| f64::from(p[i * 3 + j]));
            let local = compose(v(&out.t), out.quat(i), v(&out.s));
            world.push(if parent < 0 { local } else { mul(&world[parent as usize], &local) });
        }
        let mut component: Vec<_> = world.iter().map(to_ue).collect();
        for offset in &p.clip.bone_offsets {
            if let Some(name) = offset.active_bone(p.frame)
                && let Some(i) = sk.bone_index(name)
            {
                let [x, y, z] = offset.offset;
                component[i][12] += z;
                component[i][13] -= x;
                component[i][14] += y;
            }
        }
        component
    }

    fn pose(&self, rig: &Rig, p: &Pose<'_>, transform: [f32; 12], fighter: u32) -> FighterPose {
        let bones = self
            .sample(p)
            .iter()
            .zip(&self.mesh.inv_ref)
            .map(|(posed, inverse)| rows3x4(&mul(posed, inverse)))
            .collect();
        let mut visible = rig.visible(p).peekable();
        let shown = rig
            .meshes
            .iter()
            .map(|section| {
                while visible.next_if(|r| r.end <= section.first).is_some() {}
                visible.peek().is_some_and(|r| r.start < section.first + section.count)
            })
            .collect();
        let mesh = MeshPose {
            mesh: self.mesh.path.as_str().into(),
            to_world: transform,
            bones,
            shown,
            materials: self.materials.pose(p.clip.index, p.frame),
            ..Default::default()
        };
        FighterPose { fighter, meshes: vec![mesh], ..Default::default() }
    }

    fn world(&self, x: f64, y: f64, face: f64, k: f64) -> [f32; 12] {
        let (s, c) = self.yaw.sin_cos();
        [c * k, s * k, 0., 0., -s * k * face, c * k * face, 0., -x, 0., 0., k, y].map(|v| v as f32)
    }
}

impl Rig {
    pub(crate) fn mount(&self, store: &mvs_store::Store) -> Result<(), String> {
        let model = &self.native;
        let err = |e: mvs_store::StoreError| e.to_string();
        store.kind("mesh").map_err(err)?.attach_visual(&model.mesh.path, &model.bytes).map_err(err)?;
        let textures = store.kind("texture").map_err(err)?;
        for (name, data) in &model.textures {
            textures.attach_visual(name, data).map_err(err)?;
        }
        Ok(())
    }

    /// The caller provides the preview's camera-space placement and active stage store.
    #[allow(dead_code)]
    pub(crate) fn menu_pose(&self, clip: &str, seconds: f64, to_world: [f32; 12], slot: u32) -> Option<FighterPose> {
        let model = &self.native;
        let picker = clip == "idle";
        let clip = self.clips.get(clip).unwrap_or(&self.clips["idle"]);
        let p = Pose { form: 0, clip, frame: (seconds * 60.) as usize % clip.frames, uid: None };
        // The picker already faces the model toward its camera. Combat yaw still
        // places the victory and defeat poses on the podium, even with an idle fallback.
        if picker {
            return Some(model.pose(self, &p, to_world, slot));
        }
        let mut world = to_world;
        let (sin, cos) = (model.yaw - std::f64::consts::FRAC_PI_2).sin_cos();
        #[allow(clippy::cast_possible_truncation)]
        for row in world.as_chunks_mut::<4>().0 {
            let (x, y) = (f64::from(row[0]), f64::from(row[1]));
            row[0] = (cos * x - sin * y) as f32;
            row[1] = (sin * x + cos * y) as f32;
        }
        Some(model.pose(self, &p, world, slot))
    }
}

impl Plan {
    #[allow(dead_code)]
    pub(crate) fn mount_models(&self, store: &mvs_store::Store) -> Result<(), String> {
        for entry in self.0.iter() {
            if let Some(model) = &entry.rig {
                model.mount(store)?;
            }
            for model in entry.looks.values() {
                model.mount(store)?;
            }
        }
        Ok(())
    }

    pub(crate) fn present_models(&self, w: &World, poser: &ViewPoser, alpha: f32, out: &mut Vec<FighterPose>) {
        if self.0.is_empty() {
            return;
        }
        for (slot, id) in crate::packages::bodies(w) {
            let pawn = w.fighter(id);
            let Some(rig) = self.rig_for(w.names.str(pawn.ch), slot) else { continue };
            let model = &rig.native;
            let Some(point) = poser.hud_point(w, id, alpha) else { continue };
            let p = rig.pose(w, id);
            let transform = model.world(
                point.x,
                point.y - point.mesh_scale,
                f64::from(pawn.body.facing_dir),
                f64::from(pawn.body.size_scale),
            );
            let mut pose = model.pose(rig, &p, transform, pawn.id as u32);
            let visibility = crate::packages::body_visibility(w, id, poser);
            pose.hidden = visibility != Ghost::Shown;
            pose.outline = visibility == Ghost::Outline;
            let mesh = &mut pose.meshes[0];
            if let Some(c) = poser.fighter_colour(slot) {
                // As in ViewPoser, Body Swap moves the outline with the player driving the body.
                let driver = mvs_sim::world::wheel_events::input_slot(w, slot);
                let outline = poser.fighter_colour(driver).unwrap_or(c);
                if outline.outline || pose.outline {
                    mesh.custom_stencil = outline.stencil;
                }
                for mat in &mut mesh.materials {
                    mat.scalars[0].1 = c.team as f32;
                    if pawn.hit.hitpause > 0. {
                        mat.scalars[1].1 = pawn.stats.damage / 75.;
                    }
                }
            }
            out.push(pose);
        }
    }
}
