//! Compile local hold names to grantor-scoped classes. Only the checked
//! fighter melee path can grant one, even when actors copy hit data.
use super::{CAPTURE, CARRY, SLOW, local};
use mvs_data::{CharData, Props, Value, boxes::BoxKind, fighter::Map};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Capture {
    holds: Vec<Hold>,
    slow: Option<f64>,
    carry: Option<Carry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    socket: String,
    offset: [f64; 2],
    stun: f64,
    struggle: Option<Struggle>,
    floor_gap: Option<f64>,
    montages: Vec<String>,
    #[serde(default)]
    multiple: bool,
    flight: Option<Flight>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Struggle {
    inputs: u8,
    fraction: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flight {
    radius: f64,
    minimum: f64,
    maximum: f64,
    damage: f64,
    hit: Props,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Carry {
    hold: usize,
    enter: String,
    after: f64,
    turn: String,
    exit: String,
    #[serde(default)]
    continue_in: Vec<String>,
    #[serde(default)]
    pause_in: Vec<String>,
}

fn class(key: &str, index: usize) -> String {
    format!("@status.{key}.#hold:{index}")
}

fn distinct(names: &[String]) -> bool {
    names.len() <= 16 && names.iter().enumerate().all(|(i, n)| !names[..i].contains(n))
}

impl Hold {
    fn check(&self, d: &CharData) -> Result<(), String> {
        let socket = format!("socket:{}", self.socket);
        if self.socket.eq_ignore_ascii_case("None")
            || !d.boxes.shapes.iter().any(|s| s.kind == BoxKind::Socket && s.name == socket)
        {
            return Err(format!("unknown sampled socket {socket}"));
        }
        let sk = &d.fighter.skeleton;
        let twin = crate::combat::holds::mirror_twin(&self.socket);
        if twin != self.socket
            && (sk.sockets.contains_key(&twin)
                || sk.mirror.contains_key(&twin)
                || sk.virtual_bones.as_ref().is_some_and(|v| v.contains_key(&twin)))
        {
            let track = format!("socket:{twin}");
            if !d.boxes.shapes.iter().any(|s| s.kind == BoxKind::Socket && s.name == track) {
                return Err(format!("missing mirrored track {track}"));
            }
        }
        if !self.offset.iter().all(|n| (-2048.0..=2048.).contains(n))
            || self.floor_gap.is_some_and(|n| !(0.0..=256.).contains(&n))
        {
            return Err("invalid offset or floor_gap".into());
        }
        if !(0.3..=10.).contains(&self.stun) {
            return Err("stun must last 0.3..10 seconds".into());
        }
        if let Some(s) = &self.struggle
            && (!(1..=64).contains(&s.inputs) || !(0.01..=0.99).contains(&s.fraction))
        {
            return Err("struggle needs 1..64 inputs and a fraction in 0.01..0.99".into());
        }
        if self.montages.is_empty()
            || !distinct(&self.montages)
            || !self.montages.iter().all(|k| d.fighter.montages.contains_key(k))
        {
            return Err("expected 1..16 distinct local montages".into());
        }
        if let Some(f) = &self.flight {
            if !(1.0..=2048.).contains(&f.radius)
                || !(0.01..=1.).contains(&f.minimum)
                || !(f.minimum..=1.).contains(&f.maximum)
                || !(0.01..=65535.).contains(&f.damage)
            {
                return Err("invalid flight radius, stun fractions or damage threshold".into());
            }
            hit(&f.hit).map_err(|why| format!("flight.hit: {why}"))?;
        }
        Ok(())
    }

    fn row(&self) -> Result<Props, String> {
        // Use the ordinary held group. Secondary hits deal damage and pause
        // while the attachment suppresses launch and extra stun until release.
        let mut row: Props = serde_json::from_value(json!({
            "StateInfo":{
                "Group":"StateGroups::NewEnumerator12",
                "BlockerGroups":["StateGroups::NewEnumerator3","StateGroups::NewEnumerator12"],
                "BlockerBuffs":["Buff_StevenBubbleEnemy_C"],
                "BreakGroups":["StateGroups::NewEnumerator13"]
            },
            "DestroyBuffWhenOwnerDefeated":true,
            "DestroyOnInstigatorInterrupt":true,
            "StackDecayGate":true, "MaxStacks":1, "SpawnedStackCount":1,
            "AttachSocket":self.socket,
            "AttachOffset":{"Y":self.offset[0], "Z":self.offset[1]},
            "Stun":{
                "StunDuration":self.stun, "StunnedHitReaction":6,
                "CanStruggle":self.struggle.is_some(),
                "StruggleAmount":self.struggle.as_ref().map_or(0, |s| s.inputs),
                "MaxStruggleMult":self.struggle.as_ref().map_or(0.0, |s| s.fraction)
            },
            "TakenDamageMods":{
                "KnockBackModType":"BuffModType::NewEnumerator0", "KnockBackMod":0,
                "HitStunModType":"BuffModType::NewEnumerator0", "HitStunMod":0
            },
            "@allowed":self.montages, "@multiple":self.multiple,
            "@floor_gap":self.floor_gap
        }))
        .map_err(|e| e.to_string())?;
        if let Some(f) = &self.flight {
            let v = serde_json::from_value(json!(f)).map_err(|e| e.to_string())?;
            row.insert("@flight".into(), v);
        }
        Ok(row)
    }
}

impl Carry {
    fn check(&self, d: &CharData, holds: &[Hold]) -> Result<(), String> {
        let h = holds.get(self.hold).ok_or("capture.carry needs a declared hold index")?;
        if !h.montages.contains(&self.enter)
            || !h.montages.contains(&self.turn)
            || self.enter == self.turn
            || h.montages.contains(&self.exit)
            || !d.fighter.montages.contains_key(&self.exit)
            || !(0.0..d.fighter.montages[&self.enter].length).contains(&self.after)
            || !distinct(&self.pause_in)
            || !distinct(&self.continue_in)
            || self.continue_in.contains(&self.enter)
            || self.continue_in.contains(&self.turn)
            || !self.pause_in.iter().chain(&self.continue_in).all(|n| h.montages.contains(n))
        {
            return Err("capture.carry: invalid turn, exit, loop start or continuation montage".into());
        }
        Ok(())
    }
}

fn hit(p: &Props) -> Result<(), String> {
    for k in ["Damage", "KnockBackDirection"] {
        if !p.contains_key(k) {
            return Err(format!("missing {k}"));
        }
    }
    for (field, v) in p {
        let valid = match field.as_str() {
            "Damage" | "BaseKnockBack" | "HitStunMult" | "KnockBackScaling" | "KBI_Multiplier" => {
                v.as_f64().is_some_and(|n| (0.0..=65535.).contains(&n))
            }
            "HitPauseTime" => v.as_f64().is_some_and(|n| (0.0..=10.).contains(&n)),
            "KnockBackDirection" => v.as_obj().is_some_and(|a| {
                a.len() == 2
                    && ["X", "Y"]
                        .iter()
                        .all(|k| a.get(*k).and_then(Value::as_f64).is_some_and(|n| (-65535.0..=65535.).contains(&n)))
            }),
            "HitReaction" => v.as_f64().is_some_and(|n| (0.0..=6.).contains(&n) && n % 1. == 0.),
            "AttackDecayType" => v.as_f64().is_some_and(|n| (0.0..=5.).contains(&n) && n % 1. == 0.),
            "AttackDecayName" | "OnHitSound" => v.as_str().is_some_and(super::super::equipment::cue_name),
            _ => false,
        };
        if !valid {
            return Err(format!("unsupported or invalid {field}"));
        }
    }
    Ok(())
}

pub(crate) fn notify(class: &str, p: &Props) -> Result<(), String> {
    match class {
        "@release" if p.is_empty() => Ok(()),
        "@held_hit" if p.len() == 2 && p.get("Release").and_then(Value::as_bool).is_some() => {
            hit(p.get("Hit").and_then(Value::as_obj).ok_or("@held_hit needs Hit")?)
        }
        _ => Err(format!("{class}: unexpected or missing fields")),
    }
}

fn grant(row: &mut Props, key: &str, m: Option<&str>, holds: &[Hold]) -> Result<(), String> {
    let Some(name) = row.get("AppliedBuffs").and_then(Value::as_str).filter(|n| local(n)) else { return Ok(()) };
    let i = usize::from(name.as_bytes()[6] - b'0');
    let hold = holds.get(i).ok_or_else(|| format!("{name} needs capture.holds[{i}]"))?;
    if !m.is_some_and(|n| hold.montages.iter().any(|k| k == n))
        || row.get("ApplyBuffEnemy?") != Some(&Value::Bool(true))
        || row.get("ApplyBuffHit?") != Some(&Value::Bool(true))
        || row.get("ApplyBuffSelf?") == Some(&Value::Bool(true))
        || row.get("ApplyBuffAlly?") == Some(&Value::Bool(true))
        || row.get("StackCount").is_some_and(|n| n.as_f64() != Some(1.0))
        || !row.get("BuffDuration").and_then(Value::as_f64).is_some_and(|n| (0.05..=10.).contains(&n))
    {
        return Err(format!(
            "{name}: expected an allowed melee montage and a single enemy hit grant for 0.05..10 seconds"
        ));
    }
    row.insert("AppliedBuffs".into(), Value::Str(class(key, i)));
    Ok(())
}

fn link(key: &str, config: Option<&Capture>, m: Option<&str>, cls: &str, p: &mut Props) -> Result<(), String> {
    let holds = config.map_or(&[][..], |c| c.holds.as_slice());
    if matches!(cls, "@held_hit" | "@release")
        && !m.is_some_and(|n| holds.iter().any(|h| h.montages.iter().any(|k| k == n)))
    {
        return Err(format!("{cls} needs a declared hold montage"));
    }
    if p.get("Buff").and_then(Value::as_str) == Some(SLOW) {
        if cls != "AnimNotify_ApplyBuff_C"
            || m.is_none()
            || config.and_then(|c| c.slow).is_none()
            || p.get("BuffSelf") != Some(&Value::Bool(true))
            || p.get("BuffAllAllies") == Some(&Value::Bool(true))
            || p.get("DestroyBuffsOnNotifyEnd") != Some(&Value::Bool(true))
            || !p.get("BuffDuration").and_then(Value::as_f64).is_some_and(|n| (0.01..=10.).contains(&n))
        {
            return Err("@carry_slow needs capture.slow, a self timer and notify-end cleanup".into());
        }
        p.insert("Buff".into(), Value::Str(format!("@status.{key}.#carry_slow")));
    }
    if let Some(Value::Obj(packet)) = p.get_mut("OnHitBuffs")
        && let Some(Value::Arr(rows)) = packet.get_mut("OnHitBuffs")
    {
        let melee = matches!(cls, "AnimNotify_Hitframe_C" | super::super::settings::SCALED_HIT);
        for row in rows {
            if let Value::Obj(r) = row {
                grant(r, key, m.filter(|_| melee), holds)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn install(config: Option<Capture>, d: &mut CharData) -> Result<(), String> {
    if let Some(c) = &config {
        if !(1..=8).contains(&c.holds.len()) {
            return Err("capture needs 1..8 holds".into());
        }
        for (i, h) in c.holds.iter().enumerate() {
            h.check(d).map_err(|e| format!("capture.holds[{i}]: {e}"))?;
        }
        if let Some(carry) = &c.carry {
            carry.check(d, &c.holds)?;
            let mut p: Props = serde_json::from_value(json!(carry)).map_err(|e| e.to_string())?;
            p.insert("class".into(), Value::Str(class(&d.key, carry.hold)));
            d.fighter.pawn.insert(CARRY.into(), Value::Obj(p));
        }
        let rows = d.fighter.buffs.as_mut().ok_or("capture needs status")?;
        if let Some(speed) = c.slow {
            if !(0.01..=1.).contains(&speed) {
                return Err("capture.slow outside 0.01..1".into());
            }
            let p = serde_json::from_value(json!({
                "StateInfo":{"Group":"StateGroups::NewEnumerator0"},
                "DestroyBuffWhenOwnerDefeated":true, "CanRefresh":true,
                "StackDecayGate":true, "MaxStacks":1, "SpawnedStackCount":1,
                "SpeedModType":"BuffModType::NewEnumerator2", "SpeedMod":speed
            }))
            .map_err(|e| e.to_string())?;
            rows.insert(format!("@status.{}.#carry_slow", d.key), p);
        }
        for (i, h) in c.holds.iter().enumerate() {
            rows.insert(class(&d.key, i), h.row()?);
        }
        d.fighter.pawn.insert(CAPTURE.into(), Value::Bool(true));
    }
    let f = &mut d.fighter;
    let montage = f.montages.iter_mut().map(|(key, m)| (key, Some(key.as_str()), &mut m.notifies));
    let actors = f.actor_montages.iter_mut().flat_map(Map::iter_mut).map(|(k, m)| (k, None, &mut m.notifies));
    let seq = f
        .seq_notifies
        .iter_mut()
        .flat_map(Map::iter_mut)
        .chain(d.def.seq_notifies.iter_mut())
        .map(|(k, v)| (k, None, v));
    for (key, m, list) in montage.chain(actors).chain(seq) {
        for (i, n) in list.iter_mut().enumerate() {
            link(&d.key, config.as_ref(), m, &n.cls, &mut n.p).map_err(|e| format!("{key}.notifies[{i}]: {e}"))?;
        }
    }
    Ok(())
}
