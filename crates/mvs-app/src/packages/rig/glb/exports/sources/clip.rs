//! Offset-free bone channels with explicit frame tables for sparse keys.
//! The table of runtime byte offsets is built only from checked slices.
use super::{BTreeSet, Deserialize, json, json_bin, name, take};
use serde::Serialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Clip {
    pub(super) skeleton: String,
    frames: usize,
    length: f64,
    rate_scale: f64,
    interpolation: u8,
    root_motion: bool,
    force_root_lock: bool,
    root_lock: u8,
    normalized_root_motion_scale: bool,
    #[serde(default)]
    additive: bool,
    curves: Vec<Curve>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Curve {
    name: String,
    keys: Vec<Key>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Key {
    time: f64,
    value: f64,
    arrive: f64,
    leave: f64,
    interp: u8,
}

impl Clip {
    pub(super) fn encode(self, path: &str, skeleton: &str, joints: usize, mut body: &[u8]) -> Result<Vec<u8>, String> {
        if !(1..=16_384).contains(&self.frames)
            || !(0.000001..=600.).contains(&self.length)
            || !(0.000001..=100.).contains(&self.rate_scale)
            || self.interpolation > 1
            || self.root_lock > 2
            || self.curves.len() > 256
        {
            return Err("invalid clip timing, flags or curve count".into());
        }
        let mut names = BTreeSet::new();
        for curve in &self.curves {
            if !name(&curve.name) || !names.insert(&curve.name) || !(1..=16_384).contains(&curve.keys.len()) {
                return Err("invalid or duplicate curve".into());
            }
            let mut last = -1.;
            for k in &curve.keys {
                if !(0.0..=self.length + 1e-4).contains(&k.time)
                    || k.time <= last
                    || k.interp > 2
                    || [k.value, k.arrive, k.leave].iter().any(|x| x.abs() > 1e6)
                {
                    return Err(format!("invalid key in {}", curve.name));
                }
                last = k.time;
            }
        }
        let mut seen = BTreeSet::new();
        let mut table = Vec::new();
        let mut data = Vec::new();
        while !body.is_empty() {
            let bone = u16::from_le_bytes(take(&mut body, 2)?.try_into().unwrap());
            if usize::from(bone) >= joints || !seen.insert(bone) {
                return Err(format!("invalid or repeated animation bone {bone}"));
            }
            table.extend(i32::from(bone).to_le_bytes());
            for channel in 0..3 {
                let offset = block(&mut body, &mut data, self.frames, channel)?;
                table.extend(offset.to_le_bytes());
            }
        }
        let mut header = json!({"version":2,"path":path,"skeleton":skeleton,
            "frames":self.frames,"numFrames":self.frames,"length":self.length,"rateScale":self.rate_scale,
            "interpolation":self.interpolation,"rootMotion":self.root_motion,"forceRootLock":self.force_root_lock,
            "rootLock":self.root_lock,"normalizedRootMotionScale":self.normalized_root_motion_scale,
            "curves":self.curves,"tracks":{"offset":0,"length":table.len()},
            "data":{"offset":table.len(),"length":data.len()}});
        if self.additive {
            header["additive"] = json!({"type":1});
        }
        table.extend(data);
        Ok(json_bin(b"MVA3", header, table))
    }
}

fn block(body: &mut &[u8], data: &mut Vec<u8>, frames: usize, channel: usize) -> Result<i32, String> {
    let word = u32::from_le_bytes(take(body, 4)?.try_into().unwrap());
    if word.cast_signed() == -1 || (word.cast_signed() == -2 && channel == 2) {
        return Ok(word.cast_signed());
    }
    let count = (word & 0xff_ffff) as usize;
    let format = word >> 28;
    let dim = ((word >> 24) & 7).count_ones() as usize;
    let dim = if format == 1 && dim == 0 { 3 } else { dim };
    if count == 0 || count > frames || dim == 0 {
        return Err("invalid channel dimensions".into());
    }
    let offset = data.len() as i32;
    data.extend(word.to_le_bytes());
    let size = match format {
        1 => 4 * dim * count,
        2 => 2 * dim * count,
        3 if channel != 0 => 8 * dim + 4 * count,
        _ => return Err("unknown key encoding or interval-coded rotation".into()),
    };
    let keys = take(body, size)?;
    if channel == 0 {
        let stride = if format == 1 { 4 } else { 2 };
        for key in keys.chunks_exact(stride * dim) {
            let mut norm = 0.;
            for b in key.chunks_exact(stride) {
                let x = if format == 1 {
                    f32::from_le_bytes(b.try_into().unwrap())
                } else {
                    (f32::from(u16::from_le_bytes(b.try_into().unwrap())) - 32767.) / 32767.
                };
                norm += x * x;
            }
            if !(0.0..=1.01).contains(&norm) {
                return Err("invalid rotation key".into());
            }
        }
    } else if format != 2 {
        let floats = if format == 1 { keys } else { &keys[..8 * dim] };
        if floats.as_chunks::<4>().0.iter().any(|p| !(-1e6..=1e6).contains(&f32::from_le_bytes(*p))) {
            return Err("invalid vector key".into());
        }
    }
    data.extend(keys);
    data.resize(data.len().next_multiple_of(4), 0);
    if word & (1 << 27) != 0 {
        let width = if frames <= 255 { 1 } else { 2 };
        let indices = take(body, width * count)?;
        let mut prev = None;
        for b in indices.chunks_exact(width) {
            let i = if width == 1 { usize::from(b[0]) } else { usize::from(u16::from_le_bytes([b[0], b[1]])) };
            if i >= frames || prev.is_some_and(|p| p >= i) {
                return Err("unsorted or invalid frame index".into());
            }
            prev = Some(i);
        }
        data.extend(indices);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    Ok(offset)
}
