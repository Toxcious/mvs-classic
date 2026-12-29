//! A selected glTF clip drives local node transforms. Each channel has its own timeline.
use super::{Input, input};
use crate::scene::{positive, valid};
use mvs_math::f32::crt::{acosf, sinf};

const VALUES: usize = 262_144;
type Value = [f32; 4];

#[derive(Default, Debug)]
pub(super) struct Channels {
    pub translation: Option<Track>,
    pub rotation: Option<Track>,
    pub scale: Option<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Interpolation {
    Linear,
    Step,
    Cubic,
}

#[derive(Debug)]
pub(super) struct Track {
    interpolation: Interpolation,
    rotation: bool,
    times: Vec<f32>,
    values: Vec<Value>,
}

fn dot(a: Value, b: Value) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

pub(super) fn unit(q: Value) -> bool {
    (dot(q, q) - 1.).abs() <= 0.001
}

fn slerp(a: Value, b: Value, u: f32) -> Value {
    let cosine = dot(a, b);
    let b = if cosine < 0. { b.map(|x| -x) } else { b };
    let (left, right) = if cosine.abs() > 0.9995 {
        (1. - u, u)
    } else {
        let angle = acosf(cosine.abs());
        let inv = 1. / sinf(angle);
        (sinf((1. - u) * angle) * inv, sinf(u * angle) * inv)
    };
    std::array::from_fn(|i| a[i] * left + b[i] * right)
}

impl Track {
    fn key(&self, n: usize) -> Value {
        self.values[if self.interpolation == Interpolation::Cubic { n * 3 + 1 } else { n }]
    }

    pub(super) fn sample(&self, t: f32) -> Value {
        let next = self.times.partition_point(|&time| time <= t);
        if next == 0 {
            return self.key(0);
        }
        let start = next - 1;
        let a = self.key(start);
        if next == self.times.len() || self.interpolation == Interpolation::Step {
            return a;
        }
        let b = self.key(next);
        let dt = self.times[next] - self.times[start];
        let u = (t - self.times[start]) / dt;
        let v = if self.interpolation == Interpolation::Cubic {
            // glTF stores [incoming tangent, value, outgoing tangent] at each key.
            // Tangents are derivatives per second, so scale them by this interval.
            let h = u * u * (3. - 2. * u);
            let out = dt * u * (1. - u) * (1. - u);
            let incoming = dt * u * u * (u - 1.);
            std::array::from_fn(|k| {
                a[k] * (1. - h) + b[k] * h + self.values[start * 3 + 2][k] * out + self.values[next * 3][k] * incoming
            })
        } else if self.rotation {
            slerp(a, b, u)
        } else {
            std::array::from_fn(|k| a[k] + (b[k] - a[k]) * u)
        };
        if !self.rotation {
            return v;
        }
        let length = dot(v, v).sqrt();
        if length > 1e-8 && length.is_finite() { v.map(|x| x / length) } else { a }
    }

    pub(super) fn xyz(&self, t: f32) -> [f32; 3] {
        let [x, y, z, _] = self.sample(t);
        [x, y, z]
    }

    fn read(
        src: &Input<'_>,
        sampler: &input::Sampler,
        path: &str,
        remaining: &mut usize,
        bytes: &mut usize,
    ) -> Result<Self, String> {
        let interpolation = match sampler.interpolation.as_deref().unwrap_or("LINEAR") {
            "LINEAR" => Interpolation::Linear,
            "STEP" => Interpolation::Step,
            "CUBICSPLINE" => Interpolation::Cubic,
            mode => return Err(format!("unsupported animation interpolation {mode}")),
        };
        let rotation = path == "rotation";
        let time = src.data(sampler.input, "SCALAR", *remaining)?;
        let value = src.data(sampler.output, if rotation { "VEC4" } else { "VEC3" }, *remaining)?;
        let width = if interpolation == Interpolation::Cubic { 3 } else { 1 };
        if value.count != time.count * width || time.component != 5126 || value.component != 5126 {
            return Err(format!("expected float animation keys and {width} {path} values per key"));
        }
        // Charge every use, even if a channel refers to the same accessor many times.
        *remaining -= value.count;
        *bytes = bytes
            .checked_sub(time.count * size_of::<f32>() + value.count * size_of::<Value>())
            .ok_or("scene GLB animation data exceeds 64 MiB")?;
        let mut times = Vec::with_capacity(time.count);
        for i in 0..time.count {
            let t = time.float(i, 0)?;
            if t < 0. || times.last().is_some_and(|&prev| t <= prev) {
                return Err("animation times must be nonnegative and strictly increasing".into());
            }
            times.push(t);
        }
        let mut values = Vec::with_capacity(value.count);
        for i in 0..value.count {
            let v = [
                value.float(i, 0)?,
                value.float(i, 1)?,
                value.float(i, 2)?,
                if rotation { value.float(i, 3)? } else { 0. },
            ];
            if width == 1 || i % 3 == 1 {
                let [x, y, z, _] = v;
                let bad = match path {
                    "rotation" => !unit(v),
                    "scale" => ![x, y, z].into_iter().all(positive),
                    _ => !valid([x * 100., y * 100., z * 100.]),
                };
                if bad {
                    return Err(format!("invalid {path} animation key"));
                }
            }
            values.push(v);
        }
        Ok(Self { interpolation, rotation, times, values })
    }
}

pub(super) fn select(src: &Input<'_>, name: Option<&str>) -> Result<Option<usize>, String> {
    let clips = &src.doc.animations;
    let Some(name) = name else {
        return Ok((!clips.is_empty()).then_some(0));
    };
    let mut matches = clips.iter().enumerate().filter(|(_, clip)| clip.name == name);
    let (index, _) = matches.next().ok_or_else(|| format!("missing glTF animation {name:?}"))?;
    if name.is_empty() || matches.next().is_some() {
        return Err("select a uniquely named glTF animation".into());
    }
    Ok(Some(index))
}

pub(super) fn read(src: &Input<'_>, index: Option<usize>, bytes: &mut usize) -> Result<(Vec<Channels>, f32), String> {
    let doc = &src.doc;
    let mut tracks: Vec<_> = (0..doc.nodes.len()).map(|_| Channels::default()).collect();
    let Some(index) = index else {
        return Ok((tracks, 0.));
    };
    let clip = &doc.animations[index];
    if clip.channels.is_empty() || clip.channels.len() > doc.nodes.len() * 3 {
        return Err("expected 1..3 animation channels per animated node".into());
    }
    let mut duration = 0f32;
    let mut remaining = VALUES;
    for channel in &clip.channels {
        let target = &channel.target;
        let node = tracks.get_mut(target.node).ok_or("invalid animation target node")?;
        if doc.nodes[target.node].matrix.is_some() {
            return Err("animated nodes must use translation, rotation and scale, not a matrix".into());
        }
        let slot = match target.path.as_str() {
            "translation" => &mut node.translation,
            "rotation" => &mut node.rotation,
            "scale" => &mut node.scale,
            _ => return Err("export translation, rotation or scale animation without morph targets".into()),
        };
        if slot.is_some() {
            return Err("duplicate animation channel for a node property".into());
        }
        let sampler = clip.samplers.get(channel.sampler).ok_or("missing animation sampler")?;
        let track = Track::read(src, sampler, &target.path, &mut remaining, bytes)?;
        duration = duration.max(*track.times.last().unwrap());
        *slot = Some(track);
    }
    Ok((tracks, duration))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quaternion_linear_follows_shortest_arc_and_cubic_uses_seconds() {
        let mut track = Track {
            interpolation: Interpolation::Linear,
            rotation: true,
            times: vec![1., 5.],
            values: vec![[0., 0., 0., 1.], [0., 0., 0., -1.]],
        };
        assert_eq!(track.sample(3.), [0., 0., 0., 1.]);
        track.values[1] = [0., 0., 1., 0.];
        assert!((track.sample(2.)[2] - 0.38268343).abs() < 0.00001);
        track.rotation = false;
        track.interpolation = Interpolation::Cubic;
        track.values = vec![[0.; 4]; 6];
        track.values[2] = [2., 0., 0., 0.];
        assert_eq!(track.xyz(3.), [1., 0., 0.]);
        assert_eq!(track.xyz(0.), [0.; 3]);
        assert_eq!(track.xyz(6.), [0.; 3]);
    }
}
