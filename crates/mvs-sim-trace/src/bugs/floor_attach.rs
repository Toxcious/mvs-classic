//! An attachment of Bugs Bunny's to a floor (`chars/bugs/floor_attach.rs`) as the record writes it: the safe's
//! target and his tunnel write it as `floorAttach` while they have one.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::bugs::floor_attach::FloorAttach;
use mvs_sim::fighter::PlatformRef;
use mvs_sim::fighter::body::floor_anchor;
use mvs_trace::Value;

use crate::conv::{Plain, as_obj, check_keys, obj};
use crate::cx::{Lx, Wx};

/// An attachment, its floor by what names it (its kind, its index there, a spawned floor's actor): the oracle
/// has none, and the floor's own state is in the record elsewhere. `None` for a floor gone since: the actor's next
/// step drops it.
pub fn attach_put(a: &FloorAttach, x: &Wx) -> Option<Value> {
    floor_anchor(x.w, a.floor)?;
    let (kind, at, actor) = match a.floor {
        PlatformRef::Stage(i) => ("stage", f64::from(i), None),
        PlatformRef::Solid(i) => ("solid", f64::from(i), None),
        PlatformRef::Poly(i) => ("poly", f64::from(i), None),
        PlatformRef::Runtime(spec) => ("runtime", f64::from(spec), None),
        PlatformRef::Spawned(r, i) => ("spawned", f64::from(i), Some(r)),
    };
    let mut o = vec![
        ("kind", Value::Str(kind.into())),
        ("at", Value::Num(at)),
        ("floorX", a.floor_x.to_value(x)),
        ("floorY", a.floor_y.to_value(x)),
        ("x", a.x.to_value(x)),
        ("y", a.y.to_value(x)),
    ];
    if let Some(r) = actor {
        o.push(("actor", r.to_value(x)));
    }
    Some(obj(o))
}

/// [`attach_put`]'s inverse.
pub fn attach_load(v: &Value, l: &mut Lx) -> Option<FloorAttach> {
    let ob = as_obj(v, l)?;
    check_keys(ob, &["kind", "at", "floorX", "floorY", "x", "y", "actor"], l);
    let at = ob.get("at").and_then(|v| i32::from_value(v, l))?;
    let index = u32::try_from(at).ok();
    let kind = ob.get("kind").and_then(|k| if let Value::Str(k) = k { Some(k.as_str()) } else { None });
    let floor = match kind {
        Some("stage") => index.map(PlatformRef::Stage),
        Some("solid") => index.map(PlatformRef::Solid),
        Some("poly") => index.map(PlatformRef::Poly),
        Some("runtime") => Some(PlatformRef::Runtime(at)),
        Some("spawned") => {
            let actor = ob.get("actor").and_then(|a| ActorRef::from_value(a, l));
            actor.zip(index).map(|(a, i)| PlatformRef::Spawned(a, i))
        }
        _ => None,
    };
    let Some(floor) = floor else {
        l.miss("a floor of no kind the record writes");
        return None;
    };
    let mut num = |k: &str| ob.get(k).and_then(|v| mvs_sim::Real::from_value(v, l));
    Some(FloorAttach { floor, floor_x: num("floorX")?, floor_y: num("floorY")?, x: num("x")?, y: num("y")? })
}
