//! Lab Tools control routing. A device, playback or the ordinary bot drives each fighter on a tick.
use super::{Bank, MAX_TRACKS, Training};
use mvs_sim::{
    InputState, World,
    ai::bt::BtBot,
    fighter::{self, FighterId},
    input::{Dir, NO_INPUT},
    rng::Rng,
    sandbox::{self, Behavior, Command, Target, crowd},
    setup::InputPrefs,
    world::wheel_events::input_slot,
};

/// Extra fighters can reuse a pawn without changing the generation of its arena id.
#[derive(Clone, Copy)]
pub(super) struct Driver {
    pub fighter: FighterId,
    generation: Option<u32>,
    bot: bool,
    prefs: InputPrefs,
}

impl Driver {
    fn new(w: &World, fighter: FighterId) -> Self {
        let c = &w.fighter(fighter).controls;
        Self { fighter, generation: crowd::generation(w, fighter), bot: c.bot_controlled, prefs: c.prefs }
    }

    pub fn live(&self, w: &World) -> bool {
        w.fighters.contains(self.fighter)
            && if let Some(g) = self.generation {
                crowd::generation(w, self.fighter) == Some(g)
            } else {
                w.players.contains(&self.fighter)
            }
    }

    fn release(&self, w: &mut World) {
        // A guest may now be steering a previously possessed bot through Body Swap.
        // Restore that bot's own preferences, never change a guest seat's preferences.
        if self.live(w) && !sandbox::guest(w, self.fighter) {
            let c = &mut w.fighter_mut(self.fighter).controls;
            c.bot_controlled = self.bot;
            c.prefs = self.prefs;
        }
    }

    fn control(&self, w: &mut World, prefs: InputPrefs) {
        if sandbox::guest_controlled(w, self.fighter) {
            return;
        }
        let c = &mut w.fighter_mut(self.fighter).controls;
        c.bot_controlled = false;
        c.prefs = prefs;
    }

    fn write(&self, w: &mut World, inputs: &mut [InputState], input: InputState) {
        if let Some(slot) = w.players.iter().position(|&id| id == self.fighter) {
            if !sandbox::guest_controlled(w, self.fighter)
                && let Some(dst) = inputs.get_mut(input_slot(w, slot))
            {
                *dst = input;
            }
        } else {
            crowd::drive(w, self.fighter, input);
        }
    }
}

pub(super) fn same_fighter(now: &World, old: &World, f: FighterId) -> bool {
    Driver::new(now, f).live(old) && now.fighter(f).base_ch == old.fighter(f).base_ch
}

// Slots belong to the app. A player keeps device zero, even while steering an extra fighter.
pub(super) fn sync_bots(w: &mut World, bots: &mut [Option<BtBot>], cmd: &Command) {
    let Command::Behavior(target, _) = *cmd else { return };
    for f in sandbox::targets(w, target) {
        if sandbox::guest_controlled(w, f) {
            continue;
        }
        let Some(behavior) = crowd::player_behavior(w, f) else { continue };
        let Some(slot) = w.players.iter().position(|&id| id == f).filter(|&n| n != 0) else { continue };
        if let Some(dst) = bots.get_mut(slot) {
            let mut bot = crowd::controller(w, f, behavior);
            bot.set_keepable(true);
            *dst = Some(bot);
        }
    }
}

#[derive(Clone)]
struct Playback {
    driver: Driver,
    track: usize,
    cursor: usize,
    waiting: bool,
    delay: u32,
}

fn mirrored(mut i: InputState) -> InputState {
    i.x = -i.x;
    i.rsx = i.rsx.map(|x| -x);
    // Both press directions use screen coordinates. atk_dir is relative to facing.
    let mirror = |dir| match dir {
        Some(2) => Some(3),
        Some(3) => Some(2),
        d => d,
    };
    i.force_dir = mirror(i.force_dir);
    i.other_force_dir = mirror(i.other_force_dir);
    i
}

pub(super) fn pressed(i: InputState) -> bool {
    i.attack
        || i.special
        || i.jump
        || i.dodge
        || i.item
        || i.down_btn
        || i.neutral_evade
        || i.taunt.is_some()
        || i.force_press.is_some()
        || i.order.is_some_and(|o| o.len != 0)
        || i.x.abs() > 0.1
        || i.y.abs() > 0.1
        || i.rsx.is_some_and(|x| x.abs() > 0.1)
        || i.rsy.is_some_and(|y| y.abs() > 0.1)
}

impl Playback {
    fn read(&mut self, bank: &Bank, opts: &Training, rng: &mut Rng, user: InputState) -> Option<InputState> {
        self.waiting &= !pressed(user);
        if self.waiting {
            return Some(NO_INPUT);
        }
        if self.delay > 0 {
            self.delay -= 1;
            return Some(NO_INPUT);
        }
        if self.cursor >= bank[self.track].len() {
            if opts.random || opts.rotate {
                let mut next = (1..=MAX_TRACKS).map(|i| (self.track + i) % MAX_TRACKS).filter(|&n| !bank[n].is_empty());
                let index = if opts.random {
                    let count = next.clone().count();
                    if count == 0 {
                        return None;
                    }
                    rng.int(count as f32) as usize
                } else {
                    0
                };
                self.track = next.nth(index)?;
            } else if !opts.looping {
                return None;
            }
            self.cursor = 0;
        }
        // Older tracks could include the time spent releasing the menu and getting
        // ready. Skip only the lead-in, preserving neutral frames after the first input.
        if self.cursor == 0 {
            self.cursor = bank[self.track].iter().position(|&i| pressed(i))?;
        }
        let i = *bank[self.track].get(self.cursor)?;
        self.cursor += 1;
        Some(if opts.mirror { mirrored(i) } else { i })
    }
}

// Bind once, like playback. Replacing a pawn or reordering the menu must never move a
// delayed dodge onto another fighter. One DI direction lasts for the whole stun.
#[derive(Clone)]
struct Reaction {
    driver: Driver,
    stick: Option<(f32, f32)>,
    free: u32,
}

impl Reaction {
    fn read(&mut self, w: &World, opts: &Training, rng: &mut Rng) -> Option<InputState> {
        let f = self.driver.fighter;
        if w.fighter(f).life.dead > 0. {
            self.stick = None;
            return None;
        }
        if fighter::in_hitstun(w, f) {
            self.free = 0;
            let (x, y) = *self.stick.get_or_insert_with(|| {
                if !opts.random_di {
                    return (0., 0.);
                }
                let dirs = [(1., 0.), (1., 1.), (0., 1.), (-1., 1.), (-1., 0.), (-1., -1.), (0., -1.), (1., -1.)];
                dirs[rng.int(8.) as usize]
            });
            return Some(InputState { x, y, call_x: true, call_y: true, ..NO_INPUT });
        }
        self.stick?;
        if !fighter::moves::input_enabled(w, f) {
            return Some(NO_INPUT);
        }
        self.free += 1;
        if self.free < opts.dodge {
            return Some(NO_INPUT);
        }
        if self.free == opts.dodge {
            return Some(InputState { dodge: true, neutral_evade: true, ..NO_INPUT });
        }
        if opts.attack != 0 && fighter::is_evading(w, f) && self.free <= opts.dodge + 60 {
            return Some(NO_INPUT);
        }
        self.stick = None;
        let attack = if opts.attack == 6 { 1 + rng.int(5.) as usize } else { opts.attack };
        let dir = match attack {
            1 | 5 => Dir::Neutral,
            2 => Dir::Fwd,
            3 => Dir::Up,
            4 => Dir::Down,
            _ => return None,
        };
        Some(InputState { attack: attack != 5, special: attack == 5, atk_dir: Some(dir), ..NO_INPUT })
    }
}

#[derive(Clone)]
pub(super) struct Drill {
    pub pilot: Driver,
    pub prefs: InputPrefs,
    pub bank: Bank,
    pub opts: Training,
    streams: Vec<Playback>,
    reactions: Vec<Reaction>,
    substitute: Option<Box<BtBot>>,
    rng: Rng,
}

impl Drill {
    pub fn new(w: &World) -> Self {
        let pilot = Driver::new(w, w.players[0]);
        Self {
            pilot,
            prefs: pilot.prefs,
            bank: Bank::default(),
            opts: Training::default(),
            streams: Vec::new(),
            reactions: Vec::new(),
            substitute: None,
            rng: Rng::new(w.rng.s),
        }
    }

    pub fn active(&self) -> Option<usize> {
        self.streams.first().map(|p| p.track)
    }

    pub fn cursor(&self) -> usize {
        self.streams.first().map_or(0, |p| p.cursor)
    }

    pub fn react(&mut self, w: &World, target: Target, mut opts: Training) -> Result<(), String> {
        let active = opts.random_di || opts.dodge != 0 || opts.attack != 0;
        opts.reactions = active.then_some(target);
        let mut reactions = Vec::new();
        if active {
            let mut guest = false;
            let pilot = sandbox::me(w);
            for fighter in sandbox::targets(w, target) {
                if sandbox::guest_controlled(w, fighter) {
                    guest = true;
                } else if Some(fighter) != pilot {
                    reactions.push(Reaction { driver: Driver::new(w, fighter), stick: None, free: 0 });
                }
            }
            if reactions.is_empty() {
                let reason = if guest { super::words::GUEST } else { super::words::PICK_BOT };
                return Err(reason.into());
            }
        }
        self.reactions = reactions;
        self.opts = opts;
        Ok(())
    }

    pub fn inherit_options(&mut self, other: &Self) {
        self.opts = other.opts.clone();
        self.reactions.clone_from(&other.reactions);
        for r in &mut self.reactions {
            r.stick = None;
        }
    }

    pub fn change_behavior(&mut self, w: &mut World, t: Target) {
        let ids = sandbox::targets(w, t);
        self.stop_if(w, |p| ids.contains(&p.driver.fighter));
        if ids.contains(&w.players[0]) {
            self.substitute = None;
        }
    }

    fn stop_if(&mut self, w: &mut World, remove: impl Fn(&Playback) -> bool) {
        self.streams.retain(|p| {
            if remove(p) {
                p.driver.release(w);
                false
            } else {
                true
            }
        });
        if self.pilot.live(w) && w.sandbox.as_ref().is_some_and(|s| s.controlled == Some(self.pilot.fighter)) {
            self.pilot.control(w, self.prefs);
        }
    }

    pub fn stop(&mut self, w: &mut World) {
        self.stop_if(w, |_| true);
    }

    pub fn stop_slot(&mut self, w: &mut World, slot: usize) {
        self.stop_if(w, |p| p.track == slot);
    }

    pub fn prepare_recording(&mut self, w: &mut World, slot: usize) -> Result<(), String> {
        let pilot = sandbox::me(w).ok_or(super::words::ONE_TARGET)?;
        if sandbox::guest_controlled(w, pilot) {
            return Err(super::words::GUEST.into());
        }
        self.stop_slot(w, slot);
        self.possess(w, pilot);
        Ok(())
    }

    pub fn possess(&mut self, w: &mut World, who: FighterId) {
        if sandbox::guest_controlled(w, who) {
            return;
        }
        self.stop_if(w, |p| p.driver.fighter == who);
        self.pilot.release(w);
        self.pilot = Driver::new(w, who);
        self.pilot.control(w, self.prefs);
        w.sandbox.as_mut().unwrap().controlled = Some(who);
    }

    pub fn play(&mut self, w: &mut World, slot: usize, who: FighterId) {
        if sandbox::guest_controlled(w, who) {
            return;
        }
        self.stop_if(w, |p| p.driver.fighter == who);
        let driver = if who == self.pilot.fighter { self.pilot } else { Driver::new(w, who) };
        self.streams.push(Playback {
            driver,
            track: slot,
            cursor: 0,
            waiting: self.opts.on_input,
            delay: self.opts.delay,
        });
    }

    pub fn check(&mut self, w: &mut World) {
        // A wheel event can change the input source between ticks.
        let explicit = w.sandbox.as_ref().is_some_and(|s| s.controlled.is_some());
        if !self.pilot.live(w) || (explicit && sandbox::guest_controlled(w, self.pilot.fighter)) {
            let first = w.players[0];
            if sandbox::guest_controlled(w, first) {
                // Both players follow the wheel until their original bodies return.
                self.pilot.release(w);
                self.pilot = Driver::new(w, first);
                w.sandbox.as_mut().unwrap().controlled = None;
            } else {
                self.possess(w, first);
            }
            sandbox::notice(w, super::words::RESTORED);
        }
        self.streams.retain(|p| {
            if !p.driver.live(w) {
                return false;
            }
            if sandbox::guest_controlled(w, p.driver.fighter) {
                p.driver.release(w);
                return false;
            }
            true
        });
        self.reactions.retain(|r| r.driver.live(w) && !sandbox::guest_controlled(w, r.driver.fighter));
        if self.reactions.is_empty() && self.opts.reactions.is_some() {
            self.opts.reactions = None;
            self.opts.random_di = false;
            self.opts.dodge = 0;
            self.opts.attack = 0;
        }
    }

    pub fn route(&mut self, w: &mut World, inputs: &mut [InputState]) {
        self.check(w);
        let Some(user) = inputs.first().copied() else { return };
        let explicit = w.sandbox.as_ref().is_some_and(|s| s.controlled.is_some());
        let pilot = sandbox::me(w).expect("a Lab host");
        if explicit {
            inputs[0] = NO_INPUT;
        }
        for slot in 0..w.players.len() {
            let f = w.players[slot];
            if f == pilot || sandbox::guest_controlled(w, f) {
                continue;
            }
            let Some(b) = crowd::player_behavior(w, f) else { continue };
            let idx = input_slot(w, slot);
            let Some(dst) = inputs.get_mut(idx) else { continue };
            match b {
                Behavior::Idle | Behavior::Recorded => *dst = NO_INPUT,
                Behavior::Copy => *dst = user,
                Behavior::AttackPlayer => *dst = crowd::chase(w, f),
                _ if slot == 0 => {
                    let bot = self.substitute.get_or_insert_with(|| {
                        let mut bot = crowd::controller(w, f, b);
                        bot.set_keepable(true);
                        Box::new(bot)
                    });
                    *dst = bot.think(w, f);
                }
                _ => {}
            }
        }
        if explicit {
            self.pilot.control(w, self.prefs);
            self.pilot.write(w, inputs, user);
        } else {
            inputs[0] = user;
        }
        for r in &mut self.reactions {
            if r.driver.fighter == pilot || self.streams.iter().any(|p| p.driver.fighter == r.driver.fighter) {
                r.stick = None;
            } else if let Some(i) = r.read(w, &self.opts, &mut self.rng) {
                r.driver.write(w, inputs, i);
            }
        }
        self.streams.retain_mut(|p| {
            let Some(i) = p.read(&self.bank, &self.opts, &mut self.rng, user) else {
                if !explicit || p.driver.fighter != pilot {
                    p.driver.release(w);
                }
                return false;
            };
            p.driver.control(w, self.prefs);
            p.driver.write(w, inputs, i);
            true
        });
    }
}
