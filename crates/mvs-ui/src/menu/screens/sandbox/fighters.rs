//! The current target, combat overrides, live fighter powers, status effects and perks.
use super::{
    Command, Edit, Row, SandboxMenu, Target, Train, World,
    controls::{Control, Grid, Number, Scale},
    sim::{self, Effect, Perk, Setting, Settings, effects, powers},
    words::{self, sections},
};
use mvs_sim::fighter::FighterId;

/// The grid retains the state it painted until the next command rebuilds it.
/// Moving the pointer or controller focus never grants a buff.
pub(super) struct EffectTile {
    pub status: effects::Readback,
    pub toggle: Command,
}

fn choices(w: &World, current: Target) -> Vec<Target> {
    let mut list = vec![Target::Me];
    let mut teams = Vec::new();
    for (i, f) in sim::fighters(w).into_iter().enumerate() {
        list.push(Target::One(i));
        let team = w.fighter(f).team.team;
        if team >= 0 && !teams.contains(&team) {
            teams.push(team);
        }
    }
    // A group can become empty when the last bot leaves. Keep its selection distinct
    // from Yourself until the host chooses a new target.
    if let Target::Team(team) = current
        && !teams.contains(&team)
    {
        teams.push(team);
    }
    teams.sort_unstable();
    list.extend([Target::Bots, Target::Allies, Target::Enemies]);
    list.extend(teams.into_iter().map(Target::Team));
    list.push(Target::All);
    list
}

pub(super) fn target_name(w: &World, roster: &[(String, String)], target: Target) -> String {
    match target {
        Target::One(i) => sim::fighters(w).get(i).map_or_else(
            || words::NONE.into(),
            |&f| {
                let (_, name) = identity(w, roster, f);
                words::individual(&name, fighter_number(w, f, i))
            },
        ),
        _ => words::group(target),
    }
}

pub fn fighter_number(w: &World, f: FighterId, i: usize) -> usize {
    sim::crowd::generation(w, f).map_or(i, |g| w.players.len() + (g as usize).saturating_sub(1))
}

/// The same seat label appears on the target card and over its fighter on the stage.
pub fn fighter_tag(w: &World, f: FighterId, i: usize) -> String {
    let n = fighter_number(w, f, i);
    if sim::guest(w, f) {
        return words::guest_tag(n);
    }
    let me = sim::targets(w, Target::Me).first() == Some(&f);
    words::fighter_tag(n, me, sim::crowd::generation(w, f).is_some())
}

fn identity(w: &World, roster: &[(String, String)], f: FighterId) -> (String, String) {
    let key = w.names.str(w.fighter(f).ch);
    roster.iter().find(|(k, _)| k == key).cloned().unwrap_or_else(|| (key.to_owned(), key.to_owned()))
}

/// Only input routing is restricted. Guests remain valid targets for combat settings and tools.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ControlTargets {
    Empty,
    Guests,
    One,
    Group,
}

impl ControlTargets {
    pub(super) fn blocked(self) -> Option<&'static str> {
        match self {
            Self::Empty => Some(words::drill::NO_TARGET),
            Self::Guests => Some(words::drill::GUEST),
            Self::One | Self::Group => None,
        }
    }
}

impl SandboxMenu {
    /// A bot can leave while the editor is closed. Preserve every selection by generation,
    /// including the camera and the source of a quick spawn.
    pub fn resolve_selection(&mut self, w: &World) {
        let mut ids = None;
        let mut resolve = |t: &mut Target, known: &mut Option<(usize, u32)>| {
            let Target::One(i) = *t else {
                *known = None;
                return true;
            };
            if i < w.players.len() {
                *known = None;
                return true;
            }
            let ids = ids.get_or_insert_with(|| sim::fighters(w));
            let generation = |f| sim::crowd::generation(w, f);
            if let Some((old, g)) = *known
                && old == i
            {
                if let Some(j) = ids.iter().position(|&f| generation(f) == Some(g)) {
                    *t = Target::One(j);
                    *known = Some((j, g));
                    return true;
                }
                *known = None;
                return false;
            }
            *known = ids.get(i).and_then(|&id| generation(id)).map(|g| (i, g));
            known.is_some()
        };
        if !resolve(&mut self.target, &mut self.selected_bots[0]) {
            self.target = Target::Me;
            // A manual removal already has a confirmation for this edit.
            if self.notice.is_empty() || self.notice_pulse < 1. {
                self.notice = words::TARGET_GONE.into();
            }
        }
        if let Some(t) = &mut self.camera
            && !resolve(t, &mut self.selected_bots[1])
        {
            *t = Target::All
        }
        if !resolve(&mut self.spawn.owner, &mut self.selected_bots[2]) {
            self.spawn.owner = Target::Me
        }
    }

    /// Resolve group membership only when rebuilding the editor.
    pub(super) fn resolve_controls(&mut self, w: &World) {
        self.resolve_selection(w);
        let ids = sim::targets(w, self.target);
        self.control_targets = match ids.as_slice() {
            [] => ControlTargets::Empty,
            ids if ids.iter().all(|&id| sim::guest_controlled(w, id)) => ControlTargets::Guests,
            [_] => ControlTargets::One,
            _ => ControlTargets::Group,
        };
    }

    pub(super) fn target_pick(&mut self, w: &World, roster: &[(String, String)], label: &str) {
        let list = choices(w, self.target);
        let i = list.iter().position(|t| *t == self.target).unwrap_or_default();
        self.cycle(
            Row::Pick(label.into(), target_name(w, roster, self.target)),
            i,
            list.iter().map(|&target| target_name(w, roster, target)),
            |i| Edit::Target(list[i]),
        );
    }

    fn hero(&mut self, w: &World, roster: &[(String, String)]) -> Option<FighterId> {
        let mut list = choices(w, self.target);
        // The current player already has a card under Yourself.
        if let Some(&me) = sim::targets(w, Target::Me).first()
            && let Some(i) = sim::fighters(w).iter().position(|&id| id == me)
            && self.target != Target::One(i)
        {
            list.retain(|t| *t != Target::One(i));
        }
        let i = list.iter().position(|t| *t == self.target).unwrap_or_default();
        let fighters = sim::targets(w, self.target);
        let first = fighters.first().copied();
        let (fighter, name, tag, enemy) = if matches!(self.target, Target::Me | Target::One(_))
            && let Some(f) = first
        {
            let (key, name) = identity(w, roster, f);
            let player = sim::targets(w, Target::Me).first().copied();
            let index = sim::fighters(w).iter().position(|&id| id == f).unwrap_or_default();
            (
                key,
                name,
                fighter_tag(w, f, index),
                player.is_some_and(|p| w.fighter(p).team.team != w.fighter(f).team.team),
            )
        } else {
            (
                String::new(),
                target_name(w, roster, self.target),
                words::group_count(fighters.len()),
                self.target == Target::Enemies,
            )
        };
        self.cycle(
            Row::Hero { name, tag, fighter, enemy },
            i,
            list.iter().map(|&target| target_name(w, roster, target)),
            |i| Edit::Target(list[i]),
        );
        first
    }

    pub(super) fn fighter_rows(&mut self, w: &World, roster: &[(String, String)]) {
        let f = self.hero(w, roster);
        let tab = self.tabs(&words::FIGHTER_TABS);
        let s = if matches!(self.target, Target::Me | Target::One(_)) {
            f.map(|id| sim::settings(w, id)).unwrap_or_default()
        } else {
            sim::group_settings(w, self.target)
        };
        let t = self.target;
        let times = Scale::Times(0., 10.);
        let high = Scale::Times(0., 100.);
        match tab {
            0 => {
                self.heading(sections::MOVEMENT);
                self.number(words::SIZE, s.size, Scale::Times(0.1, 10.), Number::Set(Setting::Size));
                self.number(words::WEIGHT, s.weight, times, Number::Set(Setting::Weight));
                self.number(words::SPEED, s.speed, times, Number::Set(Setting::Speed));
                self.number(words::JUMP, s.jump, times, Number::Set(Setting::Jump));
                self.number(words::GRAVITY, s.gravity, Scale::Times(-10., 10.), Number::Set(Setting::Gravity));

                self.heading(sections::DAMAGE);
                self.number(
                    words::DAMAGE,
                    f.map_or(0., |id| w.fighter(id).stats.damage),
                    Scale::Integer(0., 9999.),
                    Number::Damage,
                );
                self.check(sections::LOCK_DAMAGE, s.lock_damage, Command::Set(t, Setting::LockDamage(!s.lock_damage)));
                self.number(words::DEALT, s.damage, high, Number::Set(Setting::Damage));
                self.number(words::TAKEN, s.damage_taken, high, Number::Set(Setting::DamageTaken));

                self.heading(sections::REACTION);
                self.number(words::KNOCKBACK, s.knockback, high, Number::Set(Setting::Knockback));
                self.number(words::LAUNCHED, s.knockback_taken, high, Number::Set(Setting::KnockbackTaken));
                self.number(words::HITSTUN, s.hitstun, times, Number::Set(Setting::Hitstun));

                self.heading(sections::DEFENSE);
                self.check(
                    words::INVULNERABLE,
                    s.invulnerable,
                    Command::Set(t, Setting::Invulnerable(!s.invulnerable)),
                );
                self.check(words::ARMOR, s.armor, Command::Set(t, Setting::Armor(!s.armor)));

                self.heading(sections::POSITION);
                self.check(words::HOLD, s.hold, Command::Set(t, Setting::Hold(!s.hold)));
                self.check(words::FROZEN, s.frozen, Command::Set(t, Setting::Frozen(!s.frozen)));
                self.buttons(
                    [(sections::TURN, Command::Turn(t).into()), (sections::TO_SPAWN, Command::ToSpawn(t).into())],
                    false,
                );
            }
            1 => {
                self.heading(words::ATTACKS);
                self.number(
                    words::ATTACK_SPEED,
                    s.attack_speed,
                    Scale::Times(0.1, 5.),
                    Number::Set(Setting::AttackSpeed),
                );
                self.check(words::CANCEL, s.cancel, Command::Set(t, Setting::Cancel(!s.cancel)));
                self.check(words::RECOVERY, s.no_recovery, Command::Set(t, Setting::NoRecovery(!s.no_recovery)));
                self.check(words::CHARGE, s.full_charge, Command::Set(t, Setting::FullCharge(!s.full_charge)));
                self.check(words::DECAY, s.no_decay, Command::Set(t, Setting::NoDecay(!s.no_decay)));

                self.heading(words::PROJECTILES_SECTION);
                self.number(words::SHOTS, s.shots as f32, Scale::Integer(1., 20.), Number::Shots);
                self.number(words::SPREAD, s.spread, Scale::Degrees, Number::Set(Setting::Spread));
                self.check(
                    words::OBJECTS,
                    s.unlimited_objects,
                    Command::Set(t, Setting::UnlimitedObjects(!s.unlimited_objects)),
                );

                self.heading(sections::AIR);
                self.check(
                    words::GROUND_IN_AIR,
                    s.ground_in_air,
                    Command::Set(t, Setting::GroundInAir(!s.ground_in_air)),
                );
                self.check(
                    words::AIR_ON_GROUND,
                    s.air_on_ground,
                    Command::Set(t, Setting::AirOnGround(!s.air_on_ground)),
                );
                self.check(words::AIR, s.infinite_air, Command::Set(t, Setting::InfiniteAir(!s.infinite_air)));

                self.heading(sections::DODGE);
                self.check(words::DODGE, s.infinite_dodge, Command::Set(t, Setting::InfiniteDodge(!s.infinite_dodge)));
                self.check(words::EMPTY_DODGE, s.empty_dodge, Command::Set(t, Setting::EmptyDodge(!s.empty_dodge)));
            }
            _ => self.ability_rows(w, roster, f, s),
        }
        self.heading(sections::CONTROL);
        self.control_buttons();
        let restore = (words::RESTORE, Command::Restore(t).into());
        if let Some((label, remove)) = self.remove_bot(w) {
            self.buttons([restore, (&label, remove)], false);
        } else {
            self.buttons([restore], false);
        }
    }

    pub(super) fn control_buttons(&mut self) {
        let pick = (words::PICK, Edit::Place(None, words::PICK));
        if self.control_targets == ControlTargets::One {
            self.buttons([pick, (words::POSSESS, Train::Possess(self.target).into())], false);
        } else {
            self.buttons([pick], false);
        }
    }

    pub(super) fn remove_bot(&self, w: &World) -> Option<(String, Edit)> {
        let n = sim::crowd::removable(w, self.target).len();
        (n > 0).then(|| (sections::remove_bots(n), Command::Remove(self.target).into()))
    }

    fn ability_rows(&mut self, w: &World, roster: &[(String, String)], fighter: Option<FighterId>, s: Settings) {
        let target = self.target;
        self.heading(words::ABILITIES);
        let abilities = fighter.map(|f| sim::combat::abilities(w, f)).unwrap_or_default();
        let mut names = vec![words::ALL.to_owned()];
        names.extend(abilities.iter().map(|a| a.1.clone()));
        let index = self.pick(words::ABILITY, &names, |d| &mut d.ability);
        let selected = index.checked_sub(1).and_then(|i| abilities.get(i));
        let slot = selected.map(|a| a.0);
        let (scale, number) = if let Some((id, _, scale, lock)) = selected {
            (*scale, Number::Ability(*id, *lock))
        } else {
            (s.cooldown, Number::Set(Setting::Cooldown))
        };
        self.number(words::COOLDOWN, scale, Scale::Times(0., 10.), number);
        self.check(words::AMMO, s.infinite_ammo, Command::Set(target, Setting::InfiniteAmmo(!s.infinite_ammo)));
        if let Some((slot, scale, lock)) = selected.map(|a| (a.0, a.2, a.3)) {
            self.check(words::LOCK, lock, Command::Ability { target, slot, scale, seconds: None, lock: !lock });
            self.local(words::REMAINING, Scale::Seconds, |d| &mut d.seconds);
            self.buttons(
                [(
                    words::SET_TIMER,
                    Command::Ability { target, slot, scale, seconds: Some(self.draft.seconds), lock }.into(),
                )],
                false,
            );
        }
        self.buttons(
            [
                (words::REFILL, Command::Refill { target, slot, empty: false }.into()),
                (words::EMPTY, Command::Refill { target, slot, empty: true }.into()),
            ],
            false,
        );
        if let Some(f) = fighter
            && matches!(target, Target::Me | Target::One(_))
        {
            self.heading(identity(w, roster, f).1);
            let powers = powers::names(w, f);
            if powers.is_empty() {
                self.text(words::NO_POWERS);
            }
            for (i, key) in powers.iter().enumerate() {
                let name = words::powers::name(key);
                if powers::instant(key) {
                    self.buttons([(name, Command::Power(target, i, true).into())], false);
                } else {
                    let active = powers::enabled(w, f, i);
                    self.check(name, active, Command::Power(target, i, !active));
                }
            }
        } else {
            self.text(words::PICK_FOR_POWERS);
        }
    }

    pub(super) fn effect_tile(&self, row: usize, index: usize) -> Option<&EffectTile> {
        let Control::Grid(len, Grid::Effects(start)) = *self.controls.get(row)? else { return None };
        self.effect_tiles.get(start..start + len)?.get(index)
    }

    fn effect_section(&mut self, label: String, items: Vec<(String, String)>) {
        if items.is_empty() {
            return;
        }
        let count = items.len();
        let start = self.effect_tiles.len() - count;
        self.heading(label);
        self.row(Row::Grid(items, 0), Control::Grid(count, Grid::Effects(start)));
    }

    pub(super) fn effects_rows(&mut self, w: &World, roster: &[(String, String)]) {
        self.hero(w, roster);
        let target = self.target;
        let ids = sim::targets(w, target);
        if self.tabs(&words::EFFECT_TABS) == 0 {
            self.local(words::STACKS, Scale::Integer(1., 999.), |d| &mut d.stacks);
            let duration = self.pick(words::DURATION, &words::DURATIONS, |d| &mut d.duration);
            if duration == 6 {
                self.local(words::SECONDS_LABEL, Scale::Seconds, |d| &mut d.effect_seconds);
            }
            let ticks = [0, 0, 60, 300, 600, 1800, (self.draft.effect_seconds * 60.).round() as u32][duration];
            let mut groups = [Vec::new(), Vec::new(), Vec::new()];
            for &(key, max) in effects::STATUSES {
                let group = match key {
                    "weakened" | "ice" | "ignite" | "shocked" | "stun" | "silence" | "tasty" | "confetti" => 0,
                    "armor" | "grey" | "shield" | "fireproof" | "iceproof" | "heal" | "invulnerable" => 1,
                    _ => 2,
                };
                groups[group].push((key, max));
            }
            let headings = [sections::DEBUFFS, sections::PROTECTION, sections::BOOSTS];
            for (heading, keys) in headings.into_iter().zip(groups) {
                let mut grid = Vec::with_capacity(keys.len());
                for (key, max) in keys {
                    let status = effects::effect_state(w, &ids, key);
                    let toggle = Command::Effect(
                        target,
                        Effect {
                            key: key.into(),
                            stacks: (self.draft.stacks as usize).min(max),
                            ticks,
                            permanent: duration == 0,
                            remove: status.active,
                        },
                    );
                    grid.push(words::status(key));
                    self.effect_tiles.push(EffectTile { status, toggle });
                }
                self.effect_section(heading.into(), grid);
            }
            if self.effect_tiles.iter().any(|e| e.status.active || e.status.mixed) {
                let clear = Effect { key: "all".into(), remove: true, stacks: 1, ticks: 0, permanent: false };
                self.buttons([(words::CLEAR_STATUSES, Command::Effect(target, clear).into())], false);
            }
        } else {
            let keys = effects::perk_keys(w);
            if keys.is_empty() {
                self.text(words::NO_PERKS);
                return;
            }
            self.local(words::COPIES, Scale::Integer(1., 2.), |d| &mut d.copies);
            let copies = self.draft.copies as usize;
            let perk = |key: &str, remove| Command::Perk(target, Perk { key: key.into(), copies, remove });
            // Match Local Play's picker order. Lab-only entries lack a menu category.
            let mut groups: [Vec<_>; 5] = std::array::from_fn(|_| Vec::new());
            for key in keys {
                let category = self.display_labels.perks.get(key).copied().unwrap_or(4).min(4);
                groups[category as usize].push(key);
            }
            for category in [3, 0, 1, 2, 4] {
                let keys = &groups[category];
                let mut grid = Vec::with_capacity(keys.len());
                for &key in keys {
                    let status = effects::perk_state(w, &ids, key);
                    grid.push(words::perk(key));
                    self.effect_tiles.push(EffectTile { status, toggle: perk(key, status.active) });
                }
                let heading =
                    self.display_labels.categories.get(category).cloned().unwrap_or_else(|| sections::UNLISTED.into());
                self.effect_section(heading, grid);
            }
            self.buttons(
                [(words::CLEAR_PERKS, perk("all", true).into()), (words::EVERY_PERK, perk("all", false).into())],
                false,
            );
        }
    }
}
