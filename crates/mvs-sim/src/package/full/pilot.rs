//! A shot steered while its creator plays one of the control montages.
//! Acceleration, self-contact and sphere overlaps open on separate clocks.
//! The guest handles attachment and the child drop at BeginPlay and EndPlay.
use super::{decisions, objects, relay, steering::Steering};
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile, ProjectileExt, ProjectileId,
        projectile::{hit_shapes, lifetime_at},
        scripted::PilotState,
    },
    combat::{
        HitPacket,
        elem::end_actor_children,
        hits::{reflecting_projectiles, refused_ally_hit},
        phases::{give_vbuf, victim_pose},
    },
    events::{Event, SoundKey},
    fighter::{
        FighterId,
        anim::{
            MontageSlot,
            grouped::{active_instance, stop_grouped},
            montages::{montage_is_active, slot_name, start_montage, stop_dash_montage, stop_montage},
        },
        invulnerable,
    },
    registry::props::flag,
};
use mvs_anim::montage::PROXY_NONE;
use mvs_data::{CharData, Props};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pilot {
    control: Vec<String>,
    turn: Real,
    acceleration: Real,
    accelerate_after: u16,
    aim: Option<[Real; 3]>,
    sphere_after: u16,
    lifetime: Real,
    collision: Option<Collision>,
    /// Damage, base knockback and scaling for clanks, area hits and the
    /// next reflection. The contact boxes retain the parent's scaled hit.
    reflected: Option<[Real; 3]>,
    radius: Real,
    #[serde(default)]
    feedback: Feedback,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Collision {
    after: u16,
    montage: String,
    hit: Props,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Feedback {
    pub(crate) launch: Option<String>,
    /// Key tag, start event and stop event. The instance sequence completes the key.
    pub(crate) looping: Option<[String; 3]>,
    pub(crate) impact: Option<String>,
    pub(crate) explosion: Option<(String, Real)>,
}

impl Feedback {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let label =
            |s: &str| !s.trim().is_empty() && s.len() <= 192 && !s.contains('#') && !s.chars().any(char::is_control);
        let key = |s: &str| s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'));
        let event = super::equipment::cue_name;
        if self.launch.iter().chain(&self.impact).any(|s| !event(s))
            || self.looping.as_ref().is_some_and(|[tag, start, stop]| {
                !label(tag)
                    || !key(tag)
                    || !event(start)
                    || !event(stop)
                    || start == stop
                    || start.starts_with("pkg_") != stop.starts_with("pkg_")
            })
            || self.explosion.as_ref().is_some_and(|(name, scale)| !label(name) || !(0.0001..=1000.).contains(scale))
        {
            return Err("shot feedback needs event names, distinct loop start and stop, and a positive scale".into());
        }
        Ok(())
    }

    fn loop_event(&self, w: &World, id: ProjectileId, start: bool) -> Option<Event> {
        let [tag, play, stop] = self.looping.as_ref()?;
        let p = w.actors.projectiles.get(id)?;
        let fighter = w.fighters.get(sound_owner(p, play)?)?.id;
        let key = SoundKey { tag: w.names.get(tag)?, n: p.seq };
        Some(if start {
            Event::SoundStart { fighter, key, ev: w.names.get(play)? }
        } else {
            Event::SoundStop { fighter, key, ev: w.names.get(stop), fade: None, curve: None, cut: false }
        })
    }

    pub(crate) fn start(&self, w: &mut World, id: ProjectileId) {
        if let Some(name) = &self.launch {
            sound(w, id, name);
        }
        if let Some(event) = self.loop_event(w, id, true) {
            w.events.push(event);
        }
    }

    pub(crate) fn stop(&self, w: &mut World, id: ProjectileId) {
        if let Some(event) = self.loop_event(w, id, false) {
            w.events.push(event);
        }
    }

    /// Separate from stop so a reset can silence a shot without an impact.
    pub(crate) fn end(&self, w: &mut World, id: ProjectileId) {
        if w.scratch.reset_pass {
            return;
        }
        if let Some((name, scale)) = &self.explosion
            && let Some(p) = w.actors.projectiles.get(id)
            && let Some(f) = p.owner.and_then(|f| w.fighters.get(f))
            && let Some(vfx) = w.names.get(name)
        {
            w.events.push(Event::ProjectileDeath {
                cls: p.cls,
                fighter: f.id,
                vfx: Some(vfx),
                x: p.x,
                y: p.y,
                ox: 0.,
                rot: [0.; 3],
                scale: *scale,
                tint: None,
                to: None,
            });
        }
        if let Some(name) = &self.impact {
            sound(w, id, name);
        }
    }
}

/// Native posts follow GetOwner. A local sample always uses this shot's
/// creator, even for the stop action after an enemy reflection.
pub(crate) fn sound_owner(p: &Projectile, event: &str) -> Option<FighterId> {
    if event.starts_with("pkg_")
        && let ProjectileExt::ScriptedShot(s) = &p.ext
    {
        return Some(s.entity.creator);
    }
    p.owner
}

pub(crate) fn sound(w: &mut World, id: ProjectileId, event: &str) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(f) = sound_owner(p, event).and_then(|f| w.fighters.get(f)) else { return };
    let Some(ev) = w.names.get(event) else { return };
    w.events.push(Event::Sound { fighter: f.id, ev, x: Some(p.x), y: Some(p.y), hit: None, pooled: false, key: None });
}

impl Pilot {
    pub(crate) fn validate(&self, d: &CharData, role: u8) -> Result<(), String> {
        let shot = d
            .fighter
            .actors
            .as_ref()
            .and_then(|a| a.get(&format!("@shot:{role}")))
            .ok_or_else(|| format!("pilot requires a declared shot {role}"))?;
        if !(1..=32).contains(&self.control.len())
            || self
                .control
                .iter()
                .enumerate()
                .any(|(i, m)| self.control[..i].contains(m) || !d.fighter.montages.contains_key(m))
        {
            return Err("pilot.control needs 1..32 distinct fighter montages".into());
        }
        self.drive(true, i32::MAX).check(d)?;
        if self.turn <= 0.
            || self.accelerate_after > 3600
            || self.sphere_after > 3600
            || !(0.001..=60.).contains(&self.lifetime)
            || !(0.01..=65535.).contains(&self.radius)
        {
            return Err("pilot turn, delays, lifetime or radius out of range".into());
        }
        if let Some(stats) = self.reflected
            && (!flag(&shot.p, "CanBeReflected") || stats.into_iter().any(|v| !(0. ..=65535.).contains(&v)))
        {
            return Err("pilot.reflected needs a reflectable shot and bounded damage and knockback".into());
        }
        if let Some(c) = &self.collision {
            if c.after > 3600 || self.control.contains(&c.montage) || !d.fighter.montages.contains_key(&c.montage) {
                return Err("pilot.collision needs a bounded delay and a distinct fighter montage".into());
            }
            objects::check_fields("pilot.collision.hit", "shot_hit", &c.hit)?;
            if !flag(&c.hit, "ForceKnockback") || !c.hit.contains_key("BaseKnockBack") {
                return Err("pilot.collision.hit needs ForceKnockback and BaseKnockBack".into());
            }
        }
        self.feedback.validate()
    }

    fn drive(&self, active: bool, age: i32) -> Steering {
        Steering::Drive {
            turn: active.then_some(self.turn),
            acceleration: if age > i32::from(self.accelerate_after) { self.acceleration } else { 0. },
            aim: self.aim,
        }
    }
}

fn state(p: &Projectile) -> Option<&PilotState> {
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return None };
    s.pilot.as_deref()
}

fn state_mut(w: &mut World, id: ProjectileId) -> Option<&mut PilotState> {
    let ProjectileExt::ScriptedShot(s) = &mut w.actors.projectiles.get_mut(id)?.ext else { return None };
    s.pilot.as_deref_mut()
}

pub(crate) fn packet(p: &Projectile) -> Option<&HitPacket> {
    Some(&state(p)?.packet)
}

pub(crate) fn packet_mut(p: &mut Projectile) -> &mut HitPacket {
    if let ProjectileExt::ScriptedShot(s) = &mut p.ext
        && let Some(pilot) = &mut s.pilot
    {
        return &mut pilot.packet;
    }
    &mut p.hit
}

pub(crate) fn overlaps_live(p: &Projectile) -> bool {
    !p.sphere_3d || state(p).is_none_or(|s| p.age > s.sphere_at)
}

pub(crate) fn begin(w: &mut World, id: ProjectileId) {
    let Some(cfg) = decisions::pilot(w, ActorRef::Projectile(id)) else { return };
    let (life, sphere_at, feedback) = (cfg.lifetime, i32::from(cfg.sphere_after), cfg.feedback.clone());
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let expires_at = lifetime_at(p, life, 1);
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    s.pilot = Some(Box::new(PilotState { sphere_at, expires_at, packet: p.hit.clone(), ..Default::default() }));
    feedback.start(w, id);
}

fn owner_contact(w: &mut World, id: ProjectileId, owner: FighterId) -> bool {
    if w.fighter(owner).life.dead > 0. {
        return false;
    }
    let Some(pose) = victim_pose(w, owner) else { return false };
    let mut shapes = Vec::new();
    hit_shapes(w, w.actors.projectiles.get(id).expect("live shot"), &mut shapes);
    let hit = crate::combat::hit::hurt_hit(w, owner, &shapes, &pose).is_some();
    give_vbuf(w, pose);
    hit
}

// Opening the gate during a continuing overlap must not count as a new contact.
fn entered(s: &mut PilotState, over: bool, age: i32, after: u16) -> bool {
    let prior = std::mem::replace(&mut s.owner_over, over);
    over && !prior && !s.reflected && age > i32::from(after)
}

/// After movement, before advancing the guest. The initial lifetime runs
/// independently of a later reflection's replacement lifespan.
pub(crate) fn step(w: &mut World, id: ProjectileId) -> bool {
    let a = ActorRef::Projectile(id);
    let Some(p) = w.actors.projectiles.get(id) else { return false };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return false };
    let Some(pilot) = s.pilot.as_deref() else { return false };
    let age = p.age;
    let expired = age >= pilot.expires_at;
    let Some(f) = p.owner.filter(|&f| w.fighters.contains(f)) else { return expired };
    let free_of_creator = pilot.reflected || f != s.entity.creator;
    let Some(cfg) = decisions::pilot(w, a) else { return expired };
    let controlled = active_instance(w, f).is_some_and(|slot| {
        let name = slot_name(w, f, slot);
        cfg.control.iter().any(|m| w.names.get(m) == Some(name))
    });
    let drive = cfg.drive(controlled, age);
    if let Some(after) = cfg.collision.as_ref().map(|c| c.after)
        && overlaps_live(p)
    {
        let over = owner_contact(w, id, f);
        // Continue recording the new owner's overlap even after a transfer.
        if state_mut(w, id).is_some_and(|s| entered(s, over, age, after))
            && !free_of_creator
            && !reflecting_projectiles(w, f)
            && let Some(c) = decisions::pilot(w, a).and_then(|cfg| cfg.collision.as_ref())
            && let Some(m) = w.names.get(&c.montage)
        {
            if !invulnerable(w, f) {
                let hit = HitPacket::from_props(&w.names, &c.hit, None);
                refused_ally_hit(w, f, f, &hit, false, a);
            }
            start_montage(w, f, m, &PROXY_NONE, None);
            w.fighter_mut(f).charge.begin_attack = false;
            return true;
        }
    }
    if !free_of_creator {
        drive.apply(w, f, a, None);
    }
    expired
}

fn release(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return };
    let f = s.entity.creator;
    let Some(cfg) = decisions::pilot(w, ActorRef::Projectile(id)) else { return };
    if !w.fighters.contains(f)
        || !cfg.control.iter().any(|m| w.names.get(m).is_some_and(|n| montage_is_active(w, f, n)))
    {
        return;
    }
    match active_instance(w, f) {
        Some(MontageSlot::Main) => stop_montage(w, f, Some(0.), None),
        Some(MontageSlot::Dash) => stop_dash_montage(w, f, 0.),
        Some(other) => {
            let name = slot_name(w, f, other);
            stop_grouped(w, f, Some(name), 0.);
        }
        None => {}
    }
}

pub(crate) fn hit_enemy(w: &mut World, id: ProjectileId, f: FighterId) {
    if let Some(s) = state_mut(w, id) {
        s.hit = Some(ActorRef::Fighter(f));
    }
}

pub(crate) fn blocked(w: &mut World, id: ProjectileId, by: ActorRef) {
    if let Some(s) = state_mut(w, id) {
        s.blocker = Some(by);
    }
}

pub(crate) fn reflected(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(cfg) = decisions::pilot(w, a) else { return };
    let stats = cfg.reflected;
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    let Some(pilot) = s.pilot.as_deref_mut() else { return };
    pilot.packet = p.hit.clone();
    if let Some([damage, base, scale]) = stats {
        pilot.packet.damage = Some(damage);
        pilot.packet.base_knock_back = Some(base);
        pilot.packet.knock_back_scaling = Some(scale);
    }
}

pub(crate) fn multicast(w: &mut World, a: ActorRef, _: FighterId, _: bool) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    let Some(pilot) = s.pilot.as_deref_mut() else { return };
    pilot.reflected = true;
    if p.owner != Some(s.entity.creator) {
        release(w, id);
    }
}

/// Before the terminal guest callback. A reset still needs the matching stop.
pub(crate) fn end(w: &mut World, id: ProjectileId) {
    let a = ActorRef::Projectile(id);
    let Some(feedback) = decisions::pilot(w, a).map(|p| p.feedback.clone()) else { return };
    if !w.scratch.reset_pass {
        end_actor_children(w, a);
        release(w, id);
        feedback.end(w, id);
    }
    feedback.stop(w, id);
}

/// After the guest has dropped its child. Resolve the area against the
/// current team, skipping the direct hit and the blocker. Pending contacts
/// must still see the boxes' original packet when the area loop finishes.
pub(crate) fn blast(w: &mut World, id: ProjectileId) {
    let a = ActorRef::Projectile(id);
    let Some(radius) = decisions::pilot(w, a).map(|p| p.radius) else { return };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let Some(s) = state(p) else { return };
    let ignore = [s.blocker, s.hit, Some(a)];
    let hit = s.packet.clone();
    let boxes = std::mem::replace(&mut p.hit, hit.clone());
    relay::explode(w, id, &ignore, radius, &hit, None);
    if let Some(p) = w.actors.projectiles.get_mut(id) {
        p.hit = boxes;
    }
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData) -> Pilot {
    use crate::{
        fighter::common::latent_frames,
        math::to_int32,
        registry::props::{num, obj},
    };
    let p = &d.fighter.actors.as_ref().unwrap()["JerryRocket_C"].p;
    let ticks = |seconds| u16::try_from(to_int32(latent_frames(seconds))).unwrap();
    let drive = super::steering::reference(d).into_iter().find(|(k, _)| *k == "DriveControlledAccel").unwrap().1;
    let Steering::Drive { turn: Some(turn), acceleration, aim } = drive else { unreachable!() };
    Pilot {
        control: vec!["Tom_and_Jerry_Rocket_Air_Montage".into(), "Tom_and_Jerry_Rocket_Ground_Montage".into()],
        turn,
        acceleration,
        aim,
        accelerate_after: ticks(0.4),
        sphere_after: ticks(0.1),
        lifetime: num(p, "InitialLifeSpan").unwrap(),
        collision: Some(Collision {
            after: ticks(1.),
            montage: "Tom_and_Jerry_Rocket_NoJerry_Hit_Montage".into(),
            hit: obj(p, "TomSelfHitDamage").unwrap().clone(),
        }),
        reflected: Some([18., 1650., 18.]),
        radius: 200.,
        feedback: Feedback {
            launch: Some("sfx_cha_tomandjerry_rocket_launch".into()),
            looping: Some([
                "jerryrocket".into(),
                "sfx_cha_tomandjerry_rocket_loop".into(),
                "sfx_cha_tomandjerry_rocket_loop_stop".into(),
            ]),
            impact: Some("sfx_cha_tomandjerry_rocket_hit".into()),
            explosion: Some(("PS_TomJerryRocket_Explosion".into(), 0.5)),
        },
    }
}
