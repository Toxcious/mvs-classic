//! Bugs Bunny's safe as the record writes it: the keys the classes add to a projectile.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::bugs::safe::{BugsBunnySafe, DropAttach, SafeDrop};
use mvs_sim::fighter::PlatformRef;
use mvs_sim::fighter::body::floor_anchor;
use mvs_trace::{Obj, Value};

use crate::conv::{Plain, as_obj, check_keys, obj, plain_keys};
use crate::cx::{Lx, Wx};

macro_rules! safe_keys {
    ($mac:ident $($pre:tt)*) => {
        $mac!($($pre)*
            "origInst" = orig_inst, "hp" = hp, "maxHp" = max_hp, "boxOn" = box_on, "safeHits" = safe_hits,
            "inside" = inside, "actorHits" ~ actor_hits, "actorsInside" ~ actors_inside, "lastHit" = last_hit,
            "landed" = landed, "landDist" = land_dist, "landAt" = land_at, "landedAge" = landed_age, "sim" = sim,
            "pmActive" = pm_active, "bvx" = bvx,
            "bvy" = bvy, "bspin" = bspin, "facingLeft" = facing_left, "dying" = dying, "deathAt" = death_at,
            "blockOpen" = block_open, "blockAt" = block_at, "reflectAt" = reflect_at,
            "reflectIdleAt" = reflect_idle_at, "shakeAge" = shake_age, "loot" = loot,
        )
    };
}

macro_rules! drop_keys {
    ($mac:ident $($pre:tt)*) => {
        $mac!($($pre)* "strike" = strike, "dest" = dest, "endAt" = end_at, "struck" = struck)
    };
}

/// A BugsBunnySafe_C's own keys. The actors that are no fighter its Hitbox has hit and overlaps (`actor_hits`,
/// `actors_inside`, which the oracle does not have) are left out while empty.
pub fn safe_put(s: &BugsBunnySafe, x: &Wx, o: &mut Vec<(String, Value)>) {
    safe_keys!(plain_keys put s, x, o;);
}

/// [`safe_put`]'s inverse; the keys it knows go into `known`.
pub fn safe_load(s: &mut BugsBunnySafe, ob: &Obj, l: &mut Lx, known: &mut Vec<&'static str>) {
    safe_keys!(plain_keys load s, ob, l;);
    known.extend(safe_keys!(plain_keys names));
}

/// A BugsBunny_SafeDrop_C's own keys (`activated` is the projectile's).
pub fn drop_put(s: &SafeDrop, x: &Wx, o: &mut Vec<(String, Value)>) {
    drop_keys!(plain_keys put s, x, o;);
    if let Some(a) = s.attached.as_ref().and_then(|a| attach_put(a, x)) {
        o.push(("floorAttach".into(), a));
    }
}

/// [`drop_put`]'s inverse; the keys it knows go into `known`.
pub fn drop_load(s: &mut SafeDrop, ob: &Obj, l: &mut Lx, known: &mut Vec<&'static str>) {
    drop_keys!(plain_keys load s, ob, l;);
    known.extend(drop_keys!(plain_keys names));
    s.attached = ob.get("floorAttach").and_then(|v| l.at("floorAttach", |l| attach_load(v, l)));
    known.push("floorAttach");
}

/// A target's attachment, its floor by what names it (its kind, its index there, a spawned floor's actor): the oracle
/// has none, and the floor's own state is in the record elsewhere. `None` for a floor gone since: the target's next
/// step drops it.
fn attach_put(a: &DropAttach, x: &Wx) -> Option<Value> {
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
fn attach_load(v: &Value, l: &mut Lx) -> Option<DropAttach> {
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
    Some(DropAttach { floor, floor_x: num("floorX")?, floor_y: num("floorY")?, x: num("x")?, y: num("y")? })
}
