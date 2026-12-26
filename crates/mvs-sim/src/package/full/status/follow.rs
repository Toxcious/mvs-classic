//! Scoped perk markers and a timed ally bonus. The grant's owner, duration
//! and hit counter live in the regular buff arena, including over rollback.
use super::base;
use crate::{
    Real, World,
    actors::ActorRef,
    combat::{
        BuffClass, BuffExt, BuffRef,
        buffs::{buff, buff_mut, buff_of, end_buff, hit_count, spawn_buff, stack_buff},
        pop_text::{GraphPopText, pop_text_on},
    },
    fighter::{
        FighterId,
        common::{buff_def, latent_frames},
    },
    math::to_int32,
    names::Name,
    registry::{BuffEntry, Registry, RegistryError, props::num},
};
use mvs_data::{CharData, Props, Value, fighter::Map};
use serde::{Deserialize, Serialize};

pub(super) const PULL: &str = "@pull";
pub(super) const SPLIT: &str = "@split";
pub(super) const GRANT: &str = "@follow_hit";
const SHARED_GRANT: &str = "@shared_follow";
pub(super) const SPEED: &str = "Buff_SpeedUp_C";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Follow {
    // One policy per class. Every granting body in this package uses it.
    #[serde(default)]
    shared_grant: bool,
    duration: f64,
    speed_duration: Option<f64>,
    delay: f64,
    limit: u16,
    max_stacks: u16,
    damage: f64,
    knockback: f64,
    icon: Option<String>,
    start_text: Option<String>,
    hit_text: Option<String>,
}

// Prebind the role to its package's name. Script and actor callers need
// only the owner, never an arbitrary buff class from guest input.
pub(super) fn scope(d: &mut CharData, role: &str) -> String {
    let class = format!("@status.{}.#{}", d.key, &role[1..]);
    d.fighter.pawn.insert(role.to_owned(), Value::Str(class.clone()));
    class
}

impl Follow {
    pub(super) fn install(self, d: &mut CharData, rows: &mut Map<Props>) -> Result<(), String> {
        let mut p = base();
        if !(0.001..=600.0).contains(&self.duration) {
            return Err("status.follow.duration expected 0.001..600 seconds".into());
        }
        if !(0.001..self.duration).contains(&self.delay)
            || crate::math::narrow(self.delay) >= crate::math::narrow(self.duration)
        {
            return Err("status.follow.delay expected 0.001 seconds or more and less than duration".into());
        }
        if self.limit == 0 || self.limit > self.max_stacks {
            return Err("status.follow.limit expected 1..max_stacks".into());
        }
        if let Some(duration) = self.speed_duration {
            if !(0.001..=600.0).contains(&duration) {
                return Err("status.follow.speed_duration expected 0.001..600 seconds".into());
            }
            if !rows.contains_key(SPEED) {
                return Err(format!("status.follow.speed_duration requires {SPEED} in status.shared"));
            }
            p.insert("@speed_duration".into(), Value::Num(duration));
        }
        if !(0.0..=65535.0).contains(&self.damage) || !(0.0..=100.0).contains(&self.knockback) {
            return Err("status.follow expected damage in 0..65535 and knockback in 0..100".into());
        }
        let mods = [
            ("DamageMod".into(), Value::Num(self.damage)),
            ("DamageModType".into(), Value::Str("BuffModType::NewEnumerator1".into())),
            ("KnockBackMod".into(), Value::Num(self.knockback)),
            ("KnockBackModType".into(), Value::Str("BuffModType::NewEnumerator2".into())),
        ];
        p.insert("DealtDamageMods".into(), Value::Obj(mods.into()));
        p.insert("BuffDuration".into(), Value::Num(self.duration));
        p.insert("CanStack".into(), Value::Bool(true));
        p.insert("MaxStacks".into(), Value::Num(self.max_stacks.into()));
        let delay = latent_frames(crate::math::narrow(self.delay));
        p.insert("@delay".into(), Value::Num(f64::from(delay)));
        p.insert("@limit".into(), Value::Num(self.limit.into()));
        for (field, value) in [("icon", self.icon), ("start_text", self.start_text), ("hit_text", self.hit_text)] {
            if let Some(id) = value {
                if id.is_empty() || id.len() > 128 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                    return Err(format!("status.follow.{field} expected a material or text key"));
                }
                p.insert(format!("@{field}"), Value::Str(id));
            }
        }
        if self.shared_grant {
            d.fighter.pawn.insert(SHARED_GRANT.into(), Value::Bool(true));
        }
        rows.insert(scope(d, GRANT), p);
        Ok(())
    }
}

pub(crate) fn supports_follow(d: &CharData) -> bool {
    d.fighter.pawn.contains_key(GRANT)
}

fn class(w: &World, owner: FighterId, role: &str) -> Option<Name> {
    let d = w.char_data(owner);
    w.names.get(d.fighter.pawn.get(role)?.as_str()?)
}

pub(crate) fn pull(w: &World, owner: FighterId) -> bool {
    class(w, owner, PULL).is_some_and(|c| buff_of(w, owner, c).is_some())
}

pub(crate) fn split(w: &World, owner: FighterId) -> bool {
    class(w, owner, SPLIT).is_some_and(|c| buff_of(w, owner, c).is_some())
}

pub(crate) fn grant_follow(w: &mut World, owner: FighterId, ally: FighterId) {
    if owner == ally || w.fighter(ally).life.is_minion || w.fighter(ally).team.team != w.fighter(owner).team.team {
        return;
    }
    let Some(c) = class(w, owner, GRANT) else { return };
    let Some(p) = w.char_data(owner).fighter.buffs.as_ref().and_then(|rows| rows.get(w.names.str(c))) else { return };
    let Some(duration) = num(p, "BuffDuration") else { return };
    let speed = num(p, "@speed_duration");
    spawn_buff(w, ally, c, duration, Some(0), Some(owner), true, None);
    if let Some(seconds) = speed {
        spawn_buff(w, ally, crate::name!("Buff_SpeedUp_C"), seconds, Some(0), Some(owner), true, None);
    }
}

fn shared(w: &World, owner: FighterId) -> bool {
    w.char_data(owner).fighter.pawn.get(SHARED_GRANT).and_then(Value::as_bool) == Some(true)
}

fn sent_by(w: &World, b: BuffRef, owner: FighterId) -> bool {
    buff(w, b).is_some_and(|x| matches!(x.ext, BuffExt::PackageHitCounter {sender:Some(sender),..} if sender == owner))
}

// SweepBuffState reuses the active class on this ally. In isolated mode
// reject both an outstanding grant from another sender (even after its
// body died) and a live carrier whose bonus has already timed out.
pub(crate) fn accepts_follow(w: &World, owner: FighterId, ally: FighterId) -> bool {
    let Some(c) = class(w, owner, GRANT) else { return false };
    if shared(w, owner) {
        return true;
    }
    if buff_of(w, ally, c).is_some_and(|b| !sent_by(w, b, owner)) {
        return false;
    }
    !super::super::follow::grant_carried(w, owner, ally)
}

fn grant(w: &World, owner: FighterId, ally: FighterId) -> Option<BuffRef> {
    let b = buff_of(w, ally, class(w, owner, GRANT)?)?;
    (shared(w, owner) || sent_by(w, b, owner)).then_some(b)
}

pub(crate) fn has_follow(w: &World, owner: FighterId, ally: FighterId) -> bool {
    grant(w, owner, ally).is_some()
}

pub(crate) fn add_follow_stack(w: &mut World, owner: FighterId, ally: FighterId) {
    if let Some(b) = grant(w, owner, ally) {
        stack_buff(w, ally, b, 1.0);
    }
}

// Physical retrieval removes the class in shared mode (@1128).
// The speed bonus always runs on its own timer.
pub(crate) fn release_follow(w: &mut World, owner: FighterId, ally: FighterId) {
    if let Some(b) = grant(w, owner, ally) {
        end_buff(w, ally, b);
    }
}

// Script retirement can only clean up the retiring sender's grant.
pub(crate) fn remove_follow(w: &mut World, owner: FighterId, ally: FighterId) {
    if let Some(b) = grant(w, owner, ally)
        && sent_by(w, b, owner)
    {
        end_buff(w, ally, b);
    }
}

struct Bonus;

fn settings(w: &World, b: BuffRef) -> Option<&Props> {
    buff_def(w, ActorRef::Fighter(b.fighter), buff(w, b)?.cls)
}

impl hit_count::Rules for Bonus {
    fn begin(w: &mut World, _: FighterId, b: BuffRef, by: Option<FighterId>, _: Option<Real>) {
        let Some(sender) = by else { return };
        let Some(delay) = settings(w, b).and_then(|p| num(p, "@delay")) else { return };
        if let Some(x) = buff_mut(w, b) {
            x.ext = BuffExt::PackageHitCounter { delay: to_int32(delay), bound: false, sender: Some(sender) };
        }
    }

    fn state(w: &mut World, b: BuffRef) -> Option<(&mut i32, &mut bool)> {
        let BuffExt::PackageHitCounter { delay, bound, .. } = &mut buff_mut(w, b)?.ext else { return None };
        Some((delay, bound))
    }

    fn limit(w: &World, b: BuffRef) -> Real {
        settings(w, b).and_then(|p| num(p, "@limit")).expect("checked hit counter")
    }

    fn icon(w: &World, b: BuffRef) -> Option<(Name, Name)> {
        let icon = settings(w, b)?.get("@icon")?.as_str()?;
        Some((buff(w, b)?.cls, w.names.get(icon)?))
    }

    fn pop(w: &mut World, f: FighterId, b: BuffRef, hit: bool) {
        let field = if hit { "@hit_text" } else { "@start_text" };
        let Some(text_key) = settings(w, b).and_then(|p| p.get(field)?.as_str()).and_then(|id| w.names.get(id)) else {
            return;
        };
        pop_text_on(
            w,
            f,
            &GraphPopText {
                text_key,
                lifetime: 0.5,
                color: [1.0; 4],
                location: [0.0, 0.0, 200.0],
                space: 3,
                scale: 1.0,
                justification: 1,
                queued: true,
                ..Default::default()
            },
        );
    }
}

pub(super) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.buffs.enter(GRANT, BuffEntry::new(BuffClass::PackageHitCounter, hit_count::hooks::<Bonus>()))?;
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(feature = "package-parity")]
impl super::Status {
    pub(in crate::package::full) fn project_companion(d: &CharData) -> Self {
        let rows = d.fighter.buffs.as_ref().unwrap();
        let actors = d.fighter.actors.as_ref().unwrap();
        let actor = &actors["Jerry_SpawnedActor_C"].p;
        let other = &actors["Jerry_SpawnedActor_TempInvincibility_C"].p;
        for field in ["Buff Duration", "SpeedBuffDuration"] {
            assert_eq!(actor[field], other[field]);
        }
        let source = &rows["Buff_Cheese_C"];
        assert_eq!(source["CanStack"].as_bool(), Some(true));
        let mods = source["DealtDamageMods"].as_obj().unwrap();
        assert_eq!(mods["DamageModType"].as_str(), Some("BuffModType::NewEnumerator1"));
        assert_eq!(mods["KnockBackModType"].as_str(), Some("BuffModType::NewEnumerator2"));
        let shared = rows
            .keys()
            .filter(|name| {
                // Damage becomes the local counter below. The pull uses the
                // shared component movement, never a status grant.
                !matches!(name.as_str(), "Buff_Cheese_C" | "Buff_MoveToPosition_LassoGrapple_C")
            })
            .cloned()
            .collect();
        let follow = Follow {
            // Pickup's DoOnce is per actor. The trap checks and stacks
            // the one class on its teammate, independent of sender.
            shared_grant: true,
            duration: actor["Buff Duration"].as_f64().unwrap(),
            speed_duration: Some(actor["SpeedBuffDuration"].as_f64().unwrap()),
            max_stacks: u16::try_from(to_int32(num(source, "MaxStacks").unwrap())).unwrap(),
            damage: mods["DamageMod"].as_f64().unwrap(),
            knockback: mods["KnockBackMod"].as_f64().unwrap(),
            delay: 0.1, // ReceiveBeginPlay @2191
            limit: 4,   // AddStack @2319
            icon: Some("MI_State_CheeseBuff".into()),
            start_text: Some("07DD8CEB405E51012D83F59BCC90C331".into()),
            hit_text: Some("32E15E3246812A63326477BE9959BC7B".into()),
        };
        Self {
            shared,
            size: None,
            on_hit: None,
            threshold: None,
            follow: Some(follow),
            rescue: None,
            empower: None,
            markers: Map::new(),
            effects: Map::new(),
            counter_icon: None,
            perks: d.perks.as_ref().unwrap().perks.clone(),
        }
    }
}
