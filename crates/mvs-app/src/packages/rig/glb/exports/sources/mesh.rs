//! Fixed vertex stream order. Only the package's declared material slots
//! can be bound. The source contains no material paths or shader programs.
use super::{Deserialize, MeshInfo, Rig, json, json_bin, name, take};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mesh {
    vertices: usize,
    slots: Vec<String>,
    sections: Vec<[usize; 2]>,
    #[serde(default)]
    uv1: bool,
    #[serde(default)]
    color: bool,
    #[serde(default)]
    eight: bool,
    rig: Option<Rig>,
}

impl Mesh {
    pub(super) fn encode(self, path: &str, data: &[u8]) -> Result<Vec<u8>, String> {
        let n = self.vertices;
        if !(1..=256_000).contains(&n)
            || !(1..=1024).contains(&self.slots.len())
            || self.slots.iter().any(|s| !name(s))
            || !(1..=1024).contains(&self.sections.len())
        {
            return Err("invalid vertex count, slots or sections".into());
        }
        let joints = self.rig.as_ref().map_or(0, |r| r.bones.len());
        let skeleton = self.rig.map(|r| r.encode(path)).transpose()?;
        let slots = self.slots.iter().map(|s| json!({"name":s,"material":null})).collect::<Vec<_>>();
        let mut sections = Vec::new();
        let mut count = 0;
        for [slot, len] in self.sections {
            if slot >= slots.len() || len == 0 || !len.is_multiple_of(3) || len > 1_152_000 - count {
                return Err("invalid triangle section".into());
            }
            sections.push(json!({"slot":slot,"first":count,"count":len,"disabled":false,"castShadow":true}));
            count += len;
        }

        let mut rest = data;
        let mut streams = json!({});
        let mut stream = |key: &str, fmt: &str, stride: usize| {
            let offset = data.len() - rest.len();
            let length = n * stride;
            streams[key] = json!({"format":fmt,"offset":offset,"length":length});
            take(&mut rest, length)
        };
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for (i, p) in stream("position", "f32x3", 12)?.as_chunks::<4>().0.iter().enumerate() {
            let x = f32::from_le_bytes(*p);
            if !(-1e6..=1e6).contains(&x) {
                return Err("invalid vertex position".into());
            }
            lo[i % 3] = lo[i % 3].min(x);
            hi[i % 3] = hi[i % 3].max(x);
        }
        for key in ["tangentX", "tangentZ"] {
            stream(key, "snorm8x4", 4)?;
        }
        for key in ["uv0", "uv1"].into_iter().take(if self.uv1 { 2 } else { 1 }) {
            if stream(key, "f32x2", 8)?
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| !(-65535.0..=65535.0).contains(&f32::from_le_bytes(*p)))
            {
                return Err("invalid texture coordinate".into());
            }
        }
        if self.color {
            stream("color", "unorm8x4", 4)?;
        }
        if joints > 0 {
            let mut sums = vec![0u16; n];
            for i in 0..if self.eight { 2 } else { 1 } {
                if stream(&format!("joints{i}"), "u16x4", 8)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|b| usize::from(u16::from_le_bytes(*b)) >= joints)
                {
                    return Err("mesh joint outside skeleton".into());
                }
                for (sum, weights) in
                    sums.iter_mut().zip(stream(&format!("weights{i}"), "unorm8x4", 4)?.as_chunks::<4>().0)
                {
                    *sum += weights.iter().copied().map(u16::from).sum::<u16>();
                }
            }
            if sums.iter().any(|s| *s != 255) {
                return Err("weights must sum to 255".into());
            }
        } else if self.eight {
            return Err("static mesh cannot have weights".into());
        }
        if rest.len() != 4 * count || rest.as_chunks::<4>().0.iter().any(|p| u32::from_le_bytes(*p) as usize >= n) {
            return Err("invalid mesh indices".into());
        }
        let extent = [0, 1, 2].map(|i| (hi[i] - lo[i]) * 0.5);
        let origin = [0, 1, 2].map(|i| lo[i] + extent[i]);
        let class = if joints == 0 { "StaticMesh" } else { "SkeletalMesh" };
        let index = json!({"format":"u32","offset":data.len()-rest.len(),"length":rest.len(),"count":count});
        let h = json!({"path":path,"class":class,"slots":slots,"skeleton":skeleton,
            "bounds":{"origin":origin,"extent":extent},
            "lods":[{"vertices":n,"streams":streams,"index":index,"sections":sections}]});
        let bytes = json_bin(b"MVM1", h, data.to_vec());
        let info = MeshInfo::read(&bytes, path).map_err(|why| why.to_string())?;
        if info.inv_ref.iter().flatten().any(|x| !x.is_finite()) {
            return Err("non-invertible reference pose".into());
        }
        Ok(bytes)
    }
}
