//! Offline Lab objects. Admit bounded work before creating an actor. A volley is a set of
//! independently initialized projectiles made from one attack, never from one another's children.
use super::{Spawn, SpawnKind, crowd, notice, powers, settings};
use crate::actors::projectile::{self, Projectile};
use crate::actors::{ActorClass, ActorRef, ItemClass as Item, ProjectileClass as Shot, ProjectileExt, ProjectileId};
use crate::fighter::FighterId;
use crate::fighter::common::actor_class_def;
use crate::fighter::match_side::{Foreign, SpawnRequest};
use crate::names::Name;
use crate::world::{World, items, spawning};
use crate::{Real, math};

pub const SHOT_LIMIT: usize = 128;
pub const ITEM_LIMIT: usize = 64;
// Includes child, manual and native spawns in the same interval. Until EndPlay has run,
// even a dead actor still costs a slot and may itself create more actors.
const NEW_LIMIT: usize = 64;
const PAIR_LIMIT: usize = 65_536;
const CASCADE_LIMIT: usize = 4;
const OTHER_LIMIT: usize = 128;

#[derive(Clone, Debug, Default)]
pub struct State {
    created: usize,
    pairs: usize,
    depth: usize,
    limit: Option<&'static str>,
    clearing: bool,
    // This one freshly created projectile belongs to a requested batch. Do not let a
    // nested, unrelated spawn inherit the exemption from the native owner limit.
    extra: Option<ProjectileId>,
}

fn state(w: &mut World) -> &mut State {
    &mut w.sandbox.as_mut().expect("active Sandbox").shots
}

pub(super) fn before(_w: &mut World) {}

pub(super) fn after(w: &mut World) {
    // A frozen projectile can remain for the whole session as its targets are removed and
    // replaced. Retain its live hit history, without accumulating every retired arena ID.
    if w.flow.tick % 8 == 0 {
        prune(w);
    }
    // At a frozen edit boundary no step runs. Repeated edits therefore share the next tick's
    // budget. The set of live actors still bounds the work after the budget replenishes.
    *state(w) = State::default();
}

fn prune(w: &mut World) {
    fn live(w: &World, a: ActorRef) -> bool {
        match a {
            ActorRef::Buff(b) if !w.fighters.contains(b.fighter) => false,
            ActorRef::Fighter(f) => w.fighters.contains(f),
            _ => !crate::actors::world_actor::actor_dead(w, a),
        }
    }
    let mut i = 0;
    while let Some(id) = w.actors.projectiles.nth(i) {
        i += 1;
        let Some(p) = w.actors.projectiles.get_mut(id) else { continue };
        let mut hits = std::mem::take(&mut p.hit_actors);
        let mut overlaps = std::mem::take(&mut p.overlapping);
        hits.retain(|&a| live(w, a));
        overlaps.retain(|&a| live(w, a));
        if let Some(p) = w.actors.projectiles.get_mut(id) {
            (p.hit_actors, p.overlapping) = (hits, overlaps);
        }
    }
    let mut i = 0;
    while let Some(id) = w.actors.items.nth(i) {
        i += 1;
        let Some(p) = w.actors.items.get_mut(id) else { continue };
        let mut hits = std::mem::take(&mut p.hit_actors);
        let mut overlaps = std::mem::take(&mut p.overlapping);
        let mut others = std::mem::take(&mut p.overlapped_by);
        hits.retain(|&a| live(w, a));
        overlaps.retain(|&a| live(w, a));
        others.retain(|&a| live(w, a));
        if let Some(p) = w.actors.items.get_mut(id) {
            (p.hit_actors, p.overlapping, p.overlapped_by) = (hits, overlaps, others);
        }
    }
}

fn limited(w: &mut World, message: &'static str) -> bool {
    if state(w).limit.replace(message).is_none() {
        notice(w, message);
    }
    false
}

pub(crate) fn clearing(w: &World) -> bool {
    w.sandbox.as_ref().is_some_and(|s| s.shots.clearing)
}

pub(crate) fn queued(w: &mut World, f: FighterId) -> bool {
    if state(w).clearing {
        return false;
    }
    w.fighter(f).requests.spawn_requests.len() < NEW_LIMIT || limited(w, "Spawn queue full")
}

enum Kind {
    Shot,
    Item,
    Other,
}

pub(crate) fn reserve_actor(w: &mut World, class: Option<ActorClass>) -> bool {
    reserve(
        w,
        match class {
            Some(ActorClass::Projectile(_)) => Kind::Shot,
            Some(ActorClass::Item(_)) => Kind::Item,
            _ => Kind::Other,
        },
    )
}

fn reserve(w: &mut World, kind: Kind) -> bool {
    if state(w).clearing {
        return false;
    }
    if state(w).depth >= CASCADE_LIMIT {
        return limited(w, "Chain reaction shortened");
    }
    if state(w).created >= NEW_LIMIT {
        return limited(w, "Spawn limit reached. Step one tick to spawn more");
    }
    let a = &w.actors;
    let other =
        a.actors.len() + a.markers.len() + a.mortars.len() + a.accelerators.len() + a.ships.len() + a.aim_punches.len();
    let shots = a.projectiles.len();
    let items = a.items.len();
    match kind {
        Kind::Shot if shots >= SHOT_LIMIT => return limited(w, "Projectile limit reached"),
        Kind::Item if items >= ITEM_LIMIT => return limited(w, "Item limit reached"),
        Kind::Shot | Kind::Item => {}
        _ if other >= OTHER_LIMIT => return limited(w, "Object limit reached"),
        _ => {}
    }
    let dealers = shots + items + 1;
    // A larger crowd also increases the number of potential projectile contacts.
    let live = w.pawns.as_deref().unwrap_or(&w.players).len();
    let targets = dealers + other + live + w.stage_run.as_ref().map_or(0, |s| s.actors.len());
    if dealers * targets > PAIR_LIMIT {
        return limited(w, "Too many overlapping objects");
    }
    state(w).created += 1;
    true
}

pub(crate) fn reserve_shot(w: &mut World) -> bool {
    reserve(w, Kind::Shot)
}

pub(crate) fn reserve_item(w: &mut World) -> bool {
    reserve(w, Kind::Item)
}

pub(crate) fn pair(w: &mut World) -> bool {
    let s = state(w);
    if s.pairs >= PAIR_LIMIT {
        return limited(w, "Overlap limit reached for this tick");
    }
    s.pairs += 1;
    true
}

// Destruction can detonate a cluster and spawn more children before any of the original
// calls returns. Bound the depth separately from how many actors may be alive at once.
pub(crate) fn enter(w: &mut World) -> bool {
    if state(w).depth >= CASCADE_LIMIT {
        return limited(w, "Chain reaction shortened");
    }
    state(w).depth += 1;
    true
}

pub(crate) fn leave(w: &mut World) {
    state(w).depth -= 1;
}

pub(crate) fn frozen(w: &World, id: ProjectileId) -> bool {
    w.sandbox.as_ref().is_some_and(|s| s.environment.freeze_shots || s.environment.shot_speed == 0.0)
        && w.actors.projectiles.get(id).is_some_and(|p| !p.attached && !p.dead)
}

pub(crate) fn speed(v: Real) -> Real {
    if v.is_finite() { math::min(20_000.0, math::max(-20_000.0, v)) } else { 0.0 }
}

pub(crate) fn dt(w: &World) -> Real {
    w.sandbox.as_ref().map_or(1.0, |s| math::min(10.0, math::max(0.0, s.environment.shot_speed))) / 60.0
}

pub(crate) fn bounce(w: &World, p: &Projectile) -> bool {
    w.sandbox.as_ref().is_some_and(|s| s.environment.bounce_shots)
        && eligible(p.class)
        && !p.attached
        && !p.no_collision
}

/// Return escaped shots at the blast bounds as well as bouncing off stage geometry.
/// One reflection per axis per move, even for a flight longer than the arena.
pub(crate) fn rebound(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get_mut(id).filter(|p| !p.dead) else { return };
    let b = &w.stage.blast;
    fn reflect(pos: &mut Real, velocity: &mut Real, lo: Real, hi: Real) {
        if *pos <= lo && *velocity < 0.0 {
            *pos = lo + 1.0;
            *velocity = -*velocity;
        } else if *pos >= hi && *velocity > 0.0 {
            *pos = hi - 1.0;
            *velocity = -*velocity;
        }
    }
    reflect(&mut p.x, &mut p.vx, b.left, b.right);
    reflect(&mut p.y, &mut p.vy, b.bottom, b.top);
}

fn eligible(class: Shot) -> bool {
    matches!(
        class,
        Shot::ShaggySandwichProjectile
            | Shot::ShaggyRageSandwichProjectile
            | Shot::C019CookGrenade
            | Shot::C019CookGrenadeNoGrav
            | Shot::C019SplitterProjectile
            | Shot::C019SplitterProjectileOnCooldown
            | Shot::C019HorizontalSplitterProjectile
            | Shot::C019BlasterChargeProjectile
            | Shot::C017SpitBolt
            | Shot::C017ThrownScrap
            | Shot::C017TenticalFastShot
            | Shot::C017CannonShot
            | Shot::C017PlasmaShot
            | Shot::C017DiscShot
            | Shot::HarleyDownAirProjectile
            | Shot::HarleySideAirProjectile2
            | Shot::SupermanIceBreathEducated
            | Shot::SupermanIceBreath
            | Shot::CreatureSpit
            | Shot::Firebolt
            | Shot::FireboltChild
            | Shot::C021HomingProjectile
            | Shot::C021DoubleStrikeProjectile
            | Shot::BugsBunnyRocketFProjectile
            | Shot::BugsBunnyRocketUpProjectile
            | Shot::BugsBunnySafe
            | Shot::BugsBunnySafeDrop
            | Shot::PieProjectile
            | Shot::C020BlasterProjectileWeak
            | Shot::C020BlasterProjectileCharged
            | Shot::C020WeaponModeMissile
            | Shot::FartBombSpawnedActor
            | Shot::C015StewSpit
            | Shot::C015StewSpitAir
            | Shot::C015Trash
            | Shot::HealGrenade
            | Shot::GarnetLightningBolt
            | Shot::JerryCork
            | Shot::TomAndJerryTennisBall
            | Shot::DynamiteSpawnedActor
            | Shot::VelmaMarkProjectile
            | Shot::VelmaAimProjectile
            | Shot::VelmaBookProjectile
            | Shot::C018CannonBlast
            | Shot::C018UpBlasterProj
            | Shot::C018UpBlasterProjAir
            | Shot::C018ComboBlasterProjVersion2
            | Shot::C018PerkCannonBlast
            | Shot::C023AArrowProjectile
            | Shot::C023APopCorn
    )
}

pub(crate) fn extra(w: &mut World, id: ProjectileId) {
    state(w).extra = Some(id);
}

pub(crate) fn lift_limit(w: &World, f: FighterId, a: ActorRef) -> bool {
    if let ActorRef::Projectile(id) = a
        && w.sandbox.as_ref().is_some_and(|s| s.shots.extra == Some(id))
    {
        return true;
    }
    if !settings(w, f).unlimited_objects && !powers::extra_objects(w, f) {
        return false;
    }
    match a {
        ActorRef::Projectile(id) => {
            w.actors.projectiles.get(id).is_some_and(|p| {
                eligible(p.class) || matches!(p.class, Shot::SeismicReactor | Shot::BugsBunnyNeutralSafe)
            })
        }
        ActorRef::Actor(id) => w
            .actors
            .actors
            .get(id)
            .is_some_and(|a| matches!(w.names.str(a.cls), "HarleyBomb_C" | "HarleyJackInTheBox_C")),
        ActorRef::Item(id) => w.actors.items.get(id).is_some_and(|i| i.class == Item::ItemBatarangV2),
        _ => false,
    }
}

pub(crate) fn volley(w: &World, r: &SpawnRequest, p: &Projectile) -> (usize, Real) {
    if !eligible(p.class) || p.attached || r.foreign != Foreign::None || r.n.montage == Name::NONE {
        return (1, 0.0);
    }
    aimed_volley(w, p)
}

pub(crate) fn aimed_volley(w: &World, p: &Projectile) -> (usize, Real) {
    let Some(f) = p.owner.filter(|_| eligible(p.class) && !p.attached) else { return (1, 0.0) };
    let config = settings(w, f);
    let mut count = config.shots;
    if matches!(p.class, Shot::C019CookGrenade | Shot::C019CookGrenadeNoGrav) && powers::volley(w, f) {
        count = count.max(5);
    }
    (count.clamp(1, 20), config.spread)
}

pub(crate) fn fan(p: &mut Projectile, index: usize, count: usize, degrees: Real) {
    if index != 0 {
        independent(p);
    }
    if count > 1 && degrees != 0.0 {
        let degrees = math::min(360.0, math::max(0.0, degrees));
        // A complete circle has no endpoint. +180 and -180 are the same shot.
        let intervals = if degrees == 360.0 { count } else { count - 1 };
        let fraction = Real::from(u16::try_from(index).expect("a bounded shot index"))
            / Real::from(u16::try_from(intervals).expect("a bounded volley"));
        let angle = (fraction - 0.5) * degrees;
        let [_, x, y] = math::ue::rotate_angle_axis([0.0, p.vx, p.vy], angle, [1.0, 0.0, 0.0]);
        (p.vx, p.vy) = (x, y);
    }
}

pub(crate) fn independent(p: &mut Projectile) {
    // The original still spends the charge and earns the on-hit refund.
    if let ProjectileExt::Arrow(a) = &mut p.ext {
        a.use_charge_gate = false;
        a.closed = true;
    }
}

// Keep the picker closed over classes that can be launched from a world point without
// a character-specific companion, equipped object, attachment or montage.
const SHOTS: &[(&str, Shot)] = &[
    ("Rocket", Shot::BugsBunnyRocketFProjectile),
    ("Up rocket", Shot::BugsBunnyRocketUpProjectile),
    ("Safe", Shot::BugsBunnySafe),
    ("Fireball", Shot::Firebolt),
    ("Pie", Shot::PieProjectile),
    ("Sandwich", Shot::ShaggySandwichProjectile),
    ("Rage sandwich", Shot::ShaggyRageSandwichProjectile),
    ("Grenade", Shot::C019CookGrenade),
    ("Splitter", Shot::C019SplitterProjectile),
    ("Arrow", Shot::C023AArrowProjectile),
    ("Blaster", Shot::C020BlasterProjectileWeak),
];

const ITEMS: &[(&str, Item)] = &[
    ("Dynamite", Item::ItemDynamite),
    ("Bounce pad", Item::ItemBouncePad),
    ("Proximity mine", Item::ItemProximityMine),
    ("Snowball", Item::ItemSnowball),
    ("Super snowball", Item::ItemSuperSnowball),
    ("Rock", Item::ItemRock),
    ("Pie", Item::ItemPie),
    ("Drumstick", Item::ItemDrumStick),
    ("Small heal", Item::ItemSmallHeal),
    ("Medium heal", Item::ItemMedHeal),
    ("Large heal", Item::ItemLargeHeal),
    ("Armor token", Item::ItemArmorToken),
    ("Mystery", Item::ItemMystery),
    ("Safe", Item::ItemSafe),
    ("Meeseeks", Item::ItemMeeseek),
    ("Helper", Item::ItemHelper),
    ("Car wheel", Item::ItemCarWheel),
];

fn choices(w: &World, f: FighterId, kind: &SpawnKind) -> Vec<(ActorClass, Name)> {
    let mut choices = Vec::new();
    let mut candidate = |key: &str, label: &str, class: ActorClass| {
        let name = class.name();
        if !key.is_empty()
            && !key.eq_ignore_ascii_case("random")
            && !key.eq_ignore_ascii_case(label)
            && !key.eq_ignore_ascii_case(name)
        {
            return;
        }
        let Some(cls) = w.names.get(name) else { return };
        let available = match class {
            ActorClass::Projectile(_) => actor_class_def(w, f, cls).is_some(),
            ActorClass::Item(_) => items::area_item_src(w, cls).is_some(),
            _ => false,
        };
        if available {
            choices.push((class, cls));
        }
    };
    match kind {
        SpawnKind::Projectile(key) => {
            for &(label, class) in SHOTS {
                candidate(key, label, ActorClass::Projectile(class));
            }
        }
        SpawnKind::Item(key) => {
            for &(label, class) in ITEMS {
                candidate(key, label, ActorClass::Item(class));
            }
        }
        SpawnKind::Bot(_) => {}
    }
    choices
}

pub(super) fn available(w: &World, f: FighterId, kind: &SpawnKind) -> bool {
    !choices(w, f, kind).is_empty()
}

pub fn spawn(w: &mut World, f: FighterId, request: &Spawn) -> Result<(), String> {
    if w.sandbox.is_none() || !w.pawns.as_ref().unwrap_or(&w.players).contains(&f) {
        return Err("Choose an active fighter".into());
    }
    if !(1..=super::BATCH_LIMIT).contains(&request.count)
        || !(0.0..=1000.0).contains(&request.spacing)
        || request.position.is_some_and(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 100_000.0))
    {
        return Err("Check the amount, position and spacing".into());
    }
    let choices = choices(w, f, &request.kind);
    if choices.is_empty() {
        return Err("This object is unavailable in this Lab".into());
    }
    let rng = w.rng.s;
    let budget = state(w).clone();
    let mut created = 0;
    for i in 0..request.count {
        let index = if choices.len() == 1 {
            0
        } else {
            let n = u16::try_from(choices.len()).expect("picker size");
            let index = math::to_int32(w.random_int(Real::from(n)));
            usize::try_from(index).unwrap_or_default().min(choices.len() - 1)
        };
        let (kind, cls) = choices[index];
        let [x, y] = crowd::position(w, request, f, i);
        if !x.is_finite() || !y.is_finite() {
            break;
        }
        match kind {
            ActorClass::Projectile(class) => {
                let (dx, dy, speed) = match class {
                    Shot::BugsBunnyRocketUpProjectile => (0.0, 1.0, 2800.0),
                    Shot::BugsBunnyRocketFProjectile => (1.0, 0.0, 3600.0),
                    Shot::BugsBunnySafe => (0.0, -1.0, 500.0),
                    Shot::C019CookGrenade => (0.75, 0.7, 1600.0),
                    Shot::Firebolt => (1.0, 0.3, 2100.0),
                    _ => (1.0, 0.0, 3200.0),
                };
                if spawning::sandbox_projectile(w, f, cls, [x, y], [dx, dy], speed).is_none() {
                    break;
                }
            }
            ActorClass::Item(_) => {
                let Some(src) = items::area_item_src(w, cls) else { continue };
                if items::spawn_area_item(w, cls, src, x, y).is_none() {
                    if state(w).created >= NEW_LIMIT || w.actors.items.len() >= ITEM_LIMIT {
                        break;
                    }
                    continue;
                }
            }
            _ => unreachable!("only projectiles or items"),
        }
        created += 1;
    }
    if created == 0 {
        // A rejected random batch should have no effect on the next roll or the next edit.
        let reason = state(w).limit.unwrap_or("No room to spawn here");
        w.rng.s = rng;
        *state(w) = budget;
        return Err(reason.into());
    }
    if created < request.count {
        let detail = state(w).limit.unwrap_or("No more room here");
        notice(w, format!("Spawned {created} of {}. {detail}", request.count));
    }
    Ok(())
}

pub fn clear(w: &mut World, items: bool, shots: bool) {
    if w.sandbox.is_some() && (items || shots) {
        retire(w, items, shots, None);
    }
}

pub(crate) fn remove_owner(w: &mut World, f: FighterId) {
    if w.sandbox.is_some() {
        retire(w, true, true, Some(f));
    }
}

pub(crate) fn disarm(p: &mut Projectile) {
    p.destroy_fx_blocked = Some(true);
    p.destroy_spawn_blocked = Some(true);
    p.disarmed = true;
    if let ProjectileExt::Rocket(r) = &mut p.ext {
        r.exploded = true;
    }
}

fn retire(w: &mut World, items: bool, shots: bool, owner: Option<FighterId>) {
    state(w).clearing = true;
    if shots {
        let mut i = 0;
        while let Some(id) = w.actors.projectiles.nth(i) {
            i += 1;
            let Some(p) = w.actors.projectiles.get_mut(id) else { continue };
            if p.dead
                || owner.is_some()
                    && ![
                        p.owner,
                        p.lookup_fighter,
                        p.parent_fighter,
                        projectile::spawner(p),
                        projectile::instigator(p),
                        p.hold_buff.map(|(f, _)| f),
                    ]
                    .contains(&owner)
                    && p.buff_home.as_ref().map(|h| h.to) != owner.map(ActorRef::Fighter)
            {
                continue;
            }
            disarm(p);
            spawning::destroy_projectile(w, id, false);
        }
    }
    if items {
        if owner.is_none() {
            crate::actors::item::clear_item_queues(w);
        }
        let mut i = 0;
        while let Some(id) = w.actors.items.nth(i) {
            i += 1;
            let Some(item) = w.actors.items.get(id) else { continue };
            if item.dead
                || owner.is_some()
                    && ![item.owner, item.lookup_fighter, item.spawner, item.pawn_of].contains(&owner)
                    && item.buff_home.as_ref().map(|h| h.to) != owner.map(ActorRef::Fighter)
                    && owner.is_none_or(|f| !item.held || item.holder != w.fighter(f).id)
            {
                continue;
            }
            if let Some(item) = w.actors.items.get_mut(id) {
                item.destroy_fx_blocked = true;
            }
            items::destroy_item(w, id);
        }
    }
    // Clear is a boundary edit, so remove dead slots even when the clock remains frozen.
    spawning::end_projectiles(w);
    state(w).clearing = false;
}

// A class can have a valid registry entry but still require an owner of a particular
// fighter type in its spawn, hit or destruction hooks. Exercise the entire picker with
// a single, unrelated fighter and no matching source pawn in play.
#[test]
fn the_whole_picker_can_run_on_a_foreign_owner() {
    use crate::setup::{MatchPlayer, MatchSetup};
    use std::sync::Arc;
    let path = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&path) else {
        eprintln!("no store at {}: skipped", path.display());
        return;
    };
    let index: Arc<mvs_data::Index> = mvs_data::shared(&store, mvs_data::path::INDEX).unwrap();
    let all: Vec<_> = index.characters.iter().map(String::as_str).collect();
    let data = mvs_data::GameData::load(&store, &all, "trainingroomsmall").unwrap();
    let player = MatchPlayer { character: Some("batman".into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player.clone(), player], ..MatchSetup::default() };
    let mut w = World::new(Arc::new(data), 7, &setup).unwrap();
    super::enable(&mut w);
    let owner = w.players[0];
    for kind in SHOTS
        .iter()
        .map(|(key, _)| SpawnKind::Projectile((*key).into()))
        .chain(ITEMS.iter().map(|(key, _)| SpawnKind::Item((*key).into())))
    {
        let request = Spawn { kind, count: 1, position: Some([0.0, 700.0]), ..Spawn::default() };
        spawn(&mut w, owner, &request).unwrap_or_else(|e| panic!("{:?}: {e}", request.kind));
        for _ in 0..15 {
            w.step(&[Default::default(); 2]);
            w.events.clear();
        }
        clear(&mut w, true, true);
        assert!(w.actors.projectiles.is_empty() && w.actors.items.is_empty(), "{:?}", request.kind);
    }
    let request = Spawn {
        kind: SpawnKind::Projectile("random".into()),
        count: NEW_LIMIT,
        position: Some([0.0, 700.0]),
        ..Spawn::default()
    };
    w.sandbox.as_mut().unwrap().environment.freeze_shots = true;
    spawn(&mut w, owner, &request).unwrap();
    let seed = w.rng.s;
    assert!(spawn(&mut w, owner, &request).unwrap_err().contains("Step"));
    // Perks and timer callbacks can create evidence outside the spawn request queue.
    // They share the exhausted budget and must leave the random stream alone on rejection.
    let evidence = |w: &mut World| {
        use crate::chars::velma::evidence::{EVIDENCE_N, spawn_evidence_actor};
        spawn_evidence_actor(w, owner, EVIDENCE_N, 0.0, 700.0, 0.0, 0.0, 0.0, 0.2)
    };
    assert!(evidence(&mut w).is_none());
    assert_eq!(w.rng.s, seed);
    clear(&mut w, true, true);
    w.step(&[Default::default(); 2]);
    assert!(evidence(&mut w).is_some());
}

#[test]
fn circular_spread_never_fires_both_endpoints_over_each_other() {
    let cardinal = [(-1.0, 0.0), (0.0, -1.0), (1.0, 0.0), (0.0, 1.0)];
    for (i, (x, y)) in cardinal.into_iter().enumerate() {
        let mut p = Projectile::new(Name::NONE, Shot::PieProjectile, None, -1, 1);
        p.vx = 1.0;
        p.vy = 0.0;
        fan(&mut p, i, 4, 360.0);
        assert!((p.vx - x).abs() < 1e-5 && (p.vy - y).abs() < 1e-5);
    }
}
