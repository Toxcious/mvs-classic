//! Independent stage materials. Both a named scene recipe and an embedded glTF material
//! resolve to linear factors and shared PNG bytes, with no imported material or shader.
use super::{Draw, Files, glb::input};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Pbr {
    pub base_color: Option<[f32; 4]>,
    pub emission: Option<[f32; 3]>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub normal_scale: Option<f32>,
    pub uv_scale: Option<[f32; 2]>,
    pub unlit: bool,
    pub double_sided: bool,
    pub alpha_cutoff: Option<f32>,
    pub base_color_map: Option<String>,
    pub emission_map: Option<String>,
    pub normal_map: Option<String>,
    pub metallic_map: Option<String>,
    pub roughness_map: Option<String>,
    pub metallic_roughness_map: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Surface {
    pub base_color: [f32; 4],
    pub emission: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub uv_scale: [f32; 2],
    pub unlit: bool,
    pub double_sided: bool,
    pub alpha_cutoff: Option<f32>,
    pub base_color_map: Option<Arc<[u8]>>,
    pub emission_map: Option<Arc<[u8]>>,
    pub normal_map: Option<Arc<[u8]>>,
    pub metallic_map: Option<Arc<[u8]>>,
    pub roughness_map: Option<Arc<[u8]>>,
    /// glTF packs roughness into green and metallic into blue. Standalone maps use red.
    pub metallic_roughness_map: Option<Arc<[u8]>>,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            base_color: [1.; 4],
            emission: [0.; 3],
            metallic: 0.,
            roughness: 0.6,
            normal_scale: 1.,
            uv_scale: [1.; 2],
            unlit: false,
            double_sided: false,
            alpha_cutoff: None,
            base_color_map: None,
            emission_map: None,
            normal_map: None,
            metallic_map: None,
            roughness_map: None,
            metallic_roughness_map: None,
        }
    }
}

impl Surface {
    fn maps(&self) -> impl Iterator<Item = &Arc<[u8]>> {
        [
            &self.base_color_map,
            &self.emission_map,
            &self.normal_map,
            &self.metallic_map,
            &self.roughness_map,
            &self.metallic_roughness_map,
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn textured(&self) -> bool {
        self.maps().next().is_some()
    }

    fn check_factors(&self) -> Result<(), String> {
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        if !self.base_color.into_iter().all(unit)
            || !unit(self.roughness)
            || !unit(self.metallic)
            || self.alpha_cutoff.is_some_and(|v| !unit(v))
        {
            return Err("base color, roughness, metallic and alpha cutoff must be in 0..1".into());
        }
        if !self.emission.into_iter().all(|v| (0.0..=64.0).contains(&v))
            || !(-16.0..=16.0).contains(&self.normal_scale)
            || !self.uv_scale.into_iter().all(|v| v.abs() <= 1024.)
        {
            return Err("expected emission in 0..64, normal scale in -16..16 and UV scales in -1024..1024".into());
        }
        Ok(())
    }
}

impl Pbr {
    pub(super) fn files(&self) -> impl Iterator<Item = &str> {
        [
            self.base_color_map.as_deref(),
            self.emission_map.as_deref(),
            self.normal_map.as_deref(),
            self.metallic_map.as_deref(),
            self.roughness_map.as_deref(),
            self.metallic_roughness_map.as_deref(),
        ]
        .into_iter()
        .flatten()
    }

    fn factors(&self) -> Surface {
        // An omitted factor passes its map through unchanged. Unmapped channels
        // use the neutral matte surface, and an explicit zero always wins.
        let defaults = Surface::default();
        let packed = self.metallic_roughness_map.is_some();
        let mapped_metal = packed || self.metallic_map.is_some();
        let mapped_roughness = packed || self.roughness_map.is_some();
        Surface {
            base_color: self.base_color.unwrap_or(defaults.base_color),
            emission: self.emission.unwrap_or(if self.emission_map.is_some() { [1.; 3] } else { defaults.emission }),
            metallic: self.metallic.unwrap_or(if mapped_metal { 1. } else { defaults.metallic }),
            roughness: self.roughness.unwrap_or(if mapped_roughness { 1. } else { defaults.roughness }),
            normal_scale: self.normal_scale.unwrap_or(defaults.normal_scale),
            uv_scale: self.uv_scale.unwrap_or(defaults.uv_scale),
            unlit: self.unlit,
            double_sided: self.double_sided,
            alpha_cutoff: self.alpha_cutoff,
            ..defaults
        }
    }

    pub(super) fn check(&self) -> Result<(), String> {
        self.factors().check_factors()?;
        if self.metallic_roughness_map.is_some() && (self.roughness_map.is_some() || self.metallic_map.is_some()) {
            return Err("choose either metallicRoughnessMap or separate roughnessMap and metallicMap".into());
        }
        if let Some(path) = self.files().find(|p| !p.ends_with(".png") || crate::package::file_limit(p).is_none()) {
            return Err(format!("expected a package PNG path, got {path}"));
        }
        Ok(())
    }

    pub(super) fn resolve(&self, files: &Files) -> Result<Arc<Surface>, String> {
        let image = |name: &Option<String>| {
            name.as_ref().map(|p| files.get(p).cloned().ok_or_else(|| format!("missing scene image {p}"))).transpose()
        };
        Ok(Arc::new(Surface {
            base_color_map: image(&self.base_color_map)?,
            emission_map: image(&self.emission_map)?,
            normal_map: image(&self.normal_map)?,
            metallic_map: image(&self.metallic_map)?,
            roughness_map: image(&self.roughness_map)?,
            metallic_roughness_map: image(&self.metallic_roughness_map)?,
            ..self.factors()
        }))
    }
}

pub(super) fn glb(src: &input::Input<'_, serde::de::IgnoredAny>) -> Result<Vec<Arc<Surface>>, String> {
    let doc = &src.doc;
    if doc.images.len() > 1024 || doc.textures.len() > 4096 {
        return Err("expected at most 1024 embedded images and 4096 textures".into());
    }
    let mut views = BTreeMap::new();
    let mut images = Vec::new();
    let mut left = src.bin_len();
    for img in &doc.images {
        if img.uri.is_some() || img.mime_type != "image/png" {
            return Err("use only embedded PNG images in stage GLBs".into());
        }
        // Several textures and even distinct buffer views can point at exactly the
        // same bytes. Overlapping ranges must not expand the size of the file in RAM.
        let bytes = src.view(img.buffer_view)?;
        let key = (bytes.as_ptr(), bytes.len());
        let image = match views.entry(key) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                left = left.checked_sub(bytes.len()).ok_or("embedded images exceed the GLB buffer")?;
                e.insert(Arc::<[u8]>::from(bytes))
            }
        };
        images.push(image.clone());
    }
    if doc.textures.iter().any(|t| t.source >= images.len()) {
        return Err("glTF texture refers to a missing image".into());
    }
    let texture = |info: Option<&input::TextureIndex>| -> Result<Option<Arc<[u8]>>, String> {
        let Some(info) = info else { return Ok(None) };
        if info.tex_coord != 0 {
            return Err("use TEXCOORD_0 for glTF stage textures".into());
        }
        let t = doc.textures.get(info.index).ok_or("glTF material refers to a missing texture")?;
        Ok(Some(images[t.source].clone()))
    };
    let mut materials = Vec::new();
    for (i, m) in doc.materials.iter().enumerate() {
        let pbr = &m.pbr_metallic_roughness;
        let alpha_cutoff = match m.alpha_mode.as_deref().unwrap_or("OPAQUE") {
            "OPAQUE" => None,
            "MASK" => Some(m.alpha_cutoff.unwrap_or(0.5)),
            _ => return Err(format!("glTF material {i}: use OPAQUE or MASK alpha mode")),
        };
        let strength = m.extensions.emission.as_ref().and_then(|e| e.emissive_strength).unwrap_or(1.);
        let emission = m.emissive_factor.unwrap_or_default();
        if !(0.0..=64.0).contains(&strength) || !emission.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
            return Err(format!("glTF material {i}: expected emissive factors in 0..1 and strength in 0..64"));
        }
        let surface = Surface {
            base_color: pbr.base_color_factor.unwrap_or([1.; 4]),
            emission: emission.map(|v| v * strength),
            metallic: pbr.metallic_factor.unwrap_or(1.),
            roughness: pbr.roughness_factor.unwrap_or(1.),
            normal_scale: m.normal_texture.as_ref().and_then(|n| n.scale).unwrap_or(1.),
            double_sided: m.double_sided,
            unlit: m.extensions.unlit.is_some(),
            alpha_cutoff,
            base_color_map: texture(pbr.base_color_texture.as_ref())?,
            normal_map: texture(m.normal_texture.as_ref().map(|n| &n.texture))?,
            emission_map: texture(m.emissive_texture.as_ref())?,
            metallic_roughness_map: texture(pbr.metallic_roughness_texture.as_ref())?,
            ..Surface::default()
        };
        surface.check_factors().map_err(|why| format!("glTF material {i}: {why}"))?;
        materials.push(Arc::new(surface));
    }
    Ok(materials)
}

/// Named PNG files have already been checked by path. Count only the embedded
/// image payloads on the original geometry, once across slots and placements.
pub(super) fn check_images(draws: &[Draw], pixels: &mut u64) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for draw in draws {
        if let Some(surface) = &draw.geometry.pbr {
            for image in surface.maps() {
                if seen.insert(image.as_ptr()) {
                    check_png(&format!("embedded PNG in glTF material {}", draw.geometry.material), image, pixels)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn check_png(path: &str, bytes: &[u8], pixels: &mut u64) -> Result<(), String> {
    let invalid = |e: png::DecodingError| format!("{path}: {e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut image = decoder.read_info().map_err(invalid)?;
    let info = image.info();
    let (w, h) = (info.width, info.height);
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || info.animation_control.is_some() {
        return Err(format!("{path}: expected one static PNG no larger than 4096 by 4096"));
    }
    *pixels += u64::from(w * h);
    if *pixels > 32 * 1024 * 1024 {
        return Err("scene PNGs exceed 32 million pixels".into());
    }
    // Validate the entire compressed stream without allocating a frame. Only
    // the renderer needs a full decode, after the player selects the stage.
    while image.next_row().map_err(invalid)?.is_some() {}
    image.finish().map_err(invalid)?;
    Ok(())
}

#[cfg(test)]
mod tests;
