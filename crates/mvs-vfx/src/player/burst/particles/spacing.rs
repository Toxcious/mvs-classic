//! Distance emission spends a fixed allowance regardless of the path taken.
//! A ribbon may follow particles of an earlier emitter in the same system.

use super::{Curve, Deserialize, Serialize, Value, json};

pub(super) const LIMIT: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Spacing {
    unit: f64,
    count: f64,
    tolerance: f64,
    ignore_rate: bool,
    process_rate: bool,
    update_tangents: bool,
    tangent_scale: f64,
    end_trail: bool,
    end_on_loss: bool,
    trails: u8,
    pub(super) source: Option<usize>,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            unit: 50.,
            count: 1.,
            tolerance: 0.1,
            ignore_rate: false,
            process_rate: true,
            update_tangents: false,
            tangent_scale: 0.,
            end_trail: true,
            end_on_loss: true,
            trails: 1,
            source: None,
        }
    }
}

impl Spacing {
    pub(super) fn check(&self, ribbon: bool) -> Result<(), String> {
        if !(1.0..=8192.).contains(&self.unit)
            || !(0.001..=64.).contains(&self.count)
            || !(0.0..=1024.).contains(&self.tolerance)
            || !(0.0..=5.).contains(&self.tangent_scale)
            || !(1..=4).contains(&self.trails)
            || (self.trails > 1 && self.source.is_none())
        {
            return Err("invalid distance spacing, trail count or tangent scale".into());
        }
        if !ribbon
            && (self.source.is_some()
                || self.update_tangents
                || self.tangent_scale != 0.
                || !self.end_trail
                || !self.end_on_loss)
        {
            return Err("trail settings require a ribbon".into());
        }
        Ok(())
    }
}

pub(super) fn apply(modules: &mut Vec<Value>, spacing: Option<&Spacing>, ribbon: bool) {
    if ribbon {
        let defaults = Spacing::default();
        let s = spacing.unwrap_or(&defaults);
        modules.push(json!({"type":"TypeDataRibbon","MaxTrailCount":s.trails,
            "MaxParticleInTrailCount":if spacing.is_some() { LIMIT } else { 96 },
            "DistanceTessellationStepSize":0,"TangentTessellationScalar":s.tangent_scale,
            "bTangentRecalculationEveryFrame":s.update_tangents,
            "bDeadTrailsOnDeactivate":s.end_trail,"bDeadTrailsOnSourceLoss":s.end_on_loss}));
        if let Some(source) = s.source {
            modules.push(json!({"type":"TrailSource","SourceMethod":"PET2SRCM_Particle",
                "SourceName":format!("package{source}")}));
        }
    }
    if let Some(s) = spacing {
        modules.push(json!({"type":"SpawnPerUnit","SpawnPerUnit":Curve::constant(&[s.count]),
            "UnitScalar":s.unit,"MovementTolerance":s.tolerance,
            "bIgnoreSpawnRateWhenMoving":s.ignore_rate,"bProcessSpawnRate":s.process_rate}));
    }
}
