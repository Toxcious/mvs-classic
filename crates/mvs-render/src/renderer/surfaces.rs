//! A stage's immutable uploads and per-selection state. A pending stage load pins the
//! resources it reuses even if an intervening preview switches the active scene.
use super::pbr;
use super::program::Program;
use super::{Arc, MeshPose, Owner, Renderer, Result, TextureSource};
use crate::{
    cmesh::OwnGeometry,
    gpu::{Gpu, Texture},
    scene::Light,
};
use mvs_stage::{
    package::Package,
    scene::{
        Node, Scene,
        glb::{Animation, compose},
    },
};
use std::collections::BTreeMap;

#[derive(Debug)]
struct Uploaded {
    mesh: Arc<super::Mesh>,
    local: [f32; 12],
    animation: Option<Animation>,
    node: usize,
    material: mvs_view::MaterialRef,
    textures: Vec<(String, Arc<Texture>)>,
}

#[derive(Debug)]
struct Resources {
    revision: String,
    meshes: Vec<Uploaded>,
    pbr: Option<pbr::Pass>,
}

#[derive(Debug)]
pub(crate) struct SurfaceCache(Option<Arc<Resources>>);

#[derive(Debug)]
pub(crate) struct Surfaces {
    pub(super) scene: Scene,
    resources: Arc<Resources>,
    poses: Vec<MeshPose>,
    transforms: Vec<Option<[f32; 12]>>,
    parents: Vec<Option<usize>>,
    joints: Vec<[f32; 12]>,
    program: Option<Program>,
    motion: Motion,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct State {
    x: f32,
    y: f32,
    degrees: f32,
    hidden: bool,
}
impl State {
    pub(super) fn vector(self) -> [f32; 4] {
        [-self.x, self.y, self.degrees, 1.]
    }
    pub(super) fn offset(self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        [x, y - self.x, z + self.y]
    }
}

#[derive(Debug, Default)]
pub(super) struct Motion {
    pub(super) phase: i32,
    pub(super) signals: Vec<i32>,
    objects: BTreeMap<String, (usize, State)>,
}

impl Motion {
    pub(super) fn get(&self, object: &Option<String>, phase: Option<i32>) -> Option<State> {
        if phase.is_some_and(|p| p != self.phase) {
            return None;
        }
        let s = match object {
            Some(id) => self.objects.get(id.as_str())?.1,
            None => State::default(),
        };
        (!s.hidden).then_some(s)
    }
}

pub(crate) struct SurfacePrep(Option<Box<Surfaces>>);

impl SurfacePrep {
    pub(crate) fn warm_materials(&self, out: &mut Vec<(mvs_view::WarmMesh, bool)>) {
        if let Some(s) = &self.0 {
            out.extend(s.resources.meshes.iter().map(|u| {
                (mvs_view::WarmMesh { materials: vec![Some(u.material.path.clone())], ..Default::default() }, false)
            }));
        }
    }

    pub(crate) fn prepare(
        gpu: &Gpu,
        assets: &crate::Assets,
        layout: Option<&mvs_stage::Layout>,
        cached: SurfaceCache,
    ) -> Result<Self> {
        let Some(p) = layout.and_then(mvs_stage::package::for_layout) else { return Ok(Self(None)) };
        let lease = p.acquire().map_err(|why| crate::stage::bad(&p.name, why))?;
        let p = lease.as_deref().unwrap_or(p);
        let Some(scene) = &p.scene else { return Ok(Self(None)) };
        let resources = match cached.0.filter(|c| c.revision == p.presentation) {
            Some(c) => c,
            None => Arc::new(Resources::upload(gpu, assets, p, scene)?),
        };
        let program = Program::build(gpu, assets, scene, &p.files)?;
        let poses = resources
            .meshes
            .iter()
            .map(|u| MeshPose { materials: vec![u.material.clone()], ..Default::default() })
            .collect();
        let transforms = vec![None; scene.nodes.len()];
        let parents = scene
            .nodes
            .iter()
            .map(|n| n.parent.as_ref().and_then(|id| scene.nodes.iter().position(|p| &p.id == id)))
            .collect();
        let mut motion = Motion::default();
        if let Some(logic) = &p.logic {
            for (i, o) in logic.objects.iter().enumerate() {
                motion.objects.insert(o.name.clone(), (i, State { hidden: o.disabled, ..State::default() }));
            }
        }
        Ok(Self(Some(Box::new(Surfaces {
            scene: scene.clone(),
            resources,
            poses,
            transforms,
            parents,
            joints: Vec::new(),
            program,
            motion,
        }))))
    }
}

impl Resources {
    fn upload(gpu: &Gpu, assets: &crate::Assets, p: &Package, scene: &Scene) -> Result<Self> {
        let mut bytes = Vec::new();
        let mut uploaded = BTreeMap::new();
        let mut textures = BTreeMap::new();
        let mut meshes = Vec::new();
        crate::scenery::layout::check_scene(assets.store(), p)?;
        let draws = scene.draws(&p.files).map_err(|why| crate::stage::bad(&p.name, why))?;
        let pbr = pbr::Pass::upload(gpu, &draws)?;
        for draw in draws.iter().filter(|d| d.pbr.is_none()) {
            let g = &draw.geometry;
            let mut material = mvs_view::MaterialRef::default();
            let mut params = Vec::new();
            if let Some(m) = scene.materials.get(&draw.material) {
                material.path = Arc::from(m.base.as_str());
                material.scalars.extend(m.scalars.iter().map(|(k, &v)| (Arc::from(k.as_str()), v)));
                material.vectors.extend(m.vectors.iter().map(|(k, &v)| (Arc::from(k.as_str()), v)));
                for (name, file) in &m.textures {
                    if !textures.contains_key(file) {
                        textures.insert(file, Arc::new(crate::assets::png_texture(gpu, &p.files[file], file)?));
                    }
                    params.push((name.clone(), textures[file].clone()));
                }
            } else {
                material.path = Arc::from(draw.material.as_str());
            }
            // Keep the decoded list alive for the entire upload so pointer identity cannot be recycled.
            let mesh = match uploaded.entry(Arc::as_ptr(g)) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let data = OwnGeometry {
                        positions: g.positions.clone(),
                        indices: g.indices.clone(),
                        uvs: g.uvs.clone(),
                        tangent_x: g.tangent_x.clone(),
                        tangent_z: g.tangent_z.clone(),
                        colors: Vec::new(),
                    };
                    e.insert(Renderer::own_mesh(gpu, &mut bytes, &mut None, None, &material.path, &data)?)
                }
            };
            meshes.push(Uploaded {
                mesh: mesh.clone(),
                node: draw.node,
                local: draw.local,
                animation: draw.animation.clone(),
                material,
                textures: params,
            });
        }
        Ok(Self { revision: p.presentation.clone(), meshes, pbr })
    }
}

/// Keep poses, lights and particles together through pauses and replay seeks. The match
/// interpolates from the previous tick, as for weather. Menu backdrops have their own clock.
pub(super) fn time(f: &mvs_view::FrameInput) -> f32 {
    if f.tick == 0 && f.fighters.is_empty() {
        f.time.real
    } else {
        ((f64::from(f.tick) + f64::from(f.alpha) - 1.).max(0.) / 60.) as f32
    }
}

fn transform(n: &Node, s: State, time: f32) -> [f32; 12] {
    let mut at = s.offset(n.at);
    let mut degrees = n.degrees;
    if let Some(last) = n.track.last() {
        let t = time.rem_euclid(last.time);
        let i = n.track.partition_point(|key| key.time <= t).clamp(1, n.track.len() - 1);
        let (a, b) = (&n.track[i - 1], &n.track[i]);
        let alpha = (t - a.time) / (b.time - a.time);
        for k in 0..3 {
            at[k] += a.offset[k] + alpha * (b.offset[k] - a.offset[k]);
            degrees[k] += a.degrees[k] + alpha * (b.degrees[k] - a.degrees[k]);
        }
    }
    // A positive turn in sim X/Y is a negative turn about world X (X = -world Y).
    degrees[0] -= s.degrees;
    let [a, b, c] = n.scale;
    let [x, y, z] = n.pivot;
    let mut m = [a, 0., 0., -x * a, 0., b, 0., -y * b, 0., 0., c, -z * c];
    for (i, angle) in degrees.into_iter().enumerate() {
        if angle == 0. {
            continue;
        }
        let (sin, cos) = angle.to_radians().sin_cos();
        let (j, k) = ((i + 1) % 3 * 4, (i + 2) % 3 * 4);
        for r in 0..4 {
            (m[j + r], m[k + r]) = (cos * m[j + r] - sin * m[k + r], sin * m[j + r] + cos * m[k + r]);
        }
    }
    for k in 0..3 {
        m[4 * k + 3] += at[k];
    }
    m
}

impl Surfaces {
    fn meshes(&mut self, renderer: &mut Renderer, time: f32) -> Result<()> {
        for (i, n) in self.scene.nodes.iter().enumerate() {
            self.transforms[i] = self.motion.get(&n.object, n.phase).and_then(|state| {
                let mut m = transform(n, state, time);
                if let Some(parent) = self.parents[i] {
                    m = compose(self.transforms[parent]?, m);
                }
                m.iter().all(|v| v.abs() <= 1.0e8).then_some(m)
            });
        }
        for (i, u) in self.resources.meshes.iter().enumerate() {
            let Some(m) = self.transforms[u.node] else { continue };
            let pose = &mut self.poses[i];
            // Cooked materials can follow rigid clips. The stage reader requires a native
            // material for weighted vertices, whose palette the creator base pass uploads.
            let local = u.animation.as_ref().map_or(u.local, |a| a.sample(time, &mut self.joints));
            pose.to_world = compose(m, local);
            let owner = Owner::Surface(i as u32);
            renderer.add_mesh_pose(owner, u.mesh.clone(), pose, None, 1, false, None)?;
            if !u.textures.is_empty()
                && let Some((_, id, _)) = renderer.slots.get(&(owner, 0))
            {
                let instance = renderer.materials.get_mut(*id);
                for (name, image) in &u.textures {
                    instance.set_texture(name, TextureSource::Asset(image.clone()));
                }
            }
        }
        Ok(())
    }

    pub(super) fn draw_opaque(&mut self, frame: &super::Frame, time: f32) -> u8 {
        let Some(pass) = &self.resources.pbr else { return 0 };
        pass.draw(frame, time, &self.transforms, &mut self.joints)
    }

    pub(super) fn lights(&self, time: f32, out: &mut Vec<Light>) {
        for (i, l) in self.scene.lights.iter().enumerate() {
            let Some(state) = self.motion.get(&l.object, l.phase) else { continue };
            let gain = l
                .pulse
                .map_or(1., |[period, depth]| 1. - 0.5 * depth * (1. - (std::f32::consts::TAU * time / period).cos()));
            out.push(
                crate::look::LookLight {
                    at: state.offset(l.at).map(f64::from),
                    color: l.color.map(|x| x * gain),
                    radius: l.radius,
                    velocity: [0.; 3],
                }
                .light(i, 0.),
            );
        }
    }

    pub(super) fn draw(&mut self, frame: &super::Frame, time: f32, show_emitters: bool) -> Result<()> {
        if let Some(p) = &mut self.program {
            p.draw(frame, &self.scene, &self.motion, time, show_emitters)?;
        }
        Ok(())
    }
}

impl Renderer {
    pub(crate) fn surfaces_cached(&self) -> SurfaceCache {
        SurfaceCache(self.surfaces.as_ref().map(|s| s.resources.clone()))
    }
    pub(crate) fn set_surfaces(&mut self, prep: SurfacePrep) -> Result<()> {
        if let Some(s) = &self.surfaces {
            for (i, u) in s.resources.meshes.iter().enumerate() {
                if !u.textures.is_empty()
                    && let Some((_, id, _)) = self.slots.get(&(Owner::Surface(i as u32), 0))
                {
                    self.materials.get_mut(*id).reset_parameters(&self.assets)?;
                }
            }
        }
        self.surfaces = prep.0;
        self.radial_base = None;
        Ok(())
    }
    pub(super) fn add_surfaces(&mut self, time: f32) -> Result<()> {
        let Some(mut s) = self.surfaces.take() else { return Ok(()) };
        let result = s.meshes(self, time);
        self.surfaces = Some(s);
        result
    }

    pub(crate) fn stage_motion(&mut self, w: &mvs_sim::World) {
        let Some(s) = &mut self.surfaces else { return };
        let Some(logic) = w.stage_logic() else { return };
        s.motion.phase = logic.phase;
        s.motion.signals.clone_from(&logic.signals);
        for (index, state) in s.motion.objects.values_mut() {
            if let Some(o) = logic.objects.get(*index) {
                *state =
                    State { x: o.x as f32, y: o.y as f32, degrees: o.centidegrees as f32 / 100., hidden: !o.active };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_replay_seek_restores_the_stage_clock() {
        let camera =
            mvs_view::Camera { origin: [0.; 3], translated_world_to_view: [[0.; 4]; 4], view_to_clip: [[0.; 4]; 4] };
        let mut f = mvs_view::FrameInput {
            tick: 120,
            alpha: 1.,
            time: Default::default(),
            camera: &camera,
            fighters: &[],
            actors: &[],
            events: &[],
        };
        assert_eq!(time(&f), 2.);
        f.time.real = 30.;
        f.tick = 61;
        f.alpha = 0.;
        assert_eq!(time(&f), 1.);
        f.tick = 0;
        assert_eq!(time(&f), 30.);
    }

    #[test]
    fn restored_object_offsets_and_turns_drive_the_same_world_pose() {
        let n: Node = serde_json::from_str(r#"{"id":"lift","half":[8,70,6],"at":[0,600,180]}"#).unwrap();
        let m = transform(&n, State { x: 40., y: 100., degrees: 90., hidden: false }, 1.);
        assert_eq!([m[3], m[7], m[11]], [0., 560., 280.]);
        assert!((m[9] + 1.).abs() < 1e-5);
    }
}
