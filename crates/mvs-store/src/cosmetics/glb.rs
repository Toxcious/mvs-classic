//! Outputs of the app's checked GLB conversion. The converter owns layout and geometry validation.
//! Check that the generated headers and links belong to this package before publishing the entries.

use super::{Arc, Asset, Cosmetics, Result, Serialize, Store, invalid, valid_name};
use serde_json::Value;

fn header(data: &[u8], magic: &[u8; 4]) -> Result<Value> {
    let bad = || invalid("invalid converted GLB header");
    let body = data.strip_prefix(magic).ok_or_else(bad)?;
    let n = u32::from_le_bytes(body.get(..4).ok_or_else(bad)?.try_into().unwrap()) as usize;
    if n > 4 << 20 || data.len() < (8 + n).next_multiple_of(16) {
        return Err(bad());
    }
    serde_json::from_slice(&body[4..4 + n]).map_err(|_| bad())
}

impl Cosmetics {
    /// Compute one canonical MVTX header and the end offset of the pixel payload.
    /// Even the longest chain (4096 down to 1) is under 90 MiB at four bytes per pixel.
    fn texture_header(format: u8, srgb: bool, w: u16, h: u16, levels: u8) -> Option<(Vec<u8>, usize)> {
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || levels == 0 || levels > w.max(h).ilog2() as u8 + 1 {
            return None;
        }
        let (block, stride) = match format {
            0..=5 if w.is_multiple_of(4) && h.is_multiple_of(4) => (4, if matches!(format, 0 | 3) { 8 } else { 16 }),
            6 => (1, 1),
            7 => (1, 4),
            _ => return None,
        };
        let mut offset = 18 + 12 * u32::from(levels);
        let mut bytes = Vec::with_capacity(offset as usize);
        bytes.extend(b"MVTX");
        bytes.extend([1, 0, format, u8::from(srgb)]);
        bytes.extend(w.to_le_bytes());
        bytes.extend(h.to_le_bytes());
        bytes.extend([1, 0, levels, 0, 0, 0]);
        for level in 0..levels {
            let width = (w >> level).max(1);
            let height = (h >> level).max(1);
            // Lower levels still occupy whole BC blocks, including the 1x1 tail.
            let size = u32::from(width.div_ceil(block)) * u32::from(height.div_ceil(block)) * stride;
            bytes.extend(width.to_le_bytes());
            bytes.extend(height.to_le_bytes());
            bytes.extend(offset.to_le_bytes());
            bytes.extend(size.to_le_bytes());
            offset += size;
        }
        Some((bytes, offset as usize))
    }

    /// Build a tightly packed 2D texture from one or more complete mip levels, largest first.
    pub fn texture_2d(format: u8, srgb: bool, w: u16, h: u16, levels: u8, data: &[u8]) -> Option<Vec<u8>> {
        let (mut bytes, end) = Self::texture_header(format, srgb, w, h, levels)?;
        if data.len() != end - bytes.len() {
            return None;
        }
        bytes.extend(data);
        Some(bytes)
    }

    /// The reference skeleton shared by a library's clips and skinned mesh.
    pub fn glb_skeleton(&mut self, store: &Store, local: &str, skeleton: &impl Serialize) -> Result<String> {
        let value = serde_json::to_value(skeleton).map_err(|e| invalid(e.to_string()))?;
        if value["path"] != self.generated_path(local)? {
            return Err(invalid("wrong generated skeleton path"));
        }
        let data = serde_json::to_vec(&value).map_err(|e| invalid(e.to_string()))?;
        self.add(store.kind("skeleton")?.as_ref(), local, Asset::Generated(Arc::new(data)))
    }

    fn own_skeleton(&self, path: &Value) -> bool {
        path.as_str().and_then(|s| s.strip_prefix(&self.prefix)).is_some_and(valid_name)
    }

    /// A converted skinned GLB mesh or static prop. Never pass a file from the package directly.
    pub fn glb_mesh(&mut self, store: &Store, local: &str, data: Arc<Vec<u8>>) -> Result<String> {
        let h = header(&data, b"MVM1")?;
        let valid = match h["class"].as_str() {
            Some("SkeletalMesh") => self.own_skeleton(&h["skeleton"]["path"]),
            Some("StaticMesh") => h.get("skeleton").is_some_and(Value::is_null),
            _ => false,
        };
        if h["path"] != self.generated_path(local)? || !valid {
            return Err(invalid("wrong generated mesh or skeleton path"));
        }
        self.add(store.kind("mesh")?.as_ref(), local, Asset::Generated(data))
    }

    /// One converted clip. Its internal skeleton link is what the animation reader will follow.
    pub fn glb_clip(&mut self, store: &Store, local: &str, data: Arc<Vec<u8>>) -> Result<String> {
        let h = header(&data, b"MVA3")?;
        if h["path"] != self.generated_path(local)? || !self.own_skeleton(&h["skeleton"]) {
            return Err(invalid("wrong generated clip or skeleton path"));
        }
        self.add(store.kind("animation")?.as_ref(), local, Asset::Generated(data))
    }

    /// Validate the complete chain of app-converted 2D pixels or BC blocks.
    /// No dimensions, pitches or offsets from a package are trusted.
    pub fn glb_texture(&mut self, store: &Store, local: &str, data: Arc<Vec<u8>>) -> Result<String> {
        let bad = || invalid("invalid converted texture");
        let h = data.get(..18).ok_or_else(bad)?;
        let w = u16::from_le_bytes([h[8], h[9]]);
        let height = u16::from_le_bytes([h[10], h[11]]);
        let (header, end) = Self::texture_header(h[6], h[7] == 1, w, height, h[14]).ok_or_else(bad)?;
        if data.len() != end || !data.starts_with(&header) {
            return Err(bad());
        }
        self.add(store.kind("texture")?.as_ref(), local, Asset::Generated(data))
    }
}
