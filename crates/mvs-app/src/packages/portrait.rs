//! Optional presentation-only sibling. No moves, rig, module or game store needed.
use mvs_ui::element::LabAtlas;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

const MAX: u64 = 512 * 1024;
/// What one fighter's portrait and icons may take together once decoded: 64 of the largest.
pub(super) const PICTURES: usize = 16 << 20;
/// `left`: what this fighter's pictures may still take once decoded.
pub(super) fn read_png(path: &Path, left: &mut usize) -> Result<Option<LabAtlas>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(meta) if !meta.is_file() => return Err("expected a regular file".into()),
        _ => {}
    }
    let mut bytes = Vec::new();
    fs::File::open(path).and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("portrait exceeds 512 KiB".into());
    }
    decode_with_budget(&bytes, left).map(Some)
}

// Keep the pixels and the selected revision's digest on the same read.
pub(super) fn decode(bytes: &[u8]) -> Result<LabAtlas, String> {
    let mut remaining = PICTURES;
    decode_with_budget(bytes, &mut remaining)
}

fn decode_with_budget(bytes: &[u8], left: &mut usize) -> Result<LabAtlas, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 2 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let error = |e| format!("portrait PNG: {e}");
    let mut reader = decoder.read_info().map_err(error)?;
    let info = reader.info();
    let w = info.width;
    if !(1..=256).contains(&w)
        || info.height != w
        || info.animation_control.is_some()
        || info.trns.is_some()
        || info.bit_depth != png::BitDepth::Eight
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err("use a static square RGB8 or RGBA8 PNG up to 256 by 256".into());
    }
    *left = left.checked_sub((w * w * 4) as usize).ok_or("the fighter's pictures exceed 16 MiB once decoded")?;
    let mut raw = vec![0; reader.output_buffer_size().ok_or("invalid portrait size")?];
    let frame = reader.next_frame(&mut raw).map_err(error)?;
    reader.finish().map_err(error)?;
    let pixels = if frame.color_type == png::ColorType::Rgb {
        raw.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
    } else {
        raw
    };
    // Rig atlases add sampler guard rows. Never reuse their GPU upload even
    // when an author uses the very same PNG for both.
    let key = Sha256::new().chain_update(b"portrait\0").chain_update(bytes).finalize();
    LabAtlas::new(key.into(), [w, w], pixels).ok_or_else(|| "invalid portrait".into())
}
