//! The embedded-buffer subset used for fighter skins. Ignore no external
//! source of bytes: every accepted accessor is bounded by its view and BIN.
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Document {
    pub asset: Asset,
    pub buffers: Vec<Buffer>,
    pub buffer_views: Vec<View>,
    pub accessors: Vec<Accessor>,
    pub meshes: Vec<Mesh>,
    #[serde(default)]
    pub skins: Vec<Skin>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub animations: Vec<Animation>,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub textures: Vec<Texture>,
    #[serde(default, deserialize_with = "super::library::bounded::<_, _, 1024>")]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub extras: Value,
    #[serde(default)]
    pub extensions_required: Vec<String>,
}
#[derive(Deserialize)]
pub(super) struct Asset {
    version: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Buffer {
    byte_length: usize,
    uri: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Accessor {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: u16,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    normalized: bool,
    sparse: Option<Value>,
}
#[derive(Deserialize)]
pub(super) struct Mesh {
    pub primitives: Vec<Primitive>,
}
#[derive(Deserialize)]
pub(super) struct Primitive {
    pub attributes: BTreeMap<String, usize>,
    pub indices: usize,
    pub mode: Option<u8>,
    pub material: Option<usize>,
    targets: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    pub extras: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind_matrices: Option<usize>,
}
#[derive(Deserialize)]
pub(super) struct Node {
    pub name: Option<String>,
    pub translation: Option<[f32; 3]>,
    pub rotation: Option<[f32; 4]>,
    pub scale: Option<[f32; 3]>,
    #[serde(default)]
    pub children: Vec<usize>,
    pub matrix: Option<Value>,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
}
#[derive(Deserialize)]
pub(super) struct Animation {
    pub name: String,
    pub channels: Vec<Channel>,
    pub samplers: Vec<Sampler>,
    #[serde(default)]
    pub extras: Value,
}
#[derive(Deserialize)]
pub(super) struct Channel {
    pub sampler: usize,
    pub target: Target,
}
#[derive(Deserialize)]
pub(super) struct Target {
    pub node: usize,
    pub path: String,
}
#[derive(Deserialize)]
pub(super) struct Sampler {
    pub input: usize,
    pub output: usize,
    pub interpolation: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Image {
    pub mime_type: String,
    pub buffer_view: usize,
    pub uri: Option<String>,
}
#[derive(Deserialize)]
pub(super) struct Texture {
    pub source: usize,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Material {
    pub name: Option<String>,
    #[serde(default)]
    pub pbr_metallic_roughness: Pbr,
    pub normal_texture: Option<NormalMap>,
    pub emissive_texture: Option<TextureIndex>,
    pub emissive_factor: Option<[f32; 3]>,
    pub extras: Option<MaterialExtras>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MaterialExtras {
    pub mvs_material: Option<super::material::Controls>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pbr {
    pub base_color_texture: Option<TextureIndex>,
    pub base_color_factor: Option<[f32; 4]>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TextureIndex {
    pub index: usize,
    #[serde(default)]
    pub tex_coord: usize,
}
#[derive(Deserialize)]
pub(super) struct NormalMap {
    #[serde(flatten)]
    pub texture: TextureIndex,
    pub scale: Option<f32>,
}

pub(super) struct Input<'a> {
    pub doc: Document,
    bin: &'a [u8],
}

fn word(buf: &[u8]) -> Result<usize, String> {
    Ok(u32::from_le_bytes(buf.get(..4).ok_or("short GLB header")?.try_into().unwrap()) as usize)
}

impl<'a> Input<'a> {
    fn embedded(raw: &'a [u8], max_json_mib: usize) -> Result<Self, String> {
        if raw.len() < 28
            || &raw[..4] != b"glTF"
            || word(&raw[4..])? != 2
            || word(&raw[8..])? != raw.len()
            || &raw[16..20] != b"JSON"
        {
            return Err("expected a binary glTF 2.0 file".into());
        }
        let n = word(&raw[12..])?;
        if n > max_json_mib << 20 {
            return Err(format!("GLB JSON exceeds {max_json_mib} MiB"));
        }
        if !n.is_multiple_of(4)
            || raw.len() < 28 + n
            || &raw[24 + n..28 + n] != b"BIN\0"
            || word(&raw[20 + n..])? != raw.len() - 28 - n
        {
            return Err("invalid GLB chunks".into());
        }
        let doc: Document = serde_json::from_slice(&raw[20..20 + n]).map_err(|e| e.to_string())?;
        let bin = &raw[28 + n..];
        if doc.asset.version != "2.0"
            || !doc.extensions_required.is_empty()
            || doc.buffers.len() != 1
            || doc.buffers[0].uri.is_some()
            || doc.buffers[0].byte_length > bin.len()
            || bin.len() - doc.buffers[0].byte_length > 3
        {
            return Err("expected one embedded glTF 2.0 buffer without required extensions".into());
        }
        Ok(Self { bin: &bin[..doc.buffers[0].byte_length], doc })
    }

    pub fn parse(raw: &'a [u8]) -> Result<Self, String> {
        Self::model(raw, 16)
    }

    pub(super) fn model(raw: &'a [u8], max_json_mib: usize) -> Result<Self, String> {
        let src = Self::embedded(raw, max_json_mib)?;
        let doc = &src.doc;
        if doc.meshes.len() != 1
            || doc.skins.len() != 1
            || !(1..=1024).contains(&doc.skins[0].joints.len())
            || !(1..=1024).contains(&doc.meshes[0].primitives.len())
            || doc.animations.len() > 512
            || doc.nodes.len() > 4096
            || doc.images.len() > 1024
        {
            return Err("expected one mesh, one skin, 1..1024 joints and sections, 1..512 clips".into());
        }
        if doc.images.iter().any(|img| img.uri.is_some() || img.mime_type != "image/png") {
            return Err("use only embedded PNG images".into());
        }
        Ok(src)
    }

    /// A prop has its transforms baked. Its material slots are supplied by the actor draw,
    /// so the prop GLB only contributes geometry and section names.
    pub fn prop(raw: &'a [u8]) -> Result<Self, String> {
        let src = Self::embedded(raw, 2)?;
        let doc = &src.doc;
        if doc.meshes.len() != 1
            || !(1..=64).contains(&doc.meshes[0].primitives.len())
            || !doc.skins.is_empty()
            || !doc.animations.is_empty()
            || !doc.images.is_empty()
            || !doc.textures.is_empty()
        {
            return Err("a prop needs one static mesh, 1..64 sections and no animations or textures".into());
        }
        let [node] = doc.nodes.as_slice() else { return Err("a prop needs one mesh node".into()) };
        if node.mesh != Some(0)
            || node.skin.is_some()
            || !node.children.is_empty()
            || node.matrix.is_some()
            || node.translation.unwrap_or_default() != [0.; 3]
            || node.scale.unwrap_or([1.; 3]) != [1.; 3]
            || node.rotation.unwrap_or([0., 0., 0., 1.]) != [0., 0., 0., 1.]
        {
            return Err("apply the prop node's transforms before export".into());
        }
        for p in &doc.meshes[0].primitives {
            if p.targets.is_some()
                || p.attributes.keys().any(|k| !matches!(k.as_str(), "POSITION" | "NORMAL" | "TANGENT" | "TEXCOORD_0"))
                || doc.accessors.get(p.indices).is_none_or(|a| a.normalized)
            {
                return Err("a prop needs plain indexed geometry without skinning or morph targets".into());
            }
        }
        Ok(src)
    }

    pub fn view(&self, id: usize) -> Result<&'a [u8], String> {
        let v = self.doc.buffer_views.get(id).filter(|v| v.buffer == 0).ok_or("invalid buffer view")?;
        self.bin
            .get(v.byte_offset..)
            .and_then(|b| b.get(..v.byte_length))
            .ok_or_else(|| "view exceeds GLB buffer".into())
    }

    pub fn data(&self, id: usize, kind: &str, max: usize) -> Result<Data<'a>, String> {
        let a = self
            .doc
            .accessors
            .get(id)
            .filter(|a| a.kind == kind && a.sparse.is_none() && (1..=max).contains(&a.count))
            .ok_or_else(|| format!("accessor {id}: expected 1..{max} dense {kind} entries"))?;
        let bytes = self.view(a.buffer_view)?.get(a.byte_offset..).ok_or("bad accessor offset")?;
        let width = match a.component_type {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            _ => return Err("unsupported component type".into()),
        };
        let size = width
            * match kind {
                "SCALAR" => 1,
                "VEC2" => 2,
                "VEC3" => 3,
                "VEC4" => 4,
                "MAT4" => 16,
                _ => unreachable!(),
            };
        let stride = self.doc.buffer_views[a.buffer_view].byte_stride.unwrap_or(size);
        if stride < size || stride > 252 || !stride.is_multiple_of(width) || (a.count - 1) * stride + size > bytes.len()
        {
            return Err(format!("accessor {id} exceeds buffer view or has invalid stride"));
        }
        Ok(Data { bytes, component: a.component_type, stride, width, count: a.count, normalized: a.normalized })
    }
}
#[derive(Clone, Copy)]
pub(super) struct Data<'a> {
    bytes: &'a [u8],
    component: u16,
    stride: usize,
    width: usize,
    pub count: usize,
    normalized: bool,
}
impl Data<'_> {
    pub fn unsigned(self, i: usize, k: usize) -> Result<u32, String> {
        let b = &self.bytes[i * self.stride + k * self.width..];
        match self.component {
            5121 => Ok(u32::from(b[0])),
            5123 => Ok(u32::from(u16::from_le_bytes(b[..2].try_into().unwrap()))),
            5125 => Ok(u32::from_le_bytes(b[..4].try_into().unwrap())),
            _ => Err("expected unsigned integer".into()),
        }
    }
    pub fn float(self, i: usize, k: usize) -> Result<f32, String> {
        if self.normalized && matches!(self.component, 5121 | 5123) {
            return Ok(self.unsigned(i, k)? as f32 / if self.component == 5121 { 255. } else { 65535. });
        }
        if self.component != 5126 || self.normalized {
            return Err("expected f32".into());
        }
        let at = i * self.stride + k * 4;
        let x = f32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap());
        if !x.is_finite() || x.abs() > 1e7 {
            return Err("invalid float in GLB".into());
        }
        Ok(x)
    }
    pub fn xyz(self, i: usize, factor: f32) -> Result<[f32; 3], String> {
        Ok([self.float(i, 0)? * factor, self.float(i, 2)? * factor, self.float(i, 1)? * factor])
    }
}
