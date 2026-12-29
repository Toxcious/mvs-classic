//! (the port's own) Chaos Wheel combat effects. A pulse keeps the impact at its original position while
//! the shield or healing sparks follow the fighter.

use std::path::Path;

use crate::assets::Assets;
use crate::gpu::Gpu;
use crate::look::{Look, LookFile};
use crate::{Frame, Result};

const FILE: (&str, &str) = ("wheel_fx.hlsl", include_str!("look/wheel_fx.hlsl"));
const PER_PASS: usize = 4;

/// Positions in UE Y and Z (cm), age in seconds since the rule triggered.
#[derive(Clone, Copy, Debug)]
pub struct Pulse {
    pub kind: i32,
    pub origin: [f32; 2],
    pub fighter: [f32; 2],
    pub age: f32,
}

pub(crate) fn look_file() -> LookFile {
    LookFile {
        params: vec![[0.0; 4]; 2 * PER_PASS],
        textures: vec![
            "/Game/Panda_Main/VFX/Textures/T_Shockwave00.T_Shockwave00".to_owned(),
            "/Game/Panda_Main/VFX/Textures/T_RingGraphic_01.T_RingGraphic_01".to_owned(),
        ],
        screen: vec!["Combat".to_owned()],
        ..LookFile::default()
    }
}

pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(FILE))
}

pub(crate) fn load(gpu: &Gpu, assets: &Assets) -> Result<Look> {
    Look::build(gpu, assets, look_file(), Some(FILE), Path::new("wheel_fx"))
}

/// Each effect takes two of the look's eight rows. Clear unused rows so a previous pulse cannot replay.
pub(crate) fn draw(look: &mut Look, fr: &Frame, pulses: &[Pulse]) -> Result<()> {
    for group in pulses.chunks(PER_PASS) {
        let p = &mut look.file.params;
        p.fill([0.0; 4]);
        for (i, pulse) in group.iter().enumerate() {
            #[allow(clippy::cast_precision_loss, reason = "the five combat effect IDs fit exactly")]
            let kind = pulse.kind as f32;
            p[i] = [pulse.origin[0], pulse.origin[1], pulse.age, kind];
            p[i + PER_PASS] = [pulse.fighter[0], pulse.fighter[1], 0.0, 0.0];
        }
        look.draw(fr)?;
    }
    Ok(())
}
