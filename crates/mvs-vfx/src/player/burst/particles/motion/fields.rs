//! Shapes, velocity and point forces on an emitter. All position curves
//! use local particle coordinates unless a world-space flag is set.

use super::{Curve, Deserialize, Serialize, Value, json};

fn enabled() -> bool {
    true
}

fn all_axes() -> [bool; 3] {
    [true; 3]
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum HeightAxis {
    X,
    Y,
    #[default]
    Z,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cylinder {
    start: Curve,
    radius: Curve,
    height: Curve,
    #[serde(default)]
    axis: HeightAxis,
    velocity_scale: Option<Curve>,
    #[serde(default = "enabled")]
    radial: bool,
    #[serde(default)]
    surface: bool,
    #[serde(default = "all_axes")]
    positive: [bool; 3],
    #[serde(default = "all_axes")]
    negative: [bool; 3],
}

impl Cylinder {
    pub(super) fn check(&self) -> Result<(), String> {
        self.start.check("cylinder.start", 3, -8192., 8192.)?;
        self.radius.check("cylinder.radius", 1, 0., 8192.)?;
        self.height.check("cylinder.height", 1, 0., 8192.)?;
        if let Some(c) = &self.velocity_scale {
            c.check("cylinder.velocity_scale", 1, -128., 128.)?;
        }
        Ok(())
    }

    pub(super) fn module(&self) -> Value {
        let axis = match self.axis {
            HeightAxis::X => "PMLPC_HEIGHTAXIS_X",
            HeightAxis::Y => "PMLPC_HEIGHTAXIS_Y",
            HeightAxis::Z => "PMLPC_HEIGHTAXIS_Z",
        };
        let mut m = json!({"type":"LocationPrimitiveCylinder","StartLocation":self.start.table(3),
            "StartRadius":self.radius.table(1),"StartHeight":self.height.table(1),"HeightAxis":axis,
            "SurfaceOnly":self.surface,"bRadialVelocity":self.radial,
            "Positive_X":self.positive[0],"Positive_Y":self.positive[1],"Positive_Z":self.positive[2],
            "Negative_X":self.negative[0],"Negative_Y":self.negative[1],"Negative_Z":self.negative[2]});
        if let Some(c) = &self.velocity_scale {
            m["Velocity"] = true.into();
            m["VelocityScale"] = c.table(1);
        }
        m
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cone {
    angle: Curve,
    velocity: Curve,
    direction: Option<[f64; 3]>,
    #[serde(default)]
    world: bool,
}

impl Cone {
    pub(super) fn check(&self) -> Result<(), String> {
        self.angle.check("cone.angle", 1, -1., 1.)?;
        self.velocity.check("cone.velocity", 1, -8192., 8192.)?;
        if self.direction.is_some_and(|p| p.iter().any(|v| !(-1.0..=1.).contains(v))) {
            return Err("cone direction components must be in -1..1".into());
        }
        Ok(())
    }

    pub(super) fn module(&self) -> Value {
        let [x, y, z] = self.direction.unwrap_or([0., 0., 1.]);
        json!({"type":"VelocityCone","Angle":self.angle.table(1),"Velocity":self.velocity.table(1),
            "Direction":{"X":x,"Y":y,"Z":z},"bInWorldSpace":self.world})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attractor {
    position: Curve,
    range: Curve,
    strength: Curve,
    #[serde(default)]
    base: bool,
    #[serde(default)]
    world: bool,
    #[serde(default = "enabled")]
    by_distance: bool,
    #[serde(default = "all_axes")]
    positive: [bool; 3],
    #[serde(default = "all_axes")]
    negative: [bool; 3],
}

impl Attractor {
    pub(super) fn check(&self) -> Result<(), String> {
        self.position.check("attractor.position", 3, -8192., 8192.)?;
        self.range.check("attractor.range", 1, 0., 8192.)?;
        self.strength.check("attractor.strength", 1, -32768., 32768.)
    }

    pub(super) fn module(&self) -> Value {
        json!({"type":"AttractorPoint","Position":self.position.table(3),"Range":self.range.table(1),
            "Strength":self.strength.table(1),"StrengthByDistance":self.by_distance,
            "bUseWorldSpacePosition":self.world,"bAffectBaseVelocity":self.base,
            "Positive_X":self.positive[0],"Positive_Y":self.positive[1],"Positive_Z":self.positive[2],
            "Negative_X":self.negative[0],"Negative_Y":self.negative[1],"Negative_Z":self.negative[2]})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    amount: Curve,
    #[serde(default = "enabled")]
    spawn: bool,
    #[serde(default)]
    update: bool,
    #[serde(default)]
    emitter_time: bool,
}

impl Channel {
    fn options(&self) -> Value {
        json!({"bProcessDuringSpawn":self.spawn,"bProcessDuringUpdate":self.update,
            "bUseEmitterTime":self.emitter_time})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Orbit {
    offset: Channel,
    rotation: Channel,
    rate: Channel,
    #[serde(default)]
    scale: bool,
}

impl Orbit {
    pub(super) fn check(&self) -> Result<(), String> {
        if self.scale {
            return Err("scaling requires a previous orbit".into());
        }
        self.offset.amount.check("orbit.offset", 3, -8192., 8192.)?;
        self.rotation.amount.check("orbit.rotation", 3, -256., 256.)?;
        self.rate.amount.check("orbit.rate", 3, -256., 256.)
    }

    pub(super) fn module(&self) -> Value {
        json!({"type":"Orbit",
            "OffsetAmount":self.offset.amount.table(3),"OffsetOptions":self.offset.options(),
            "RotationAmount":self.rotation.amount.table(3),"RotationOptions":self.rotation.options(),
            "RotationRateAmount":self.rate.amount.table(3),"RotationRateOptions":self.rate.options()})
    }
}
