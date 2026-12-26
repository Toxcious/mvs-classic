//! Piecewise linear flight in actor ticks. Class data holds the keys,
//! so rollback only needs the existing age, velocity and collision state.
use mvs_data::{Props, Value};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    age: u16,
    speed_percent: u16,
    size_percent: u16,
}

pub(super) fn install(vars: &mut Props, keys: &[Key], size: u16, frames: u16) -> Result<(), String> {
    if !(1..=32).contains(&keys.len()) || !(1..=1000).contains(&size) {
        return Err("motion.curve needs 1..32 keys and initial size_percent in 1..1000".into());
    }
    let mut previous = 0;
    let mut points = vec![0., 100., f32::from(size)];
    for (i, key) in keys.iter().enumerate() {
        if key.age <= previous || key.age >= frames {
            return Err(format!("motion.curve[{i}].age must increase after {previous} and precede {frames}"));
        }
        if !(1..=1000).contains(&key.speed_percent) || !(1..=1000).contains(&key.size_percent) {
            return Err(format!("motion.curve[{i}] needs speed_percent and size_percent in 1..1000"));
        }
        previous = key.age;
        points.extend([f32::from(key.age), f32::from(key.speed_percent), f32::from(key.size_percent)]);
    }
    vars.insert("@flight".into(), Value::F32s(points));
    Ok(())
}

// The first movement step has age zero. Positive speeds keep the previous
// sample invertible. Updating just the ratio preserves outside speed changes.
pub(super) fn sample(vars: &Props, age: f32) -> Option<(f32, f32)> {
    let Value::F32s(points) = vars.get("@flight")? else { return None };
    if age <= 0. {
        return None;
    }
    let [mut start, mut speed, mut size] = [points[0], points[1], points[2]];
    for p in points[3..].as_chunks::<3>().0 {
        if age <= p[0] {
            let at = |t: f32, from: f32, to: f32| {
                if t == p[0] { to } else { from + (to - from) * ((t - start) / (p[0] - start)) }
            };
            let change = at(age, speed, p[1]) / at(age - 1., speed, p[1]);
            return Some((change, at(age, size, p[2]) / 100.));
        }
        [start, speed, size] = [p[0], p[1], p[2]];
    }
    None
}
