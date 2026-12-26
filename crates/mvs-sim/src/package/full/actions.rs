//! Author-defined shared actor behaviors. Actor defaults and collision shapes live in the
//! owner's validated class table. Per-instance state stays in the ordinary actor arenas.
use crate::{
    World,
    actors::{
        ActorClass, Projectile, ProjectileClass, ProjectileExt, ProjectileId, WorldActorClass, WorldActorState,
        classes::registered_role, ground_wave, healing_pickup, projectile, throw,
    },
    combat::defense::end_rage,
    events::{Event, SoundKey},
    fighter::FighterId,
    name,
    names::Name,
    package::LIVE_ACTORS,
    registry::{
        ActorEntry, ActorHooks, Registry, RegistryError,
        entries::ProjectileHooks,
        props::{name_of, num},
    },
    world::Actors,
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Actions {
    throw: Option<Throw>,
    heavy: Option<Throw>,
    burst: Option<Burst>,
    pickup: Option<Pickup>,
    wave: Option<Wave>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Throw {
    heal_seconds: f64,
    heal_amount: f64,
    hit_voice: Option<Voice>,
    #[serde(default)]
    flight: String,
    #[serde(default)]
    impact: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Voice {
    alias: String,
    chance: f64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Burst {
    end_charge: bool,
    #[serde(default)]
    activate: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pickup {
    ally_seconds: f64,
    enemy_seconds: f64,
    lifetime: f64,
    spread: f64,
    spin: f64,
    upward: f64,
    #[serde(default)]
    appear: String,
    #[serde(default)]
    collect: String,
    #[serde(default)]
    collect_fx: String,
    #[serde(default)]
    timeout: String,
    #[serde(default)]
    timeout_fx: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Wave {
    interval: f64,
    linger: f64,
}

fn number(p: &mut Props, field: &str, v: f64, min: f64, max: f64) -> Result<(), String> {
    if !(min..=max).contains(&v) {
        return Err(format!("{field} expected {min}..{max}"));
    }
    p.insert(format!("@{field}"), Value::Num(v));
    Ok(())
}

fn cue(p: &mut Props, field: &str, s: String) -> Result<(), String> {
    if s.len() > 256 || s.chars().any(char::is_control) {
        return Err(format!("{field} expected an event name of at most 256 bytes"));
    }
    p.insert(format!("@{field}"), Value::Str(s));
    Ok(())
}

fn declare<T>(
    d: &mut CharData,
    key: &str,
    v: Option<T>,
    compile: impl FnOnce(&mut Props, T) -> Result<(), String>,
) -> Result<(), String> {
    let obj = d.fighter.actors.as_mut().and_then(|a| a.get_mut(key));
    match (obj, v) {
        (Some(obj), Some(settings)) => compile(&mut obj.p, settings).map_err(|why| format!("actions.{key}.{why}")),
        (Some(_), None) => Err(format!("actions.{key} missing actor settings")),
        (None, Some(_)) => Err(format!("actions.{key} missing actor definition")),
        (None, None) => Ok(()),
    }
}

fn projectile_rules(p: &mut Props, a: Throw) -> Result<(), String> {
    number(p, "heal_seconds", a.heal_seconds, 0.001, 600.)?;
    number(p, "heal_amount", a.heal_amount, 0., 65535.)?;
    if let Some(vo) = a.hit_voice {
        if vo.alias.is_empty() {
            return Err("hit_voice.alias cannot be empty".into());
        }
        cue(p, "hit_voice", vo.alias)?;
        number(p, "voice_chance", vo.chance, 0., 1.)?;
    }
    cue(p, "flight", a.flight)?;
    cue(p, "impact", a.impact)
}

impl Actions {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        declare(d, "@throw", self.throw, projectile_rules)?;
        declare(d, "@heavy", self.heavy, projectile_rules)?;
        declare(d, "@burst", self.burst, |p, a| {
            p.insert("@end_charge".into(), Value::Bool(a.end_charge));
            cue(p, "activate", a.activate)
        })?;
        declare(d, "@pickup", self.pickup, |p, a| {
            number(p, "ally_seconds", a.ally_seconds, 0.001, 600.)?;
            number(p, "enemy_seconds", a.enemy_seconds, 0.001, 600.)?;
            number(p, "lifetime", a.lifetime, 0.001, 600.)?;
            number(p, "spread", a.spread, 0., 65535.)?;
            number(p, "spin", a.spin, 0., 65535.)?;
            number(p, "upward", a.upward, -65535., 65535.)?;
            cue(p, "appear", a.appear)?;
            cue(p, "collect", a.collect)?;
            cue(p, "collect_fx", a.collect_fx)?;
            cue(p, "timeout", a.timeout)?;
            cue(p, "timeout_fx", a.timeout_fx)
        })?;
        declare(d, "@wave", self.wave, |p, a| {
            for (field, seconds) in [("interval", a.interval), ("linger", a.linger)] {
                if !(0.001..=600.).contains(&seconds) {
                    return Err(format!("{field} expected 0.001..600 seconds"));
                }
                let frames = crate::fighter::common::latent_frames(crate::math::narrow(seconds));
                p.insert(format!("@{field}"), Value::Num(f64::from(frames)));
            }
            Ok(())
        })
    }

    #[cfg(feature = "package-parity")]
    pub(super) fn project(_d: &CharData) -> Self {
        let shot = Throw {
            heal_seconds: 1.5,
            heal_amount: 2.,
            hit_voice: Some(Voice { alias: "ability_sandwich_hit".into(), chance: 0.2 }),
            flight: "sfx_cha_shaggy_sandwich_loop".into(),
            impact: "sfx_cha_shaggy_sandwich_hit".into(),
        };
        Self {
            throw: Some(shot.clone()),
            heavy: Some(shot),
            burst: Some(Burst { end_charge: true, activate: "sfx_cha_shaggy_teleport_blast".into() }),
            wave: Some(Wave { interval: 0.15, linger: 0.5 }),
            pickup: Some(Pickup {
                ally_seconds: 2.,
                enemy_seconds: 1.,
                lifetime: 7.,
                spread: 200.,
                spin: 200.,
                upward: 800.,
                appear: "sfx_cha_shaggy_scooby_snack_spawn".into(),
                collect: "sfx_cha_shaggy_scooby_snack_buff_start".into(),
                collect_fx: "PS_ShaggyScoobySnacksPickup".into(),
                timeout: "sfx_cha_shaggy_scooby_snack_despawn".into(),
                timeout_fx: "PS_ShadowClone_Impact".into(),
            }),
        }
    }
}

fn overlap(w: &mut World, id: ProjectileId, f: FighterId) {
    let Some(shot) = w.actors.projectiles.get(id) else { return };
    let p = projectile::class_p(w, shot);
    if let (Some(seconds), Some(amount)) = (num(p, "@heal_seconds"), num(p, "@heal_amount")) {
        throw::heal_ally(w, id, f, seconds, amount);
    }
}

fn flight(w: &World, id: ProjectileId) -> Option<(i32, crate::names::Name, SoundKey)> {
    let shot = w.actors.projectiles.get(id)?;
    shot.owner?;
    let ev = name_of(w, projectile::class_p(w, shot), "@flight").filter(|n| !n.is_none())?;
    Some((shot.owner_id, ev, SoundKey { tag: name!("proj"), n: shot.seq }))
}

fn begin(w: &mut World, id: ProjectileId) {
    if let Some((fighter, ev, key)) = flight(w, id) {
        w.events.push(Event::SoundStart { fighter, ev, key });
    }
}

fn end(w: &mut World, id: ProjectileId) {
    if let Some((fighter, _, key)) = flight(w, id) {
        w.events.push(Event::SoundStop { fighter, key, fade: None, ev: None, curve: None, cut: false });
    }
}

fn at_actor(w: &mut World, id: ProjectileId, field: &str) {
    let Some(shot) = w.actors.projectiles.get(id) else { return };
    if let Some(ev) = name_of(w, projectile::class_p(w, shot), field).filter(|n| !n.is_none()) {
        w.events.push(Event::Sound {
            fighter: shot.owner_id,
            ev,
            x: Some(shot.x),
            y: Some(shot.y),
            hit: None,
            pooled: false,
            key: None,
        });
    }
}

fn burst(w: &mut World, id: ProjectileId) {
    if let Some(shot) = w.actors.projectiles.get(id)
        && let Some(owner) = shot.owner
        && crate::registry::props::flag(projectile::class_p(w, shot), "@end_charge")
    {
        end_rage(w, owner);
    }
}

// The registry shares one entry per scripted family. Only declarations carry a local index.
fn package_role(role: &str) -> bool {
    matches!(role, "@shot" | "@body") || super::actor(role)
}

/// Trials show the same live slots the full simulation checks before spawning.
/// Short moves count authored shots, including any package shots reflected to them.
pub fn live_actor_count(w: &World, f: FighterId) -> usize {
    if super::active(w.char_data(f)) {
        return occupied(&w.actors, f) + super::probes::live(&w.actors, f);
    }
    w.actors
        .projectiles
        .iter()
        .filter(|(_, a)| {
            !a.dead && a.owner == Some(f) && (a.class == ProjectileClass::Authored || package_role(a.class.name()))
        })
        .count()
}

// A scripted actor still runs its creator's code after reflection. Charge both
// fighters once each, including when a reflected shot makes a child.
fn counts_for(shot: &Projectile, f: FighterId) -> bool {
    shot.owner == Some(f) || matches!(&shot.ext, ProjectileExt::ScriptedShot(s) if s.entity.creator == f)
}

fn occupied(actors: &Actors, f: FighterId) -> usize {
    let shots =
        actors.projectiles.iter().filter(|(_, a)| !a.dead && counts_for(a, f) && !super::probes::is_probe(a)).count();
    let placed = actors
        .actors
        .iter()
        .filter(|(_, a)| {
            !a.dead && (a.owner == f || matches!(&a.state, WorldActorState::ScriptedBody(s) if s.entity.creator == f))
        })
        .count();
    // A death drop belongs to its original spawner, even after pickup.
    let items = actors.items.iter().filter(|(_, a)| !a.dead && a.spawner == Some(f)).count();
    shots + placed + items
}

fn full_budget(actors: &Actors, owner: FighterId, creator: FighterId) -> Option<FighterId> {
    if occupied(actors, owner) >= LIVE_ACTORS {
        Some(owner)
    } else if owner != creator && occupied(actors, creator) >= LIVE_ACTORS {
        Some(creator)
    } else {
        None
    }
}

/// Count a thrown body and its death drop against the same budget. The body is dead
/// by the time the drop is requested. Charge pickups and waves share these slots.
pub(crate) fn at_limit(w: &World, f: FighterId, cls: Name) -> bool {
    if super::probes::class(w, f, cls) {
        return super::probes::at_limit(w, f, cls);
    }
    at_limit_for(w, f, f, cls)
}

/// Check each immediate child before insertion. The parent supplies its immutable
/// creator and its current owner, which can differ even in a mirror match.
pub(crate) fn at_limit_for(w: &World, owner: FighterId, creator: FighterId, cls: Name) -> bool {
    use crate::package::debug;
    let key = w.names.str(cls);
    if crate::actors::classes::scripted_class(key).is_some() && crate::package::script::disabled(w, creator) {
        return true;
    }
    if !package_role(registered_role(key)) {
        return false;
    }
    let Some(f) = full_budget(&w.actors, owner, creator) else { return false };
    debug::note(w, f, || debug::Event::Dropped { actor: key.to_owned(), limit: LIVE_ACTORS });
    true
}

/// An enemy reflection consumes one slot in the recipient's budget. Check both
/// full packages receiving a foreign shot and their shots going to other fighters.
/// Returning a scripted shot to its creator costs no additional slot.
pub(crate) fn transfer_at_limit(w: &World, f: FighterId, id: ProjectileId) -> bool {
    let Some(shot) = w.actors.projectiles.get(id) else { return false };
    if super::probes::is_probe(shot) {
        return true;
    }
    !counts_for(shot, f)
        && (package_role(shot.class.name()) || super::active(w.char_data(f)))
        && occupied(&w.actors, f) >= LIVE_ACTORS
}

pub(crate) fn request_pickup(w: &mut World, f: FighterId) {
    if let Some(actors) = &w.char_data(f).fighter.actors
        && let Some(key) = actors.keys().find(|k| crate::actors::classes::registered_role(k) == "@pickup")
        && let Some(cls) = w.names.get(key)
    {
        healing_pickup::request(w, f, cls);
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    for class in [ProjectileClass::HealingThrow, ProjectileClass::HeavyHealingThrow] {
        let hooks = ProjectileHooks {
            begin: Some(begin),
            overlap: Some(overlap),
            hit_enemy: Some(|w, id, _| at_actor(w, id, "@impact")),
            end: Some(end),
            ..Default::default()
        };
        let mut entry = ActorEntry::new(ActorClass::Projectile(class), ActorHooks::Projectile(hooks));
        entry.foreign_owner = true;
        r.actors.enter(class.name(), entry)?;
    }
    let class = ProjectileClass::ChargeBurst;
    let hooks = ProjectileHooks {
        begin: Some(burst),
        activate: Some(|w, id| at_actor(w, id, "@activate")),
        ..Default::default()
    };
    r.actors.enter(class.name(), ActorEntry::new(ActorClass::Projectile(class), ActorHooks::Projectile(hooks)))?;
    let wave = WorldActorClass::GroundWave;
    r.actors.enter(wave.name(), ground_wave::entry(wave))?;
    let satchel = WorldActorClass::Satchel;
    r.actors.enter(satchel.name(), crate::chars::harley::bomb::entry(satchel))?;
    let pickup = WorldActorClass::HealingPickup;
    r.actors.enter(pickup.name(), healing_pickup::entry(pickup))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_roles_use_the_package_budget() {
        for class in ["@shot:0#mod.test.one", "@body:31#mod.test.two", "@throw#mod.test.one", "@satchel#mod.test.four"]
        {
            assert!(package_role(registered_role(class)));
        }
        for class in ["@shot:53#mod.test.one", "@body:1#bad", "Native_C"] {
            assert!(!package_role(registered_role(class)));
        }
    }

    #[test]
    fn full_probe_budget_keeps_all_ordinary_slots() {
        use crate::package::full::{entities::ScriptedShot, probes};

        let f = FighterId::new(0, 0);
        let mut actors = Actors::default();
        for index in 0..64 {
            let mut probe = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(f), 0, 0);
            let mut s = ScriptedShot::new(f, index / 16);
            s.contact_probe = true;
            probe.ext = ProjectileExt::ScriptedShot(Box::new(s));
            actors.projectiles.insert(probe);
        }
        let ordinary = Projectile::new(Name::NONE, ProjectileClass::HealingThrow, Some(f), 0, 0);
        for _ in 0..LIVE_ACTORS {
            assert_eq!(full_budget(&actors, f, f), None);
            actors.projectiles.insert(ordinary.clone());
        }
        assert_eq!(probes::live(&actors, f), 64);
        assert_eq!(full_budget(&actors, f, f), Some(f));
    }

    #[test]
    fn reflected_shots_and_immediate_children_share_creator_and_owner_limits() {
        use crate::package::full::entities::ScriptedShot;

        let creator = FighterId::new(0, 0);
        let owner = FighterId::new(1, 0);
        let peer = FighterId::new(2, 0);
        let mut actors = Actors::default();
        let mut shot = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(creator), 0, 0);
        shot.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 31)));
        let id = actors.projectiles.insert(shot);
        assert_eq!(occupied(&actors, creator), 1);
        actors.projectiles.get_mut(id).unwrap().owner = Some(owner);
        assert_eq!(occupied(&actors, creator), 1);
        assert_eq!(occupied(&actors, owner), 1);
        assert_eq!(occupied(&actors, peer), 0);
        for _ in 1..LIVE_ACTORS {
            let mut child = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(peer), 2, 0);
            child.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 0)));
            assert_eq!(full_budget(&actors, peer, creator), None);
            actors.projectiles.insert(child);
        }
        assert_eq!(full_budget(&actors, owner, creator), Some(creator));
        assert_eq!(full_budget(&actors, creator, creator), Some(creator));
        // A return reflection already counts against this full budget.
        assert!(counts_for(actors.projectiles.get(id).unwrap(), creator));
        actors.projectiles.get_mut(id).unwrap().dead = true;
        assert_eq!(full_budget(&actors, owner, creator), None);
        let resident = Projectile::new(Name::NONE, ProjectileClass::HealingThrow, Some(owner), 1, 0);
        for _ in 0..LIVE_ACTORS {
            actors.projectiles.insert(resident.clone());
        }
        assert_eq!(full_budget(&actors, owner, creator), Some(owner));
        assert_eq!(occupied(&actors, creator), LIVE_ACTORS - 1);
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn reflection_requires_a_free_slot_before_changing_either_fighter() {
        use crate::{
            MatchSetup,
            actors::ActorRef,
            combat::reflect::reflect_projectile,
            fighter::moves::V2,
            package::{Definition, LIVE_ACTORS, lab_world, reference_source},
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
        };
        const ID: &str = "mod.test.limit";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
        let setup = MatchSetup {
            players: [0, 1]
                .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
                .to_vec(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        let (from, to) = (w.players[0], w.players[1]);
        let cls = w.lit("@throw#mod.test.limit");
        let shot = |w: &World, owner| {
            projectile::Projectile::new(cls, ProjectileClass::HealingThrow, Some(owner), w.fighter(owner).id, 0)
        };
        let mut incoming = shot(&w, from);
        incoming.hit_set.insert(w.fighter(to).id);
        let id = w.actors.projectiles.insert(incoming);
        let actor = ActorRef::Projectile(id);
        w.fighter_mut(from).items.spawned_actors.push(actor);
        let resident = shot(&w, to);
        let blocker = w.actors.projectiles.insert(resident.clone());
        for _ in 1..LIVE_ACTORS {
            w.actors.projectiles.insert(resident.clone());
        }
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let run = |w: &mut World| {
            let reflect = |w: &mut World| reflect_projectile(w, to, actor, V2 { x: 1., y: 0. }, None);
            assert_eq!(live_actor_count(w, to), LIVE_ACTORS);
            assert!(!transfer_at_limit(w, to, blocker));
            let before = hash_of(w);
            let events = w.events.len();
            assert!(!reflect(w));
            assert_eq!(hash_of(w), before);
            assert_eq!(w.events.len(), events);
            assert_eq!(live_actor_count(w, from), 1);
            w.actors.projectiles.get_mut(blocker).unwrap().dead = true;
            assert!(reflect(w));
            assert_eq!(w.actors.projectiles.get(id).unwrap().owner, Some(to));
            assert_eq!(live_actor_count(w, from), 0);
            assert_eq!(live_actor_count(w, to), LIVE_ACTORS);
            assert!(at_limit(w, to, cls));
            hash_of(w)
        };
        let after = run(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(run(&mut w), after);
    }

    #[test]
    fn rejects_missing_or_invalid_throw_rules() {
        let mut p = Props::new();
        let mut shot = Throw {
            heal_seconds: 1.,
            heal_amount: 1.,
            flight: String::new(),
            impact: String::new(),
            hit_voice: Some(Voice { alias: "hit".into(), chance: 2. }),
        };
        assert!(projectile_rules(&mut p, shot.clone()).unwrap_err().contains("chance"));
        shot.hit_voice = None;
        shot.heal_seconds = f64::INFINITY;
        assert!(projectile_rules(&mut p, shot).unwrap_err().contains("heal_seconds"));
        assert!(serde_json::from_str::<Throw>(r#"{"heal_seconds":1,"heal_amount":2,"class":"X"}"#).is_err());
    }
}
