//! (the port's own) The main menu's Festiversus background brought to life: a pass over the background plane
//! (`look/holiday_menu.hlsl`) that lights its village and lets snow fall, drawn while the main menu shows that
//! picture (`event_002`), before the menu's translucency: the fighter and the slants stay in front of it.

use std::path::Path;
use std::sync::Arc;

use super::format::{MainMenuScene, ScenePlane};
use crate::Result;
use crate::gpu::{TexDesc, TexKind, TexViews, Texture};
use crate::look::cpu::{hash_i, noise};
use crate::look::{Look, LookFile};
use crate::renderer::Frame;

const SHADER: &str = include_str!("../look/holiday_menu.hlsl");
/// The look's shader file: its name and text.
const SHADER_FILE: (&str, &str) = ("holiday_menu.hlsl", SHADER);

/// The event whose background the look is made for (the Event Lookup Table's slug).
const EVENT: &str = "event_002";

/// The store's texture the look reads: the event background's own picture.
const PICTURE: &str = "/Game/Panda_Main/UI/Events/Event_002/Art/holiday2022BGHomescreen.holiday2022BGHomescreen";

/// The picture on the menu's 16:9 frame, taken as 1920 x 1080: its left and top edges there and its width and height.
/// The menu's camera does not move and shows that frame whole in any window.
// Unverified: measured off the drawn menu by the picture's painted windows (24 of them, to 0.2 pixels), not worked
// out from M_MapBG's Zoom and offsets.
const PICTURE_AT: [f32; 4] = [-11.16, -509.17, 2136.16, 2134.28];

/// The shader's seed (`holiday_menu.hlsl` SEED).
const SEED: u32 = 0x051f_15e5;
/// The painted windows (`holiday_menu.hlsl` WINDOWS).
const WINDOWS: usize = 26;
/// The falling snow's layers (`holiday_menu.hlsl` Snow).
const LAYERS: usize = 9;
/// Tex1's texels: a window's Burn each, the moon's breath, a snow layer's each.
const TEXELS: usize = WINDOWS + 1 + LAYERS;

/// What the shader reads from Tex1 at the look's clock `time`: what changes once a frame, not across the picture,
/// in the shader's own math (f32), made once here rather than in every pixel.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
fn frame_rows(time: f32) -> [[f32; 4]; TEXELS] {
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let mut out = [[0.0f32; 4]; TEXELS];
    // (Burn: a slow swell and a quick candle waver, each window its own)
    for (k, row) in out.iter_mut().take(WINDOWS).enumerate() {
        let k = k as i32;
        let (a, b) = (hash_i([k, 1], SEED), hash_i([k, 2], SEED));
        let slow = noise([time * (0.16 + 0.22 * a) + a * 70.0, 3.1 + b * 50.0]);
        let quick = noise([time * (1.6 + 2.2 * b) + b * 90.0, 9.7 + a * 50.0]);
        row[0] = 0.55 + 0.45 * slow + 0.25 * quick * smooth(0.35, 0.8, slow);
    }
    out[WINDOWS][0] = 0.85 + 0.3 * noise([time * 0.11, 2.7]);
    for k in 0..LAYERS {
        let fk = k as f32 / 8.0;
        let ki = k as i32;
        let lean = 0.48 + 0.14 * (hash_i([ki, 11], SEED) - 0.5);
        let gust = (noise([time * 0.07 + k as f32 * 0.31, 5.3]) - 0.5) * lerp(0.05, 0.30, fk);
        let cell = lerp(0.028, 0.30, fk * fk) * (0.9 + 0.2 * hash_i([ki, 12], SEED));
        out[WINDOWS + 1 + k] = [lean.sin(), lean.cos(), gust, cell];
    }
    out
}

/// The look's file as `Holiday::draw` compiles it.
pub(crate) fn look_file() -> LookFile {
    LookFile {
        textures: vec![PICTURE.to_owned()],
        params: vec![PICTURE_AT, [0.0; 4]],
        screen: vec!["HolidayMenu".to_owned()],
        ..LookFile::default()
    }
}

/// The HLSL `Holiday::draw` compiles (`shaders.rs` lists it for Linux).
pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(SHADER_FILE))
}

/// Whether a main menu of `data` with `active` events shows the picture the look is made for.
pub(crate) fn shows(data: &MainMenuScene, active: &[String]) -> bool {
    active.iter().find(|s| data.events.contains_key(s.as_str())).is_some_and(|s| s == EVENT)
}

/// The look, compiled the first time the picture shows.
#[derive(Debug, Default)]
pub(crate) struct Holiday {
    look: Option<Look>,
    /// The look's Tex1 (`frame_rows`), filled each frame it draws.
    rows: Option<Arc<Texture>>,
}

impl Holiday {
    /// The look over the background `plane` (none: nothing is drawn) into SceneColor, its clock at `time` (s).
    pub(crate) fn draw(&mut self, fr: &Frame, plane: Option<&ScenePlane>, time: f32) -> Result<()> {
        let Some(plane) = plane else { return Ok(()) };
        let look = match &mut self.look {
            Some(l) => l,
            none => {
                let mut look =
                    Look::build(fr.gpu, fr.assets, look_file(), Some(SHADER_FILE), Path::new("holiday menu"))?;
                let rows = Arc::new(fr.gpu.texture(
                    &TexDesc {
                        kind: TexKind::D2,
                        size: [TEXELS as u32, 1, 1],
                        mips: 1,
                        format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT,
                        views: TexViews { srv: true, ..Default::default() },
                    },
                    &[],
                )?);
                look.set_texture(1, rows.clone());
                self.rows = Some(rows);
                none.insert(look)
            }
        };
        if let Some(t) = &self.rows {
            let data = frame_rows(time);
            // SAFETY: a default-usage 2D texture of TEXELS RGBA32F texels, one row of them in `data`.
            unsafe {
                fr.gpu.ctx.UpdateSubresource(&t.res, 0, None, data.as_ptr().cast(), 16 * TEXELS as u32, 0);
            }
        }
        // (the plane's depth, less a little: what lies nearer is the menu's fighter)
        let cam = fr.input.camera;
        let depth: f64 =
            (0..3).map(|i| (plane.loc[i] - cam.origin[i]) * cam.translated_world_to_view[i][2]).sum::<f64>();
        look.file.params[1][0] = (depth.abs() * 0.95) as f32;
        look.time = time;
        look.draw_placed(fr, &[], true)
    }
}
