//! Optional movement, facing and frame controls for a package emitter.
//! Only known modules and bounded distributions reach the particle player.

use super::{Curve, Deserialize, Serialize, Value, json};

mod fields;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Motion {
    sphere: Option<Sphere>,
    cylinder: Option<fields::Cylinder>,
    cone: Option<fields::Cone>,
    orbit: Option<fields::Orbit>,
    attractor: Option<fields::Attractor>,
    size_life: Option<Curve>,
    spin_scale: Option<Curve>,
    acceleration: Option<Curve>,
    #[serde(default)]
    world: bool,
    drag: Option<Curve>,
    velocity_life: Option<Curve>,
    #[serde(default)]
    absolute: bool,
    pivot: Option<[f64; 2]>,
    axis_lock: Option<Axis>,
    flip: Option<Flip>,
    atlas: Option<Atlas>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sphere {
    start: Curve,
    radius: Curve,
    velocity_scale: Option<Curve>,
    #[serde(default)]
    surface: bool,
    positive: [bool; 3],
    negative: [bool; 3],
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Axis {
    PositiveX,
    PositiveY,
    PositiveZ,
    NegativeX,
    NegativeY,
    NegativeZ,
    RotateX,
    RotateY,
    RotateZ,
}

impl Axis {
    fn flag(self) -> &'static str {
        match self {
            Self::PositiveX => "EPAL_X",
            Self::PositiveY => "EPAL_Y",
            Self::PositiveZ => "EPAL_Z",
            Self::NegativeX => "EPAL_NEGATIVE_X",
            Self::NegativeY => "EPAL_NEGATIVE_Y",
            Self::NegativeZ => "EPAL_NEGATIVE_Z",
            Self::RotateX => "EPAL_ROTATE_X",
            Self::RotateY => "EPAL_ROTATE_Y",
            Self::RotateZ => "EPAL_ROTATE_Z",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Flip {
    RandomU,
    RandomUv,
    RandomUvIndependent,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Linear,
    LinearBlend,
    Random,
    RandomBlend,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Atlas {
    #[serde(default)]
    before_shape: bool,
    columns: u8,
    rows: u8,
    method: Method,
    index: Option<Curve>,
    #[serde(default)]
    changes: u8,
    time: Option<f64>,
}

impl Atlas {
    fn check(&self) -> Result<(), String> {
        if !(1..=32).contains(&self.columns)
            || !(1..=32).contains(&self.rows)
            || self.time.is_some_and(|t| !(0.0..=1.).contains(&t))
        {
            return Err("atlas needs 1..32 columns and rows, and time in 0..1".into());
        }
        let count = f64::from(self.columns) * f64::from(self.rows);
        match (&self.index, self.method) {
            (Some(curve), Method::Linear | Method::LinearBlend) => curve.check_atlas(count),
            (None, Method::Random | Method::RandomBlend) => Ok(()),
            _ => Err("provide atlas.index only for linear and linear_blend".into()),
        }
    }

    fn apply(&self, modules: &mut Vec<Value>) {
        let req = &mut modules[0];
        req["SubImages_Horizontal"] = self.columns.into();
        req["SubImages_Vertical"] = self.rows.into();
        req["InterpolationMethod"] = match self.method {
            Method::Linear => "PSUVIM_Linear",
            Method::LinearBlend => "PSUVIM_Linear_Blend",
            Method::Random => "PSUVIM_Random",
            Method::RandomBlend => "PSUVIM_Random_Blend",
        }
        .into();
        req["RandomImageChanges"] = self.changes.into();
        req["RandomImageTime"] = self.time.unwrap_or(1.).into();
        let index = self.index.as_ref().map_or_else(|| Curve::constant(&[0.]), |c| c.table(1));
        modules.push(json!({"type":"SubUV","SubImageIndex":index}));
    }
}

impl Motion {
    pub(super) fn check(&self, sheet: bool) -> Result<(), String> {
        if let Some(c) = &self.cylinder {
            c.check()?;
        }
        if let Some(c) = &self.cone {
            c.check()?;
        }
        if let Some(o) = &self.orbit {
            o.check()?;
        }
        if let Some(a) = &self.attractor {
            a.check()?;
        }
        if let Some(c) = &self.size_life {
            c.check("size_life", 3, -64., 64.)?;
        }
        if let Some(c) = &self.spin_scale {
            c.check("spin_scale", 3, -64., 64.)?;
        }
        if let Some(s) = &self.sphere {
            s.start.check("sphere.start", 3, -8192., 8192.)?;
            s.radius.check("sphere.radius", 1, 0., 8192.)?;
            if let Some(c) = &s.velocity_scale {
                c.check("sphere.velocity_scale", 1, -128., 128.)?;
            }
        }
        if let Some(c) = &self.acceleration {
            c.check("acceleration", 3, -32768., 32768.)?;
        } else if self.world {
            return Err("world needs acceleration".into());
        }
        if let Some(c) = &self.drag {
            c.check("drag", 1, 0., 60.)?;
        }
        if let Some(c) = &self.velocity_life {
            let limit = if self.absolute { 8192. } else { 64. };
            // Drag feeds a fraction of the scaled velocity back into the
            // base every tick. Keep that fraction in 0..1 at 60 Hz.
            if let Some(drag) = &self.drag
                && !self.absolute
            {
                c.check("velocity_life", 3, 0., limit)?;
                if c.maximum() * drag.maximum() > 60. {
                    return Err("velocity_life times drag must be at most 60".into());
                }
            } else {
                c.check("velocity_life", 3, -limit, limit)?;
            }
        } else if self.absolute {
            return Err("absolute needs velocity_life".into());
        }
        if self.pivot.is_some_and(|p| p.iter().any(|v| !(-32.0..=32.).contains(v))) {
            return Err("pivot offsets must be in -32..32".into());
        }
        if let Some(atlas) = &self.atlas {
            if sheet {
                return Err("sheet and motion.atlas both control frame selection".into());
            }
            atlas.check()?;
        }
        Ok(())
    }

    // SizeScale starts from the original size. Apply it first so that
    // SizeMultiplyLife can still shrink a particle as it ages.
    pub(super) fn apply_size(&self, modules: &mut Vec<Value>) {
        if let Some(c) = &self.size_life {
            modules.push(json!({"type":"SizeScale","SizeScale":c.table(3)}));
        }
    }

    pub(super) fn apply(&self, modules: &mut Vec<Value>) {
        // Spawn distributions share a stream. Selecting a random image
        // before sampling a volume changes both the image and the position.
        if let Some(atlas) = &self.atlas
            && atlas.before_shape
        {
            atlas.apply(modules);
        }
        if let Some(c) = &self.cylinder {
            modules.push(c.module());
        }
        if let Some(c) = &self.cone {
            modules.push(c.module());
        }
        if let Some(o) = &self.orbit {
            modules.push(o.module());
        }
        if let Some(a) = &self.attractor {
            modules.push(a.module());
        }
        if let Some(c) = &self.spin_scale {
            modules.push(json!({"type":"MeshRotationRateMultiplyLife","LifeMultiplier":c.table(3)}));
        }
        if let Some(s) = &self.sphere {
            let mut sphere = json!({"type":"LocationPrimitiveSphere","StartLocation":s.start.table(3),
                "StartRadius":s.radius.table(1),"SurfaceOnly":s.surface,
                "Positive_X":s.positive[0],"Positive_Y":s.positive[1],"Positive_Z":s.positive[2],
                "Negative_X":s.negative[0],"Negative_Y":s.negative[1],"Negative_Z":s.negative[2]});
            if let Some(c) = &s.velocity_scale {
                sphere["Velocity"] = true.into();
                sphere["VelocityScale"] = c.table(1);
            }
            modules.push(sphere);
        }
        if let Some(c) = &self.velocity_life {
            modules.push(json!({"type":"VelocityOverLifetime","VelOverLife":c.table(3),"Absolute":self.absolute}));
        }
        if let Some(c) = &self.acceleration {
            modules.push(json!({"type":"Acceleration","Acceleration":c.table(3),"bAlwaysInWorldSpace":self.world}));
        }
        if let Some(c) = &self.drag {
            modules.push(json!({"type":"AccelerationDrag","DragCoefficientRaw":c.table(1)}));
        }
        if let Some([x, y]) = self.pivot {
            modules.push(json!({"type":"PivotOffset","PivotOffset":{"X":x,"Y":y}}));
        }
        if let Some(axis) = self.axis_lock {
            modules.push(json!({"type":"OrientationAxisLock","LockAxisFlags":axis.flag()}));
        }
        if let Some(flip) = self.flip {
            modules[0]["UVFlippingMode"] = match flip {
                Flip::RandomU => "RandomFlipUOnly",
                Flip::RandomUv => "RandomFlipUV",
                Flip::RandomUvIndependent => "RandomFlipUVIndependent",
            }
            .into();
        }
        if let Some(atlas) = &self.atlas
            && !atlas.before_shape
        {
            atlas.apply(modules);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Emitter, EmitterTemplate};
    use super::*;
    use crate::template::{Flip as TextureFlip, Module, SubUvMethod};

    fn template(motion: Value) -> EmitterTemplate {
        let emitter: Emitter = serde_json::from_value(json!({
            "material":"dust", "duration":1, "rate":1,
            "lifetime":{"values":[1]}, "size":{"values":[1,1,1]},
            "color":{"values":[1,1,1]}, "alpha":{"values":[1]}, "motion":motion,
            "size_scale":{"hz":1,"values":[1,1,1,0,0,0]}
        }))
        .unwrap();
        emitter.validate().unwrap();
        EmitterTemplate::new(&emitter.modules("dust"), None)
    }

    #[test]
    fn image_can_be_selected_before_sampling_a_shape() {
        let t = template(json!({
            "atlas":{"columns":2,"rows":2,"method":"random","before_shape":true},
            "sphere":{"start":{"values":[0,0,0]},"radius":{"values":[2]},
                      "positive":[true,true,true],"negative":[true,true,true]}
        }));
        assert!(matches!(t.mods.as_slice(), [.., Module::SubUV { .. }, Module::LocationSphere { .. }]));
    }

    #[test]
    fn resolves_spawn_and_update_modules_in_order() {
        let t = template(json!({
            "sphere":{"start":{"values":[0,1,2]}, "radius":{"values":[4]}, "surface":true,
                "positive":[true,false,false], "negative":[false,true,false], "velocity_scale":{"values":[2]}},
            "acceleration":{"values":[0,0,-10]}, "world":true, "drag":{"values":[1]},
            "velocity_life":{"values":[1,2,3]}, "pivot":[0.25,-0.5], "axis_lock":"negative_y",
            "atlas":{"columns":4,"rows":2,"method":"linear_blend","index":{"hz":1,"values":[0,7.5]}}
        }));
        assert_eq!(t.pivot, [-0.25, -1.]);
        assert_eq!(t.lock, Some([-3, -1]));
        assert_eq!(t.interp, SubUvMethod::LinearBlend);
        assert_eq!([t.sub_h, t.sub_v], [4., 2.]);
        assert!(matches!(
            t.mods.as_slice(),
            [
                ..,
                Module::LocationSphere {
                    pos: [true, false, false],
                    neg: [false, true, false],
                    surface: true,
                    velocity: true,
                    ..
                },
                Module::VelocityOverLifetime { absolute: false, .. },
                Module::Acceleration { world: true, .. },
                Module::AccelerationDrag { .. },
                Module::None,
                Module::None,
                Module::SubUV { .. }
            ]
        ));
    }

    #[test]
    fn random_frames_use_the_player_clock() {
        let t = template(json!({
            "atlas":{"columns":4,"rows":1,"method":"random","changes":4,"time":0.2},
            "flip":"random_uv_independent"
        }));
        assert_eq!(t.flip, TextureFlip::RandomFlipUvIndependent);
        assert_eq!(t.interp, SubUvMethod::Random);
        assert_eq!(t.random_changes, 4.);
        assert_eq!(t.random_time, Some(0.2));
    }

    #[test]
    fn resolves_shapes_forces_and_orbit_channels() {
        let t = template(json!({
            "cylinder":{"start":{"values":[0,0,0]}, "radius":{"values":[3]}, "height":{"values":[2]},
                "velocity_scale":{"values":[1]}, "axis":"x"},
            "cone":{"angle":{"values":[0.2]},"velocity":{"values":[40]},"world":true},
            "orbit":{"offset":{"amount":{"values":[5,0,0]}},"rotation":{"amount":{"values":[0,1,1]}},
                "rate":{"amount":{"values":[0,1,0]},"spawn":false,"update":true}},
            "attractor":{"position":{"values":[0,2,4]}, "range":{"values":[30]},
                "strength":{"values":[3]},"base":true},
            "size_life":{"values":[1,2,1]},"flip":"random_uv"
        }));
        assert_eq!(t.flip, TextureFlip::RandomFlipUv);
        assert_eq!(t.orbit_scale, Some(false));
        assert!(matches!(t.mods.as_slice(), [
            ..,
            Module::SizeScale {..},
            Module::SizeMultiplyLife {..},
            Module::LocationCylinder { h:0,velocity:true,radial_velocity:true,.. },
            Module::VelocityCone { world:true, .. },
            Module::Orbit {offset, rate, ..},
            Module::AttractorPoint { base:true, by_distance:true,..}
        ] if offset.spawn && !rate.spawn && rate.update));
    }

    #[test]
    fn fixed_atlas_indices_have_the_sheet_frame_budget() {
        let valid = |count: usize| {
            let curve: Curve = serde_json::from_value(json!({"hz":60,"values":vec![1.; count]})).unwrap();
            assert!(curve.check("scalar", 1, 0., 2.).is_err());
            curve.check_atlas(2.).is_ok()
        };
        assert!(valid(512));
        assert!(!valid(513));
    }

    #[test]
    fn rejects_bad_motion_before_registration() {
        for v in [
            json!({"cylinder":{"start":{"values":[0,0,0]},"radius":{"values":[1]},"height":{"values":[-1]}}}),
            json!({"cone":{"angle":{"values":[0.2]},"velocity":{"values":[40]},"direction":[2,1,0]}}),
            json!({"attractor":{"position":{"values":[1,2,3]},"range":{"values":[-1]},"strength":{"values":[5]}}}),
            json!({"spin_scale":{"values":[1,1,65]}}),
            json!({"atlas":{"columns":1,"rows":0,"method":"random"}}),
            json!({"atlas":{"columns":1,"rows":1,"method":"linear","index":{"values":[2]}}}),
            json!({"atlas":{"columns":4,"rows":1,"method":"linear_blend"}}),
            json!({"velocity_life":{"values":[1,2]}}),
            json!({"velocity_life":{"values":[1,2,31]},"drag":{"values":[2]}}),
            json!({"velocity_life":{"values":[1,-1,2]},"drag":{"values":[1]}}),
            json!({"absolute":true}),
            json!({"drag":{"values":[-1]}}),
            json!({"pivot":[0,33]}),
        ] {
            let m: Motion = serde_json::from_value(v).unwrap();
            assert!(m.check(false).is_err());
        }
        let m: Motion = serde_json::from_value(json!({"atlas":{"columns":2,"rows":1,"method":"random"}})).unwrap();
        assert!(m.check(true).is_err());
        assert!(serde_json::from_value::<Motion>(json!({"module":"arbitrary"})).is_err());
    }
}
