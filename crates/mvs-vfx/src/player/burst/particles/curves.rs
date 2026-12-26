//! A sample is one scalar or XYZ vector. Random curves store a pair
//! per sample. Derive the table stride here, never from the package.

use super::{Deserialize, Serialize, Value, json};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Fixed,
    Uniform,
    Either,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Curve {
    values: Vec<f64>,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    hz: f64,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    lock: u8,
}

impl Curve {
    pub(super) fn single(&self) -> bool {
        self.values.len() == 1
    }

    fn stride(&self, width: usize) -> usize {
        if matches!(self.mode, Mode::Fixed) { width } else { 2 * width }
    }

    pub(super) fn check(&self, field: &str, width: usize, lo: f64, hi: f64) -> Result<(), String> {
        self.bounded(field, width, lo, hi, 128)
    }

    // A fixed atlas index has the same 512-frame budget as a sprite sheet.
    pub(super) fn check_atlas(&self, count: f64) -> Result<(), String> {
        let limit = if matches!(self.mode, Mode::Fixed) { 512 } else { 128 };
        self.bounded("atlas.index", 1, 0., count, limit)
    }

    fn bounded(&self, field: &str, width: usize, lo: f64, hi: f64, limit: usize) -> Result<(), String> {
        let stride = self.stride(width);
        let n = self.values.len() / stride;
        if !(1..=limit).contains(&n)
            || !self.values.len().is_multiple_of(stride)
            || self.values.iter().any(|v| !(lo..=hi).contains(v))
            || !(0.0..=8192.).contains(&self.hz)
            || !(-10.0..=10.).contains(&self.start)
            || (n > 1 && self.hz == 0.)
            || self.lock > 4
            || (self.lock != 0 && (width != 3 || !matches!(self.mode, Mode::Uniform)))
        {
            return Err(format!(
                "{field}: expected 1..{limit} samples of {stride} values in {lo}..{hi} and a valid time scale"
            ));
        }
        Ok(())
    }

    pub(super) fn maximum(&self) -> f64 {
        self.values.iter().copied().max_by(f64::total_cmp).unwrap_or_default()
    }

    pub(super) fn constant(values: &[f64]) -> Value {
        json!({"table":{"op":1,"n":1,"st":values.len(),"sub":0,"ts":0,"tb":0,"v":values}})
    }

    pub(super) fn table(&self, width: usize) -> Value {
        let op = match self.mode {
            Mode::Fixed => 1,
            Mode::Uniform => 2,
            Mode::Either => 3,
        };
        let stride = self.stride(width);
        json!({"table":{"op":op,"n":self.values.len()/stride,"st":stride,"sub":stride-width,
            "ts":self.hz,"tb":self.start,"v":self.values,"lock":self.lock}})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Parameter {
    curve: Curve,
    #[serde(default)]
    team: bool,
    #[serde(default)]
    emitter_time: bool,
    #[serde(default)]
    spawn_only: bool,
}

impl Parameter {
    pub(super) fn check(&self) -> Result<(), String> {
        self.curve.check("parameter", 1, -4096., 4096.)?;
        if self.team && self.curve.values.len() != 1 {
            return Err("team parameter requires a single fallback value".into());
        }
        Ok(())
    }

    pub(super) fn value(&self) -> Value {
        let mut value = self.curve.table(1);
        if self.team {
            value["param"] = json!({"ParameterName":"Team","Constant":self.curve.values[0]});
        }
        json!({"ValueMethod":"EDPV_UserSet","ParamValue":value,
            "bUseEmitterTime":self.emitter_time,"bSpawnTimeOnly":self.spawn_only})
    }
}
