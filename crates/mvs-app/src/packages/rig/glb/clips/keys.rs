//! Float96 track keys in bone-local UE space. Optional additive keys undo
//! the GLB rest pose using the inverse of the player's accumulate_held_delta.
use super::{Data, rotation};
use mvs_view::math::qmul;

pub(super) struct Rest {
    pub q: [f32; 4],
    pub t: [f32; 3],
    pub s: [f32; 3],
}

impl Rest {
    pub(super) fn key(&self, k: usize, data: Option<Data<'_>>, j: usize, additive: bool) -> Result<[f32; 3], String> {
        let Some(v) = data else {
            // Missing scale has its own no-stream marker. Missing rotation
            // and translation use the rest value or the identity delta.
            let [x, y, z, _] = self.q;
            return Ok(if additive {
                [0.; 3]
            } else if k == 0 {
                [x, y, z]
            } else {
                self.t
            });
        };
        if k == 0 {
            let q = rotation([v.float(j, 0)?, v.float(j, 1)?, v.float(j, 2)?, v.float(j, 3)?])?;
            if !additive {
                return Ok([q[0], q[1], q[2]]);
            }
            // delta * rest = key. Float96 reconstructs a non-negative w.
            let [x, y, z, w] = self.q.map(f64::from);
            let d = qmul(q.map(f64::from), [-x, -y, -z, w]);
            let factor = d[3].signum() / d.iter().map(|x| x * x).sum::<f64>().sqrt();
            return Ok(std::array::from_fn(|i| (d[i] * factor) as f32));
        }
        let mut key = v.xyz(j, if k == 1 { 100. } else { 1. })?;
        let limit = if k == 1 { 1e6 } else { 1000. };
        for (i, x) in key.iter_mut().enumerate() {
            if x.abs() > limit {
                return Err("animation transform exceeds limits".into());
            }
            if additive {
                *x = if k == 1 { *x - self.t[i] } else { *x / self.s[i] - 1. };
                if x.abs() > limit {
                    return Err("additive transform exceeds limits".into());
                }
            }
        }
        Ok(key)
    }
}
