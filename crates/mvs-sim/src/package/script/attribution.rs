//! Source identity for full simulation attacks. A guest names montages,
//! so the corresponding row within that montage is the notify index.
use super::{FighterId, World, signals};
use crate::{
    actors::{ProjectileExt, classes::registered_role, projectile::Origin},
    events::NotifyRef,
    fighter::match_side::{Foreign, SpawnRequest},
    package::{actors, has_simulation},
};
use mvs_data::Value;

fn action(w: &World, f: FighterId, n: NotifyRef) -> i32 {
    // A summoned body shares its controller's binding, not its cast or creator ID.
    let life = &w.fighter(f).life;
    let controller = if life.is_minion { life.minion_creator.unwrap_or(f) } else { f };
    signals::index(w, controller, n.montage).unwrap_or(-1)
}

fn cast(w: &World, f: FighterId, n: NotifyRef) -> i32 {
    w.fighter(f)
        .montages
        .montage
        .as_ref()
        .filter(|m| m.montage.name == n.montage)
        .map_or(-1, |m| m.montage.uid.cast_signed())
}

/// Only a real package Hitframe enters guest attribution. The overlap key
/// still distinguishes a second mesh from a coincidentally named local
/// montage here. An earlier deferred hit can stop or replace it before dispatch.
pub(crate) fn direct(w: &World, f: FighterId, n: NotifyRef, key: i32) -> Option<i32> {
    use crate::fighter::anim::{self, MontageSlot};
    if !matches!(w.fighter(f).cs, crate::chars::CharState::Package(_)) {
        return None;
    }
    let d = w.char_data(f);
    if !has_simulation(d) || anim::FOREIGN_INSTS.contains(&(key / anim::KEY_STRIDE)) {
        return None;
    }
    let nt = d.fighter.montages.get(w.names.str(n.montage))?.notifies.get(n.index as usize)?;
    if !matches!(nt.cls.as_str(), "AnimNotify_Hitframe_C" | "AnimNotify_HitframeWithSpecificScales_C") {
        return None;
    }
    if key < 0 {
        // Negative keys also include sequence notifies. A lingering
        // branching-point hit belongs to the fade keeping that exact key.
        let fade = w.fighter(f).montages.fading.iter().find(|fade| {
            fade.m.montage.name == n.montage
                && fade.hits.as_ref().is_some_and(|hits| hits.iter().any(|h| h.idx == key && h.n == n))
        })?;
        return Some(fade.m.montage.uid.cast_signed());
    }
    let slot = anim::resolve(w, f, crate::real(key))?;
    if slot.n != n || !matches!(slot.m, MontageSlot::Main | MontageSlot::Grouped(_)) {
        return None;
    }
    anim::montages::slot_uid(w, f, slot.m).map(u32::cast_signed)
}

pub(crate) fn melee(
    w: &World,
    f: FighterId,
    victim: FighterId,
    p: &crate::combat::HitPacket,
    cast: Option<i32>,
) -> mvs_script::Event {
    let mut event = super::event(w, Some(f), victim, None, p);
    if let (Some(uid), Some(n)) = (cast, p.from) {
        event.kind = 1;
        event.creator = event.owner;
        event.action = action(w, f, n);
        event.index = n.index.cast_signed();
        event.cast = uid;
    }
    event
}

const CAST: &str = "@source_cast";

// A notify may queue a shot and stop or branch before the spawn pass.
// Freeze the resolved properties in the request's existing rollback storage.
pub(crate) fn capture(w: &World, f: FighterId, mut r: SpawnRequest) -> SpawnRequest {
    if r.foreign != Foreign::None
        || r.props.is_some()
        || r.n.montage == crate::names::Name::NONE
        || !matches!(registered_role(w.names.str(r.cls)), "@throw" | "@heavy" | "@burst" | "@shot")
        || !has_simulation(w.char_data(f))
        || crate::combat::polymorph::package_poly_source(w, f, r.n).is_some()
        || crate::combat::disguise::copy_running(w, f)
        || !w.players.iter().any(|&player| super::scripted(w, player))
    {
        return r;
    }
    let mut props = crate::world::spawning::request_props(w, f, &r);
    let uid = if r.attack_id == w.fighter(f).decay.attack_count { cast(w, f, r.n) } else { -1 };
    actors::stamp(&mut props, action(w, f, r.n), r.n.index as usize);
    props.insert(CAST.into(), Value::Num(f64::from(uid)));
    r.props = Some(props.into());
    r
}

pub(crate) fn origin(ext: &ProjectileExt) -> Option<&Origin> {
    match ext {
        ProjectileExt::Authored(src) => Some(src),
        ProjectileExt::ScriptedShot(s) => s.origin.as_ref(),
        _ => None,
    }
}

pub(crate) fn attach(ext: &mut ProjectileExt, creator: i32, r: &SpawnRequest) {
    if origin(ext).is_none()
        && let Some(props) = &r.props
        && let Some(uid) = props.get(CAST).and_then(Value::as_f64)
        && let Some((action, index)) = actors::origin(props)
    {
        let src = Origin { creator, action, index, cast: crate::math::dbl::to_int32(uid), generation: -1 };
        match ext {
            ProjectileExt::Plain => *ext = ProjectileExt::Authored(src),
            ProjectileExt::ScriptedShot(s) => s.origin = Some(src),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::Name;

    #[test]
    fn only_a_captured_request_can_replace_plain_state() {
        let mut r = SpawnRequest {
            cls: Name::NONE,
            n: NotifyRef { montage: Name::NONE, index: 0 },
            attack_id: 0,
            foreign: Foreign::None,
            copy: None,
            charge: None,
            aim: None,
            props: None,
            instigator: None,
            origin: None,
        };
        let mut ext = ProjectileExt::Plain;
        attach(&mut ext, 3, &r);
        assert!(matches!(ext, ProjectileExt::Plain));
        let mut props = mvs_data::Props::new();
        actors::stamp(&mut props, 2, 6);
        props.insert(CAST.into(), Value::Num(19.));
        r.props = Some(props.into());
        attach(&mut ext, 3, &r);
        attach(&mut ext, 7, &r);
        let ProjectileExt::Authored(src) = ext else { panic!("missing source") };
        assert_eq!((src.creator, src.action, src.index, src.cast, src.generation), (3, 2, 6, 19, -1));
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn projectile_keeps_its_notify_across_interruption_reflection_and_rewind() {
        use crate::{
            MatchSetup,
            actors::ActorRef,
            combat::reflect::reflect_projectile,
            fighter::{anim, moves::V2},
            package::{Definition, lab_world, reference_source, script::event},
            setup::MatchPlayer,
            state::hash_of,
            world::spawning,
        };
        const ID: &str = "mod.test.casts";
        const THROW: &str = "Shaggy_RockThrow_Ground_Montage";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let guest = wat::parse_str(
            r#"(module
            (memory (export "memory") 1 1)
            (func (export "before_control"))
            (func (export "hit_given") (param f32)))"#,
        )
        .unwrap();
        let config = serde_json::from_value(serde_json::json!({
            "abi":1,"words":0,"reset":"stock","moves":["Shaggy_Heavy_D_Montage",THROW]
        }))
        .unwrap();
        let def = Definition::new(ID, Default::default())
            .unwrap()
            .with_simulation(&json, &samples)
            .unwrap()
            .with_script(config, &guest)
            .unwrap();
        let setup = MatchSetup {
            players: [0, 1]
                .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
                .to_vec(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        for _ in 0..90 {
            w.step(&[crate::input::NO_INPUT; 2]);
        }
        let (from, to) = (w.players[0], w.players[1]);
        let attack = w.lit("Shaggy_Heavy_D_Montage");
        let index = w.char_data(from).fighter.montages[w.names.str(attack)]
            .notifies
            .iter()
            .position(|nt| {
                matches!(nt.cls.as_str(), "AnimNotify_Hitframe_C" | "AnimNotify_HitframeWithSpecificScales_C")
            })
            .unwrap();
        let n = NotifyRef { montage: attack, index: u32::try_from(index).unwrap() };
        anim::start_montage(&mut w, from, attack, &mvs_anim::montage::PROXY_NONE, None);
        let hit = direct(&w, from, n, n.index.cast_signed()).unwrap();
        for foreign in anim::FOREIGN_INSTS {
            assert_eq!(direct(&w, from, n, foreign * anim::KEY_STRIDE + n.index.cast_signed()), None);
        }
        let cls = w.lit("@throw#mod.test.casts");
        let montage = w.lit(THROW);
        anim::start_montage(&mut w, from, montage, &mvs_anim::montage::PROXY_NONE, None);
        let packet = crate::combat::HitPacket { from: Some(n), ..Default::default() };
        let e = melee(&w, from, to, &packet, Some(hit));
        assert_eq!((e.kind, e.action, e.index, e.cast), (1, 0, n.index.cast_signed(), hit));
        assert_eq!(melee(&w, from, to, &packet, None).kind, 0);

        let index = w.char_data(from).fighter.montages[THROW]
            .notifies
            .iter()
            .position(|nt| nt.p.get("ActorClass").and_then(Value::as_str) == Some(w.names.str(cls)))
            .unwrap();
        let n = NotifyRef { montage, index: u32::try_from(index).unwrap() };
        assert!(direct(&w, from, n, n.index.cast_signed()).is_none());
        let uid = w.fighter(from).montages.montage.as_ref().unwrap().montage.uid.cast_signed();
        let request = SpawnRequest {
            cls,
            n,
            attack_id: w.fighter(from).decay.attack_count,
            foreign: Foreign::None,
            copy: None,
            charge: None,
            aim: None,
            props: None,
            instigator: None,
            origin: None,
        };
        spawning::request_spawn(&mut w, from, request);
        let saved = w.clone();
        let run = |w: &mut World| {
            anim::stop_montage(w, from, Some(0.), None);
            spawning::serve_requests(w, from);
            let id = w.actors.projectiles.iter().find(|(_, p)| p.cls == cls).unwrap().0;
            let actor = ActorRef::Projectile(id);
            let observe = |w: &World, victim| {
                let shot = w.actors.projectiles.get(id).unwrap();
                let e = event(w, shot.owner, victim, Some(actor), &shot.hit);
                assert_eq!((e.kind, e.action, e.index, e.cast, e.generation), (2, 1, n.index.cast_signed(), uid, -1));
                assert_eq!(e.creator, w.fighter(from).id);
                e
            };
            let first = observe(w, to);
            assert_eq!(first.owner, first.creator);
            assert!(reflect_projectile(w, to, actor, V2 { x: 1., y: 0. }, None));
            let next = observe(w, from);
            assert_eq!(next.owner, w.fighter(to).id);
            assert_eq!(next.projectile, first.projectile);
            hash_of(w)
        };
        let after = run(&mut w);
        w.clone_from(&saved);
        assert_eq!(run(&mut w), after);
    }
}
