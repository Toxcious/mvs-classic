//! The sim's events under rollback. A tick that is simulated again queues its events again;
//! the presenter must show each one once. An event's key is its tick, its variant, the actors and names in it, and its
//! count among equal ones in that tick.
//!
//! The key of an event is a typed key per [`Event`] variant holding the same fields (a data reference by its id in the
//! data).

use indexmap::IndexMap;
use mvs_sim::Event;
use mvs_sim::events::{ElectricKind, Fid, NotifyRef, PopKind, SoundKey, UiAbilityOp, UiStateOp};
use mvs_sim::names::Name;

/// `baseKey`: what tells two events of one tick apart, without their count.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct EventKey {
    tag: std::mem::Discriminant<Event>,
    parts: Vec<u64>,
}

/// The fields of a key: the event's key fields, then the uiState op's and an item UI event's `actor`.
#[derive(Clone, Copy)]
enum F {
    Fighter,
    Attacker,
    Victim,
    Item,
    Team,
    Ev,
    Key,
    Cls,
    Name,
    Group,
    Kind,
    Phase,
    On,
    Hide,
    N,
    Add,
    Remove,
    Actor,
}

/// A `null` (a field that is there with no value: `rumbleStop`'s `name`), apart from every value.
const NULL: u64 = u64::MAX;

/// A key's parts: each field as its tag and its value.
struct Parts(Vec<u64>);

impl Parts {
    fn put(&mut self, f: F, v: u64) -> &mut Self {
        self.0.push(f as u64);
        self.0.push(v);
        self
    }
    fn int(&mut self, f: F, v: i32) -> &mut Self {
        self.put(f, u64::from(v.cast_unsigned()))
    }
    fn name(&mut self, f: F, v: Name) -> &mut Self {
        self.put(f, u64::from(v.0))
    }
    fn bool(&mut self, f: F, v: bool) -> &mut Self {
        self.put(f, u64::from(v))
    }
    /// A notify of the loaded data: the same on every simulation of the tick.
    fn notify(&mut self, f: F, n: &NotifyRef) -> &mut Self {
        self.put(f, (u64::from(n.montage.0) << 32) | u64::from(n.index))
    }
    /// A sound key (the string `'proj' + id`): its tag and its number.
    fn sound_key(&mut self, f: F, k: &SoundKey) -> &mut Self {
        self.put(f, (u64::from(k.tag.0) << 32) | u64::from(k.n.cast_unsigned()))
    }
    /// An optional field: left out where it is undefined.
    fn opt<T>(&mut self, v: Option<T>, put: impl FnOnce(&mut Self, T) -> &mut Self) -> &mut Self {
        if let Some(v) = v {
            put(self, v);
        }
        self
    }
    /// An item UI event of a spawned actor that is no item: its id is a projectile's, which meets the items' ids.
    fn actor(&mut self, actor: bool) -> &mut Self {
        if actor {
            self.put(F::Actor, 1);
        }
        self
    }
}

impl EventKey {
    /// The key of `e`: its variant and its `KEY_FIELDS` (`fighter`, `attacker`, `victim`, `item`, `team`, `ev`, `key`,
    /// `cls`, `name`, `group`, `kind`, `phase`, `on`, `hide`, `n`; a uiState's added id or removed name; an item UI
    /// event's `actor`).
    pub fn of(e: &Event) -> EventKey {
        use F::*;
        let mut p = Parts(Vec::with_capacity(8));
        match e {
            Event::Sound { fighter, ev, key, .. } => {
                p.int(Fighter, *fighter).name(Ev, *ev).opt(key.as_ref(), |p, k| p.sound_key(Key, k));
            }
            Event::SpawnedSound { instigator, ev, .. } => {
                p.int(Fighter, *instigator).name(Ev, *ev);
            }
            Event::SoundStart { fighter, ev, key } => {
                p.int(Fighter, *fighter).name(Ev, *ev).sound_key(Key, key);
            }
            Event::SoundStop { fighter, key, ev, .. } => {
                p.int(Fighter, *fighter).opt(*ev, |p, v| p.name(Ev, v)).sound_key(Key, key);
            }
            Event::Rtpc { fighter, name, .. }
            | Event::Rumble { fighter, name, .. }
            | Event::MatScalar { fighter, name, .. } => {
                p.int(Fighter, *fighter).name(Name, *name);
            }
            Event::RumbleStop { fighter, name, .. } => {
                p.int(Fighter, *fighter).put(Name, name.map_or(NULL, |n| u64::from(n.0)));
            }
            Event::Switch { fighter, group, .. } => {
                p.int(Fighter, *fighter).name(Group, *group);
            }
            Event::Hit { attacker, victim, .. } => {
                p.int(Attacker, *attacker).int(Victim, *victim);
            }
            Event::ItemFx { cls, item, fighter, .. } => {
                p.int(Fighter, *fighter).int(Item, *item).name(Cls, *cls);
            }
            Event::ProjectileDeath { cls, fighter, .. } => {
                p.int(Fighter, *fighter).name(Cls, *cls);
            }
            Event::ShockwaveVfx { fighter, cls, n, .. } => {
                p.int(Fighter, *fighter).name(Cls, *cls).int(N, *n);
            }
            Event::SlotActive { on, .. } | Event::CameraMovement { on } => {
                p.bool(On, *on);
            }
            Event::CameraShake { cls } | Event::MutatorPopText { cls, .. } => {
                p.name(Cls, *cls);
            }
            Event::WheelNext { index } | Event::WheelChange { index } => {
                p.int(N, *index);
            }
            Event::SmokeTrail { fighter, on }
            | Event::RageVfx { fighter, on }
            | Event::SpawnFx { fighter, on }
            | Event::RageGlow { fighter, on, .. }
            | Event::SwordGlow { fighter, on }
            | Event::EatUi { fighter, on, .. } => {
                p.int(Fighter, *fighter).bool(On, *on);
            }
            Event::DiVisual { fighter, attacker, .. } => {
                p.int(Fighter, *fighter).int(Attacker, *attacker);
            }
            Event::Backstab { fighter, victim } => {
                p.int(Fighter, *fighter).int(Victim, *victim);
            }
            Event::AryaKnife { fighter, kind, victim, .. } => {
                p.int(Fighter, *fighter).int(Victim, *victim).put(Kind, *kind as u64);
            }
            Event::GauntletHit { fighter, cls, victim } => {
                p.int(Fighter, *fighter).int(Victim, *victim).name(Cls, *cls);
            }
            Event::ReflectFx { item, .. } => {
                p.bool(Item, *item);
            }
            Event::PopText { fighter, kind, .. } => {
                p.int(Fighter, *fighter).put(Kind, *kind as u64);
            }
            Event::ItemUiCreate { item, fighter, actor, .. } => {
                p.int(Fighter, *fighter).int(Item, *item).actor(*actor);
            }
            Event::ItemUi { item, fighter, hide, actor, .. } => {
                p.int(Fighter, *fighter).int(Item, *item).bool(Hide, *hide).actor(*actor);
            }
            Event::ItemUiExit { item, fighter, actor } => {
                p.opt(*fighter, |p, f| p.int(Fighter, f)).int(Item, *item).actor(*actor);
            }
            Event::ElectricFx { fighter, kind, on, .. } => {
                p.int(Fighter, *fighter).put(Kind, *kind as u64).opt(*on, |p, v| p.bool(On, v));
            }
            Event::TazHealFx { fighter, kind } => {
                p.int(Fighter, *fighter).put(Kind, *kind as u64);
            }
            Event::MoveFx { fighter, kind, .. } => {
                p.int(Fighter, *fighter).put(Kind, *kind as u64);
            }
            Event::DisguiseFx { fighter, kind } => {
                p.int(Fighter, *fighter).put(Kind, *kind as u64);
            }
            Event::TeamScore { team, .. }
            | Event::MatchPoint { team }
            | Event::MatchPointShow { team }
            | Event::MatchOver { team } => {
                p.int(Team, *team);
            }
            Event::MatchEnd { phase, team } => {
                p.int(Team, *team).put(Phase, *phase as u64);
            }
            Event::UiState { fighter, op } => {
                p.int(Fighter, *fighter);
                match op {
                    UiStateOp::Add(a) => p.name(Add, a.id),
                    UiStateOp::Remove(r) => p.name(Remove, *r),
                };
            }
            Event::CloudLabel { fighter, on, hide, .. } => {
                p.int(Fighter, *fighter).bool(On, *on).opt(*hide, |p, v| p.bool(Hide, v));
            }
            Event::UiAbility { fighter, n, op } => {
                let kind = match op {
                    UiAbilityOp::Exit => 0,
                    UiAbilityOp::Error => 1,
                    UiAbilityOp::Update { .. } => 2,
                };
                p.int(Fighter, *fighter).put(Kind, kind).int(N, *n);
            }
            Event::NotifyVfx { fighter, n, on, .. }
            | Event::EmoteVfx { fighter, n, on, .. }
            | Event::ActorVfx { fighter, n, on, .. }
            | Event::ParticleNotify { fighter, n, on, .. } => {
                p.int(Fighter, *fighter).bool(On, *on).notify(N, n);
            }
            Event::HitVfx { victim, .. } => {
                p.int(Victim, *victim);
            }
            Event::ComboCounts { fighter, .. }
            | Event::CombatInput { fighter }
            | Event::MarkerBurst { fighter }
            | Event::MortarBoom { fighter, .. }
            | Event::AcceleratorBuff { fighter, .. }
            | Event::AcceleratorEnd { fighter, .. }
            | Event::Ko { fighter }
            | Event::ArmorHit { fighter, .. }
            | Event::ArmorBreak { fighter }
            | Event::Respawn { fighter }
            | Event::SlotBound { fighter, .. }
            | Event::PriorityAdd { fighter }
            | Event::KoVfx { fighter, .. }
            | Event::BlastBoxSound { fighter, .. }
            | Event::EvadeFx { fighter }
            | Event::RageResidual { fighter, .. }
            | Event::SizeScale { fighter, .. }
            | Event::EnlargeFx { fighter, .. }
            | Event::GrowFx { fighter }
            | Event::PolymorphFx { fighter, .. }
            | Event::TjPoof { fighter, .. }
            | Event::Stocks { fighter, .. }
            | Event::Abduct { fighter }
            | Event::IntroFx { fighter }
            | Event::IntroReveal { fighter }
            | Event::StruggleUi { fighter, .. }
            | Event::AbilityAmmo { fighter, .. }
            | Event::SubMeshAnim { fighter, .. }
            | Event::PulseHit { fighter, .. }
            | Event::AbilityUiCreate { fighter, .. } => {
                p.int(Fighter, *fighter);
            }
            Event::TutorialUi { .. } | Event::BounceVfx { .. } | Event::DoublePoints | Event::TimeUp => {}
        }
        EventKey { tag: std::mem::discriminant(e), parts: p.0 }
    }
}

/// What a tick queued for the first time (`fresh`) and what was shown for that tick before but did not come again
/// (`gone`: the prediction it came from was wrong); `waiting`: an event of it was left to wait (not shown, not kept as
/// shown), to come as fresh once the tick runs again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub fresh: Vec<Event>,
    pub gone: Vec<Event>,
    pub waiting: bool,
}

/// `EventLog`: by tick, the events shown for it, by key and count.
#[derive(Clone, Debug, Default)]
pub struct EventLog {
    shown: IndexMap<u32, IndexMap<(EventKey, u32), Event>>,
}

impl EventLog {
    pub fn new() -> EventLog {
        EventLog::default()
    }

    /// `take`: the tick's events as simulated now, against what was shown for it. An event `wait` names (by its index in
    /// `events`) that was not shown for the tick yet is left out (`Taken::waiting`); one shown already stays shown.
    pub fn take(&mut self, tick: u32, events: &[Event], wait: impl Fn(usize) -> bool) -> Taken {
        let before = self.shown.get(&tick);
        let mut now = IndexMap::with_capacity(events.len());
        let mut counts: IndexMap<EventKey, u32> = IndexMap::new();
        let mut fresh = Vec::new();
        let mut waiting = false;
        for (i, e) in events.iter().enumerate() {
            let b = EventKey::of(e);
            let n = counts.entry(b.clone()).or_insert(0);
            let k = (b, *n);
            *n += 1;
            if !before.is_some_and(|m| m.contains_key(&k)) {
                if wait(i) {
                    waiting = true;
                    continue;
                }
                fresh.push(e.clone());
            }
            now.insert(k, e.clone());
        }
        let gone = before.map_or_else(Vec::new, |b| {
            b.iter().filter(|(k, _)| !now.contains_key(*k)).map(|(_, e)| e.clone()).collect()
        });
        self.shown.insert(tick, now);
        Taken { fresh, gone, waiting }
    }

    /// `forget`: ticks up to this one are final (confirmed on every peer): they are not simulated again.
    pub fn forget(&mut self, up_to: u32) {
        self.shown.retain(|&t, _| t > up_to);
    }
}

/// The two sides of a hit that one of its one-shots names (fighter ids, -1 for an actor that is no fighter); `None`
/// where the event does not say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitSides {
    pub attacker: Option<Fid>,
    pub victim: Option<Fid>,
}

/// A hit's one-shot: a sound or a burst a hit landing (or dodged) plays once, which nothing takes back once shown
/// ([`undo`]), and its sides. The pain voice (`hit`), the hit sound (a `sound` with its `hit` part, the charged hit's
/// `sfx_shared_combat_charge_hit_*` on the victim), the impact sparks (`hitVfx`), the DI arrow (`diVisual`), the camera
/// shake, the armour's block and break, Arya's backstab, the gauntlet's hit; a dodged hit's PS_EvadeConfirm burst
/// (`evadeFx`), its `ui_ability_evade` and its DODGED text. The hit pose and the hit-stop are the World's state, which
/// goes back with it. A camera shake names no side (a move's own shake is no hit's: it is one only in a tick with a hit
/// in it); the victim-side ones are paired with their attacker by the tick's two-sided events.
pub fn hit_one_shot(e: &Event) -> Option<HitSides> {
    let sides = |attacker, victim| Some(HitSides { attacker, victim });
    match e {
        Event::Hit { attacker, victim, .. } => sides(Some(*attacker), Some(*victim)),
        Event::Sound { fighter, hit: Some(h), .. } => {
            sides(if *fighter >= 0 { Some(*fighter) } else { h.instigator }, Some(h.victim))
        }
        Event::Sound { fighter, ev, hit: None, .. }
            if [
                mvs_sim::name!("sfx_shared_combat_charge_hit_large"),
                mvs_sim::name!("sfx_shared_combat_charge_hit_small"),
                mvs_sim::name!("ui_ability_evade"),
            ]
            .contains(ev) =>
        {
            sides(None, Some(*fighter))
        }
        Event::DiVisual { fighter, attacker, .. } => sides(Some(*attacker), Some(*fighter)),
        Event::Backstab { fighter, victim } | Event::GauntletHit { fighter, victim, .. } => {
            sides(Some(*fighter), Some(*victim))
        }
        Event::HitVfx { victim, .. } => sides(None, Some(*victim)),
        Event::ArmorHit { fighter, .. }
        | Event::ArmorBreak { fighter }
        | Event::EvadeFx { fighter }
        // (the DODGED word and its removal wait alike, so the removal never comes first)
        | Event::PopText { fighter, kind: PopKind::Dodged | PopKind::DodgedOff, .. } => sides(None, Some(*fighter)),
        Event::CameraShake { .. } => sides(None, None),
        _ => None,
    }
}

/// Which of a predicted tick's events (one not confirmed yet) are hit one-shots that wait for its confirmation (by
/// index; `None`: none waits). `remote`: whether a fighter's input on the tick is a guess (a remote player's or a
/// bot's); `any`: whether the match has such a fighter.
///
/// A rollback session shows a predicted tick's events at once, and a wrong guess of the other player's input can turn
/// the hit it showed into a dodge: the hit's sound and sparks would have played for a hit that never was (a one-shot
/// cannot be taken back). So a hit's one-shots wait while its tick is not confirmed and its attacker or its victim is a
/// guessed fighter, and play the frame the tick is confirmed, as the confirmed run has them (the ones it lacks never
/// play), a round trip late at the most. A hit between fighters whose inputs this peer knows (its own players) plays at
/// once; a bot's input on a predicted tick is held from its last ruled one, so its hits wait too. A remote player's
/// stream ruled up to the tick waits all the same (another's guess can still move the hit, and the choice stays the
/// same each time the tick is shown again, so a session that goes back every frame shows what one that kept its
/// predicted line does). A one-shot that names only its victim takes the attackers the tick's two-sided events pair
/// with that victim; one with no attacker in the tick (a dodge's DODGED, a lone armour block) waits in a match with a
/// remote player. The port's own: the beta's servers ruled the hits.
pub fn hits_waiting(events: &[Event], remote: impl Fn(Fid) -> bool, any: bool) -> Option<Vec<bool>> {
    if !any {
        return None;
    }
    let sides: Vec<Option<HitSides>> = events.iter().map(hit_one_shot).collect();
    if sides.iter().all(Option::is_none) {
        return None;
    }
    let pairs: Vec<(Fid, Fid)> = sides
        .iter()
        .filter_map(|s| match s {
            Some(HitSides { attacker: Some(a), victim: Some(v) }) => Some((*a, *v)),
            _ => None,
        })
        .collect();
    let waits: Vec<bool> = sides
        .iter()
        .map(|s| match *s {
            None => false,
            Some(HitSides { attacker: Some(a), victim: Some(v) }) => remote(a) || remote(v),
            Some(HitSides { attacker: None, victim: Some(v) }) => {
                let mut by = pairs.iter().filter(|p| p.1 == v).peekable();
                remote(v) || by.peek().is_none() || by.any(|p| remote(p.0))
            }
            Some(HitSides { attacker: Some(a), victim: None }) => remote(a),
            Some(HitSides { attacker: None, victim: None }) => pairs.iter().any(|p| remote(p.0) || remote(p.1)),
        })
        .collect();
    waits.contains(&true).then_some(waits)
}

/// `undo`: the event that takes back one that was shown from a wrong prediction, where one exists: what was switched
/// on goes off and the other way round. Single shots (a sound, a burst of particles) are left to play out.
pub fn undo(e: &Event) -> Option<Event> {
    let mut u = e.clone();
    match &mut u {
        // A notify's end taken back is not turned into a begin: the effect would start again with no end to come when
        // the resim ended it at another tick (a dodge cancelled, a hit landing in a long move), and stay on for good.
        // Deviation: an end a correction moves later cuts the effect off those few ticks early.
        Event::NotifyVfx { on: false, .. }
        | Event::EmoteVfx { on: false, .. }
        | Event::ActorVfx { on: false, .. }
        | Event::ParticleNotify { on: false, .. } => return None,
        Event::SoundStart { fighter, key, .. } => {
            return Some(Event::SoundStop {
                fighter: *fighter,
                key: *key,
                fade: None,
                ev: None,
                curve: None,
                cut: false,
            });
        }
        // (a taunt's sticker over the head, AnimNotify_PlayEmoteVFX: removed at its NotifyEnd; Arya's sword: a glow
        // lit by a montage the prediction got wrong stays lit until her next Off otherwise; Taz's Chew / Spit labels:
        // a wrong prediction's are taken off, every one of them)
        Event::SmokeTrail { on, .. }
        | Event::RageVfx { on, .. }
        | Event::SpawnFx { on, .. }
        | Event::RageGlow { on, .. }
        | Event::NotifyVfx { on, .. }
        | Event::EmoteVfx { on, .. }
        | Event::ActorVfx { on, .. }
        | Event::ParticleNotify { on, .. }
        | Event::SwordGlow { on, .. }
        | Event::EatUi { on, .. }
        | Event::CameraMovement { on } => *on = !*on,
        // (the TeamFightCloud's NEUTRAL + attack label likewise, a wrong one taken off at once)
        Event::CloudLabel { on, hide, .. } => {
            *on = !*on;
            *hide = Some(true);
        }
        Event::ElectricFx { kind, on, .. } => {
            if *kind != ElectricKind::Loop {
                return None;
            }
            *on = Some(!on.unwrap_or(false));
        }
        Event::ItemUiCreate { item, fighter, actor, .. } => {
            return Some(Event::ItemUiExit { item: *item, fighter: Some(*fighter), actor: *actor });
        }
        Event::ItemUi { hide, .. } => *hide = !*hide,
        Event::UiState { fighter, op } => {
            let UiStateOp::Add(a) = op else { return None };
            return Some(Event::UiState { fighter: *fighter, op: UiStateOp::Remove(a.id) });
        }
        // (the struggle bar a wrong prediction showed is hidden; a hide it made is left: the next call sets the bar)
        Event::StruggleUi { time_left, hide_input, .. } => {
            // (NaN too: the test is `timeLeft > 0`)
            if (*time_left).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return None;
            }
            *time_left = 0.0;
            *hide_input = false;
        }
        _ => return None,
    }
    Some(u)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::events::SoundHit;

    fn sound(fighter: Fid, ev: u32) -> Event {
        Event::Sound { fighter, ev: Name(ev), x: None, y: None, hit: None, pooled: false, key: None }
    }

    #[test]
    fn a_tick_simulated_again_shows_only_what_is_new_and_what_went() {
        let mut log = EventLog::new();
        let a = sound(0, 1);
        assert_eq!(log.take(5, &[a.clone(), a.clone()], |_| false).fresh.len(), 2);
        // the second of the two gone, another in its place
        let b = Event::Ko { fighter: 1 };
        let t = log.take(5, &[a.clone(), b.clone()], |_| false);
        assert_eq!(t.fresh, vec![b]);
        assert_eq!(t.gone, vec![a.clone()]);
        // a value outside the key (x) does not make it another event
        let mut moved = sound(0, 1);
        if let Event::Sound { x, .. } = &mut moved {
            *x = Some(3.0);
        }
        assert_eq!(log.take(5, &[moved, Event::Ko { fighter: 1 }], |_| false), Taken::default());
        log.forget(5);
        assert_eq!(log.take(5, std::slice::from_ref(&a), |_| false).fresh, vec![a]);
    }

    #[test]
    fn a_null_name_and_an_undefined_field_are_kept_apart() {
        let stop = |name| Event::RumbleStop { fighter: 0, name, tag: Name(1) };
        assert_ne!(EventKey::of(&stop(None)), EventKey::of(&stop(Some(Name(0)))));
        let e = |on| Event::ElectricFx { fighter: 0, kind: ElectricKind::Loop, on, target: None, x: None, y: None };
        assert_ne!(EventKey::of(&e(None)), EventKey::of(&e(Some(false))));
    }

    #[test]
    fn undo_switches_back() {
        let e = Event::ElectricFx { fighter: 0, kind: ElectricKind::Loop, on: None, target: None, x: None, y: None };
        assert!(matches!(undo(&e), Some(Event::ElectricFx { on: Some(true), .. })));
        let burst =
            Event::ElectricFx { fighter: 0, kind: ElectricKind::Burst, on: None, target: None, x: None, y: None };
        assert_eq!(undo(&burst), None);
        let c = Event::ItemUiCreate { item: 3, fighter: 1, action: 0, on_ground: true, actor: true };
        assert_eq!(undo(&c), Some(Event::ItemUiExit { item: 3, fighter: Some(1), actor: true }));
        let s = Event::StruggleUi { fighter: 0, time_left: 1.0, total: 2.0, hide_input: true };
        assert!(matches!(undo(&s), Some(Event::StruggleUi { hide_input: false, .. })));
        assert_eq!(undo(&sound(0, 1)), None);
    }

    /// A tick shown as the session shows it: on a predicted tick (`fin` false) the hit one-shots of slot 1 (the remote
    /// player; 0 is this peer's, 2 a bot) wait.
    fn show(log: &mut EventLog, tick: u32, events: &[Event], fin: bool) -> Vec<Event> {
        let waits = if fin { None } else { hits_waiting(events, |f| f == 1, true) };
        let taken = log.take(tick, events, |i| waits.as_ref().is_some_and(|w| w[i]));
        let mut out: Vec<Event> = taken.gone.iter().filter_map(undo).collect();
        out.extend(taken.fresh);
        out
    }

    fn hit_of(attacker: Fid, victim: Fid) -> Vec<Event> {
        let hit = SoundHit { victim, z_floor: None, charge: None, surface: None, instigator: None };
        vec![
            Event::Sound { fighter: attacker, ev: Name(9), x: None, y: None, hit: Some(hit), pooled: false, key: None },
            Event::Hit {
                attacker,
                victim,
                damage: 5.0,
                pain_damage: 5.0,
                speed: 0.0,
                hitpause: 0.0,
                lockout: 0.0,
                x: 0.0,
                y: 0.0,
                light: false,
            },
            Event::HitVfx {
                victim,
                x: 0.0,
                y: 0.0,
                z_floor: 0.0,
                vx: 0.0,
                vy: 0.0,
                dist: 0.0,
                decay_stacks: 0.0,
                override_vfx: None,
                force_small: false,
            },
            Event::CameraShake { cls: Name(4) },
        ]
    }

    fn dodge_of(dodger: Fid) -> Vec<Event> {
        vec![
            Event::EvadeFx { fighter: dodger },
            Event::Sound {
                fighter: dodger,
                ev: mvs_sim::name!("ui_ability_evade"),
                x: None,
                y: None,
                hit: None,
                pooled: false,
                key: None,
            },
            Event::PopText { fighter: dodger, kind: PopKind::Dodged, stacks: 0.0, gain: None, params: None },
        ]
    }

    fn hit_sounds(out: &[Event]) -> usize {
        out.iter().filter(|e| matches!(e, Event::Sound { hit: Some(_), .. })).count()
    }

    #[test]
    fn a_remote_guess_hit_taken_back_as_a_dodge_plays_no_hit_sound() {
        let mut log = EventLog::new();
        let mut walk = vec![sound(1, 2)];
        walk.extend(hit_of(1, 0));
        // predicted: the remote's swing lands; only what is no hit's plays
        assert_eq!(show(&mut log, 10, &walk, false), vec![sound(1, 2)]);
        // shown again on another guess, still predicted: nothing new
        assert_eq!(show(&mut log, 10, &walk, false), vec![]);
        // confirmed: this peer had dodged it
        let mut ruled = vec![sound(1, 2)];
        ruled.extend(dodge_of(0));
        let out = show(&mut log, 10, &ruled, true);
        assert_eq!(hit_sounds(&out), 0);
        assert!(!out.iter().any(|e| hit_one_shot(e).is_some_and(|s| s.attacker.is_some())), "{out:?}");
        assert_eq!(out, dodge_of(0));
    }

    #[test]
    fn a_remote_guess_hit_confirmed_plays_once_on_confirmation() {
        let mut log = EventLog::new();
        let hit = hit_of(0, 1);
        assert_eq!(show(&mut log, 10, &hit, false), vec![]);
        let out = show(&mut log, 10, &hit, true);
        assert_eq!(out, hit);
        // the tick run again from a snapshot behind it: shown already
        assert_eq!(show(&mut log, 10, &hit, true), vec![]);
    }

    #[test]
    fn a_hit_between_known_inputs_plays_at_once() {
        let mut log = EventLog::new();
        // the bot hits this peer's player: shown on the predicted line, once
        let hit = hit_of(2, 0);
        assert_eq!(show(&mut log, 10, &hit, false), hit);
        assert_eq!(show(&mut log, 10, &hit, true), vec![]);
        // a move's own shake in a tick with no hit does not wait
        let shake = [Event::CameraShake { cls: Name(4) }];
        assert_eq!(show(&mut log, 11, &shake, false), shake.to_vec());
        // a dodge names no attacker: it waits in a match with a remote player
        assert_eq!(show(&mut log, 12, &dodge_of(0), false), vec![]);
        assert_eq!(hits_waiting(&dodge_of(0), |_| false, false), None);
    }

    #[test]
    fn a_one_shot_shown_already_stays_shown_when_its_tick_turns_to_waiting() {
        let mut log = EventLog::new();
        // shown at once as the bot's hit, run again with the remote's too from a new guess: not shown twice
        let a = hit_of(2, 0);
        assert_eq!(show(&mut log, 10, &a, false), a);
        let mut both = a.clone();
        both.extend(hit_of(1, 0));
        assert_eq!(show(&mut log, 10, &both, false), vec![]);
        let out = show(&mut log, 10, &both, true);
        assert_eq!(out, hit_of(1, 0));
    }

    #[test]
    fn a_notify_end_taken_back_never_starts_its_effect_again() {
        let n = NotifyRef { montage: Name(7), index: 2 };
        let vfx = |on| Event::NotifyVfx { fighter: 0, n, on, left: false, copy: false, poly: false };
        let mut log = EventLog::new();
        log.take(5, &[vfx(true)], |_| false);
        log.take(10, &[vfx(false)], |_| false);
        // the resim ends it at tick 7 instead; tick 10's end goes
        let mut shown: Vec<Event> = Vec::new();
        for (t, evs) in [(7, vec![vfx(false)]), (10, vec![])] {
            let taken = log.take(t, &evs, |_| false);
            shown.extend(taken.gone.iter().filter_map(undo));
            shown.extend(taken.fresh);
        }
        assert!(!shown.iter().any(|e| matches!(e, Event::NotifyVfx { on: true, .. })), "{shown:?}");
        // a begin taken back still ends its effect
        assert!(matches!(undo(&vfx(true)), Some(Event::NotifyVfx { on: false, .. })));
    }
}
