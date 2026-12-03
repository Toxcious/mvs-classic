//! (the port's own) A custom stage's own scene look: the shapes its layout places (`Layout.looks`, each an entry of
//! `mvs_stage::LOOK_ENTRIES`: the Christmas look's string lights, a pine's baubles and tiny lights and its star,
//! `look/xmas.hlsl`, approved in `tools/looks/christmas`), the lights it adds to its base's (`Layout.lights`), and
//! snow on its tops (`Layout.snowy`, `look/snow_cap.hlsl`). One look serves every layout: a pixel shader per entry
//! whatever the layout places, so its source never changes and its blobs are committed (`shaders.rs`). It is drawn
//! every frame of a match and of the stage select: the snow after the lighting and the fog, before the translucency;
//! the shapes on the picture (one off it is not drawn) after the weather and before the floods' water.

use std::path::Path;

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Blend, Look, LookFile, LookLight, Placed, Shape};
use crate::renderer::Frame;

const XMAS: &str = include_str!("look/xmas.hlsl");
const SNOW: &str = include_str!("look/snow_cap.hlsl");

/// The params rows every shape starts from, each shape's own over them from row 0: the Christmas look's string
/// lights (span, sag, bulb radius, seed), its tree's base and height, and its canopy's radius and bottom.
const PARAMS: [[f32; 4]; 3] = [[300.0, 55.0, 11.0, 0.37], [-2600.0, 1000.0, -150.0, 1505.0], [560.0, 220.0, 0.0, 0.0]];

/// The look's shader text: the decorations, then the snow.
fn shader_text() -> String {
    format!("{XMAS}\n#line 1 \"snow_cap.hlsl\"\n{SNOW}")
}

/// The look's file as it is compiled: a shape per entry (its place set per draw), the snow's screen pass.
pub(crate) fn look_file() -> LookFile {
    let shapes = mvs_stage::LOOK_ENTRIES
        .iter()
        .map(|&entry| Shape {
            entry: entry.to_owned(),
            center: [0.0; 3],
            u: [0.0, 1.0, 0.0],
            v: [0.0, 0.0, 1.0],
            blend: Blend::Alpha,
            velocity: [0.0; 3],
            params: Vec::new(),
        })
        .collect();
    LookFile { params: PARAMS.to_vec(), shapes, screen: vec!["Snow".to_owned()], ..LookFile::default() }
}

/// The HLSL the look compiles (`shaders.rs` lists it for Linux).
pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(("xmas.hlsl", &shader_text())))
}

/// What a layout gives the look: its shapes placed, its lights and whether it snows.
#[derive(Clone, Debug, Default)]
pub struct OwnLook {
    shapes: Vec<Placed>,
    lights: Vec<LookLight>,
    snowy: bool,
}

impl OwnLook {
    /// The layout's shapes (an entry `check` refused is left out), lights and snow.
    #[allow(clippy::cast_possible_truncation)]
    pub fn of(layout: &mvs_stage::Layout) -> OwnLook {
        let shapes = layout
            .looks
            .iter()
            .filter_map(|s| {
                Some(Placed {
                    shape: mvs_stage::LOOK_ENTRIES.iter().position(|&e| e == s.entry)?,
                    center: s.center,
                    u: s.u,
                    v: s.v,
                    params: s.params.iter().map(|r| r.map(|x| x as f32)).collect(),
                })
            })
            .collect();
        let lights = layout
            .lights
            .iter()
            .map(|l| LookLight {
                at: l.at,
                color: l.color.map(|x| x as f32),
                radius: l.radius as f32,
                velocity: [0.0; 3],
            })
            .collect();
        OwnLook { shapes, lights, snowy: layout.snowy }
    }

    /// Whether the look draws anything.
    pub fn draws(&self) -> bool {
        !self.shapes.is_empty() || self.snowy
    }

    /// Its lights as the lighting pass takes them.
    pub(crate) fn lights(&self) -> impl Iterator<Item = crate::scene::Light> + '_ {
        self.lights.iter().enumerate().map(|(k, l)| l.light(k, 0.0))
    }
}

/// The stage look: compiled once a stage that draws it is set, and the stage's own.
#[derive(Debug, Default)]
pub struct StageLook {
    look: Option<Look>,
    own: OwnLook,
}

impl StageLook {
    /// The stage's own look; the look compiled when it draws and is not yet.
    pub(crate) fn set(&mut self, gpu: &Gpu, assets: &crate::assets::Assets, own: OwnLook) -> Result<()> {
        if own.draws() && self.look.is_none() {
            let text = shader_text();
            self.look =
                Some(Look::build(gpu, assets, look_file(), Some(("xmas.hlsl", &text)), Path::new("stage look"))?);
        }
        self.own = own;
        Ok(())
    }

    /// The stage's snow into SceneColor, its clock at `time` (s): after the lighting and the fog, before the
    /// translucency, so a translucent effect in front of a snowy top is not whitened.
    pub(crate) fn draw_snow(&mut self, fr: &Frame, time: f32) -> Result<()> {
        let Some(look) = &mut self.look else { return Ok(()) };
        if !self.own.snowy {
            return Ok(());
        }
        look.time = time;
        look.draw_placed(fr, &[], true)
    }

    /// The stage's own shapes into SceneColor, its clock at `time` (s).
    pub(crate) fn draw(&mut self, fr: &Frame, time: f32) -> Result<()> {
        let Some(look) = &mut self.look else { return Ok(()) };
        if self.own.shapes.is_empty() {
            return Ok(());
        }
        look.time = time;
        look.draw_placed(fr, &self.own.shapes, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layouts_shapes_take_their_entrys_shader_and_their_own_rows() {
        let mut l = mvs_stage::shipped().into_iter().find(|l| l.key == "rising").expect("Rising Arena's layout");
        assert!(!OwnLook::of(&l).draws());
        l.looks.push(mvs_stage::LookShape {
            entry: "Star".to_owned(),
            center: [1.0, 2.0, 3.0],
            u: [0.0, 100.0, 0.0],
            v: [0.0, 0.0, 100.0],
            params: vec![[1.0, 2.0, 3.0, 4.0]],
        });
        let own = OwnLook::of(&l);
        assert!(own.draws());
        assert_eq!(own.shapes[0].shape, 2);
        assert_eq!(own.shapes[0].params, vec![[1.0f32, 2.0, 3.0, 4.0]]);
        let file = look_file();
        assert_eq!(file.shapes[own.shapes[0].shape].entry, "Star");
        // (snow alone draws too)
        l.looks.clear();
        l.snowy = true;
        assert!(OwnLook::of(&l).draws());
    }
}
