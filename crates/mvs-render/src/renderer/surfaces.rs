//! The port's own Moonbridge stonework, using materials from the local import.
use super::{Arc, MeshPose, Renderer, Result, moonbridge_geometry};
use crate::cmesh::CMeshGeometry;

#[derive(Debug)]
pub(crate) struct Surfaces {
    pub(super) meshes: Vec<(Arc<super::Mesh>, MeshPose)>,
    pub(super) look: crate::look::Look,
}

pub(crate) enum SurfacePrep {
    Off,
    Reuse,
    Install(Box<Surfaces>),
}

impl SurfacePrep {
    /// Own geometry is already uploaded. Its materials still need the same
    /// preparation as the scenery before the first live menu draw.
    pub(crate) fn warm_materials(&self, out: &mut Vec<(mvs_view::WarmMesh, bool)>) {
        if let Self::Install(s) = self {
            out.extend(s.meshes.iter().map(|(_, pose)| {
                let materials = pose.materials.iter().map(|m| Some(m.path.clone())).collect();
                (mvs_view::WarmMesh { materials, ..Default::default() }, false)
            }));
        }
    }

    pub(crate) fn prepare(
        gpu: &crate::gpu::Gpu,
        assets: &crate::Assets,
        layout: Option<&mvs_stage::Layout>,
        cached: bool,
    ) -> Result<Self> {
        if layout.is_none_or(|l| l.key != "moonbridge") {
            return Ok(Self::Off);
        }
        if cached {
            return Ok(Self::Reuse);
        }
        let meshes = moonbridge_geometry::read()?;
        let look = crate::look::Look::build(
            gpu,
            assets,
            crate::shaders::moonbridge_file(),
            Some(crate::shaders::MOONBRIDGE),
            std::path::Path::new("moonbridge"),
        )?;
        let mut uploaded = Vec::new();
        let mut bytes = Vec::new();
        for (_, m) in meshes.iter() {
            let CMeshGeometry::Own(g) = &m.geometry else { continue };
            let mesh = Renderer::own_mesh(gpu, &mut bytes, &mut None, None, &m.material, g)?;
            let pose = MeshPose {
                to_world: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                materials: vec![mvs_view::MaterialRef { path: Arc::clone(&m.material), ..Default::default() }],
                ..Default::default()
            };
            uploaded.push((mesh, pose));
        }
        Ok(Self::Install(Box::new(Surfaces { meshes: uploaded, look })))
    }
}

impl Renderer {
    pub(crate) fn surfaces_cached(&self) -> bool {
        self.surfaces.is_some()
    }

    pub(crate) fn set_surfaces(&mut self, prep: SurfacePrep) {
        self.show_surfaces = !matches!(prep, SurfacePrep::Off);
        if let SurfacePrep::Install(surfaces) = prep {
            self.surfaces = Some(surfaces);
        }
        debug_assert!(!self.show_surfaces || self.surfaces_cached());
    }
}
