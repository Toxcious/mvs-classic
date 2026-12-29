//! (the port's own) A fighter's charge, target or countdown stays with its scoreboard portrait.
//! Shared progress stays with the wheel. The wheel's incoming pick can spin while the old fuse still runs.

mod current;
mod draw;

use mvs_sim::world::wheel_risk;
use mvs_sim::{World, real};

use super::custom_text as words;

const ICE: &str = "Mutator_Boost_IceGauntlets";
const SHIELD: &str = "Mutator_GreyHealth";
const DIE: &str = "Chaos_HighRoller";
const BILL: &str = "Chaos_BuyNowPayLater";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Gold,
    Ice,
    Mint,
    Red,
    White,
    Dim,
}

#[derive(Clone, Copy, Debug)]
enum Cue {
    Bar(Tone, f32, bool),
    Pips(Tone, u8),
    Text(Tone, &'static str),
    Label(Tone, &'static str, f32),
    Target(usize, f32),
    Fuse(i32),
    Die(i32, bool),
    Due(f32, bool),
    Tricks(i32),
}

#[derive(Default, Debug)]
pub(super) struct Cues {
    tick: i32,
    slots: Vec<Slot>,
}

#[derive(Default, Debug)]
struct Slot {
    // In the Lab a player can pin several meters alongside both timed picks.
    rows: Vec<Cue>,
    freeze: Option<u8>,
    ice_until: i32,
    refilling: bool,
    full_until: i32,
}

impl Cues {
    pub(super) fn observe(&mut self, w: &World) {
        let now = w.flow.tick;
        if w.flow.match_over || (w.wheel.is_none() && w.setup.mutators.is_empty()) {
            self.slots.clear();
            return;
        }
        if now < self.tick {
            self.slots.clear();
        }
        self.tick = now;
        let key = |n: i32| w.setup.wheel.as_ref()?.pool.get(usize::try_from(n).ok()?).map(String::as_str);
        let keys = w.wheel.as_ref().map_or([None; 2], |s| [key(s.current), key(s.also)]);
        self.slots.resize_with(w.players.len(), Slot::default);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if w.fighter(w.players[i]).life.dead > 0.0 {
                *slot = Slot::default();
                continue;
            }
            slot.observe(w, i, keys);
        }
    }
}

impl Slot {
    fn observe(&mut self, w: &World, i: usize, keys: [Option<&str>; 2]) {
        let now = w.flow.tick;
        self.rows.clear();
        let s = w.wheel.as_ref();
        let p = s.and_then(|s| s.risk.players.get(i));
        // A roll and a bill can settle together as the next two picks come in. Use the actual
        // outcome so that dealing damage on the deadline never shows a false penalty.
        let pinned = w.setup.mutators.iter().map(String::as_str).filter(|&key| {
            w.sandbox.is_some()
                && key != ICE
                && key != SHIELD
                && !keys.contains(&Some(key))
                && mvs_sim::world::wheel::window_has(w, key)
        });
        let active = keys.into_iter().flatten().chain(pinned);
        let outcomes =
            s.into_iter().flat_map(|s| &s.risk.results).filter(|r| usize::try_from(r.slot).ok() == Some(i)).map(
                |result| {
                    if result.burst {
                        ("Chaos_PressureCooker", Cue::Text(Tone::Red, words::PORTRAIT_BOOM))
                    } else if result.face > 0 {
                        (DIE, Cue::Die(result.face, true))
                    } else if result.paid {
                        (BILL, Cue::Text(Tone::Mint, words::PORTRAIT_PAID))
                    } else {
                        (BILL, Cue::Text(Tone::Red, words::PORTRAIT_OWED))
                    }
                },
            );
        // Replace the meter in its own row. A resolved die should not displace a ticking fuse.
        for (rule, cue) in outcomes.clone() {
            if !active.clone().any(|key| key == rule) {
                self.rows.push(cue);
            }
        }
        for key in active.chain([ICE, SHIELD].into_iter().filter(|k| !keys.contains(&Some(k)))) {
            let outcome = outcomes.clone().rev().find(|&(rule, _)| key == rule).map(|(_, cue)| cue);
            let cue = match key {
                _ if outcome.is_some() => outcome,
                ICE => {
                    let count = match current::cue(w, i, key) {
                        Some(Cue::Pips(_, n)) => Some(n),
                        _ => None,
                    };
                    if self.freeze == Some(2) && count == Some(0) {
                        self.ice_until = now + 16;
                    }
                    self.freeze = count;
                    count.map(|n| Cue::Pips(Tone::Ice, if n == 0 && now < self.ice_until { 3 } else { n }))
                }
                SHIELD => {
                    let bar = current::cue(w, i, key);
                    if let Some(Cue::Bar(_, fill, _)) = bar
                        && fill >= 1.0
                    {
                        if self.refilling {
                            self.full_until = now + 20;
                        }
                        self.refilling = false;
                        (now < self.full_until).then_some(Cue::Text(Tone::White, words::PORTRAIT_FULL))
                    } else {
                        self.refilling = bar.is_some();
                        bar
                    }
                }
                "Chaos_Showoff" | "Chaos_PressureCooker" | DIE | BILL | "Chaos_TrickShot" => {
                    p.and_then(|player| risk(player, key, now, i))
                }
                _ => current::cue(w, i, key),
            };
            if let Some(value) = cue {
                self.rows.push(value);
            }
        }
        if w.sandbox.is_none() {
            self.rows.truncate(2);
        }
    }
}

fn risk(p: &wheel_risk::Player, key: &str, now: i32, slot: usize) -> Option<Cue> {
    let a = &p.moves;
    let t = &p.timed;
    match key {
        "Chaos_Showoff" if a.doubled => Some(Cue::Text(Tone::Gold, words::PORTRAIT_READY)),
        "Chaos_Showoff" if a.pose_until > now => {
            Some(Cue::Bar(Tone::Gold, 1.0 - real(a.pose_until - now) / 60.0, false))
        }
        "Chaos_Showoff" if a.show_ready > now => {
            Some(Cue::Bar(Tone::Dim, 1.0 - real(a.show_ready - now) / 300.0, false))
        }
        "Chaos_PressureCooker" if t.fuse_at > 0 => Some(Cue::Fuse(t.fuse_at - now)),
        DIE if t.roll_at > 0 => {
            let left = t.roll_at - now;
            if left <= 64 {
                let phase = i32::try_from(slot).ok()?;
                Some(Cue::Die(1 + (now / 5 + phase).rem_euclid(6), false))
            } else {
                None
            }
        }
        BILL if t.debt > 0.0 => Some(Cue::Due(t.debt, t.debt >= 40.0)),
        "Chaos_TrickShot" if a.trick_at > 0 && now - a.trick_at < 18 => Some(Cue::Tricks(7)),
        "Chaos_TrickShot" => Some(match a.tricks {
            3 => Cue::Text(Tone::Gold, words::PORTRAIT_SPECIAL),
            5 => Cue::Text(Tone::Gold, words::PORTRAIT_AIR),
            6 => Cue::Text(Tone::Gold, words::PORTRAIT_GROUND),
            mask => Cue::Tricks(mask),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::sandbox::{enable, mutators};
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn pinned_portrait_meters_work_without_automatic_spins() {
        let p = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let ms = MatchSetup { players: vec![p; 2], ..MatchSetup::default() };
        let Some(mut h) = mvs_sim_trace::harness::fresh(&ms, 1) else {
            eprintln!("skip: no store for Lab portrait meters");
            return;
        };
        let w = &mut h.w;
        enable(w);
        for key in ["Chaos_Overload", "Chaos_Showoff", "Chaos_TrickShot", "Chaos_PressureCooker"] {
            mutators::set(w, key, true).unwrap();
        }
        let state = w.wheel.as_mut().unwrap();
        assert_eq!(state.current, -1);
        state.risk.players[0].moves.doubled = true;
        let mut cues = Cues::default();
        cues.observe(w);
        assert!(matches!(
            cues.slots[0].rows.as_slice(),
            [Cue::Bar(_, _, true), Cue::Text(_, words::PORTRAIT_READY), Cue::Tricks(0), Cue::Fuse(300)]
        ));
        mutators::set(w, "Chaos_PressureCooker", false).unwrap();
        cues.observe(w);
        assert!(cues.slots[0].rows.iter().all(|c| !matches!(c, Cue::Fuse(_))));
    }
}
