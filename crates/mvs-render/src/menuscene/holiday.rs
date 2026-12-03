//! (the port's own) The main menu's Festiversus background brought to life: a pass over the background plane
//! (`look/holiday_menu.hlsl`) that lights its village and lets snow fall, drawn while the main menu shows that
//! picture (`event_002`), before the menu's translucency: the fighter and the slants stay in front of it.

use std::path::Path;

use super::format::{MainMenuScene, ScenePlane};
use crate::Result;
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
}

impl Holiday {
    /// The look over the background `plane` (none: nothing is drawn) into SceneColor, its clock at `time` (s).
    pub(crate) fn draw(&mut self, fr: &Frame, plane: Option<&ScenePlane>, time: f32) -> Result<()> {
        let Some(plane) = plane else { return Ok(()) };
        let look = match &mut self.look {
            Some(l) => l,
            none => {
                none.insert(Look::build(fr.gpu, fr.assets, look_file(), Some(SHADER_FILE), Path::new("holiday menu"))?)
            }
        };
        // (the plane's depth, less a little: what lies nearer is the menu's fighter)
        let cam = fr.input.camera;
        let depth: f64 =
            (0..3).map(|i| (plane.loc[i] - cam.origin[i]) * cam.translated_world_to_view[i][2]).sum::<f64>();
        look.file.params[1][0] = (depth.abs() * 0.95) as f32;
        look.time = time;
        look.draw_placed(fr, &[], true)
    }
}
