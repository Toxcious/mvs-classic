//! (the port's own) A look: a visual idea drawn into a real frame before it is built as a feature, the preview
//! binary's (`bin/preview.rs`). A look is a folder: `look.json` ([`LookFile`]) and one HLSL file of pixel shaders
//! that starts from `look/prelude.hlsl`. The renderer draws the look's shapes (world rectangles shaded by its
//! shaders, behind what stands in front of them) and its screen passes (shaders over the whole picture) into
//! SceneColor after the translucency and before the post chain, so bloom, tonemapping and outlines treat them as the
//! scene. The preview binary adds the look's lights, meshes, particles and camera to the frame itself.
//!
//! In a match the renderer draws no look but an approved one built as a feature: Rising Lava's (`lava.rs`).

pub(crate) mod cpu;

use std::path::Path;
use std::sync::Arc;

use mvs_d3d::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use mvs_d3d::Direct3D11::*;
use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;
use mvs_d3d::core::Interface;
use mvs_view::Camera;
use serde::Deserialize;

use crate::gpu::{
    BlendKey, BlendTarget, BufDesc, BufKind, Buffer, DepthKey, Gpu, RasterKey, SamplerKey, StateId, StateKey,
    StencilFace, StencilKey, TexDesc, TexKind, TexViews, Texture, dx,
};
use crate::lighting::compile;
use crate::renderer::Frame;
use crate::{Error, Result};

const PRELUDE: &str = include_str!("look/prelude.hlsl");

/// The store textures a look binds (Tex0..Tex7).
const TEXTURES: usize = 8;
/// The `params` rows the shaders read.
const PARAMS: usize = 8;

/// `look.json`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookFile {
    /// The HLSL file beside it, its pixel shaders.
    pub shader: Option<String>,
    /// Store texture paths, bound as Tex0.. in order.
    #[serde(default)]
    pub textures: Vec<String>,
    /// Rows the shaders read as Params[0..8].
    #[serde(default)]
    pub params: Vec<[f32; 4]>,
    #[serde(default)]
    pub shapes: Vec<Shape>,
    /// Pixel shaders run over the whole picture, in order; each one's output replaces the scene's colour.
    #[serde(default)]
    pub screen: Vec<String>,
    /// Pictures made once a frame before the shapes and the screen passes and bound for them as the textures after
    /// `textures`, in order: what they would otherwise work out again at every pixel. They do not read each other.
    #[serde(default)]
    pub bakes: Vec<LookBake>,
    #[serde(default)]
    pub lights: Vec<LookLight>,
    #[serde(default)]
    pub meshes: Vec<LookMesh>,
    #[serde(default)]
    pub particles: Vec<LookParticles>,
    #[serde(default)]
    pub camera: LookCamera,
}

/// A picture made once a frame (`LookFile::bakes`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookBake {
    /// Its pixel shader, a screen pass's.
    pub entry: String,
    /// Width and height in pixels, each a half float RGBA.
    pub size: [u32; 2],
    /// It reads the scene's colour, as it is before the look.
    #[serde(default)]
    pub reads_scene: bool,
}

/// A rectangle in the world shaded by a pixel shader of the look's file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// The pixel shader: `float4 <entry>(ShapeIn i)`.
    pub entry: String,
    /// World centre (cm, UE axes: Z up).
    pub center: [f64; 3],
    /// Half axes (cm): +u is the shape's right edge, +v its top edge.
    pub u: [f64; 3],
    pub v: [f64; 3],
    #[serde(default)]
    pub blend: Blend,
    /// Its move (cm a second).
    #[serde(default)]
    pub velocity: [f64; 3],
    /// Its own rows over the look's `params` from Params[0].
    #[serde(default)]
    pub params: Vec<[f32; 4]>,
}

/// How a shape's colour joins the scene's.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    /// Over the scene by its alpha.
    #[default]
    Alpha,
    /// Added to the scene (glows).
    Add,
    /// Replaces the scene.
    Opaque,
}

/// A point light added to the stage's.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookLight {
    pub at: [f64; 3],
    /// Linear colour times intensity.
    pub color: [f32; 3],
    /// Attenuation radius (cm).
    pub radius: f32,
    /// Its move (cm a second).
    #[serde(default)]
    pub velocity: [f64; 3],
}

/// A store mesh placed in the stage.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookMesh {
    pub mesh: String,
    /// Its sections' materials in slot order.
    pub materials: Vec<String>,
    pub at: [f64; 3],
    /// Pitch, yaw, roll (degrees).
    #[serde(default)]
    pub rotation: [f64; 3],
    #[serde(default = "one3")]
    pub scale: [f64; 3],
}

/// A store particle system spawned at the look's start.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookParticles {
    pub system: String,
    pub at: [f64; 3],
    #[serde(default)]
    pub rotation: [f64; 3],
    #[serde(default = "one3")]
    pub scale: [f64; 3],
}

/// Changes to the match camera.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookCamera {
    /// Roll (degrees, positive turns the picture clockwise) and its swing: roll + swing x sin(2 pi t / period).
    #[serde(default)]
    pub roll: f64,
    #[serde(default)]
    pub swing: f64,
    #[serde(default = "default_period")]
    pub period: f64,
    /// Field of view scale: above 1 zooms in.
    #[serde(default = "one")]
    pub zoom: f64,
}

impl Default for LookCamera {
    fn default() -> LookCamera {
        LookCamera { roll: 0.0, swing: 0.0, period: default_period(), zoom: 1.0 }
    }
}

fn one() -> f64 {
    1.0
}

fn one3() -> [f64; 3] {
    [1.0; 3]
}

fn default_period() -> f64 {
    4.0
}

impl LookFile {
    pub fn read(path: &Path) -> Result<LookFile> {
        let text = std::fs::read_to_string(path).map_err(|e| bad(path, e))?;
        serde_json::from_str(&text).map_err(|e| bad(path, e))
    }
}

impl LookCamera {
    /// `cam` rolled and zoomed at look time `t`.
    pub fn apply(&self, cam: &mut Camera, t: f64) {
        let roll = self.roll + self.swing * (std::f64::consts::TAU * t / self.period.max(0.01)).sin();
        if roll != 0.0 {
            // View space is X right, Y up, Z forward, points taken as rows: a roll turns the view's X and Y columns.
            let (s, c) = roll.to_radians().sin_cos();
            for row in &mut cam.translated_world_to_view {
                let (x, y) = (row[0], row[1]);
                row[0] = x * c + y * s;
                row[1] = y * c - x * s;
            }
        }
        cam.view_to_clip[0][0] *= self.zoom;
        cam.view_to_clip[1][1] *= self.zoom;
    }

    pub fn moves(&self) -> bool {
        self.roll != 0.0 || self.swing != 0.0 || self.zoom != 1.0
    }
}

impl LookLight {
    /// The light as the lighting pass takes it, at look time `t`.
    pub fn light(&self, k: usize, t: f64) -> crate::scene::Light {
        crate::scene::Light {
            name: format!("look light {k}"),
            kind: crate::scene::LightKind::Point,
            position: [0, 1, 2].map(|i| self.at[i] + self.velocity[i] * t),
            direction: [0.0, 0.0, -1.0],
            tangent: [0.0, 0.0, -1.0],
            color: self.color,
            inv_radius: 1.0 / self.radius.max(1.0),
            // (not 0, which is inverse-squared: the colour then wants thousands; this fades to 0 at the radius)
            falloff_exponent: 2.0,
            // A point light's SpotAngles.
            spot_angles: [-2.0, 1.0],
            source_radius: 0.0,
            soft_source_radius: 0.0,
            source_length: 0.0,
            specular_scale: 1.0,
            channels: 1,
            shadow_channel: -1,
            cast_shadows: false,
            translucent: true,
        }
    }
}

fn bad(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Format { what: path.display().to_string(), why: e.to_string() }
}

/// The HLSL a look of `file` compiles: the prelude, the shader file (its name and text), then each shape's entry
/// behind a test of the scene's depth (hidden where the scene stands in front). It depends on the shapes' entries
/// alone, not where they stand, so a look's source is the same every frame (`shaders.rs` lists it for Linux).
pub(crate) fn source(file: &LookFile, shader: Option<(&str, &str)>) -> String {
    let mut src = PRELUDE.to_string();
    if let Some((name, text)) = shader {
        src.push_str(&format!("#line 1 \"{name}\"\n"));
        src.push_str(text);
    }
    for (k, s) in file.shapes.iter().enumerate() {
        src.push_str(&format!(
            "\nfloat4 LookShape{k}(ShapeIn i) : SV_Target {{ if (SceneDepth(i.pos.xy) < i.depth - 1) discard; return {}(i); }}\n",
            s.entry
        ));
    }
    src
}

/// Every (entry, target) a look of `file` compiles: its two vertex shaders, a pixel shader per shape, then one per
/// screen pass.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn entries(file: &LookFile) -> Vec<(String, &'static str)> {
    let mut e = vec![("ShapeVS".to_owned(), "vs_5_0"), ("ScreenVS".to_owned(), "vs_5_0")];
    e.extend((0..file.shapes.len()).map(|k| (format!("LookShape{k}"), "ps_5_0")));
    e.extend(file.screen.iter().chain(file.bakes.iter().map(|b| &b.entry)).map(|s| (s.clone(), "ps_5_0")));
    e
}

/// A shape's pixel shader and blend.
#[derive(Debug)]
struct ShapeDraw {
    ps: ID3D11PixelShader,
    blend: StateId,
}

/// A loaded look: its file, compiled shaders, textures and the frame's clock.
#[derive(Debug)]
pub struct Look {
    pub file: LookFile,
    /// Seconds since the look's start, set by the caller before each frame.
    pub time: f32,
    shape_vs: ID3D11VertexShader,
    screen_vs: ID3D11VertexShader,
    shapes: Vec<ShapeDraw>,
    screens: Vec<ID3D11PixelShader>,
    /// The file's bakes: each one's shader and picture.
    bakes: Vec<(ID3D11PixelShader, Texture)>,
    textures: Vec<Arc<Texture>>,
    constants: Buffer,
    /// SceneColor's copy the shaders read while SceneColor is drawn to.
    copy: Option<Texture>,
    /// `draw`'s shapes placed, kept so a frame makes no new list.
    placed: Vec<Placed>,
    raster: StateId,
    no_depth: StateId,
    /// no_depth with the stencil's draw::FIGHTER_BIT tested clear (under_fighters).
    no_fighters: StateId,
    opaque: StateId,
    /// opaque with the alpha written too: a bake's four values.
    whole: StateId,
    wrap: StateId,
    clamp: StateId,
    /// (the port's own) The shapes draw only where no fighter's base pass pixels are (draw::Layer): a fighter stands
    /// in front of them. The screen passes draw everywhere.
    pub under_fighters: bool,
    /// Which of the file's shapes read SceneColor's copy (SceneColorTex), by shape; empty: every one does. A draw
    /// whose shapes read none takes no copy.
    pub(crate) reads_copy: Vec<bool>,
    /// For local reads only: extra pixels sampled beyond each shape, given its projected diagonal.
    /// Without this bound, a shader may read anywhere on the screen.
    pub(crate) copy_padding: Option<fn(&Placed, f64) -> f64>,
    scene_stencil: Option<(usize, ID3D11ShaderResourceView)>,
    /// The scene depth's read-only depth-stencil view (under_fighters), by its resource.
    depth_view: Option<(usize, ID3D11DepthStencilView)>,
}

impl Look {
    /// Bind the base pass stencil at t13 for the impact pass. Resize replaces the depth resource.
    pub(crate) fn bind_scene_stencil(&mut self, gpu: &Gpu, targets: &crate::targets::SceneTargets) -> Result<()> {
        let key = targets.depth.res.as_raw() as usize;
        if self.scene_stencil.as_ref().is_none_or(|(k, _)| *k != key) {
            self.scene_stencil = Some((key, crate::post::stencil_view(gpu, &targets.depth)?));
        }
        Ok(())
    }

    /// The look in `dir`: `look.json` read, its shader file compiled against the prelude, its textures loaded.
    pub fn load(gpu: &Gpu, assets: &crate::assets::Assets, dir: &Path) -> Result<Look> {
        let file = LookFile::read(&dir.join("look.json"))?;
        let shader = match &file.shader {
            Some(name) => {
                let path = dir.join(name);
                Some((name.clone(), std::fs::read_to_string(&path).map_err(|e| bad(&path, e))?))
            }
            None => None,
        };
        Look::build(gpu, assets, file, shader.as_ref().map(|(n, s)| (n.as_str(), s.as_str())), dir)
    }

    /// The look of `file` with its shader's name and source: compiled against the prelude, its textures loaded.
    /// `dir` names it in an error.
    pub fn build(
        gpu: &Gpu,
        assets: &crate::assets::Assets,
        file: LookFile,
        shader: Option<(&str, &str)>,
        dir: &Path,
    ) -> Result<Look> {
        let src = source(&file, shader);
        let textures = file.textures.len() + file.bakes.len();
        if textures > TEXTURES {
            return Err(bad(dir, format!("{textures} textures and bakes, at most {TEXTURES}")));
        }
        if file.params.len() > PARAMS {
            return Err(bad(dir, format!("{} params rows, at most {PARAMS}", file.params.len())));
        }
        let vs = |entry: &str| -> Result<ID3D11VertexShader> {
            let code = compile(&src, entry, "vs_5_0")?;
            let mut s = None;
            // SAFETY: DXBC just compiled for this device's shader model.
            unsafe { gpu.dev.CreateVertexShader(&code, None, Some(&mut s)).map_err(dx("CreateVertexShader look"))? };
            Ok(s.expect("CreateVertexShader"))
        };
        let ps = |entry: &str| -> Result<ID3D11PixelShader> {
            let code = compile(&src, entry, "ps_5_0")?;
            let mut s = None;
            // SAFETY: as `vs`.
            unsafe { gpu.dev.CreatePixelShader(&code, None, Some(&mut s)).map_err(dx("CreatePixelShader look"))? };
            Ok(s.expect("CreatePixelShader"))
        };
        let blend_of = |b: Blend| {
            let mut key = BlendKey::OPAQUE;
            let (src, dst) = match b {
                Blend::Alpha => (D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_INV_SRC_ALPHA),
                Blend::Add => (D3D11_BLEND_ONE, D3D11_BLEND_ONE),
                Blend::Opaque => (D3D11_BLEND_ONE, D3D11_BLEND_ZERO),
            };
            key.targets[0] = BlendTarget {
                color_src: src.0 as u8,
                color_dst: dst.0 as u8,
                write_mask: (D3D11_COLOR_WRITE_ENABLE_RED.0
                    | D3D11_COLOR_WRITE_ENABLE_GREEN.0
                    | D3D11_COLOR_WRITE_ENABLE_BLUE.0) as u8,
                ..BlendTarget::OPAQUE
            };
            gpu.state(StateKey::Blend(key))
        };
        let shapes = (0..file.shapes.len())
            .map(|k| Ok(ShapeDraw { ps: ps(&format!("LookShape{k}"))?, blend: blend_of(file.shapes[k].blend) }))
            .collect::<Result<Vec<_>>>()?;
        let screens = file.screen.iter().map(|e| ps(e)).collect::<Result<Vec<_>>>()?;
        let bakes = file
            .bakes
            .iter()
            .map(|b| {
                let desc = TexDesc {
                    kind: TexKind::D2,
                    size: [b.size[0], b.size[1], 1],
                    mips: 1,
                    format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                    views: TexViews { srv: true, rtv: true, ..Default::default() },
                };
                Ok((ps(&b.entry)?, gpu.texture(&desc, &[])?))
            })
            .collect::<Result<Vec<_>>>()?;
        let textures = file.textures.iter().map(|p| assets.texture(p)).collect::<Result<Vec<_>>>()?;
        let sampler = |address| gpu.state(StateKey::Sampler(SamplerKey::of(D3D11_FILTER_MIN_MAG_MIP_LINEAR, address)));
        Ok(Look {
            time: 0.0,
            shape_vs: vs("ShapeVS")?,
            screen_vs: vs("ScreenVS")?,
            shapes,
            screens,
            bakes,
            textures,
            constants: gpu.buffer(&BufDesc { kind: BufKind::Constant, size: ROWS as u32 * 16, dynamic: true }, None)?,
            copy: None,
            placed: Vec::new(),
            raster: gpu.state(StateKey::Raster(RasterKey {
                fill: D3D11_FILL_SOLID.0 as u8,
                cull: D3D11_CULL_NONE.0 as u8,
                front_ccw: false,
                depth_bias: 0,
                slope_scaled_depth_bias: 0,
            })),
            no_depth: gpu.state(StateKey::Depth(DepthKey {
                depth_write: false,
                depth_func: D3D11_COMPARISON_ALWAYS.0 as u8,
                stencil: None,
            })),
            no_fighters: {
                let equal = StencilFace {
                    func: D3D11_COMPARISON_EQUAL.0 as u8,
                    fail: D3D11_STENCIL_OP_KEEP.0 as u8,
                    depth_fail: D3D11_STENCIL_OP_KEEP.0 as u8,
                    pass: D3D11_STENCIL_OP_KEEP.0 as u8,
                };
                let stencil =
                    StencilKey { front: equal, back: equal, read_mask: crate::draw::FIGHTER_BIT, write_mask: 0 };
                gpu.state(StateKey::Depth(DepthKey {
                    depth_write: false,
                    depth_func: D3D11_COMPARISON_ALWAYS.0 as u8,
                    stencil: Some(stencil),
                }))
            },
            opaque: blend_of(Blend::Opaque),
            whole: gpu.state(StateKey::Blend(BlendKey::OPAQUE)),
            wrap: sampler(D3D11_TEXTURE_ADDRESS_WRAP),
            clamp: sampler(D3D11_TEXTURE_ADDRESS_CLAMP),
            under_fighters: false,
            reads_copy: Vec::new(),
            copy_padding: None,
            depth_view: None,
            scene_stencil: None,
            file,
        })
    }

    /// Binds `texture` as Tex`k` in place of the file's: a texture the renderer writes (the weather's share of sky).
    /// `k` is at most the count bound so far.
    pub(crate) fn set_texture(&mut self, k: usize, texture: Arc<Texture>) {
        assert!(k <= self.textures.len() && k < TEXTURES, "Tex{k} past the look's {} textures", self.textures.len());
        if k == self.textures.len() {
            self.textures.push(texture);
        } else {
            self.textures[k] = texture;
        }
    }

    /// The look's shapes, then its screen passes, into SceneColor (after the translucency, before the post chain).
    pub(crate) fn draw(&mut self, fr: &Frame) -> Result<()> {
        let t = f64::from(self.time);
        // (the file's shapes placed into a buffer kept from frame to frame)
        let mut placed = std::mem::take(&mut self.placed);
        placed.clear();
        placed.extend(self.file.shapes.iter().enumerate().map(|(k, s)| Placed {
            shape: k,
            center: [0, 1, 2].map(|i| s.center[i] + s.velocity[i] * t),
            u: s.u,
            v: s.v,
            params: s.params.clone(),
        }));
        let done = self.draw_parts(fr, placed.iter(), true, false);
        self.placed = placed;
        done
    }

    /// The screen passes (when `screens`), then the shapes `placed`, into SceneColor: the shapes a caller places each
    /// frame over a look compiled once.
    pub(crate) fn draw_placed<'a>(
        &mut self,
        fr: &Frame,
        placed: impl IntoIterator<Item = &'a Placed, IntoIter: Clone>,
        screens: bool,
    ) -> Result<()> {
        self.draw_parts(fr, placed.into_iter(), screens, true)
    }

    /// The shapes `placed`, then (when `screens`) the screen passes, into SceneColor: a look whose screen pass draws
    /// over its shapes.
    pub(crate) fn draw_shapes_then_screens(&mut self, fr: &Frame, placed: &[Placed], screens: bool) -> Result<()> {
        self.draw_parts(fr, placed.iter(), screens, false)
    }

    /// The shapes `placed` and, when `screens`, the screen passes: after the shapes, or before them when
    /// `screens_first`. A shape wholly off the picture is not drawn.
    fn draw_parts<'a>(
        &mut self,
        fr: &Frame,
        placed: impl Iterator<Item = &'a Placed> + Clone,
        screens: bool,
        screens_first: bool,
    ) -> Result<()> {
        let screen_count = if screens { self.screens.len() } else { 0 };
        let cam = fr.input.camera;
        let m = crate::lighting::translated_world_to_clip(cam);
        let mut placed = placed.peekable();
        if screen_count == 0 && placed.peek().is_none() {
            return Ok(());
        }
        let gpu = fr.gpu;
        let t = fr.targets;
        let size = t.size;
        if self.copy.as_ref().is_none_or(|c| c.desc.size[..2] != size) {
            self.copy = Some(gpu.texture(
                &TexDesc {
                    kind: TexKind::D2,
                    size: [size[0], size[1], 1],
                    mips: 1,
                    format: t.scene_color.desc.format,
                    views: TexViews { srv: true, ..Default::default() },
                },
                &[],
            )?);
        }
        let copy = self.copy.as_ref().expect("made above");
        let mut rows = [[0f32; 4]; ROWS];
        for (i, row) in m.iter().enumerate() {
            rows[i] = row.map(|v| v as f32);
        }
        rows[4] = [cam.origin[0] as f32, cam.origin[1] as f32, cam.origin[2] as f32, 0.0];
        let [w, h] = size.map(|v| v as f32);
        rows[5] = [w, h, 1.0 / w, 1.0 / h];
        let p = &cam.view_to_clip;
        rows[6] = [self.time, p[2][2] as f32, p[3][2] as f32, 0.0];
        for (k, r) in self.file.params.iter().enumerate() {
            rows[10 + k] = *r;
        }
        for (i, row) in crate::view::inverse(&m).iter().enumerate() {
            rows[10 + PARAMS + i] = row.map(|v| v as f32);
        }
        // t0 SceneColor's copy, t1 depth, t2..t9 the look's textures, t10 GBufferA (the world normal), t11 the custom
        // depth (the fighters'), t12 GBufferC (the base colour, linear through its sRGB view; black where unlit or
        // translucent).
        let mut srvs: Vec<Option<ID3D11ShaderResourceView>> = vec![copy.srv.clone(), t.depth.srv.clone()];
        srvs.extend((0..TEXTURES).map(|k| self.textures.get(k).and_then(|x| x.srv.clone())));
        srvs.push(t.gbuffer[0].srv.clone());
        srvs.push(t.custom_depth.srv.clone());
        srvs.push(t.gbuffer[2].srv.clone());
        if let Some((_, view)) = &self.scene_stencil {
            srvs.push(Some(view.clone()));
        }
        let samplers = [Some(gpu.sampler(self.wrap)), Some(gpu.sampler(self.clamp))];
        let dsv = match self.under_fighters {
            true => {
                let key = t.depth.res.as_raw() as usize;
                match &self.depth_view {
                    Some((k, v)) if *k == key => Some(v.clone()),
                    _ => {
                        let v = crate::targets::read_only_depth_view(gpu, &t.depth)?;
                        self.depth_view = Some((key, v.clone()));
                        Some(v)
                    }
                }
            }
            false => None,
        };
        let shape_depth = if dsv.is_some() { self.no_fighters } else { self.no_depth };
        gpu.viewport([0, 0, size[0], size[1]]);
        gpu.set_geometry_shader(None);
        // (the shapes' copy; a screen pass takes its own: none here when the screens draw first or no shape reads it)
        let reads = |s: &Placed| self.reads_copy.get(s.shape).copied().unwrap_or(true);
        let mut readers = placed.clone().filter(|s| reads(s));
        let full = D3D11_BOX { left: 0, top: 0, right: w as u32, bottom: h as u32, front: 0, back: 1 };
        let region = if screens_first && screen_count > 0 {
            None
        } else if let Some(padding) = self.copy_padding {
            copy_region(&m, cam.origin, full, readers, padding)
        } else {
            readers.next().is_some().then_some(full)
        };
        // SAFETY: SceneColor's copy (made with SceneColor's size and format) is taken before any draw reads it; the
        // targets, views, shaders and buffers are this device's, and the views are unbound after.
        unsafe {
            let ctx = &gpu.ctx;
            if let Some(bounds) = region {
                if bounds.right == full.right && bounds.bottom == full.bottom && bounds.left == 0 && bounds.top == 0 {
                    ctx.CopyResource(&copy.res, &t.scene_color.res);
                } else {
                    ctx.CopySubresourceRegion(
                        &copy.res,
                        0,
                        bounds.left,
                        bounds.top,
                        0,
                        &t.scene_color.res,
                        0,
                        Some(&bounds),
                    );
                }
            }
            ctx.OMSetRenderTargets(Some(std::slice::from_ref(&t.scene_color.rtv)), dsv.as_ref());
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.PSSetShaderResources(0, Some(&srvs));
            ctx.PSSetSamplers(0, Some(&samplers));
        }
        // The bakes: each draws to its own picture (bound to no slot meanwhile), which then follows the look's
        // textures.
        if !self.bakes.is_empty() {
            let first = 2 + self.file.textures.len() as u32;
            let reads_scene = self.file.bakes.iter().any(|b| b.reads_scene);
            gpu.write_rows(&self.constants, &rows.map(|r| r.map(f32::to_bits)));
            gpu.set_states(self.whole, self.raster, self.no_depth, 0);
            // SAFETY: as above; a bake's picture is bound to be read only once it is no target.
            unsafe {
                let ctx = &gpu.ctx;
                ctx.OMSetRenderTargets(None, None);
                if reads_scene {
                    ctx.CopyResource(&copy.res, &t.scene_color.res);
                }
                ctx.PSSetShaderResources(first, Some(&vec![None; self.bakes.len()]));
                ctx.VSSetShader(&self.screen_vs, None);
                ctx.VSSetConstantBuffers(0, Some(&[Some(self.constants.buf.clone())]));
                ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.buf.clone())]));
                for (ps, picture) in &self.bakes {
                    gpu.viewport([0, 0, picture.desc.size[0], picture.desc.size[1]]);
                    ctx.OMSetRenderTargets(Some(std::slice::from_ref(&picture.rtv)), None);
                    ctx.PSSetShader(ps, None);
                    ctx.Draw(3, 0);
                }
                let made: Vec<_> = self.bakes.iter().map(|b| b.1.srv.clone()).collect();
                ctx.OMSetRenderTargets(Some(std::slice::from_ref(&t.scene_color.rtv)), dsv.as_ref());
                ctx.PSSetShaderResources(first, Some(&made));
            }
            gpu.viewport([0, 0, size[0], size[1]]);
        }
        let draw_screens = |rows: &[[f32; 4]; ROWS]| {
            for ps in &self.screens[..screen_count] {
                gpu.write_rows(&self.constants, &rows.map(|r| r.map(f32::to_bits)));
                gpu.set_states(self.opaque, self.raster, self.no_depth, 0);
                // SAFETY: as above; SceneColor is unbound while its copy is refreshed for the pass to read.
                unsafe {
                    let ctx = &gpu.ctx;
                    ctx.OMSetRenderTargets(None, None);
                    ctx.CopyResource(&copy.res, &t.scene_color.res);
                    ctx.OMSetRenderTargets(Some(std::slice::from_ref(&t.scene_color.rtv)), dsv.as_ref());
                    ctx.VSSetShader(&self.screen_vs, None);
                    ctx.PSSetShader(ps, None);
                    ctx.VSSetConstantBuffers(0, Some(&[Some(self.constants.buf.clone())]));
                    ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.buf.clone())]));
                    ctx.Draw(3, 0);
                }
            }
        };
        if screens_first {
            draw_screens(&rows);
        }
        // Every quad uses the same vertex shader and dynamic constant buffer, even as the
        // buffer contents change with WRITE_DISCARD. Bind them once after any screen passes.
        if placed.peek().is_some() {
            // SAFETY: the shaders and buffer belong to this context's device.
            unsafe {
                let ctx = &gpu.ctx;
                ctx.VSSetShader(&self.shape_vs, None);
                let buffer = [Some(self.constants.buf.clone())];
                ctx.VSSetConstantBuffers(0, Some(&buffer));
                ctx.PSSetConstantBuffers(0, Some(&buffer));
            }
        }
        let mut previous = None;
        for s in placed {
            let Some(draw) = self.shapes.get(s.shape) else { continue };
            if corners(&m, s, cam.origin).is_none() {
                continue;
            }
            let at = [0, 1, 2].map(|i| (s.center[i] - cam.origin[i]) as f32);
            let mut rows = rows;
            rows[7] = [at[0], at[1], at[2], 0.0];
            rows[8] = [s.u[0] as f32, s.u[1] as f32, s.u[2] as f32, 0.0];
            rows[9] = [s.v[0] as f32, s.v[1] as f32, s.v[2] as f32, 0.0];
            for (k, r) in s.params.iter().take(PARAMS).enumerate() {
                rows[10 + k] = *r;
            }
            gpu.write_rows(&self.constants, &rows.map(|r| r.map(f32::to_bits)));
            if previous != Some(s.shape) {
                gpu.set_states(draw.blend, self.raster, shape_depth, 0);
                // SAFETY: the shape shader belongs to this device.
                unsafe { gpu.ctx.PSSetShader(&draw.ps, None) };
                previous = Some(s.shape);
            }
            // SAFETY: as above.
            unsafe {
                gpu.ctx.Draw(4, 0);
            }
        }
        if !screens_first {
            draw_screens(&rows);
        }
        let none: Vec<Option<ID3D11ShaderResourceView>> = vec![None; srvs.len()];
        // SAFETY: plain state calls.
        unsafe {
            gpu.ctx.PSSetShaderResources(0, Some(&none));
            gpu.ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

/// A shape placed for one draw: the look's shape `shape` (its pixel shader and blend) at its own centre (cm, world)
/// and half axes, its own `params` rows over the look's from Params[0].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    pub shape: usize,
    pub center: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub params: Vec<[f32; 4]>,
}

/// Clip-space corners unless the entire quad lies beyond one side of the picture.
fn corners(m: &[[f64; 4]; 4], s: &Placed, origin: [f64; 3]) -> Option<[[f64; 4]; 4]> {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(a, b)| {
        let p: [f64; 3] = [0, 1, 2].map(|i| s.center[i] - origin[i] + s.u[i] * a + s.v[i] * b);
        [0, 1, 2, 3].map(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j])
    });
    if corners.iter().all(|c| c[3] > 0.0) {
        let all = |f: &dyn Fn(&[f64; 4]) -> bool| corners.iter().all(f);
        if all(&|c| c[0] < -c[3]) || all(&|c| c[0] > c[3]) || all(&|c| c[1] < -c[3]) || all(&|c| c[1] > c[3]) {
            return None;
        }
    }
    Some(corners)
}

/// One copy covering all visible local reads. Round outwards and allow an extra pixel for
/// rasterisation. A quad crossing the eye plane has no finite projected bound.
fn copy_region<'a>(
    m: &[[f64; 4]; 4],
    origin: [f64; 3],
    full: D3D11_BOX,
    readers: impl Iterator<Item = &'a Placed>,
    padding: fn(&Placed, f64) -> f64,
) -> Option<D3D11_BOX> {
    let (w, h) = (f64::from(full.right), f64::from(full.bottom));
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0.0_f64, 0.0_f64);
    for s in readers {
        let Some(quad) = corners(m, s, origin) else { continue };
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for [x, y, _, z] in quad {
            if z <= 0.0 {
                return Some(full);
            }
            let (x, y) = ((1.0 + x / z) * 0.5 * w, (1.0 - y / z) * 0.5 * h);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        let pad = 1.0 + padding(s, (x1 - x0).hypot(y1 - y0));
        left = left.min(x0 - pad);
        right = right.max(x1 + pad);
        top = top.min(y0 - pad);
        bottom = bottom.max(y1 + pad);
    }
    (right > left && bottom > top).then_some(D3D11_BOX {
        left: left.max(0.0) as u32,
        top: top.max(0.0) as u32,
        right: right.ceil().min(w) as u32,
        bottom: bottom.ceil().min(h) as u32,
        ..full
    })
}

/// The Look buffer's rows (prelude.hlsl): WorldToClip 4, CameraOrigin, Screen, TimeDepth, Center, AxisU, AxisV,
/// Params 8, ClipToWorld 4.
const ROWS: usize = 22;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_copy_covers_visible_readers_and_their_sample_rings() {
        let mut m = [[0.; 4]; 4];
        for (i, row) in m.iter_mut().enumerate() {
            row[i] = 1.;
        }
        let full = D3D11_BOX { left: 0, top: 0, right: 128, bottom: 64, front: 0, back: 1 };
        let quad =
            |x| Placed { shape: 0, center: [x, 0., 0.], u: [0.125, 0., 0.], v: [0., 0.25, 0.], params: Vec::new() };
        let shapes = [quad(-0.5), quad(2.), quad(0.5)];
        let area = copy_region(&m, [0.; 3], full, shapes.iter(), |_, _| 3.).unwrap();
        assert_eq!((area.left, area.top, area.right, area.bottom), (20, 20, 108, 44));
        assert!(copy_region(&m, [0.; 3], full, shapes[1..2].iter(), |_, _| 3.).is_none());
        let edge = copy_region(&m, [0.; 3], full, [quad(1.)].iter(), |_, _| 3.).unwrap();
        assert_eq!((edge.left, edge.right), (116, 128));
        m[0][3] = 2.;
        let crossing = copy_region(&m, [0.; 3], full, shapes[..1].iter(), |_, _| 0.).unwrap();
        assert_eq!((crossing.left, crossing.top, crossing.right, crossing.bottom), (0, 0, 128, 64));
    }

    #[test]
    fn a_look_file_reads_with_its_defaults() {
        let f: LookFile = serde_json::from_str(
            r#"{"shader": "a.hlsl", "shapes": [{"entry": "A", "center": [0, 0, 0], "u": [0, 1, 0], "v": [1, 0, 0]}],
                "lights": [{"at": [0, 0, 0], "color": [1, 1, 1], "radius": 100}]}"#,
        )
        .unwrap();
        assert_eq!(f.shapes[0].blend, Blend::Alpha);
        assert_eq!(f.shapes[0].velocity, [0.0; 3]);
        assert_eq!(f.camera.zoom, 1.0);
        assert!(!f.camera.moves());
        assert!(serde_json::from_str::<LookFile>(r#"{"shapez": []}"#).is_err());
    }

    #[test]
    fn a_roll_turns_right_and_up_and_keeps_forward() {
        let mut cam = Camera {
            origin: [0.0; 3],
            translated_world_to_view: [
                [0.0, 0.0, 1.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            view_to_clip: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 10.0, 0.0]],
        };
        LookCamera { roll: 90.0, zoom: 2.0, ..Default::default() }.apply(&mut cam, 0.0);
        // World Y (the view's right) now reads as the view's down; world Z (up) as its right.
        let m = &cam.translated_world_to_view;
        assert!((m[1][1] + 1.0).abs() < 1e-9 && m[1][0].abs() < 1e-9);
        assert!((m[2][0] - 1.0).abs() < 1e-9);
        assert_eq!(m[0][2], 1.0);
        assert_eq!(cam.view_to_clip[0][0], 2.0);
    }
}
