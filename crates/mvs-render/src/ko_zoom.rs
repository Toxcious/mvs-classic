//! (the port's own) KO Zoom draws a burst behind the fighters before bloom and the HUD.

use std::path::Path;

use crate::Result;
use crate::assets::Assets;
use crate::gpu::Gpu;
use crate::look::{Look, LookFile};

const FILE: (&str, &str) = ("ko_zoom.hlsl", include_str!("look/ko_zoom.hlsl"));

pub(crate) fn look_file() -> LookFile {
    LookFile { params: vec![[0.0; 4]], screen: vec!["Impact".to_owned()], ..LookFile::default() }
}

pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(FILE))
}

pub(crate) fn load(gpu: &Gpu, assets: &Assets) -> Result<Look> {
    Look::build(gpu, assets, look_file(), Some(FILE), Path::new("ko_zoom"))
}
