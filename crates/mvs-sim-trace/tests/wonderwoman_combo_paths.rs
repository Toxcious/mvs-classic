//! Wonder Woman's Combo_1 into a buffered Combo_2 against a fighter that presses dodge on every tick, a path no trace
//! match runs. A fresh World (Wonder Woman against Shaggy on the trace stage). Wonder Woman presses attack +
//! side, and presses it again 6 ticks later inside Combo_1's ComboWindow_C_0, so Combo_2 waits in the buffer and starts
//! when the Immediate ComboWindow_C_2 opens. Shaggy stands `gap` units ahead of her and, from Combo_1's hit on, presses
//! the neutral evade on every tick.
//!
//! Combo_1's hit gives 18 ticks of hitstun (0.3 s). The HitstunTimer starts after the hit's 5-tick pause plus the
//! two ticks of the pause and unpause (`hitstun_handler_tick`), so it reads 1 on the 24th tick after the hit. That is
//! the tick Combo_2's Hitframe opens (montage 0.2268 s). The timer pass at the end of that tick ends the stun, and on
//! the next tick the victim's controller runs before Wonder Woman's mesh tick (TG_PrePhysics: every controller
//! before every mesh), so its evade starts first and is invulnerable from the press (Evade Server). Combo_2 is true
//! only when it overlaps on its first active tick:
//! - near (Combo_2's sweep reaches the victim on its first active tick: in this setup up to a gap of 210), the
//!   victim is hit while its stun still reads 1, and the dodge never comes out;
//! - at the tip (gap 215 up to Combo_1's reach, about 575), Combo_2 first overlaps one tick later, which is the
//!   tick the stun has ended, and the dodge pressed on that tick gets through.
//!
//! `MVS_WW_COMBO_DUMP=<dir>` writes one line per tick of each run.

use mvs_sim::Real;
use mvs_sim::fighter::{FighterId, is_evading};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

/// Combo_2 reaches the victim on its first active tick.
const NEAR: Real = 100.0;
/// Combo_1 still hits; Combo_2 reaches the victim one tick after its first active tick.
const TIP: Real = 300.0;

fn montage(h: &Harness, f: FighterId) -> String {
    h.w.fighter(f).montages.montage.as_ref().map_or("-".to_owned(), |m| {
        format!("{}@{:.4}", h.w.names.str(m.montage.name).trim_start_matches("WonderWoman_"), m.pos)
    })
}

/// The ticks of one run.
#[derive(Debug, Default)]
struct Run {
    /// Combo_1's hit.
    c1_hit: Option<i32>,
    /// The last tick of Combo_1's stun (its HitstunTimer reads 1 at the tick's end).
    stun_last: Option<i32>,
    /// Combo_2's Hitframe open.
    c2_active: Option<i32>,
    /// Combo_2's hit.
    c2_hit: Option<i32>,
    /// The victim's first tick evading.
    evade: Option<i32>,
}

fn run(gap: Real, dodge: bool) -> Option<Run> {
    let p = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![p("wonderwoman"), p("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let (ww, sh) = (h.fighter(0), h.fighter(1));
    for _ in 0..60 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let x0 = h.w.fighter(ww).body.x;
    {
        let b = &mut h.w.fighter_mut(sh).body;
        b.x = x0 + gap;
        b.prev_x = b.x;
    }
    for _ in 0..30 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let side = InputState { x: 1.0, attack: true, ..NO_INPUT };
    let evade = InputState { neutral_evade: true, dodge: true, ..NO_INPUT };
    let mut r = Run::default();
    let mut lines = Vec::new();
    // The HitstunTimer's count at the end of the last tick.
    let mut prev_stun = 0.0;
    for i in 0..60 {
        let a = if i == 0 || i == 6 { side } else { NO_INPUT };
        let b = if dodge && r.c1_hit.is_some() { evade } else { NO_INPUT };
        let dmg = h.w.fighter(sh).stats.damage;
        h.step(&[a, b]);
        let t = h.w.flow.tick;
        let c2 = montage(&h, ww).starts_with("Attack_Combo_2");
        let s = h.w.fighter(sh);
        let mut restunned = false;
        if s.stats.damage > dmg {
            if r.c1_hit.is_none() {
                r.c1_hit = Some(t);
            } else if c2 && r.c2_hit.is_none() {
                r.c2_hit = Some(t);
                restunned = true;
            }
        }
        // The count Combo_1's timer reached this tick: the frame's timer tick takes one off before the tick's hits,
        // so a tick whose hit set the timer anew had the last count less one.
        let count = if restunned { prev_stun - 1.0 } else { s.hit.hitstun };
        if r.c1_hit.is_some() && r.stun_last.is_none() && count == 1.0 {
            r.stun_last = Some(t);
        }
        prev_stun = s.hit.hitstun;
        let open = !h.w.fighter(ww).montages.active_hits.is_empty();
        if c2 && open && r.c2_active.is_none() {
            r.c2_active = Some(t);
        }
        let ev = is_evading(&h.w, sh);
        if ev && r.evade.is_none() {
            r.evade = Some(t);
        }
        lines.push(format!(
            "{t} ww {} open {} x {:.2} | victim x {:.2} dmg {:.1} stun {} pause {} evading {} {}",
            montage(&h, ww),
            u8::from(open),
            h.w.fighter(ww).body.x,
            s.body.x,
            s.stats.damage,
            s.hit.hitstun,
            s.hit.hitpause,
            u8::from(ev),
            montage(&h, sh),
        ));
    }
    eprintln!("gap {gap} dodge {dodge}: {r:?}");
    if let Ok(dir) = std::env::var("MVS_WW_COMBO_DUMP") {
        std::fs::write(format!("{dir}/combo_{gap}_{dodge}.txt"), lines.join("\n") + "\n").expect("the dump");
    }
    Some(r)
}

/// The schedule both spacings share: Combo_2's Hitframe opens on the last tick of Combo_1's stun, 24 ticks after
/// Combo_1's hit.
fn schedule(r: &Run) -> i32 {
    let hit = r.c1_hit.expect("Combo_1 hits");
    let last = r.stun_last.expect("Combo_1's stun reads 1 on a tick");
    assert_eq!(last, hit + 24, "the stun's last tick: {r:?}");
    assert_eq!(r.c2_active, Some(last), "Combo_2 opens on the stun's last tick: {r:?}");
    last
}

#[test]
fn near_combo_2_lands_on_the_stuns_last_tick_and_the_dodge_never_comes_out() {
    let Some(r) = run(NEAR, false) else { return };
    let last = schedule(&r);
    assert_eq!(r.c2_hit, Some(last), "Combo_2 overlaps on its first active tick: {r:?}");
    let r = run(NEAR, true).expect("the same World");
    let last = schedule(&r);
    assert_eq!(r.c2_hit, Some(last), "true against the dodge: {r:?}");
    assert!(r.evade.is_none_or(|e| e > last), "no evade before Combo_2's hit: {r:?}");
}

#[test]
fn at_the_tip_combo_2_overlaps_a_tick_late_and_the_dodge_on_the_release_gets_through() {
    let Some(r) = run(TIP, false) else { return };
    let last = schedule(&r);
    assert_eq!(r.c2_hit, Some(last + 1), "Combo_2 first overlaps the tick after its first active one: {r:?}");
    let r = run(TIP, true).expect("the same World");
    let last = schedule(&r);
    assert_eq!(r.evade, Some(last + 1), "the evade starts on the first tick out of the stun: {r:?}");
    assert_eq!(r.c2_hit, None, "Combo_2 misses the evading victim: {r:?}");
}
