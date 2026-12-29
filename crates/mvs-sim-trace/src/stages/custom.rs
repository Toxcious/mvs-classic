//! The port's sea and winter state. Keep poses in trace numbers so a dormant sleigh's NaN
//! survives a round trip, and unsigned bit sets as exact numbers.

use crate::conv::{Plain, as_obj, check_keys, num, plain_keys, plain_struct, via_default};
use crate::cx::{Lx, Wx};
use mvs_sim::world::own_rules::SeaOwn;
use mvs_sim::world::winter::{BlizzardRun, IceRun, IcicleRun, PresentRun, SleighRun, WinterOwn};
use mvs_trace::{Obj, Value};

/// The record's general u32 conversion is for transient montage instances. These are counts,
/// seeds or player masks. An f64 holds every u32 exactly.
fn unsigned(v: &Value, l: &mut Lx) -> Option<u32> {
    let n = num(v, l)?;
    if !(0.0..=f64::from(u32::MAX)).contains(&n) || n.fract() != 0.0 {
        l.miss("expected an unsigned 32-bit stage value");
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "integer in range above")]
    Some(n as u32)
}

macro_rules! custom {
    ($ty:ty { $($name:literal = $field:ident),* $(,)? } unsigned { $($key:literal = $bits:ident),* $(,)? }) => {
        impl Plain for $ty {
            fn to_value(&self, x: &Wx) -> Value {
                let mut entries = Vec::new();
                plain_keys!(put self, x, entries; $($name = $field),*);
                $(entries.push(($key.into(), Value::Num(f64::from(self.$bits))));)*
                Value::Obj(Obj::new(entries))
            }
            fn load_value(&mut self, value: &Value, l: &mut Lx) {
                let Some(ob) = as_obj(value, l) else { return };
                check_keys(ob, &[$($name,)* $($key,)*], l);
                plain_keys!(load self, ob, l; $($name = $field),*);
                $(match ob.get($key) {
                    Some(v) => l.at($key, |l| {
                        if let Some(n) = unsigned(v, l) { self.$bits = n; }
                    }),
                    None => l.miss(concat!("absent stage field ", $key)),
                })*
            }
            fn from_value(v: &Value, l: &mut Lx) -> Option<Self> {
                via_default(v, l, Self::load_value)
            }
        }
    };
}

custom!(SeaOwn { "eruption" = eruption } unsigned { "launched" = launched });

custom!(IceRun {
    "solid" = solid, "left" = left, "right" = right, "bottom" = bottom, "top" = top,
    "cracks" = cracks, "crackX" = crack_x, "crackAt" = crack_at, "brokeAt" = broke_at, "vy" = vy,
} unsigned { "touch" = touch, "fast" = fast });

custom!(IcicleRun {
    "x" = x, "root" = root, "phase" = phase, "at" = at, "len" = len, "tip" = tip, "vy" = vy, "hit" = hit,
} unsigned { "n" = n, "dodged" = dodged });

custom!(BlizzardRun { "at" = at, "dir" = dir } unsigned { "n" = n });

custom!(SleighRun { "at" = at, "dir" = dir, "dropX" = drop_x, "dropped" = dropped } unsigned { "n" = n });

plain_struct!(PresentRun {
    "x" = x, "y" = y, "vy" = vy, "droppedAt" = dropped_at, "landedAt" = landed_at,
});

custom!(WinterOwn {
    "sea" = sea, "begun" = begun, "ice" = ice, "icicles" = icicles,
    "blizzard" = blizzard, "sleigh" = sleigh, "present" = present,
} unsigned { "seed" = seed });
