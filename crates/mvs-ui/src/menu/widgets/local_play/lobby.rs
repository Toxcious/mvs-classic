//! The local lineup. Card positions, controller numbers and match indices are independent.
//! A human owns their input settings even when a CPU is inserted ahead of them.
use super::{Cx, Device, LocalPlay, Manager, SkinInfo, local_player_devices, show_modal_generic, style_of};
use crate::menu::custom_text::local_lobby as words;
use crate::menu::lobby::loadout::simulate_perk_unlock;
use mvs_settings::{LocalPlayPlayer, LocalPlaySettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Fighter(usize),
    OwnPerks,
    OwnOptions,
    OwnSkin,
    OwnTeam,
    Settings,
    AddCpu,
    AddSlot,
    Back,
    Start,
    Kind(usize),
    Team(usize, i32),
    Skin(usize, i32),
    Options(usize),
    Perks(usize),
    Difficulty(usize, i32),
    Portrait(usize),
    Remove(usize),
    Controls(usize),
    Cosmetics(usize),
    Name(usize),
}

#[derive(Debug, Default)]
pub(super) struct Board {
    pub seats: Vec<Seat>,
    pub picker: Option<super::picker::Picker>,
    pub pointers: [Option<[f64; 2]>; 4],
    pub status: String,
    pub editing_bot: Option<usize>,
    pub options: Option<usize>,
    option_direction: i8,
    // Per-player loadouts for returning to a fighter during setup.
    saved: [std::collections::BTreeMap<usize, LocalPlayPlayer>; 4],
}

#[derive(Debug, Default)]
pub(super) struct Seat {
    pub human: Option<usize>,
    pub cpu: bool,
    pub team: u8,
    pub fighter: Option<usize>,
    pub locked: bool,
    pub skin: Option<SkinInfo>,
    pub perks: [String; 4],
    pub difficulty: u8,
    pub name: String,
}

impl Seat {
    fn active(&self) -> bool {
        self.cpu || self.human.is_some()
    }

    fn from_player(cx: &Cx<'_>, id: usize) -> Self {
        let p = &cx.prefs.local_play.players[id];
        let catalog = if id >= 4 { cx.view.roster() } else { cx.view.local_roster() };
        let fighter = catalog.iter().position(|r| r.slug == p.character_slug && r.fighter.is_some());
        let mut seat = Self {
            human: (id < 4).then_some(id),
            cpu: id >= 4,
            team: p.team_index,
            difficulty: p.bot_difficulty,
            name: p.username.clone(),
            locked: fighter.is_some(),
            ..Self::default()
        };
        if let Some(i) = fighter {
            seat.preview(cx, i, Some(p));
        }
        seat
    }

    fn preview(&mut self, cx: &Cx<'_>, i: usize, saved: Option<&LocalPlayPlayer>) {
        let Some(key) = cx.view.local_roster().get(i).and_then(|r| r.fighter.as_deref()) else { return };
        let Some(f) = cx.view.fighters().get(key) else { return };
        self.fighter = Some(i);
        self.skin = saved
            .and_then(|p| f.skins.iter().find(|s| s.slug == p.skin_slug))
            .or_else(|| f.skins.iter().find(|s| s.is_default))
            .or_else(|| f.skins.first())
            .cloned();
        self.perks = if let Some(p) = saved {
            p.perk_slugs.clone()
        } else if let Some(m) = cx.view.bundle.menu.as_ref() {
            let ids = simulate_perk_unlock(m, key, 8);
            std::array::from_fn(|j| m.perks.get(&ids[j]).map(|p| p.slug.clone()).unwrap_or_default())
        } else {
            Default::default()
        };
    }

    fn cycle(&mut self, cx: &Cx<'_>, dir: i32) {
        let Some(f) = self
            .fighter
            .and_then(|i| cx.view.local_roster()[i].fighter.as_ref())
            .and_then(|k| cx.view.fighters().get(k))
        else {
            return;
        };
        if f.skins.is_empty() {
            return;
        }
        let at = f.skins.iter().position(|s| self.skin.as_ref().is_some_and(|k| s.slug == k.slug)).unwrap_or(0);
        self.skin = Some(f.skins[(at as i32 + dir).rem_euclid(f.skins.len() as i32) as usize].clone());
    }

    pub(super) fn write(&self, cx: &mut Cx<'_>, id: usize) {
        let p = &mut cx.prefs.local_play.players[id];
        p.team_index = self.team;
        if self.cpu {
            p.bot_difficulty = self.difficulty;
        }
        if !self.locked {
            return;
        }
        let Some(i) = self.fighter else { return };
        let slug = &cx.view.local_roster()[i].slug;
        if p.character_slug != *slug {
            p.taunts = Default::default();
        }
        p.character_slug.clone_from(slug);
        p.perk_slugs.clone_from(&self.perks);
        p.skin_slug = self.skin.as_ref().map(|s| s.slug.clone()).unwrap_or_default();
        p.skin_reference = self.skin.as_ref().map(|s| s.path.clone()).unwrap_or_default();
    }
}

fn teams(p: &LocalPlaySettings) -> u8 {
    if p.team_style == 1 { p.teams.clamp(2, 4) } else { 2 }
}
fn start_position(id: usize) -> [f64; 2] {
    [130.0 + id as f64 * 300.0, 210.0]
}

impl Board {
    pub(super) fn restore(cx: &Cx<'_>) -> Self {
        let p = &cx.prefs.local_play;
        let mut b = Self::default();
        let devices = local_player_devices();
        if p.lineup.is_empty() {
            b.seats.push(Seat::from_player(cx, 0));
            if p.players.len() < p.seat_cap() + 3 {
                b.seats.push(Seat { team: 1, ..Seat::default() });
            }
            for id in 4..p.players.len().min(p.seat_cap() + 3) {
                b.seats.push(Seat::from_player(cx, id));
            }
        } else {
            for id in &p.lineup {
                b.seats.push(match id {
                    Some(i) if *i < p.players.len() && (*i >= 4 || devices.get(*i).is_some_and(Option::is_some)) => {
                        Seat::from_player(cx, *i)
                    }
                    _ => Seat::default(),
                });
            }
        }
        if b.index(0).is_none() {
            if let Some(s) = b.seats.iter_mut().find(|s| !s.active()) {
                *s = Seat::from_player(cx, 0);
            } else if b.seats.len() < p.seat_cap() {
                b.seats.push(Seat::from_player(cx, 0));
            } else if let Some(s) = b.seats.iter_mut().find(|s| s.cpu) {
                *s = Seat::from_player(cx, 0);
            }
        }
        for id in b.humans() {
            b.pointers[id] = Some(start_position(id));
        }
        b.validate(p);
        b
    }

    pub(super) fn humans(&self) -> Vec<usize> {
        (0..4).filter(|&id| self.index(id).is_some()).collect()
    }
    pub(super) fn index(&self, id: usize) -> Option<usize> {
        self.seats.iter().position(|s| s.human == Some(id))
    }
    pub(super) fn save(&self, cx: &mut Cx<'_>) {
        cx.prefs.local_play.players.truncate(4);
        let mut order = Vec::new();
        for seat in &self.seats {
            let id = if seat.cpu {
                let p = &mut cx.prefs.local_play.players;
                p.push(LocalPlayPlayer::default());
                Some(p.len() - 1)
            } else {
                seat.human
            };
            if let Some(i) = id {
                seat.write(cx, i);
            }
            order.push(id);
        }
        cx.prefs.local_play.lineup = order;
    }

    fn free_team(&self, p: &LocalPlaySettings) -> u8 {
        (0..teams(p)).min_by_key(|&t| self.seats.iter().filter(|s| s.active() && s.team == t).count()).unwrap_or(0)
    }

    pub(super) fn counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];
        for s in &self.seats {
            if s.active() {
                counts[usize::from(s.team.min(3))] += 1;
            }
        }
        counts
    }
    pub(super) fn validate(&mut self, p: &LocalPlaySettings) {
        let n = self.seats.iter().filter(|s| s.active()).count();
        let counts = self.counts();
        let count = &counts[..usize::from(teams(p))];
        let msg = if self.editing_bot.is_some() {
            words::PICK_BOT
        } else if n > p.seat_cap() {
            words::TOO_MANY
        } else if n < 2 {
            words::ADD
        } else if self.seats.iter().any(|s| s.active() && !s.locked) {
            words::PICK
        } else if p.team_style == 1
            && (count.contains(&0) || count.iter().any(|&v| v > if p.many_teams() { 2 } else { 4 }))
        {
            words::TEAMS
        } else {
            ""
        };
        if self.status != msg {
            self.status = msg.into();
        }
    }

    fn open(&mut self, p: &LocalPlaySettings) -> Option<usize> {
        if let Some(i) = self.seats.iter().position(|s| !s.active()) {
            return Some(i);
        }
        if self.seats.len() >= p.seat_cap() {
            return None;
        }
        self.seats.push(Seat::default());
        Some(self.seats.len() - 1)
    }
    fn join(&mut self, cx: &Cx<'_>, id: usize) {
        let Some(i) = self.open(&cx.prefs.local_play) else { return };
        let mut s = Seat::from_player(cx, id);
        s.team = self.free_team(&cx.prefs.local_play);
        s.locked = false;
        self.seats[i] = s;
        self.pointers[id] = Some(start_position(id));
    }
    pub(super) fn leave(&mut self, i: usize) {
        if let Some(id) = self.seats[i].human {
            self.pointers[id] = None;
        }
        self.options = None;
        self.editing_bot = None;
        if self.seats.len() > 2 {
            self.seats.remove(i);
        } else {
            self.seats[i] = Seat::default();
        }
    }

    fn choose(&mut self, cx: &mut Cx<'_>, i: usize, mut fighter: usize) {
        let roster = if self.seats[i].cpu { cx.view.roster() } else { cx.view.local_roster() };
        if fighter == cx.view.local_roster().len() {
            let choices: Vec<_> =
                roster.iter().enumerate().filter(|(_, r)| r.fighter.is_some()).map(|(i, _)| i).collect();
            if choices.is_empty() {
                return;
            }
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let k = (cx.view.manager.random() * choices.len() as f64) as usize;
            fighter = choices[k.min(choices.len() - 1)];
        } else if !roster.get(fighter).is_some_and(|r| r.fighter.is_some()) {
            return;
        }
        let seat = &mut self.seats[i];
        if let Some(id) = seat.human {
            let p = &cx.prefs.local_play.players[id];
            if let Some(old) = cx.view.local_roster().iter().position(|r| r.slug == p.character_slug) {
                self.saved[id].insert(old, p.clone());
            }
            let saved = self.saved[id].get(&fighter);
            if seat.fighter != Some(fighter) {
                seat.preview(cx, fighter, saved);
            }
            seat.locked = true;
            seat.write(cx, id);
            if let Some(p) = saved {
                cx.prefs.local_play.players[id].taunts.clone_from(&p.taunts);
            }
        } else {
            seat.preview(cx, fighter, None);
            seat.locked = true;
        }
        self.editing_bot = None;
    }
}

impl LocalPlay {
    fn add_cpu(&mut self, cx: &mut Cx<'_>, i: usize) {
        let s = &self.board.seats[i];
        let team = if s.active() { s.team } else { self.board.free_team(&cx.prefs.local_play) };
        let fighter = s.fighter.filter(|&index| index < cx.view.roster().len()).unwrap_or(cx.view.local_roster().len());
        if let Some(p) = s.human {
            self.board.pointers[p] = None;
        }
        self.board.seats[i] = Seat { cpu: true, team, difficulty: 4, ..Seat::default() };
        self.board.choose(cx, i, fighter);
    }

    fn perform(&mut self, cx: &mut Cx<'_>, id: usize, own: usize, a: Action) {
        use Action::*;
        let host = id == 0;
        let old = if self.board.options == Some(own) { self.board.options.take() } else { None };
        // Another player's pointer cannot operate this human's card.
        let allowed = |i: usize| i == own || (host && self.board.seats.get(i).is_some_and(|s| s.cpu));
        match a {
            Fighter(f) => {
                let target = if host { self.board.editing_bot.unwrap_or(own) } else { own };
                let editing = self.board.editing_bot;
                self.board.choose(cx, target, f);
                if !host {
                    self.board.editing_bot = editing;
                }
            }
            Settings if host => self.show_match_settings(cx),
            Start if host => {
                self.board.validate(&cx.prefs.local_play);
                if self.board.status.is_empty() {
                    self.board.save(cx);
                    self.show_map_selector(cx);
                }
            }
            AddCpu if host => {
                if let Some(i) = self.board.open(&cx.prefs.local_play) {
                    self.add_cpu(cx, i);
                }
            }
            AddSlot if host && self.board.seats.len() < cx.prefs.local_play.seat_cap() => {
                self.board.seats.push(Seat::default());
            }
            Kind(i) if host && i < self.board.seats.len() => {
                if self.board.seats[i].cpu {
                    self.board.seats[i] = Seat::default();
                    self.board.editing_bot = None;
                } else if self.board.seats[i].human == Some(0) {
                    // The organiser keeps their device. Move it to an open card before swapping.
                    if let Some(j) = self.board.open(&cx.prefs.local_play) {
                        self.board.seats.swap(i, j);
                        self.add_cpu(cx, i);
                    } else if let Some(j) = self.board.seats.iter().position(|s| s.cpu) {
                        self.board.seats.swap(i, j);
                        self.board.editing_bot = None;
                    }
                } else {
                    self.add_cpu(cx, i);
                }
            }
            Remove(i) if i < self.board.seats.len() && (host || i == own) && self.board.seats[i].human != Some(0) => {
                self.board.leave(i)
            }
            Portrait(i) if host && self.board.seats.get(i).is_some_and(|s| s.cpu) => {
                self.board.editing_bot = (self.board.editing_bot != Some(i)).then_some(i);
            }
            Portrait(i) if i == own => self.board.seats[i].locked = false,
            Team(i, d) if allowed(i) && style_of(cx) == 1 => {
                let seat = &mut self.board.seats[i];
                seat.team = (i32::from(seat.team) + d).rem_euclid(i32::from(teams(&cx.prefs.local_play))) as u8;
            }
            Skin(i, d) if allowed(i) => self.board.seats[i].cycle(cx, d),
            Difficulty(i, d) if host && self.board.seats.get(i).is_some_and(|s| s.cpu) => {
                let s = &mut self.board.seats[i];
                s.difficulty = ((i32::from(s.difficulty) - 2 + d).rem_euclid(5) + 2) as u8;
            }
            Options(i) if i == own => self.board.options = (old != Some(i)).then_some(i),
            Controls(i) if i == own => {
                show_modal_generic(cx, false, "UI_InputBindingModal", "inputSettings", &id.to_string());
            }
            Perks(i) if i == own && self.board.seats[i].locked => {
                self.board.picker = super::picker::Picker::new(cx, id, &self.board.seats, i);
            }
            Cosmetics(i) | Name(i) if i == own && self.board.seats[i].locked => {
                let step = match a {
                    Cosmetics(_) => super::COSMETICS,
                    _ => super::CONFIRM_READY,
                };
                self.open_editor(cx, id, i, step);
            }
            Back if old.is_some() => {}
            Back if host && self.board.editing_bot.is_some() => self.board.editing_bot = None,
            Back if self.board.seats[own].locked => self.board.seats[own].locked = false,
            Back if host => self.exit_or_ask(cx),
            Back => self.board.leave(own),
            _ => {}
        }
    }

    pub(super) fn poll(&mut self, cx: &mut Cx<'_>, dt: f64) {
        for e in super::take_pad_events() {
            if e.connected {
                continue;
            }
            let Some(id) = e.player else { continue };
            let Some(i) = self.board.index(id) else { continue };
            if self.board.picker.as_ref().is_some_and(|p| p.owner == id) {
                self.board.picker = None;
            }
            if self.editor.is_some_and(|(p, _)| p == id) {
                self.finish_editor(cx);
            }
            if id != 0 {
                self.board.leave(i);
            } else {
                self.board.seats[i].locked = false;
                // Keep a way back if the organiser loses their only pad.
                let mut devices = local_player_devices();
                if let Some(k) = devices.iter().position(|d| *d == Some(Device::Kbm))
                    && !cx.view.local_joined[k]
                {
                    devices.swap(0, k);
                    super::set_local_player_devices(devices);
                } else if !devices.contains(&Some(Device::Kbm)) {
                    devices[0] = Some(Device::Kbm);
                    super::set_local_player_devices(devices);
                }
            }
            if cx.view.manager.get_modal("mapSelector").is_some() {
                Manager::dismiss_modal(cx, "mapSelector");
            }
            if cx.view.manager.get_modal("inputSettings").is_some() {
                Manager::dismiss_modal(cx, "inputSettings");
            }
        }
        // Native panels read the manager's per-player device when they open.
        // Apply this after joining has assigned the final controller numbers.
        for (id, input) in cx.view.local_input.iter().enumerate() {
            if let Some(device) = input.device {
                cx.view.manager.last_interaction_type[id] = device;
                cx.view.manager.input_type[id] = device;
            }
        }
        if let Some(mut picker) = self.board.picker.take() {
            let id = picker.owner;
            if let Some(i) = self.board.index(id) {
                let input = cx.view.local_input[id];
                let seat = &mut self.board.seats[i];
                let previous = (picker.focus, picker.slot);
                let close = picker.update(seat, input, dt);
                let confirm = close || input.accept || input.click || input.rules || input.options;
                if (confirm || previous != (picker.focus, picker.slot))
                    && let Some(sound) = &self.sounds[usize::from(confirm)]
                {
                    cx.post(sound);
                }
                if close {
                    seat.write(cx, id);
                    if let Some(pos) = picker.hover {
                        self.board.pointers[id] = Some(pos);
                    }
                } else {
                    self.board.picker = Some(picker);
                }
            }
        } else if cx.view.local_slots().is_some() {
            for (id, key) in cx.view.local_input.into_iter().enumerate() {
                let Some(i) = self.board.index(id) else {
                    if key.join {
                        self.board.join(cx, id);
                        if self.board.index(id).is_some() && key.mouse.is_some() {
                            self.board.pointers[id] = key.mouse;
                        }
                    }
                    continue;
                };
                let seat_count = self.board.seats.len();
                let pos = self.board.pointers[id].get_or_insert_with(|| start_position(id));
                if let Some(mouse) = key.mouse {
                    *pos = mouse;
                }
                if self.board.options == Some(i) && key.mouse.is_none() {
                    let dir = if key.axis[1] > 0. {
                        1
                    } else if key.axis[1] < 0. {
                        -1
                    } else {
                        0
                    };
                    if dir != 0 && self.board.option_direction != dir {
                        let current = match self.paint.hit(*pos) {
                            Some(Action::Cosmetics(_)) => 1,
                            Some(Action::Name(_)) => 2,
                            _ => 0,
                        };
                        let count = if self.board.seats[i].locked { 3 } else { 1 };
                        let next = (current + i32::from(dir)).rem_euclid(count);
                        if let Some(center) = self.paint.option_center(seat_count, i, next) {
                            *pos = center;
                        }
                    }
                    self.board.option_direction = dir;
                } else if key.axis != [0.; 2] {
                    for j in 0..2 {
                        pos[j] = (pos[j] + key.axis[j] * dt.clamp(0.0, 0.05) * 1160.0).clamp(0.0, [1919.0, 1079.0][j]);
                    }
                }
                let hit = self.paint.hit(*pos);
                if let Some(Action::Fighter(f)) = hit
                    && f < cx.view.local_roster().len()
                    && !self.board.seats[i].locked
                    && self.board.seats[i].fighter != Some(f)
                {
                    let p = &cx.prefs.local_play.players[id];
                    let saved = if p.character_slug == cx.view.local_roster()[f].slug {
                        Some(p)
                    } else {
                        self.board.saved[id].get(&f)
                    };
                    self.board.seats[i].preview(cx, f, saved);
                }
                let a = if key.back {
                    Some(Action::Back)
                } else if key.start {
                    Some(Action::Start)
                } else if key.rules {
                    Some(Action::Settings)
                } else if key.perks {
                    Some(Action::Perks(i))
                } else if key.options {
                    Some(Action::Options(i))
                } else if key.team_prev || key.team_next {
                    Some(Action::Team(i, if key.team_prev { -1 } else { 1 }))
                } else if key.prev || key.next {
                    Some(Action::Skin(i, if key.prev { -1 } else { 1 }))
                } else if key.accept || key.click {
                    hit
                } else {
                    None
                };
                if self.hovered[id] != hit {
                    self.hovered[id] = hit;
                    if hit.is_some()
                        && (key.mouse.is_some() || key.axis != [0.; 2])
                        && let Some(sound) = &self.sounds[0]
                    {
                        cx.post(sound);
                    }
                }
                if let Some(a) = a {
                    let a = match a {
                        Action::OwnPerks => Action::Perks(i),
                        Action::OwnOptions => Action::Options(i),
                        Action::OwnSkin => Action::Skin(i, 1),
                        Action::OwnTeam => Action::Team(i, 1),
                        other => other,
                    };
                    if let Some(sound) = &self.sounds[1] {
                        cx.post(sound);
                    }
                    self.perform(cx, id, i, a);
                    if matches!(a, Action::Options(_) | Action::OwnOptions)
                        && !key.click
                        && self.board.options == Some(i)
                    {
                        self.board.option_direction = 0;
                        if let Some(center) = self.paint.option_center(seat_count, i, 0) {
                            self.board.pointers[id] = Some(center);
                        }
                    }
                }
                if self.board.picker.is_some() || cx.view.local_slots().is_none() {
                    break;
                }
            }
        }
        self.board.validate(&cx.prefs.local_play);
        cx.view.local_joined = self.board.pointers.map(|v| v.is_some());
        let visible = cx.view.manager.get_modal("mapSelector").is_none();
        self.paint.show(cx, visible);
        if visible {
            self.paint.draw(cx, &self.board);
        }
    }
}
