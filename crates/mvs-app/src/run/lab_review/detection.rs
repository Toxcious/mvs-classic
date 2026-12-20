//! Detect the local fighter's attempts in a two-fighter Lab. Contact confirms the attempt.
//! Earlier button presses and owned objects supply context, not proof of what hit.
use mvs_sim::{Event, World, fighter, input::InputState};

pub(super) const HISTORY: u32 = 600;
pub(super) type Pair = [InputState; 2];

#[derive(Default)]
pub(super) struct Contacts {
    pub hits: usize,
    pub damage: f64,
    counter: bool,
    ko: bool,
}

impl Contacts {
    pub(super) fn read(w: &World) -> Self {
        let player = w.fighter(w.players[0]);
        let bot = w.fighter(w.players[1]);
        let mut c = Self::default();
        for e in &w.events {
            match *e {
                Event::Hit { attacker, victim, damage, .. }
                    if attacker == player.id && victim == bot.id && !bot.hit.bouncing =>
                {
                    c.hits += 1;
                    c.damage += f64::from(damage);
                }
                Event::Hit { attacker, victim, .. }
                    if attacker == bot.id && victim == player.id && !player.hit.bouncing =>
                {
                    c.counter = true
                }
                Event::Ko { fighter } if fighter == player.id || fighter == bot.id => c.ko = true,
                _ => {}
            }
        }
        c
    }
}

// Keep the setup lead separate from the first confirmed hit. An owned actor is context,
// not proof that it dealt the hit.
#[derive(Default)]
struct Intent {
    last: Option<u32>,
    previous: InputState,
    actors: Vec<((u8, i64), u32)>,
    special: Option<u32>,
    equip: Option<u32>,
}
impl Intent {
    fn observe(&mut self, w: &World, x: InputState, t: u32) -> Option<u32> {
        let old = self.previous;
        if x.attack && !old.attack
            || x.special && !old.special
            || x.item && !old.item
            || x.force_press.is_some() && x.force_press != old.force_press
            || x.rsx.unwrap_or(0.).abs().max(x.rsy.unwrap_or(0.).abs()) > 0.5
                && old.rsx.unwrap_or(0.).abs().max(old.rsy.unwrap_or(0.).abs()) <= 0.5
        {
            self.last = Some(t)
        }
        if x.special && !old.special {
            self.special = Some(t)
        }
        self.previous = x;
        let owner = w.players[0];
        if fighter::active_montage_name(w, owner)
            .is_some_and(|id| w.names.str(id) == "HarleyQuinn_Item_EquipBatBomb_Montage")
        {
            self.equip = self.special;
        }
        let lead = self.actors.iter().map(|a| a.1).min();
        let mut next = Vec::new();
        let mut track = |id: (u8, i64), origin: Option<u32>| {
            let from = self
                .actors
                .iter()
                .find(|a| a.0 == id)
                .map_or_else(|| origin.filter(|l| t - l <= 360).unwrap_or(t), |a| a.1);
            next.push((id, from));
        };
        for (_, p) in w.actors.projectiles.iter().filter(|(_, p)| p.owner == Some(owner) && !p.dead) {
            track(
                (0, i64::from(p.seq)),
                if w.names.str(p.cls) == "BugsBunnySafe_C" { lead.or(self.last) } else { self.last },
            );
        }
        for (_, p) in w.actors.items.iter().filter(|(_, p)| p.owner.or(p.spawner) == Some(owner) && !p.dead) {
            track((1, i64::from(p.seq)), self.last);
        }
        for (_, p) in w
            .actors
            .actors
            .iter()
            .filter(|(_, p)| p.owner == owner && !p.dead && w.names.str(p.cls) != "ItemDispenser_Bugs_C")
        {
            let from = if w.names.str(p.cls) == "HarleyBomb_C" { self.equip.or(self.last) } else { self.last };
            track((2, i64::from(p.seq)), from);
        }
        // Carry the setup through Batman's equip → timed debuff handoff.
        for (slot, f) in w.players.iter().enumerate() {
            for b in &w.fighter(*f).buffs.buffs {
                match w.names.str(b.cls) {
                    "Buff_BatmanOnHitApplyBuff_C" if slot == 0 => track((3, i64::from(b.serial)), self.special),
                    "Buff_DelayKnockUp_C" if matches!(&b.ext,mvs_sim::combat::BuffExt::DelayKnockUp(e) if e.by==Some(owner)) => {
                        track((4, i64::from(b.serial)), lead.or(self.last))
                    }
                    _ => {}
                }
            }
        }
        self.actors = next;
        lead.into_iter().chain(self.actors.iter().map(|a| a.1)).min()
    }
}

pub(super) struct Attempt {
    pub from: u32,
    pub first: u32,
    pub last: u32,
    pub hits: usize,
    free: u32,
}

#[derive(Default)]
pub(super) struct Detector {
    intent: Intent,
    pub active: Option<Attempt>,
}

impl Detector {
    /// Finish on a counter, KO, the history limit or 24 free ticks. Allow 12 more
    /// free ticks when a fresh press after contact might still connect.
    pub(super) fn observe(&mut self, w: &World, t: u32, input: InputState, c: &Contacts) -> bool {
        let lead = self.intent.observe(w, input, t);
        if c.hits != 0 {
            let press = self.intent.last.filter(|l| t - l <= 120);
            let a = self.active.get_or_insert_with(|| {
                let from =
                    lead.into_iter().chain(press).min().unwrap_or(t).saturating_sub(12).max(t.saturating_sub(360));
                Attempt { from, first: t, last: t, hits: 0, free: 0 }
            });
            a.last = t;
            a.hits += c.hits;
            a.free = 0;
        }
        if c.ko {
            self.intent = Intent::default();
            return self.active.is_some();
        }
        let Some(a) = self.active.as_mut() else { return false };
        let bot = w.players[1];
        if a.last < t && !fighter::in_hitstun(w, bot) && w.fighter(bot).hit.hitpause <= 0. {
            a.free += 1;
        }
        let follow_up = self.intent.last.is_some_and(|p| p > a.last && t - p <= 16);
        c.counter || t - a.from + 1 >= HISTORY || a.free >= if follow_up { 36 } else { 24 }
    }
}
