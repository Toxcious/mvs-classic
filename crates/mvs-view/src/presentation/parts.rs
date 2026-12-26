//! Per-clip visibility for skin parts and an optional prop following the
//! released fighter. Only the holder's own pose is modified.
use super::{Presentation, invalid, valid_name};
use crate::{
    Result,
    anim::{Clips, Pose},
    chars::{PoseHook, PreviewOf, PreviewStep},
    curves::{CURVE_EPS, clip_curve},
    math::{self, Mat4},
    pose::Rec,
    view::{CharView, PoseCx, PoseRules},
};
use mvs_sim::{World, fighter::FighterId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PartCurve {
    part: String,
    curve: String,
    #[serde(default = "threshold")]
    threshold: f64,
    #[serde(default)]
    strict: bool,
    #[serde(default)]
    keep_missing: bool,
}

fn threshold() -> f64 {
    0.5
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CarriedPart {
    part: String,
    root: String,
    socket: String,
}

#[derive(Debug)]
struct Follow {
    part: usize,
    root: usize,
    socket: usize,
}

#[derive(Debug)]
struct Parts {
    curves: Vec<(usize, PartCurve)>,
    follow: Option<Follow>,
    target: Option<[f64; 3]>,
}

fn has_root(parents: &[i32], root: usize, socket: usize) -> bool {
    if root >= socket || socket >= parents.len() || parents[root] < 0 {
        return false;
    }
    let mut bone = socket;
    while bone > root {
        let Ok(next) = usize::try_from(parents[bone]) else { return false };
        if next >= bone {
            return false;
        }
        bone = next;
    }
    bone == root
}

impl Presentation {
    pub(super) fn check_parts(&self) -> std::result::Result<(), String> {
        if self.part_curves.len() > 64 {
            return Err("view.part_curves exceeds 64".into());
        }
        for (i, c) in self.part_curves.iter().enumerate() {
            if !valid_name(&c.part)
                || !valid_name(&c.curve)
                || !(-65535.0..=65535.).contains(&c.threshold)
                || self.part_curves[..i].iter().any(|other| other.part == c.part)
            {
                return Err(format!("view.part_curves[{i}] invalid or duplicate part, curve or threshold"));
            }
        }
        if let Some(p) = &self.carried_part
            && (!valid_name(&p.part) || !valid_name(&p.root) || !valid_name(&p.socket) || p.root == p.socket)
        {
            return Err("view.carried_part needs a part and two distinct bones".into());
        }
        Ok(())
    }

    pub(super) fn bind_parts(&self, r: &mut Rec) -> Result<()> {
        if self.part_curves.is_empty() && self.carried_part.is_none() {
            return Ok(());
        }
        let part = |name: &str| {
            r.skin
                .parts
                .iter()
                .position(|p| p.key == name)
                .ok_or_else(|| invalid(format!("{} missing part {name}", r.skin.name)))
        };
        let mut curves = Vec::new();
        for c in &self.part_curves {
            curves.push((part(&c.part)?, c.clone()));
        }
        let follow = if let Some(p) = &self.carried_part {
            let bone =
                |name: &str| r.view.rig.index(name).ok_or_else(|| invalid(format!("carried_part missing bone {name}")));
            let root = bone(&p.root)?;
            let socket = bone(&p.socket)?;
            if !has_root(&r.view.parents, root, socket) {
                return Err(invalid("carried_part requires a non-root prop bone and a socket beneath it".into()));
            }
            Some(Follow { part: part(&p.part)?, root, socket })
        } else {
            None
        };
        let hook = Parts { curves, follow, target: None };
        hook.show(&mut r.view, None);
        r.pose = Some(Box::new(hook));
        Ok(())
    }
}

impl PartCurve {
    fn visible(&self, value: Option<f64>) -> Option<bool> {
        if self.keep_missing && value.is_none() {
            return None;
        }
        let v = value.unwrap_or_default();
        Some(if self.strict { v > self.threshold } else { v >= self.threshold })
    }
}

impl Parts {
    fn show(&self, view: &mut CharView, frame: Option<(&Clips, &str, f64)>) {
        let clip = frame.and_then(|(clips, key, t)| Some((clips, clips.get(key)?, t + CURVE_EPS)));
        for (part, c) in &self.curves {
            let v = clip.and_then(|(clips, i, t)| clip_curve(clips, i, &c.curve, t));
            if let Some(on) = c.visible(v) {
                view.set_part_visible(*part, on);
            }
        }
        if let Some(p) = &self.follow
            && self.target.is_some()
        {
            view.set_part_visible(p.part, true);
        }
    }
}

impl PoseHook for Parts {
    fn set(&mut self, w: &World, f: FighterId, view: &mut CharView, clips: &Clips) {
        self.target = self.follow.as_ref().and_then(|_| mvs_sim::package::thrown(w, f)).map(|v| {
            let b = &w.fighter(v).body;
            let position = [0., f64::from(b.y) / 100., -f64::from(b.x) / 100.];
            point(&math::invert(&view.model_world()), position)
        });
        let anim = &w.fighter(f).anim;
        self.show(view, Some((clips, w.names.str(anim.anim), f64::from(anim.anim_time))));
    }

    fn preview(&mut self, view: &mut CharView, _: &PreviewOf<'_>) {
        self.target = None;
        self.show(view, None);
    }

    fn preview_step(&mut self, view: &mut CharView, clips: &Clips, step: &PreviewStep<'_>) {
        self.show(view, Some((clips, step.anim, step.time)));
    }

    fn reset(&mut self, _: &mut dyn FnMut(usize, &str, f64)) {
        self.target = None;
    }
}

fn point(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
}

fn transform(pose: &Pose, parents: &[i32], bone: usize) -> Mat4 {
    let local = |i: usize| {
        let xyz = |v: &[f32]| std::array::from_fn(|axis| f64::from(v[i * 3 + axis]));
        math::compose(xyz(&pose.t), pose.quat(i), xyz(&pose.s))
    };
    let mut matrix = local(bone);
    let mut i = bone;
    while let Ok(parent) = usize::try_from(parents[i]) {
        matrix = math::mul(&local(parent), &matrix);
        i = parent;
    }
    matrix
}

impl Follow {
    fn place(&self, pose: &mut Pose, parents: &[i32], target: [f64; 3]) {
        let Ok(parent) = usize::try_from(parents[self.root]) else { return };
        let root = transform(pose, parents, self.root);
        let socket = transform(pose, parents, self.socket);
        let want = std::array::from_fn(|k| root[12 + k] + target[k] - socket[12 + k]);
        let inverse = math::invert(&transform(pose, parents, parent));
        if inverse[15] == 0. {
            return;
        }
        let local = point(&inverse, want);
        if local.iter().all(|v| v.abs() <= f64::from(f32::MAX)) {
            #[allow(clippy::cast_possible_truncation, reason = "bounded view coordinates")]
            pose.t[self.root * 3..self.root * 3 + 3].copy_from_slice(&local.map(|v| v as f32));
        }
    }
}

impl PoseRules for Parts {
    fn rule(&mut self, cx: &mut PoseCx<'_>, pose: &mut Pose, _dt: f64) {
        if let (Some(p), Some(target)) = (&self.follow, self.target) {
            p.place(pose, cx.parents, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_can_keep_the_normal_part_when_a_curve_is_absent() {
        let p = Presentation::from_json(
            br#"{"part_curves":[
            {"part":"arm","curve":"raise"},
            {"part":"leg","curve":"step","strict":true,"keep_missing":true}
        ]}"#,
        )
        .unwrap();
        assert_eq!(p.part_curves[0].visible(Some(0.5)), Some(true));
        assert_eq!(p.part_curves[0].visible(None), Some(false));
        assert_eq!(p.part_curves[1].visible(Some(0.5)), Some(false));
        assert_eq!(p.part_curves[1].visible(None), None);
        assert!(
            Presentation::from_json(br#"{"part_curves":[{"part":"a","curve":"x"},{"part":"a","curve":"y"}]}"#).is_err()
        );
    }

    #[test]
    fn carried_socket_reaches_the_target_under_a_scaled_parent() {
        let parents = [-1, 0, 1, 0];
        assert!(!has_root(&parents, 0, 2));
        assert!(!has_root(&parents, 1, 3));
        assert!(has_root(&parents, 1, 2));
        let mut p = Pose::new(4);
        p.s.fill(1.);
        for q in p.r.as_chunks_mut::<4>().0 {
            q[3] = 1.;
        }
        p.s[1] = 2.;
        p.t[0] = 4.;
        p.t[7] = 3.;
        let target = [-2., 8., 3.];
        Follow { part: 0, root: 1, socket: 2 }.place(&mut p, &parents, target);
        assert_eq!(transform(&p, &parents, 2)[12..15], target);
        assert_eq!(&p.t[0..3], &[4., 0., 0.]);
    }
}
