//! Resolve embedded PNGs and material controls against one cooked skeletal
//! recipe. Package data never chooses a shader or an asset path.
mod controls;
#[cfg(test)]
mod tests;
use super::{
    Clip,
    cache::Cache,
    input::{Input, Material, TextureIndex},
};
pub(super) use controls::Controls;
use controls::Slot;
use mvs_view::MaterialRef;
use std::{collections::BTreeMap, sync::Arc};

// A skeletal base-pass permutation with shadows, Team, ColorMap and the
// priority mask. No package is allowed to supply a shader or a material path.
const SHADER: &str = "/Game/Panda_Main/Characters/Shaggy/Shaggy_Base_BLUE_MIC.Shaggy_Base_BLUE_MIC";
pub(super) type Textures = BTreeMap<Arc<str>, Arc<Vec<u8>>>;

pub(super) fn decode(bytes: &[u8], limit: u32, budget: &mut usize) -> Result<([u32; 2], Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 128 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0
        || h == 0
        || w > limit
        || h > limit
        || info.animation_control.is_some()
        || info.bit_depth == png::BitDepth::Sixteen
    {
        return Err(format!("expected static PNG up to {limit} by {limit} at 8 bits per channel"));
    }
    let size = (w * h * 4) as usize;
    *budget = budget.checked_sub(size).ok_or("images exceed decoded texture budget")?;
    let mut raw = vec![0; reader.output_buffer_size().ok_or("invalid PNG size")?];
    let frame = reader.next_frame(&mut raw).map_err(|e| e.to_string())?;
    reader.finish().map_err(|e| e.to_string())?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => raw,
        png::ColorType::Rgb => raw.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => raw.as_chunks::<2>().0.iter().flat_map(|&[v, a]| [v, v, v, a]).collect(),
        _ => return Err("unsupported image format".into()),
    };
    if rgba.len() != size {
        return Err("unfinished image".into());
    }
    Ok(([w, h], rgba))
}

pub(super) fn mvtx([w, h]: [u32; 2], srgb: bool, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(30 + pixels.len());
    out.extend(b"MVTX");
    out.extend([1, 0, 7, u8::from(srgb)]);
    for n in [w, h, 1] {
        out.extend((n as u16).to_le_bytes());
    }
    out.extend([1, 0, 0, 0]);
    for n in [w, h] {
        out.extend((n as u16).to_le_bytes());
    }
    out.extend(30u32.to_le_bytes());
    out.extend((pixels.len() as u32).to_le_bytes());
    out.extend(pixels);
    out
}

// Linear maps cannot share their asset with a colour sampler even when the
// author uses the same PNG for both. Charge each version once.
struct Images<'a, 'b> {
    src: &'a Input<'b>,
    prefix: &'a str,
    textures: Textures,
    cache: &'a mut Cache,
    remaining: usize,
}

impl Images<'_, '_> {
    fn path(&self, key: &str) -> Arc<str> {
        format!("{}/{key}.{key}", self.prefix).into()
    }

    fn solid(&mut self, rgba: [u8; 4]) -> Result<Arc<str>, String> {
        let key = self.path(&format!("solid{:08x}", u32::from_be_bytes(rgba)));
        if !self.textures.contains_key(&key) {
            self.remaining = self.remaining.checked_sub(4).ok_or("images exceed decoded texture budget")?;
            self.textures.insert(key.clone(), Arc::new(mvtx([1, 1], false, &rgba)));
        }
        Ok(key)
    }

    fn map(&mut self, index: usize, srgb: bool, tint: [f32; 3]) -> Result<Arc<str>, String> {
        let i = self.src.doc.textures.get(index).ok_or_else(|| format!("unknown texture {index}"))?.source;
        let image = self.src.doc.images.get(i).ok_or_else(|| format!("unknown image {i}"))?;
        let [r, g, b] = tint.map(f32::to_bits);
        let space = if srgb { "colour" } else { "linear" };
        let key = self.path(&format!("{space}{i}_{r:08x}{g:08x}{b:08x}"));
        if !self.textures.contains_key(&key) {
            let mut available = self.remaining;
            let src = self.src;
            let blob = self.cache.block(30 + available.min(4096 * 4096 * 4), || {
                let (size, mut pixels) = decode(src.view(image.buffer_view)?, 4096, &mut available)?;
                if tint != [1.; 3] {
                    tint_emissive(&mut pixels, tint);
                }
                Ok(mvtx(size, srgb, &pixels))
            })?;
            let count = blob.len().checked_sub(30).ok_or("invalid cached image")?;
            self.remaining = self.remaining.checked_sub(count).ok_or("images exceed decoded texture budget")?;
            self.textures.insert(key.clone(), Arc::new(blob));
        }
        Ok(key)
    }

    fn slot(&mut self, mat: &Material, clips: &BTreeMap<String, Clip>) -> Result<Slot, String> {
        let default = Controls::default();
        let controls = mat.extras.as_ref().and_then(|e| e.mvs_material.as_ref()).unwrap_or(&default);
        let coord = |info: &TextureIndex| {
            if info.tex_coord != 0 { Err("only TEXCOORD_0 is supported") } else { Ok(info.index) }
        };
        let pbr = &mat.pbr_metallic_roughness;
        let colour = pbr.base_color_factor.unwrap_or([1.; 4]);
        let emission = mat.emissive_factor.unwrap_or([1.; 3]);
        if !colour.iter().chain(&emission).all(|v| (0.0..=1.).contains(v)) {
            return Err("baseColorFactor and emissiveFactor components must be in 0..=1".into());
        }
        let bytes = |v: f32| (v * 255.).round() as u8;
        let (base, tint) = match &pbr.base_color_texture {
            Some(info) => (self.map(coord(info)?, true, [1.; 3])?, [colour[0], colour[1], colour[2]]),
            None => (self.solid(colour.map(bytes))?, [1.; 3]),
        };
        let normal = match &mat.normal_texture {
            Some(info) => self.map(coord(&info.texture)?, false, [1.; 3])?,
            None => self.solid([128, 128, 255, 255])?,
        };
        let mask = match controls.mask {
            Some(i) => self.map(i, false, [1.; 3])?,
            None => self.solid([0, 0, 0, 255])?,
        };
        let orm = match controls.orm {
            Some(i) => self.map(i, false, [1.; 3])?,
            None => self.solid([0, 0, 0, 255])?,
        };
        let emissive = match &mat.emissive_texture {
            Some(info) => self.map(coord(info)?, true, emission)?,
            None => self.solid([bytes(emission[0]), bytes(emission[1]), bytes(emission[2]), 255])?,
        };
        let material = MaterialRef {
            path: Arc::from(SHADER),
            textures: vec![
                ("BaseColor".into(), base),
                ("Mask".into(), mask),
                ("Normal".into(), normal),
                ("ORM".into(), orm),
                ("Emissive".into(), emissive),
            ],
            scalars: vec![("Team".into(), 0.), ("ColorMap".into(), 0.)],
            ..Default::default()
        };
        let strength = mat.normal_texture.as_ref().map(|m| m.scale.unwrap_or(1.));
        if strength.is_some_and(|v| !(0.0..=4.).contains(&v)) {
            return Err("normalTexture.scale must be in 0..=4".into());
        }
        controls.finish(material, clips, tint, strength, mat.emissive_factor.is_some())
    }
}

// The recipe has an emissive multiplier, but no RGB factor. Apply glTF's
// emissiveFactor once in linear light and keep the PNG's alpha.
fn tint_emissive(pixels: &mut [u8], tint: [f32; 3]) {
    let tables = tint.map(|scale| {
        std::array::from_fn::<_, 256, _>(|i| {
            let x = i as f32 / 255.;
            let linear = if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
            let v = linear * scale;
            let srgb = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
            (srgb * 255.).round() as u8
        })
    });
    for pixel in pixels.as_chunks_mut::<4>().0 {
        for i in 0..3 {
            pixel[i] = tables[i][usize::from(pixel[i])];
        }
    }
}

#[derive(Debug)]
pub(super) struct Materials(Vec<Arc<Slot>>);

impl Materials {
    pub(super) fn pose(&self, clip: usize, frame: usize) -> Vec<MaterialRef> {
        self.0.iter().map(|s| s.pose(clip, frame)).collect()
    }
}

pub(super) fn make(
    src: &Input<'_>,
    prefix: &str,
    slots: &[Option<usize>],
    clips: &BTreeMap<String, Clip>,
    cache: &mut Cache,
) -> Result<(Textures, Materials), String> {
    let mut images = Images { src, prefix, textures: Textures::new(), cache, remaining: super::super::TEXTURE_BYTES };
    let mut materials = Vec::new();
    let mut compiled = BTreeMap::new();
    let default = Material::default();
    for (section, &index) in slots.iter().enumerate() {
        let mat = match index {
            Some(i) => src.doc.materials.get(i).ok_or("invalid material slot")?,
            None => &default,
        };
        let attrs = &src.doc.meshes[0].primitives[section].attributes;
        if mat.normal_texture.is_some() && !attrs.contains_key("TANGENT") {
            return Err(format!("section {section}: normalTexture needs TANGENT"));
        }
        let controls = mat.extras.as_ref().and_then(|e| e.mvs_material.as_ref());
        if !attrs.contains_key("TEXCOORD_0")
            && (mat.normal_texture.is_some()
                || mat.emissive_texture.is_some()
                || controls.is_some_and(|c| c.mask.is_some() || c.orm.is_some()))
        {
            return Err(format!("section {section}: material maps need TEXCOORD_0"));
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = compiled.entry(index) {
            let slot = images.slot(mat, clips).map_err(|e| format!("section {section} material: {e}"))?;
            entry.insert(Arc::new(slot));
        }
        materials.push(Arc::clone(&compiled[&index]));
    }
    Ok((images.textures, Materials(materials)))
}
