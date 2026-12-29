//! A stage's optional menu framing. The still pose never drifts. None of these
//! settings enter the playing camera or collision.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub origin: [f64; 3],
    pub fov: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Adjustment {
    pub aspect: f64,
    pub width: f64,
    pub offset: [f64; 3],
    #[serde(default)]
    pub fov: f64,
    /// Centre the lens horizontally as the panel reaches the end of this range.
    #[serde(default)]
    pub center: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Drift {
    pub distance: [f64; 3],
    pub seconds: [f64; 3],
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub live: Pose,
    #[serde(default)]
    pub still: Option<Pose>,
    #[serde(default)]
    pub narrow: Option<Adjustment>,
    #[serde(default)]
    pub wide: Option<Adjustment>,
    #[serde(default)]
    pub drift: Option<Drift>,
    #[serde(default)]
    pub border: bool,
}

fn vector(v: [f64; 3]) -> bool {
    v.into_iter().all(|a| a.abs() <= 1_000_000.)
}

impl Preview {
    pub fn check(&self) -> Result<(), String> {
        let valid = |pose: Pose| vector(pose.origin) && pose.origin[0] > 0. && (1.0..=165.).contains(&pose.fov);
        if !valid(self.live) || self.still.is_some_and(|p| !valid(p)) {
            return Err("scene.camera: invalid origin or field of view".into());
        }
        let mut nearest = self.live.origin[0];
        if let (Some(n), Some(w)) = (self.narrow, self.wide)
            && n.aspect > w.aspect
        {
            return Err("scene.camera: narrow and wide ranges overlap".into());
        }
        for adj in [self.narrow, self.wide].into_iter().flatten() {
            if !(0.1..=10.).contains(&adj.aspect)
                || !(0.001..=10.).contains(&adj.width)
                || !vector(adj.offset)
                || !(1.0..=165.).contains(&(self.live.fov + adj.fov))
            {
                return Err("scene.camera: invalid aspect adjustment".into());
            }
            nearest = nearest.min(self.live.origin[0] + adj.offset[0]);
        }
        if let Some(wave) = self.drift {
            if !vector(wave.distance) || !wave.seconds.iter().all(|x| (0.1..=3600.).contains(x)) {
                return Err("scene.camera.drift: invalid distance or period".into());
            }
            nearest -= wave.distance[0].abs();
        }
        if nearest <= 0. {
            return Err("scene.camera: the preview crosses the stage plane".into());
        }
        Ok(())
    }

    pub fn pose(&self, aspect: f64, time: f64, still: bool) -> Pose {
        if still {
            return self.still.unwrap_or(self.live);
        }
        let mut pose = self.live;
        let mut pan = 1.;
        for (range, sign) in [(self.narrow, -1.), (self.wide, 1.)] {
            if let Some(r) = range {
                let t = (sign * (aspect - r.aspect) / r.width).clamp(0., 1.);
                for (p, delta) in pose.origin.iter_mut().zip(r.offset) {
                    *p += t * delta;
                }
                pose.fov += t * r.fov;
                if r.center {
                    pan *= 1. - t;
                }
            }
        }
        if let Some(d) = self.drift {
            let phase = time * std::f64::consts::TAU;
            for (i, p) in pose.origin.iter_mut().enumerate() {
                *p += d.distance[i] * (phase / d.seconds[i]).sin();
            }
        }
        pose.origin[1] *= pan;
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_cannot_drift_through_the_stage_on_a_narrow_panel() {
        let mut camera: Preview = serde_json::from_value(serde_json::json!({
            "live": {"origin":[100.,0.,0.], "fov":60.},
            "narrow":{"aspect":1.5,"width":0.5,"offset":[-80.,0.,0.]},
            "drift":{"distance":[25.,0.,0.],"seconds":[5.,5.,5.]}
        }))
        .unwrap();
        assert!(camera.check().is_err());
        camera.drift.as_mut().unwrap().distance[0] = 15.;
        camera.check().unwrap();
        assert_eq!(camera.pose(1., 3.75, true), camera.live);
        assert!((camera.pose(1., 3.75, false).origin[0] - 5.).abs() < 1e-8);
    }
}
