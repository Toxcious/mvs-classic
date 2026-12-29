//! The sim's events under rollback. A tick that is simulated again queues its events again;
//! the presenter must show each one once. An event's key is its tick, its variant, the actors and names in it, and its
//! count among equal ones in that tick.
//!
//! The key of an event is a typed key per [`Event`] variant holding the same fields (a data reference by its id in the
//! data).

use indexmap::IndexMap;
use mvs_sim::Event;
use mvs_sim::combat::hits::HitFeedback;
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
            Event::ProjectileDeath { cls, fighter, .. } | Event::AuthoredEnd { cls, fighter, .. } => {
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
            | Event::ParryFx { fighter }
            | Event::EvadeTimeFx { fighter, .. }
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
            Event::TutorialUi { .. } | Event::BounceVfx { .. } | Event::DoublePoints | Event::TimeUp { .. } => {}
        }
        EventKey { tag: std::mem::discriminant(e), parts: p.0 }
    }

    /// The fighter the key names (its `fighter` field, a spawned sound's `instigator`), if any.
    pub fn fighter(&self) -> Option<Fid> {
        self.parts
            .as_chunks::<2>()
            .0
            .iter()
            .find(|[tag, _]| *tag == F::Fighter as u64)
            .and_then(|[_, v]| u32::try_from(*v).ok())
            .map(u32::cast_signed)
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
        | Event::ParryFx { fighter }
        // (the DODGED word and its removal wait alike, so the removal never comes first; PARRIED in its place too)
        | Event::PopText { fighter, kind: PopKind::Dodged | PopKind::DodgedOff | PopKind::Parried, .. } => {
            sides(None, Some(*fighter))
        }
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

/// Include the hit's plain sounds, voice lines, rumble and decay text. Only the sim knows which of these the hit caused.
/// A move's own cue can name the same fighter and play in the same tick.
pub(crate) fn hits_waiting_with_feedback(
    events: &[Event],
    feedback: &[HitFeedback],
    remote: impl Fn(Fid) -> bool,
    any: bool,
) -> Option<Vec<bool>> {
    let mut waits = hits_waiting(events, &remote, any);
    if any {
        for cue in feedback {
            if cue.queue.is_none() && (remote(cue.victim) || cue.attacker.is_some_and(&remote)) {
                waits.get_or_insert_with(|| vec![false; events.len()])[cue.index] = true;
            }
        }
    }
    waits
}

/// Events of a predicted tick that wait for its confirmation whatever the tick holds: what a guess can get wrong and
/// nothing takes back. The match's end (`MatchOver`, `MatchEnd`) and the losers it abducts (`Abduct`: a time-up's
/// winners come from the scores, which a guess can move); every score the HUD keeps until the next (`TeamScore`: a
/// ring-out's point in each team style, a Free For All bonus, its leader moved by a hit's damage; `Stocks`;
/// `MatchPoint`). The port's own: the beta's servers ruled the scores.
pub fn confirmed_only(e: &Event) -> bool {
    // A predicted impact can destroy a projectile that a ruled dodge leaves flying. Its loop may have started
    // before the rollback window, so there is no start to replay. Hold the stop until the end is confirmed.
    // These keys include the spawn sequence (also the rocket's descent loop), so the stop cannot cut off the
    // next shot. A predicted launch still plays at once and undo can stop it if the launch itself disappears.
    if let Event::SoundStop { key, .. } = e {
        // InterruptVO must also wait for a hit's line to start. Each speaker numbers its lines in order.
        return key.tag == mvs_sim::name!("proj")
            || key.tag == mvs_sim::name!("proj#d")
            || key.tag == mvs_sim::name!(":vo");
    }
    matches!(
        e,
        Event::MatchOver { .. }
            | Event::MatchEnd { .. }
            | Event::Abduct { .. }
            | Event::TeamScore { .. }
            | Event::Stocks { .. }
            | Event::MatchPoint { .. }
    )
}

/// Which of a predicted tick's events wait for its confirmation as a ring-out's (by index; `None`: no ring-out in the
/// tick, or `any` false: no fighter's input is a guess). Every way a fighter leaves the match by the blast box runs
/// `blast.rs` `ring_out` (a hit, a stage hazard, a self-destruct, any team style, the stock rule, a mode's round end)
/// and posts `Ko` and a player's `KoVfx`, or a minion's `BlastBoxSound`. A tick with one holds those, its camera
/// shake, its pop texts (the Free For All's ring-out, assist and spree points), its plain sounds of any fighter (the
/// reactions to the ring-out: an ally's rage, a perk's refresh, a stage's own) and every event of a loser that nothing
/// takes back ([`undo`]: its death voice, its `mix_stop_all_character_sfx`, its sound stops); the scores wait in any
/// tick ([`confirmed_only`]). A guess the ruled run turns into a recovery would otherwise have shown the blast and
/// given the point to a fighter that comes back. Switches that `undo` takes back are left to it, and so are a keyed
/// sound and another fighter's ends except for stops held by [`confirmed_only`]. Holding an end ahead of a new
/// start with the same key would let the start come first. The held events play when the tick is confirmed, and
/// never when the ruled run has no ring-out there. The port's own: the beta's servers ruled the ring-outs.
pub fn ring_out_waiting(events: &[Event], any: bool) -> Option<Vec<bool>> {
    if !any {
        return None;
    }
    let losers: Vec<Fid> = events
        .iter()
        .filter_map(|e| match e {
            Event::Ko { fighter } | Event::KoVfx { fighter, .. } | Event::BlastBoxSound { fighter, .. } => {
                Some(*fighter)
            }
            _ => None,
        })
        .collect();
    if losers.is_empty() {
        return None;
    }
    let waits = events
        .iter()
        .map(|e| match e {
            Event::Ko { .. }
            | Event::KoVfx { .. }
            | Event::BlastBoxSound { .. }
            | Event::CameraShake { .. }
            | Event::PopText { .. }
            | Event::Sound { key: None, .. }
            | Event::SpawnedSound { .. } => true,
            _ => undo(e).is_none() && EventKey::of(e).fighter().is_some_and(|f| losers.contains(&f)),
        })
        .collect();
    Some(waits)
}

/// A frame's events to show, in the order they go out: the take-backs ([`undo`]) of every tick it showed again, then
/// every tick's fresh events. A frame that goes back can move a switch to an earlier tick: the new tick's start comes
/// in the frame ahead of the old tick's take-back, and a take-back handed out after it (a keyed sound's stop naming
/// the key the new start uses) would end what just started. Taking the old line back whole before the new one is shown
/// keeps every kind of switch right (an end moved earlier is not undone into a begin after it either), where dropping
/// an undo whose key a fresh event of the frame names would have to know each kind's key.
#[derive(Debug, Default)]
pub struct Shown {
    undos: Vec<Event>,
    fresh: Vec<Event>,
}

impl Shown {
    /// A tick's `take`, added to the frame's.
    pub fn add(&mut self, taken: Taken) {
        self.undos.extend(taken.gone.iter().filter_map(undo));
        self.fresh.extend(taken.fresh);
    }

    /// The frame's events in their order.
    pub fn into_events(self) -> Vec<Event> {
        let mut out = self.undos;
        out.extend(self.fresh);
        out
    }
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
    /// player; 0 is this peer's, 2 a bot), a ring-out's events and the `confirmed_only` ones wait.
    fn show(log: &mut EventLog, tick: u32, events: &[Event], fin: bool) -> Vec<Event> {
        show_with_feedback(log, tick, events, fin, &[])
    }

    fn show_with_feedback(
        log: &mut EventLog,
        tick: u32,
        events: &[Event],
        fin: bool,
        feedback: &[HitFeedback],
    ) -> Vec<Event> {
        let waits = if fin { None } else { hits_waiting_with_feedback(events, feedback, |f| f == 1, true) };
        let rings = if fin { None } else { ring_out_waiting(events, true) };
        let only = |i: usize| !fin && confirmed_only(&events[i]);
        let taken = log.take(tick, events, |i| {
            only(i) || waits.as_ref().is_some_and(|w| w[i]) || rings.as_ref().is_some_and(|r| r[i])
        });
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
    fn a_moves_startup_stays_immediate_when_its_impact_waits() {
        let rumble = |fighter, name| Event::Rumble {
            fighter,
            name: Name(name),
            looping: false,
            tag: Name::NONE,
            ignore_time_dilation: false,
            play_while_paused: false,
        };
        for (attacker, victim) in [(0, 1), (1, 0)] {
            let mut log = EventLog::new();
            let startup = vec![rumble(attacker, 1), sound(attacker, 2)];
            let mut hit = hit_of(attacker, victim);
            let first = startup.len() + hit.len();
            hit.extend([
                sound(attacker, 3),
                sound(attacker, 4),
                rumble(attacker, 5),
                rumble(victim, 6),
                Event::PopText { fighter: attacker, kind: PopKind::AttackDecay, stacks: 4.0, gain: None, params: None },
            ]);
            let mut all = startup.clone();
            all.extend(hit.clone());
            let feedback: Vec<_> = (first..all.len())
                .map(|index| HitFeedback { index, queue: None, attacker: Some(attacker), victim })
                .collect();
            let mut dodge = startup.clone();
            dodge.extend(dodge_of(victim));
            assert_eq!(show_with_feedback(&mut log, 10, &all, false, &feedback), startup);
            assert_eq!(show(&mut log, 10, &dodge, true), dodge_of(victim));
            assert_eq!(show(&mut log, 11, &dodge, false), startup);
            assert_eq!(show(&mut log, 11, &all, true), hit);
            assert!(show(&mut log, 11, &all, true).is_empty());
            assert_eq!(show_with_feedback(&mut log, 12, &all, false, &feedback), startup);
            assert_eq!(show(&mut log, 12, &all, true), hit);
            assert!(show(&mut log, 12, &all, true).is_empty());
            assert_eq!(hits_waiting_with_feedback(&all, &feedback, |_| false, true), None);
        }
    }

    #[test]
    fn a_dodged_sandwich_keeps_only_the_later_destruction_sound() {
        use mvs_sim::input::NO_INPUT;
        use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
        use mvs_sim::{InputState, World};

        let setup = MatchSetup {
            players: [("shaggy", 0), ("batman", 1)]
                .into_iter()
                .map(|(key, team)| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
                .collect(),
            team_style: TeamStyle::OneVsOne,
            rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
            flow: true,
            allow_hazards: true,
            ..Default::default()
        };
        // The hit also wins the roll for the attacker's voice line.
        let Some(mut h) = mvs_sim_trace::harness::fresh_on(&setup, 2_800_102, "m011") else { return };
        let w = &mut h.w;
        for _ in 1..INPUT_OPEN_TICKS {
            w.events.clear();
            w.step(&[NO_INPUT; 2]);
        }
        for t in 0..50 {
            w.events.clear();
            let throw = InputState { y: -1.0, special: true, ..NO_INPUT };
            w.step(&[if t == 4 { throw } else { NO_INPUT }, NO_INPUT]);
        }
        w.events.clear();
        let mut predicted = w.clone();
        predicted.predicted = true;
        predicted.step(&[NO_INPUT; 2]);
        let cues = |world: &World, events: &[Event]| {
            let mut counts = [0; 4];
            for e in events {
                match e {
                    Event::Rumble { fighter: 1, .. } => counts[0] += 1,
                    Event::Sound { ev, hit: None, .. } => match world.names.str(*ev) {
                        "sfx_cha_shaggy_sandwich_hit" => counts[1] += 1,
                        "sfx_cha_shaggy_sandwich_impact" => counts[2] += 1,
                        _ => {}
                    },
                    Event::SoundStart { fighter: 0, key, .. } if key.tag == mvs_sim::name!(":vo") => counts[3] += 1,
                    _ => {}
                }
            }
            counts
        };
        let mut log = EventLog::new();
        let guessed = show_with_feedback(&mut log, 50, &predicted.events, false, &predicted.scratch.hit_feedback);
        assert_eq!(cues(&predicted, &predicted.events), [1; 4]);
        assert_eq!(cues(&predicted, &guessed), [0; 4]);
        w.step(&[NO_INPUT, InputState { x: -1.0, dodge: true, ..NO_INPUT }]);
        let ruled = show(&mut log, 50, &w.events, true);
        assert!(ruled.iter().any(|e| matches!(e, Event::EvadeFx { fighter: 1 })));
        assert_eq!(cues(w, &ruled), [0; 4]);
        w.predicted = true;
        for t in 51..=71 {
            w.events.clear();
            w.step(&[NO_INPUT; 2]);
            let shown = show_with_feedback(&mut log, t, &w.events, false, &w.scratch.hit_feedback);
            assert_eq!(cues(w, &shown), [0, 0, i32::from(t == 71), 0]);
        }
    }

    #[test]
    fn a_hit_voice_plays_before_its_interruption() {
        let mut log = EventLog::new();
        let key = SoundKey { tag: mvs_sim::name!(":vo"), n: 1 };
        let start = [Event::SoundStart { fighter: 0, ev: Name(42), key }];
        let stop = [Event::SoundStop { fighter: 0, key, fade: Some(0.01), ev: None, curve: None, cut: false }];
        let feedback = [HitFeedback { index: 0, queue: None, attacker: Some(0), victim: 1 }];
        assert!(show_with_feedback(&mut log, 50, &start, false, &feedback).is_empty());
        assert!(show(&mut log, 51, &stop, false).is_empty());
        assert_eq!(show(&mut log, 50, &start, true), start);
        assert_eq!(show(&mut log, 51, &stop, true), stop);
        assert!(show(&mut log, 51, &stop, true).is_empty());
        // A line outside the hit still starts immediately and can be taken back.
        let next = [Event::SoundStart { fighter: 0, ev: Name(43), key: SoundKey { n: 2, ..key } }];
        assert_eq!(show(&mut log, 52, &next, false), next);
        assert_eq!(show(&mut log, 52, &[], true), [undo(&next[0]).expect("the next line's stop")]);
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

    /// Fighter `loser`'s ring-out by fighter `by` as blast.rs and flow.rs post it in one tick (a Free For All's).
    fn ring_out_of(loser: Fid, by: Fid) -> Vec<Event> {
        let p = [0.0, 0.0];
        vec![
            Event::KoVfx { fighter: loser, asset: Name(20), hold: 1.0, p, tl: p, tr: p, bl: p, center: p },
            sound(loser, 21),
            sound(loser, 22),
            Event::SoundStop { fighter: loser, key: key(23), fade: None, ev: None, curve: None, cut: false },
            Event::PopText { fighter: by, kind: PopKind::FfaRingout, stacks: 1.0, gain: None, params: None },
            Event::TeamScore { team: by, score: 1.0, is_leader: true, tied: false },
            Event::Stocks { fighter: loser, stocks: 2 },
            Event::MatchPoint { team: by },
            Event::Ko { fighter: loser },
            Event::CameraShake { cls: Name(24) },
        ]
    }

    fn key(n: i32) -> SoundKey {
        SoundKey { tag: Name(30), n }
    }

    #[test]
    fn a_ring_out_the_ruled_run_takes_back_shows_none_of_its_events() {
        let mut log = EventLog::new();
        // this peer's (0) walk, the remote's (1) ring-out on a guess, and a switch of the loser's
        let start = Event::SoundStart { fighter: 1, ev: Name(25), key: key(26) };
        let mut guess = vec![sound(0, 2), start.clone()];
        guess.extend(ring_out_of(1, 0));
        // (the tick's plain sounds wait with it, this peer's walk too; the loser's switch is left to `undo`)
        assert_eq!(show(&mut log, 20, &guess, false), vec![start.clone()]);
        assert_eq!(show(&mut log, 20, &guess, false), vec![]);
        // ruled: the remote jumped back
        let ruled = vec![sound(0, 2), sound(1, 27)];
        let out = show(&mut log, 20, &ruled, true);
        assert_eq!(out, vec![undo(&start).expect("a stop"), sound(0, 2), sound(1, 27)]);
    }

    #[test]
    fn a_confirmed_ring_out_shows_each_of_its_events_once() {
        let mut log = EventLog::new();
        let mut guess = vec![sound(0, 2)];
        guess.extend(ring_out_of(1, 0));
        assert_eq!(show(&mut log, 20, &guess, false), vec![]);
        assert_eq!(show(&mut log, 20, &guess, true), guess);
        // run again from a snapshot behind it: shown already
        assert_eq!(show(&mut log, 20, &guess, true), vec![]);
        // a minion's ring-out waits alike, but for a keyed start; a match with no guessed fighter waits for none
        let start = Event::SoundStart { fighter: 0, ev: Name(25), key: key(26) };
        let minion = vec![Event::BlastBoxSound { fighter: 5, p: [0.0, 0.0] }, sound(5, 28), start];
        assert_eq!(ring_out_waiting(&minion, true), Some(vec![true, true, false]));
        assert_eq!(ring_out_waiting(&guess, false), None);
        assert_eq!(ring_out_waiting(&[sound(1, 21)], true), None);
    }

    #[test]
    fn a_score_and_an_abduction_wait_in_any_tick() {
        let mut log = EventLog::new();
        // a Free For All leader moved by a hit's damage, a time-up's losers
        let tick =
            vec![Event::TeamScore { team: 2, score: 1.0, is_leader: true, tied: true }, Event::Abduct { fighter: 1 }];
        assert_eq!(show(&mut log, 30, &tick, false), vec![]);
        assert_eq!(show(&mut log, 30, &tick, true), tick);
    }

    #[test]
    fn a_projectile_loop_survives_a_predicted_hit_until_the_ruled_end() {
        let mut log = EventLog::new();
        let key = SoundKey { tag: mvs_sim::name!("proj"), n: 7 };
        let start = [Event::SoundStart { fighter: 0, ev: mvs_sim::name!("sfx_cha_shaggy_sandwich_loop"), key }];
        let stop = [Event::SoundStop { fighter: 0, key, fade: None, ev: None, curve: None, cut: false }];
        assert_eq!(show(&mut log, 22, &start, false), start);
        assert!(show(&mut log, 22, &start, true).is_empty());
        log.forget(22);
        // The defender dodged. The corrected line never starts this loop again.
        assert!(show(&mut log, 50, &stop, false).is_empty());
        assert!(show(&mut log, 50, &[], true).is_empty());
        // The actual end waits, then goes out once even on a second pass over that tick.
        assert!(show(&mut log, 71, &stop, false).is_empty());
        assert_eq!(show(&mut log, 71, &stop, true), stop);
        assert!(show(&mut log, 71, &stop, true).is_empty());
    }

    #[test]
    fn a_projectile_loop_ends_once_with_its_owner_or_its_retracted_launch() {
        let mut log = EventLog::new();
        let key = SoundKey { tag: mvs_sim::name!("proj#d"), n: 8 };
        let start = [Event::SoundStart { fighter: 0, ev: mvs_sim::name!("sfx_cha_bugs_rocketride_loop_down"), key }];
        let stop = undo(&start[0]).expect("the launch can be taken back");
        let end = [stop.clone(), Event::Ko { fighter: 0 }];
        assert_eq!(show(&mut log, 10, &start, false), start);
        assert!(show(&mut log, 11, &end[..1], false).is_empty());
        assert!(show(&mut log, 11, &end, false).is_empty());
        assert_eq!(show(&mut log, 10, &[], true), [stop]);
        assert!(show(&mut log, 11, &[], true).is_empty());

        let mut log = EventLog::new();
        assert_eq!(show(&mut log, 10, &start, true), start);
        assert!(show(&mut log, 11, &end, false).is_empty());
        assert_eq!(show(&mut log, 11, &end, true), end);
    }

    #[test]
    fn a_keyed_sound_a_rollback_moves_earlier_keeps_playing() {
        let start = Event::SoundStart { fighter: 0, ev: Name(40), key: key(41) };
        let mut log = EventLog::new();
        let mut frame = Shown::default();
        frame.add(log.take(10, std::slice::from_ref(&start), |_| false));
        assert_eq!(frame.into_events(), vec![start.clone()]);
        // the frame that goes back starts it at tick 9 instead: tick 10's start is taken back before the new one
        let mut frame = Shown::default();
        frame.add(log.take(9, std::slice::from_ref(&start), |_| false));
        frame.add(log.take(10, &[], |_| false));
        let out = frame.into_events();
        assert_eq!(out, vec![undo(&start).expect("a stop"), start]);
        // an end moved earlier likewise: the old end's take-back (a begin) never comes after the new end
        let trail = |on| Event::SmokeTrail { fighter: 0, on };
        log.take(20, &[trail(false)], |_| false);
        let mut frame = Shown::default();
        frame.add(log.take(18, &[trail(false)], |_| false));
        frame.add(log.take(20, &[], |_| false));
        assert_eq!(frame.into_events(), vec![trail(true), trail(false)]);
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
