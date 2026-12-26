//! Decimal fields in move scripts. Round the exact small rational to binary32 once.
use serde::{Deserialize, Deserializer, de::Error};

#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Integer(i64),
    Decimal(String),
    Legacy(f64),
}

impl Number {
    fn value(self) -> Result<f64, String> {
        match self {
            Self::Integer(n) => i32::try_from(n).map(f64::from).map_err(|_| format!("integer {n} out of range")),
            Self::Decimal(s) => decimal(&s, 1000),
            Self::Legacy(x) if x.is_finite() => Ok(x),
            Self::Legacy(_) => Err("nonfinite value".into()),
        }
    }
}

pub(crate) fn scalar<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Number::deserialize(d)?.value().map_err(D::Error::custom)
}
pub(crate) fn pair<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 2], D::Error> {
    let [x, y] = <[Number; 2]>::deserialize(d)?;
    Ok([x.value().map_err(D::Error::custom)?, y.value().map_err(D::Error::custom)?])
}
pub(crate) fn decimal(s: &str, den: u64) -> Result<f64, String> {
    let bad = || format!("invalid decimal {s:?}, expected up to six digits and three decimal places");
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (a, b) = digits.split_once('.').unwrap_or((digits, ""));
    if !(1..=6).contains(&a.len())
        || b.len() > 3
        || (digits.contains('.') && b.is_empty())
        || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
    {
        return Err(bad());
    }
    let n = a.parse::<u64>().map_err(|_| bad())? * 1000 + format!("{b:0<3}").parse::<u64>().map_err(|_| bad())?;
    if n == 0 {
        return Ok(0.);
    }
    // 1e-6..1e6. Normalize to [1,2), then retain the implicit bit and 23 fraction bits.
    let mut x = n;
    let mut y = den;
    let mut exp = 127u32;
    while x < y {
        x *= 2;
        exp -= 1;
    }
    while x >= y * 2 {
        y *= 2;
        exp += 1;
    }
    x <<= 23;
    let mut bits = x / y;
    let twice = 2 * (x % y);
    if twice > y || (twice == y && bits % 2 == 1) {
        bits += 1;
    }
    // Addition carries a rounded 2.0 into the exponent.
    let raw = ((exp - 1) << 23) + u32::try_from(bits).expect("24-bit mantissa");
    Ok(f64::from(f32::from_bits(raw | (u32::from(s.starts_with('-')) << 31))))
}

/// Frame marks retain the original middle-of-tick convention. A literal
/// time is already a position in seconds and never gets a frame offset.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mark {
    Frame(u16),
    Seconds(f64),
}
impl<'de> Deserialize<'de> for Mark {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Number::deserialize(d)? {
            Number::Integer(n) => u16::try_from(n).map(Self::Frame).map_err(D::Error::custom),
            Number::Decimal(s) => Self::milliseconds(&s).map_err(D::Error::custom),
            _ => Err(D::Error::custom("expected a frame number or quoted milliseconds")),
        }
    }
}
impl Mark {
    pub(crate) fn milliseconds(s: &str) -> Result<Self, String> {
        let t = decimal(s.strip_suffix("ms").ok_or_else(|| format!("{s} expected milliseconds"))?, 1_000_000)?;
        if t < 0. {
            return Err(format!("negative time {s}"));
        }
        Ok(Self::Seconds(t))
    }
    pub(crate) fn position(self) -> f64 {
        match self {
            Self::Frame(n) => super::seconds(n),
            Self::Seconds(t) => t,
        }
    }
    pub(crate) fn at(self, frames: u16) -> f64 {
        match self {
            Self::Frame(n) if n != frames => (f64::from(n) + 0.5) / 60.,
            _ => self.position(),
        }
    }
    pub(crate) fn pulse(self, frames: u16) -> [f64; 2] {
        let t = self.at(frames);
        [
            t,
            match self {
                Self::Frame(n) => Self::Frame(n.saturating_add(1).min(frames)).at(frames),
                Self::Seconds(_) => mvs_math::js::min(t + 1. / 60., super::seconds(frames)),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_decimal() {
        for s in ["0", "-0.125", "1.1", "0.001", "65536.125", "999999.999", "131072.125"] {
            assert_eq!(decimal(s, 1000).unwrap(), f64::from(s.parse::<f32>().unwrap()));
        }
        assert_eq!(decimal("83.125", 1000000).unwrap(), f64::from(0.083125f32));
        assert_eq!(decimal("524288.031", 1000).unwrap(), 524288.);
        for s in ["NaN", "-.", "1.0001", "9e2", "-", "1234567", "1."] {
            assert!(decimal(s, 1000).is_err());
        }
    }
}
