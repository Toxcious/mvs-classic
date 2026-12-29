//! Portrait cues from the existing wheel windows and the fighter's live mutator buffs.

use mvs_sim::combat::{BuffClass, BuffExt, mutator_buffs};
use mvs_sim::world::{wheel, wheel_combat, wheel_events};
use mvs_sim::{World, real};

use crate::hud::custom_text::{PORTRAIT_BLAST, PORTRAIT_BUFFED, PORTRAIT_GUARD, PORTRAIT_HOT, PORTRAIT_STEAL};

use super::{Cue, Tone};

pub(super) fn cue(w: &World, slot: usize, key: &str) -> Option<Cue> {
    let &f = w.players.get(slot)?;
    let pawn = w.fighter(f);
    if w.flow.match_over || pawn.life.dead > 0.0 {
        return None;
    }

    // These can also come from a full-match rule or Silly. The first hit creates Freeze Touch's counter.
    match key {
        "Mutator_Boost_IceGauntlets" => {
            let b =
                pawn.buffs.buffs.iter().find(|b| b.frames > 0.0 && b.class == BuffClass::MutatorBoostIceGauntlets)?;
            let hits = match &b.ext {
                BuffExt::Chaos(e) => u8::try_from(e.hits).ok()?,
                _ => 0,
            };
            return Some(Cue::Pips(Tone::Ice, hits));
        }
        "Mutator_GreyHealth" => return Some(Cue::Bar(Tone::White, mutator_buffs::shield_refill(w, f)?, false)),
        _ => {}
    }

    // Pinned combat rules are active even when the first timed window has never started.
    let state = w.wheel.as_ref()?;
    let owner = i32::try_from(slot).ok()?;
    let now = w.flow.tick;
    let player = state.combat.players.get(slot);
    match key {
        "Chaos_Overload" => {
            let blast = state
                .combat
                .cues
                .iter()
                .any(|c| c.slot == owner && c.kind == wheel_combat::OVERLOAD && now - c.tick < 20);
            Some(if blast {
                Cue::Text(Tone::Gold, PORTRAIT_BLAST)
            } else {
                Cue::Bar(Tone::Gold, wheel_combat::gauges(w, f).charge, true)
            })
        }
        "Chaos_ComboBreaker" => {
            let p = player?;
            Some(if now < p.shield_until {
                Cue::Text(Tone::Ice, PORTRAIT_GUARD)
            } else if now < p.breaker_ready {
                let fill = 1.0 - real(p.breaker_ready - now) / real(wheel_combat::COOLDOWN);
                Cue::Bar(Tone::Dim, fill, false)
            } else {
                Cue::Bar(Tone::Ice, wheel_combat::gauges(w, f).breaker, false)
            })
        }
        "Chaos_Revenge" => {
            // The chance belongs to this fighter. Name the opponent by whoever drives that pawn now.
            let target = usize::try_from(player?.target?).ok()?;
            let left = wheel_combat::revenge(w, *w.players.get(target)?, f);
            (left > 0.0).then(|| Cue::Target(wheel_events::input_slot(w, target), left))
        }
        "Chaos_Pickpocket" => {
            let left = player?.steal_ready - now;
            if left <= 0 {
                None
            } else if wheel_combat::STEAL_TICKS - left < 24 {
                Some(Cue::Text(Tone::Mint, PORTRAIT_STEAL))
            } else {
                Some(Cue::Bar(Tone::Mint, 1.0 - real(left) / real(wheel_combat::STEAL_TICKS), false))
            }
        }
        "Chaos_HotPotato" if state.potato == owner => {
            let (_, length) = wheel::window_of(w, key)?;
            let left = state.change_at - now;
            let tone = if left <= 60 { Tone::Red } else { Tone::Gold };
            Some(Cue::Label(tone, PORTRAIT_HOT, real(left) / real(length)))
        }
        "Chaos_Underdog" if state.underdog == owner => {
            let (start, _) = wheel::window_of(w, key)?;
            (now - start < 76).then_some(Cue::Text(Tone::Gold, PORTRAIT_BUFFED))
        }
        _ => None,
    }
}
