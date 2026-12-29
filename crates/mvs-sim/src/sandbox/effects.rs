//! Offline Lab status timers, armor and perk choices. Buffs go through the ordinary
//! BeginPlay, stack and EndPlay paths, including their HUD and movement changes.
use super::{Command, Effect, Perk, Target, fighters, notice};
use crate::combat::buffs::{buff, buff_mut, buff_of, end_buff, inst_view, spawn_buff};
use crate::combat::defense::{ArmorPack, add_armor_pack, add_temp_health_pack, remove_armor, remove_temp_health_pack};
use crate::combat::perks::{self, give_perk_stack};
use crate::fighter::FighterId;
use crate::fighter::common::lit;
use crate::names::Name;
use crate::{Real, World, real};
use indexmap::IndexMap;
use mvs_data::tables::PerkEntry;
use mvs_data::value::{Props, Value};
use std::sync::LazyLock;

pub(super) fn intern(names: &mut crate::names::Names) {
    for s in [ARMOR, ALWAYS, GREY, STUN] {
        names.intern(s);
    }
}

const ARMOR: &str = "SandboxArmor";
const ALWAYS: &str = "SandboxUnlimitedArmor";
pub(crate) const GREY: &str = "SandboxGreyHealth";
pub(crate) const STUN: &str = "Buff_SandboxStun_C";

/// The police car's arrest has its own stun, damage, attachment and struggle.
/// A Lab stun uses only the ordinary buff-stun timer and its release path.
pub(crate) static STUN_DEF: LazyLock<Props> = LazyLock::new(|| {
    let mut stun = Props::new();
    stun.insert("StunDuration".into(), Value::Num(1.0));
    let mut def = Props::new();
    def.insert("Stun".into(), Value::Obj(stun));
    def.insert("DestroyBuffWhenOwnerDefeated".into(), Value::Bool(true));
    def.insert("IsDebuff".into(), Value::Bool(true));
    def
});

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Buff(&'static str),
    Armor,
    Grey,
}

macro_rules! statuses {
    ($($key:literal, $max:literal, $kind:expr;)*) => {
        /// Stable menu keys and the greatest useful starting count. Tasty and
        /// Confetti trigger on a subsequent stack, Ice on reaching the cap.
        pub const STATUSES: &[(&str, usize)] = &[$(($key, $max)),*];

        fn kind(key: &str) -> Option<Kind> {
            match key {
                $($key => Some($kind),)*
                _ => None,
            }
        }
    };
}

statuses! {
    "weakened", 5, Kind::Buff("Buff_Weakened_C");
    "ice", 15, Kind::Buff("Buff_Ice_C");
    "ignite", 10, Kind::Buff("Buff_Fire_C");
    "shocked", 10, Kind::Buff("Buff_Damage_Electric_C");
    "armor", 99, Kind::Armor;
    "grey", 999, Kind::Grey;
    "shield", 1, Kind::Buff("Buff_ProjectileImunity_C");
    "stun", 1, Kind::Buff(STUN);
    "silence", 1, Kind::Buff("C023A_Buff_Silenced_C");
    "invisible", 1, Kind::Buff("Buff_Invisibility_Fog_C");
    "tasty", 17, Kind::Buff("Buff_Tasty_C");
    "speed", 1, Kind::Buff("Buff_SpeedUp_C");
    "thorns", 5, Kind::Buff("Buff_Thorns_C");
    "sharpened", 1, Kind::Buff("Buff_Sharpened_C");
    "fireproof", 1, Kind::Buff("Buff_Elemental_Fireproof_C");
    "iceproof", 1, Kind::Buff("Buff_Elemental_Iceproof_C");
    "heal", 1, Kind::Buff("Buff_HealOverTime_C");
    "confetti", 4, Kind::Buff("Buff_ConfettiCount_C");
    "invulnerable", 1, Kind::Buff("Buff_Invulnerable_C");
}

#[derive(Clone, Debug)]
struct Grant {
    request: Effect,
    kind: Kind,
    serial: Option<u32>,
    left: u32,
    retry: u8,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    grants: IndexMap<FighterId, Vec<Grant>>,
    // The last "all" command replaces older choices. An individual choice
    // after that wins, including explicit removal. Only imported IDs go here.
    perks: IndexMap<FighterId, IndexMap<String, usize>>,
    added: IndexMap<FighterId, IndexMap<Name, AddedPerk>>,
}

// Remember the specific buff that was changed. A naturally granted replacement
// with the same class must survive removal of an older Lab edit.
#[derive(Clone, Copy, Debug)]
struct AddedPerk {
    serial: u32,
    // A native single upgraded to a team stack keeps its original source.
    original: Option<FighterId>,
}

/// State of a Lab Tools tile. Active means that every compatible fighter has a
/// Lab grant, so the next click can remove it. Native includes live effects
/// from the game or a separate control. Counts and durations are for display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Readback {
    pub available: bool,
    pub active: bool,
    pub mixed: bool,
    pub native: bool,
    pub count: usize,
    /// Zero for an untimed grant, including one that a hit can consume.
    pub ticks: u32,
    pub permanent: bool,
}

fn group(ids: &[FighterId], mut read: impl FnMut(FighterId) -> Readback) -> Readback {
    let mut result = Readback::default();
    let mut native = Readback::default();
    for &f in ids {
        let next = read(f);
        if !next.available {
            // An innate buff may be visible even when the Lab cannot change it.
            // Only eligible fighters participate in the group's toggle decision.
            if next.native && (!native.native || next.count > native.count) {
                native = next;
            }
            continue;
        }
        if !result.available {
            result = next;
        } else if result != next {
            result.mixed = true;
            result.active &= next.active;
            result.permanent &= next.permanent;
            result.native |= next.native;
            result.count = result.count.max(next.count);
            result.ticks = result.ticks.max(next.ticks);
        }
    }
    if !result.available {
        return native;
    }
    result.native |= native.native;
    result
}

fn quantity(n: Real) -> usize {
    usize::try_from(crate::math::to_int32(n.ceil())).unwrap_or(0)
}

pub fn effect_state(w: &World, ids: &[FighterId], key: &str) -> Readback {
    let (Some(s), Some(k)) = (&w.sandbox, kind(key)) else { return Readback::default() };
    group(ids, |f| {
        let Some(me) = w.fighters.get(f) else { return Readback::default() };
        let request = s.effects.grants.get(&f).and_then(|list| list.iter().find(|g| g.kind == k));
        let mut tile = Readback { available: true, ..Readback::default() };
        match k {
            Kind::Buff(class) => {
                let cls = lit(w, class);
                tile.available = !cls.is_none() && !resists(w, f, cls);
                if let Some(b) = me.buffs.buffs.iter().find(|b| b.cls == cls && b.frames > 0.0) {
                    tile.count = quantity(b.stacks).max(1);
                    tile.active = request.is_some_and(|g| g.serial == Some(b.serial));
                    tile.native = !tile.active;
                    tile.available &= !tile.native;
                    tile.ticks = crate::math::to_uint32(b.frames.ceil());
                }
            }
            Kind::Armor => {
                for p in &me.armor.armor_packs {
                    if w.names.str(p.kind) == ARMOR {
                        tile.active = true;
                        tile.count = quantity(p.max_hits).saturating_sub(1);
                    } else {
                        tile.native = true;
                    }
                }
            }
            Kind::Grey => {
                for p in &me.stats.temp_health {
                    if p.amount > 0.0 {
                        if w.names.str(p.kind) == GREY {
                            tile.active = true;
                            tile.count = quantity(p.amount);
                        } else {
                            tile.native = true;
                        }
                    }
                }
            }
        }
        if let Some(g) = request
            && (g.request.permanent || tile.active)
        {
            // Keep a permanent grant removable during respawn or a delayed retry.
            tile.active = true;
            tile.available = true;
            tile.permanent = g.request.permanent;
            tile.ticks = g.left;
        }
        tile
    })
}

pub fn saved(w: &World, f: FighterId, target: Target) -> Vec<Command> {
    let Some(s) = &w.sandbox else { return Vec::new() };
    let mut list = Vec::new();
    if let Some(grants) = s.effects.grants.get(&f) {
        for grant in grants {
            if !grant.request.permanent && (!w.fighters.contains(f) || !grant.live(w, f)) {
                continue;
            }
            let mut effect = grant.request.clone();
            if !effect.permanent {
                effect.ticks = grant.left;
            }
            list.push(Command::Effect(target, effect));
        }
    }
    if let Some(choices) = s.effects.perks.get(&f) {
        for (key, &copies) in choices {
            list.push(Command::Perk(target, Perk { key: key.clone(), copies, remove: copies == 0 }));
        }
    }
    list
}

pub fn active(w: &World, f: FighterId, key: &str) -> bool {
    let Some(me) = w.fighters.get(f) else { return false };
    match kind(key) {
        Some(Kind::Buff(cls)) => buff_of(w, f, lit(w, cls)).is_some(),
        Some(Kind::Armor) => !me.armor.armor_packs.is_empty(),
        Some(Kind::Grey) => me.stats.temp_health.iter().any(|p| p.amount > 0.0),
        None => false,
    }
}

/// The elemental protection classes normally guard a projectile. On a
/// Sandbox fighter, guard direct grants too, including a new stack from a hit.
pub(crate) fn resists(w: &World, f: FighterId, cls: Name) -> bool {
    match w.names.str(cls) {
        "Buff_Fire_C" => active(w, f, "fireproof"),
        "Buff_Ice_C" => active(w, f, "iceproof"),
        _ => false,
    }
}

fn add_armor(w: &mut World, f: FighterId, kind: Name, max_hits: Real) {
    // CalculateArmor's zero MaxHits is unlimited. A one-hit pack starts
    // at two because that pass decrements before testing its last hit.
    let pack = ArmorPack { kind, max_hits, amount: 1.0e12, dmg_res: 1.0, ..Default::default() };
    add_armor_pack(w, f, &pack);
}

fn remove(w: &mut World, f: FighterId, kind: Kind) {
    match kind {
        Kind::Buff(cls) => {
            if let Some(b) = buff_of(w, f, lit(w, cls)) {
                end_buff(w, f, b);
            }
        }
        Kind::Armor => {
            let cls = w.lit(ARMOR);
            remove_armor(w, f, cls);
        }
        Kind::Grey => {
            if w.fighter(f).stats.temp_health.iter().any(|p| w.names.str(p.kind) == GREY) {
                let cls = w.lit(GREY);
                remove_temp_health_pack(w, f, cls);
            }
        }
    }
}

impl Grant {
    fn live(&self, w: &World, f: FighterId) -> bool {
        match self.kind {
            Kind::Buff(cls) => buff_of(w, f, lit(w, cls)).is_some_and(|b| Some(b.serial) == self.serial),
            Kind::Armor => w.fighter(f).armor.armor_packs.iter().any(|p| w.names.str(p.kind) == ARMOR),
            Kind::Grey => w.fighter(f).stats.temp_health.iter().any(|p| w.names.str(p.kind) == GREY && p.amount > 0.0),
        }
    }

    fn start(&mut self, w: &mut World, f: FighterId) -> bool {
        let n = i32::try_from(self.request.stacks).unwrap_or(1);
        self.left = self.request.ticks;
        match self.kind {
            Kind::Grey => {
                let cls = w.lit(GREY);
                add_temp_health_pack(w, f, cls, real(n), true, 0.0);
            }
            Kind::Armor => {
                let cls = w.lit(ARMOR);
                add_armor(w, f, cls, real(n + 1));
            }
            Kind::Buff(cls) => {
                let ticks = real(i32::try_from(self.left).unwrap_or_default());
                // Source-free damage can hit the target itself. Tasty and Confetti need
                // an instigator for their next knockback. Never borrow a removable bot.
                let by = match self.request.key.as_str() {
                    "shocked" | "ignite" | "stun" | "ice" => None,
                    "tasty" | "confetti" => w.players.iter().copied().find(|&p| p != f).or(Some(f)),
                    _ => Some(f),
                };
                let cls = lit(w, cls);
                let Some(b) = spawn_buff(w, f, cls, ticks / 60.0, Some(n), by, false, None) else {
                    return false;
                };
                match self.request.key.as_str() {
                    "fireproof" => remove(w, f, Kind::Buff("Buff_Fire_C")),
                    "iceproof" => remove(w, f, Kind::Buff("Buff_Ice_C")),
                    _ => {}
                }
                let Some(entry) = buff_mut(w, b) else { return false };
                self.serial = Some(b.serial);
                // The selected lifetime replaces the class's normal stack decay.
                // A zero length pins the timer but still permits a hit or cleanse.
                let frames = if ticks == 0.0 { Real::INFINITY } else { ticks };
                entry.frames = frames;
                entry.stack_frames = Real::INFINITY;
                if entry.stun {
                    let st = &mut w.fighter_mut(f).buffs;
                    st.buff_stun = frames;
                    st.buff_stun_len = if ticks == 0.0 { 99_999.0 } else { ticks / 60.0 };
                    st.buff_stun_age = 0.0;
                }
            }
        }
        self.live(w, f)
    }

    fn advance(&mut self, w: &mut World, f: FighterId) -> bool {
        if super::physics::frozen(w, f) {
            return true;
        }
        // A knockback can release a stun without destroying a data buff.
        if self.kind == Kind::Buff(STUN) && !w.fighter(f).buffs.buff_stunned && self.live(w, f) {
            remove(w, f, self.kind);
        }
        if self.live(w, f) && w.fighter(f).life.dead <= 0.0 {
            // A hit can arm another stack timer on a pinned buff.
            if let Some(serial) = self.serial
                && let Some(entry) = buff_mut(w, crate::combat::BuffRef { fighter: f, serial })
            {
                entry.stack_frames = Real::INFINITY;
                if self.left == 0 {
                    entry.frames = Real::INFINITY;
                }
            }
            if self.left == 0 {
                return true;
            }
            self.left -= 1;
            if self.left != 0 {
                return true;
            }
            remove(w, f, self.kind);
        }
        if !self.request.permanent {
            return false;
        }
        // A natural replacement owns its own timer. Wait for it to leave
        // instead of refreshing or adding stacks on each retry.
        if matches!(self.kind, Kind::Buff(_)) && active(w, f, &self.request.key) {
            return true;
        }
        if self.retry > 0 {
            self.retry -= 1;
        } else if w.fighter(f).life.dead <= 0.0 && !self.start(w, f) {
            // A blocker can live indefinitely. Retry at most twice a second.
            self.retry = 29;
        }
        true
    }
}

fn clear_grants(w: &mut World, f: FighterId) {
    let grants = w.sandbox.as_mut().unwrap().effects.grants.shift_remove(&f);
    if w.fighters.contains(f) {
        for grant in grants.into_iter().flatten() {
            if grant.live(w, f) {
                remove(w, f, grant.kind);
            }
        }
    }
}

pub fn effect(w: &mut World, f: FighterId, request: &Effect) -> Result<(), String> {
    if w.sandbox.is_none() || !w.fighters.contains(f) {
        return Err("Fighter unavailable".into());
    }
    if request.remove && request.key == "all" {
        clear_grants(w, f);
        return Ok(());
    }
    let k = kind(&request.key).ok_or("Unknown effect")?;
    let Some(&(_, max)) = STATUSES.iter().find(|&&(key, _)| key == request.key) else {
        return Err("Unknown effect".into());
    };
    if !request.remove && !(1..=max).contains(&request.stacks) {
        return Err(format!("{} takes 1 to {max} stacks", request.key));
    }
    if !request.remove && request.ticks > 216_000 {
        return Err("Effect duration exceeds one hour".into());
    }
    if !request.remove
        && let Kind::Buff(cls) = k
    {
        if resists(w, f, lit(w, cls)) {
            return Err(format!("Remove elemental protection to apply {}", request.key));
        }
        if effect_state(w, &[f], &request.key).native {
            return Err(format!("{} is already active in the match", request.key));
        }
    }
    if let Some(grants) = w.sandbox.as_mut().unwrap().effects.grants.get_mut(&f)
        && let Some(index) = grants.iter().position(|g| g.kind == k)
        && grants.remove(index).live(w, f)
    {
        remove(w, f, k);
    }
    if request.remove {
        return Ok(());
    }
    let mut grant = Grant { kind: k, request: request.clone(), serial: None, left: 0, retry: 0 };
    if !grant.start(w, f) {
        return Err(format!("{} is unavailable or blocked on this fighter", request.key));
    }
    w.sandbox.as_mut().unwrap().effects.grants.entry(f).or_default().push(grant);
    Ok(())
}

// Only signatures whose hooks read a property of the victim alone work
// unmodified for a different fighter. The others need their own moves,
// actors or character state. A package never lends another fighter its IDs.
fn borrowed(p: &PerkEntry) -> bool {
    !p.buffs.is_empty()
        && p.buffs.iter().all(|c| matches!(c.as_str(), "Buff_Superman_IceBreaker_C" | "Buff_C021_Shocked_C"))
}

/// Imported IDs, including signatures of active fighters. A different target
/// can still be selected before the command arrives, so resolve again below.
pub fn perk_keys(w: &World) -> Vec<&str> {
    let cast = fighters(w);
    let mut keys: Vec<_> =
        w.data.perks.perks.iter().filter(|(_, p)| !p.buffs.is_empty()).map(|(key, _)| key.as_str()).collect();
    for (key, c) in &w.data.chars {
        let Some(table) = c.perks.as_ref() else { continue };
        let playing = cast.iter().any(|&f| w.names.str(w.fighter(f).ch) == key);
        for (id, p) in &table.perks {
            if !p.buffs.is_empty() && (playing || (!mvs_data::is_package_key(key) && borrowed(p))) {
                keys.push(id);
            }
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

// Share the compatibility checks between the command and its readback. A
// visible tile only needs a lookup, without allocating a list per fighter.
fn visit_perk<'a>(w: &'a World, f: FighterId, key: &str, mut visit: impl FnMut(Name)) -> Result<(), &'a str> {
    let own = w.names.str(w.fighter(f).ch);
    let all = key == "all";
    let mut collect = |p: &PerkEntry| {
        for class in &p.buffs {
            if let Some(cls) = w.names.get(class)
                && !cls.is_none()
            {
                visit(cls);
            }
        }
    };
    if all {
        for p in w.data.perks.perks.values() {
            collect(p);
        }
    } else if let Some(p) = w.data.perks.perks.get(key) {
        collect(p);
    }
    for (ch, c) in &w.data.chars {
        let Some(table) = c.perks.as_ref() else { continue };
        let compatible = |p: &PerkEntry| ch == own || (!mvs_data::is_package_key(ch) && borrowed(p));
        if all {
            for p in table.perks.values() {
                if compatible(p) {
                    collect(p);
                }
            }
        } else if let Some(p) = table.perks.get(key) {
            if !compatible(p) {
                return Err(ch);
            }
            collect(p);
        }
    }
    Ok(())
}

fn perk_classes(w: &World, f: FighterId, key: &str) -> Result<Vec<Name>, String> {
    let mut classes = Vec::new();
    visit_perk(w, f, key, |cls| {
        if !classes.contains(&cls) {
            classes.push(cls);
        }
    })
    .map_err(|ch| format!("This signature needs {ch}"))?;
    if classes.is_empty() {
        return Err("No compatible perk loaded".into());
    }
    Ok(classes)
}

pub fn perk_state(w: &World, ids: &[FighterId], key: &str) -> Readback {
    let Some(s) = &w.sandbox else { return Readback::default() };
    group(ids, |f| {
        let Some(me) = w.fighters.get(f) else { return Readback::default() };
        let choices = s.effects.perks.get(&f);
        let mut tile = Readback::default();
        let added = s.effects.added.get(&f);
        let result = visit_perk(w, f, key, |cls| {
            let Some(b) = me.buffs.buffs.iter().find(|b| b.cls == cls && b.frames > 0.0) else {
                tile.available = true;
                return;
            };
            let extra = added.and_then(|m| m.get(&cls)).filter(|grant| grant.serial == b.serial);
            tile.native |= extra.is_none_or(|g| g.original.is_some());
            tile.count = tile.count.max(quantity(b.stacks).clamp(1, perks::PERK_COPIES));
            tile.available |= extra.is_some()
                || (b.stacks < 2.0 && can_stack(w, crate::combat::BuffRef { fighter: f, serial: b.serial }));
        });
        if result.is_err() {
            return Readback::default();
        }
        if !tile.available {
            return tile;
        }
        if let Some(choices) = choices {
            tile.active = choices.get(key).or_else(|| choices.get("all")).is_some_and(|&n| n > 0);
            if key == "all" && choices.iter().any(|(id, &n)| id != "all" && Some(&n) != choices.get("all")) {
                tile.mixed = true;
                tile.active = false;
            }
        }
        tile.permanent = tile.active;
        tile
    })
}

fn can_stack(w: &World, b: crate::combat::BuffRef) -> bool {
    let def = inst_view(w, b);
    def.flag("CanStack")
        && !def.flag("CanOverride")
        && !def.flag("PreventStacksWhenReapplied")
        && def.num("MaxStacks").unwrap_or(1.0) >= 2.0
}

// A team stack is two grants. A single spawn with a larger count skips
// AddStack hooks, including Triple Jump's unconditional extra jump.
fn grant_perks(w: &mut World, f: FighterId, classes: &[Name], copies: usize) -> (usize, usize) {
    let mut blocked = 0;
    let mut single = 0;
    for &cls in classes {
        let mut current = buff_of(w, f, cls);
        let added = w
            .sandbox
            .as_mut()
            .unwrap()
            .effects
            .added
            .get_mut(&f)
            .and_then(|list| list.shift_remove(&cls))
            .filter(|a| current.is_some_and(|b| b.serial == a.serial));
        let original = match added {
            Some(a) => a.original,
            None => {
                if copies == 0 {
                    continue;
                }
                // A Lab choice never takes an existing team stack down to one.
                if let Some(b) = current.and_then(|r| buff(w, r)) {
                    if copies == 1 || b.stacks >= 2.0 {
                        continue;
                    }
                    Some(b.src.unwrap_or(f))
                } else {
                    None
                }
            }
        };
        // AddStack can enable movement modifiers for the lifetime of a perk.
        // Recreate a native single with its own instigator when undoing that upgrade.
        if let Some(old) = current
            && (copies == 0 || (copies == 1 && buff(w, old).is_some_and(|b| b.stacks > 1.0)))
        {
            end_buff(w, f, old);
            current = None;
            if let Some(source) = original {
                if w.fighter(f).life.dead <= 0.0 {
                    let source = if w.fighters.contains(source) { source } else { f };
                    spawn_buff(w, f, cls, 0.0, Some(1), Some(source), true, None);
                }
                continue;
            }
        }
        if copies == 0 {
            continue;
        }
        let Some(first) = current.or_else(|| give_perk_stack(w, f, cls, 1)) else {
            blocked += 1;
            continue;
        };
        if copies == 2 && buff(w, first).is_some_and(|b| b.stacks < 2.0) {
            if can_stack(w, first) {
                give_perk_stack(w, f, cls, 1);
            } else {
                single += 1;
            }
        }
        if let Some(now) = buff_of(w, f, cls)
            && (original.is_none() || buff(w, now).is_some_and(|b| b.stacks > 1.0))
        {
            let added = AddedPerk { serial: now.serial, original };
            w.sandbox.as_mut().unwrap().effects.added.entry(f).or_default().insert(cls, added);
        }
    }
    (blocked, single)
}

fn clear_perks(w: &mut World, f: FighterId) {
    let state = &mut w.sandbox.as_mut().unwrap().effects;
    state.perks.shift_remove(&f);
    if w.fighters.contains(f)
        && let Some(entries) = state.added.get(&f)
    {
        let classes: Vec<_> = entries.keys().copied().collect();
        grant_perks(w, f, &classes, 0);
    }
    w.sandbox.as_mut().unwrap().effects.added.shift_remove(&f);
}

pub fn perk(w: &mut World, f: FighterId, request: &Perk) -> Result<(), String> {
    if w.sandbox.is_none() || !w.fighters.contains(f) {
        return Err("Fighter unavailable".into());
    }
    let copies = if request.remove { 0 } else { request.copies };
    if !request.remove && !(1..=perks::PERK_COPIES).contains(&copies) {
        return Err("Use one perk or a team stack of two".into());
    }
    if request.remove && request.key == "all" {
        clear_perks(w, f);
        return Ok(());
    }
    let classes = perk_classes(w, f, &request.key)?;
    let (blocked, single) = grant_perks(w, f, &classes, copies);
    if blocked == classes.len() {
        return Err("Perk blocked or unavailable on this fighter".into());
    }
    if blocked != 0 {
        notice(w, format!("{blocked} perk effects blocked or missing"));
    } else if single != 0 {
        let message =
            if single == 1 { "One perk cannot stack".to_owned() } else { format!("{single} perks cannot stack") };
        notice(w, message);
    }
    let choices = w.sandbox.as_mut().unwrap().effects.perks.entry(f).or_default();
    if request.key == "all" {
        choices.clear();
    }
    if copies == 0 && !choices.contains_key("all") {
        choices.shift_remove(&request.key);
    } else {
        choices.insert(request.key.clone(), copies);
    }
    Ok(())
}

/// Called after the pawn's ordinary perks on respawn. Saved edits do not
/// touch the Lab loadout or get copied to teammates.
pub(crate) fn respawn(w: &mut World, f: FighterId) {
    let Some(choices) = w.sandbox.as_ref().and_then(|s| s.effects.perks.get(&f)).cloned() else { return };
    for (key, copies) in choices {
        if let Ok(classes) = perk_classes(w, f, &key) {
            grant_perks(w, f, &classes, copies);
        }
    }
}

pub fn restore(w: &mut World, f: FighterId) {
    if w.sandbox.is_some() {
        clear_grants(w, f);
        clear_perks(w, f);
        if w.fighters.contains(f) {
            let cls = w.lit(ALWAYS);
            remove_armor(w, f, cls);
        }
    }
}

pub(super) fn armor(w: &mut World, f: FighterId, armor: bool) {
    let want = armor && w.fighter(f).life.dead <= 0.0;
    let has = w.fighter(f).armor.armor_packs.iter().any(|p| w.names.str(p.kind) == ALWAYS);
    if want && !has {
        let cls = w.lit(ALWAYS);
        add_armor(w, f, cls, 0.0);
    } else if !want && has {
        let cls = w.lit(ALWAYS);
        remove_armor(w, f, cls);
    }
}

pub(super) fn before(_w: &mut World) {}

pub(super) fn after(w: &mut World) {
    let Some(s) = &mut w.sandbox else { return };
    s.effects.perks.retain(|f, _| w.fighters.contains(*f));
    s.effects.added.retain(|f, _| w.fighters.contains(*f));
    if s.effects.grants.is_empty() {
        return;
    }
    let mut lists = std::mem::take(&mut s.effects.grants);
    lists.retain(|&f, grants| {
        if !w.fighters.contains(f) {
            return false;
        }
        grants.retain_mut(|grant| grant.advance(w, f));
        !grants.is_empty()
    });
    w.sandbox.as_mut().unwrap().effects.grants = lists;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{MatchPlayer, MatchSetup};
    use mvs_data::{GameData, Index};
    use std::sync::Arc;

    // Effects can need definitions from fighters absent from the duel. A registry
    // entry alone does not give a fighter the imported defaults that activate it.
    #[test]
    fn effects_work_without_their_source_in_play_and_can_be_cleared() {
        let path = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&path) else {
            eprintln!("no store at {}: skipped", path.display());
            return;
        };
        let index: Arc<Index> = mvs_data::shared(&store, mvs_data::path::INDEX).unwrap();
        let all: Vec<_> = index.characters.iter().map(String::as_str).collect();
        let data = GameData::load(&store, &all, "trainingroomsmall").unwrap();
        let players = ["shaggy", "batman"]
            .into_iter()
            .map(|name| MatchPlayer { character: Some(name.into()), ..Default::default() })
            .collect();
        let mut w = World::new(Arc::new(data), 7, &MatchSetup { players, ..Default::default() }).unwrap();
        super::super::enable(&mut w);
        let f = w.players[0];
        let other = w.players[1];
        assert!(!effect_state(&w, &[], "weakened").available);
        for &(key, stacks) in STATUSES {
            let req = Effect { key: key.into(), stacks, ticks: 0, permanent: false, remove: false };
            effect(&mut w, f, &req).unwrap_or_else(|e| panic!("{key}: {e}"));
            assert!(active(&w, f, key), "{key} applied");
            let tile = effect_state(&w, &[f], key);
            assert!(tile.active && tile.available && !tile.native && !tile.permanent, "{key}: {tile:?}");
            assert!(tile.count > 0, "{key}");
            assert_eq!(tile.ticks, 0);
            w.step(&[Default::default(); 2]);
            assert!(active(&w, f, key), "{key} fixed");
            if key == "stun" || key == "ice" {
                assert!(w.fighter(f).buffs.buff_stunned, "{key} disables input");
            }
            let remove = Effect { remove: true, ..req };
            effect(&mut w, f, &remove).unwrap();
            effect(&mut w, f, &remove).unwrap();
            assert!(!active(&w, f, key), "{key} removed");
            assert!(!effect_state(&w, &[f], key).active);
            assert!(!w.fighter(f).buffs.buff_stunned, "{key} released");
        }
        let proof = Effect { key: "iceproof".into(), stacks: 1, ticks: 2, permanent: false, remove: false };
        let ice = Effect { key: "ice".into(), stacks: 14, ..proof.clone() };
        effect(&mut w, f, &proof).unwrap();
        let tile = effect_state(&w, &[f, other], "iceproof");
        assert!(tile.mixed && !tile.active && tile.available);
        assert_eq!(tile.ticks, 2);
        assert!(!effect_state(&w, &[f], "ice").available);
        assert!(effect(&mut w, f, &ice).is_err());
        w.step(&[Default::default(); 2]);
        assert!(active(&w, f, "iceproof"));
        assert_eq!(effect_state(&w, &[f], "iceproof").ticks, 1);
        w.step(&[Default::default(); 2]);
        assert!(!active(&w, f, "iceproof"));
        assert!(!effect_state(&w, &[f], "iceproof").active);
        effect(&mut w, f, &ice).unwrap();
        assert_eq!(effect_state(&w, &[f], "ice").count, 14);
        assert!(!w.fighter(f).buffs.buff_stunned);
        let req = Effect { key: "shield".into(), stacks: 1, ticks: 12, permanent: true, remove: false };
        effect(&mut w, f, &req).unwrap();
        assert!(w.fighter(f).invuln.projectile_armor);
        let shield = buff_of(&w, f, lit(&w, "Buff_ProjectileImunity_C")).unwrap();
        end_buff(&mut w, f, shield);
        let retry = effect_state(&w, &[f], "shield");
        assert!(retry.active && retry.permanent);
        w.step(&[Default::default(); 2]);
        assert!(w.fighter(f).invuln.projectile_armor);
        let jump = "Buff_Perk_JumpCount_C";
        let key = w.data.perks.perks.iter().find(|(_, p)| p.buffs.iter().any(|b| b == jump)).unwrap().0.clone();
        let jump_cls = lit(&w, jump);
        let native = give_perk_stack(&mut w, f, jump_cls, 1).unwrap();
        let tile = perk_state(&w, &[f], &key);
        assert!(tile.native && !tile.active && tile.count == 1);
        let mut one = Perk { key: key.clone(), copies: 1, remove: false };
        perk(&mut w, f, &one).unwrap();
        assert!(perk_state(&w, &[f], &key).active);
        one.remove = true;
        perk(&mut w, f, &one).unwrap();
        assert_eq!(buff_of(&w, f, jump_cls), Some(native));
        let grant = Perk { key: "all".into(), copies: 2, remove: false };
        perk(&mut w, f, &grant).unwrap();
        assert!(buff_of(&w, f, lit(&w, "Buff_Superman_IceBreaker_C")).is_some());
        assert!(buff_of(&w, f, lit(&w, "Buff_C021_Shocked_C")).is_some());
        assert!(buff_of(&w, f, lit(&w, "Buff_Batman_HeavyGrapple_C")).is_none());
        let tile = perk_state(&w, &[f], &key);
        assert!(tile.active && tile.permanent && tile.native && tile.count == 2);
        assert!(perk_state(&w, &[f, other], &key).mixed);
        let n = w.fighter(f).buffs.buffs.len();
        perk(&mut w, f, &grant).unwrap();
        assert_eq!(w.fighter(f).buffs.buffs.len(), n);
        perk(&mut w, f, &one).unwrap();
        let tile = perk_state(&w, &[f], &key);
        assert!(!tile.active && tile.native && tile.count == 1);
        assert!(perk_state(&w, &[f], "all").mixed);
        restore(&mut w, f);
        assert_eq!(crate::combat::buffs::buff_stacks(&w, f, jump), 1.0);
        assert!(saved(&w, f, Target::Me).is_empty());
        assert!(!w.fighter(f).invuln.projectile_armor);
        assert!(buff_of(&w, f, lit(&w, "Buff_Superman_IceBreaker_C")).is_none());
        give_perk_stack(&mut w, f, jump_cls, 1);
        let tile = perk_state(&w, &[f], &key);
        assert!(tile.native && !tile.available && !tile.active && tile.count == 2);

        // A hit can replace a Lab buff between frames. Removing the old grant
        // or clearing the page must leave the match's new instance intact.
        let mut weak = Effect { key: "weakened".into(), stacks: 1, ticks: 30, permanent: false, remove: false };
        effect(&mut w, f, &weak).unwrap();
        let cls = lit(&w, "Buff_Weakened_C");
        let old = buff_of(&w, f, cls).unwrap();
        end_buff(&mut w, f, old);
        let hit = spawn_buff(&mut w, f, cls, 4.0, Some(2), Some(other), false, None).unwrap();
        let tile = effect_state(&w, &[f], &weak.key);
        assert!(tile.native && !tile.available && !tile.active && tile.count == 2);
        assert!(effect(&mut w, f, &weak).is_err());
        weak.remove = true;
        effect(&mut w, f, &weak).unwrap();
        assert_eq!(buff_of(&w, f, cls), Some(hit));
        effect(&mut w, f, &proof).unwrap();
        effect(&mut w, f, &Effect { key: "all".into(), ..weak }).unwrap();
        assert_eq!(buff_of(&w, f, cls), Some(hit));
        assert!(!active(&w, f, "iceproof"));
    }
}
