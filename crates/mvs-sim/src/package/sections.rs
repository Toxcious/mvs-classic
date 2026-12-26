//! Native montage links and input-driven jumps. Never expand a loop into copies.
use super::{CharData, Mark, Move, Notify, Props, Value, checks, guards, row, seconds, timed};
use crate::{
    World,
    fighter::{FighterId, anim::TimedLoop},
};
use mvs_data::fighter::Section as Link;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Section {
    name: String,
    at: Mark,
    #[serde(default)]
    repeat: bool,
    loop_ticks: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Jump {
    window: String,
    to: String,
    guard: Option<String>,
    held: Option<String>,
    released: Option<String>,
    input: Option<String>,
    #[serde(default)]
    once: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hold {
    section: String,
    release: String,
    #[serde(deserialize_with = "super::numbers::scalar")]
    damage: f64,
    #[serde(deserialize_with = "super::numbers::scalar")]
    knockback: f64,
    /// Full-charge distance multiplier for MoveCommand, interpolated from one.
    #[serde(default = "super::one", deserialize_with = "super::numbers::scalar")]
    movement: f64,
    ticks: Option<u32>,
    save: Option<String>,
    aim: Option<String>,
    /// [steps to either side, maximum angle in whole degrees].
    steering: Option<[u16; 2]>,
}

fn button(key: &str) -> Result<u8, String> {
    match key {
        "attack" => Ok(0),
        "special" => Ok(1),
        "jump" => Ok(2),
        "dodge" => Ok(3),
        _ => Err(format!("unknown button {key}")),
    }
}
fn direction(key: &str) -> Result<u8, String> {
    use crate::input::Dir;
    Ok(match key {
        "neutral" => Dir::Neutral,
        "up" => Dir::Up,
        "down" => Dir::Down,
        "forward" => Dir::Fwd,
        "back" => Dir::Back,
        "forward_up" => Dir::FwdUp,
        "forward_down" => Dir::FwdDown,
        "back_up" => Dir::BackUp,
        "back_down" => Dir::BackDown,
        _ => return Err(format!("input unknown {key}")),
    } as u8)
}

impl Jump {
    fn install(&self, d: &CharData, m: &Move, links: &[Link]) -> Result<Notify, String> {
        if !links.iter().any(|s| s.name == self.to) {
            return Err(format!("to unknown {}", self.to));
        }
        let mut span = m.window(&self.window)?;
        let mut p: Props = [("JumpToSection".into(), Value::Str(self.to.clone()))].into();
        let cls = match (&self.guard, &self.held, &self.released, &self.input) {
            (Some(g), None, None, None) => {
                // A one-tick condition uses the same polling pass, so a jump cannot chain through another begin.
                if self.once {
                    span[1] = mvs_math::js::min(span[1], span[0] + 1. / 60.);
                }
                p.insert("Conditions".into(), row(&checks(d, std::slice::from_ref(g))?));
                "AnimNotify_ConditionSectionJump_C"
            }
            (None, Some(b), None, None) if !self.once => {
                p.insert("ActiveButton".into(), row(&[button(b)?]));
                "AnimNotify_ButtonPressedSectionJump_C"
            }
            (None, None, Some(b), None) if !self.once => {
                p.insert("ActiveButton".into(), row(&button(b)?));
                "AnimNotify_ButtonHoldSectionJump_C"
            }
            (None, None, None, Some(dir)) if !self.once => {
                p.insert("InputeDirection".into(), row(&[direction(dir)?]));
                "AnimNotify_InputSectionJump_C"
            }
            _ => return Err("expected one selector (once requires guard)".into()),
        };
        Ok(timed(cls, span, p))
    }
}
pub(super) fn install(m: &Move, d: &CharData, events: &mut Vec<Notify>) -> Result<Vec<Link>, String> {
    let mut links = Vec::new();
    if m.sections.is_empty() {
        links.push(Link { name: "Default".into(), next: None, t: 0. });
    }
    let mut names = std::collections::BTreeSet::new();
    let mut budgets = Props::new();
    for (i, s) in m.sections.iter().enumerate() {
        if !guards::identifier(&s.name)
            || s.name.eq_ignore_ascii_case("None")
            || !names.insert(s.name.to_ascii_lowercase())
        {
            return Err(format!("sections[{i}].name invalid or duplicate {}", s.name));
        }
        let at = s.at.position();
        let end = m.sections.get(i + 1).map_or(seconds(m.frames), |t| t.at.position());
        // A native link must advance at least one tick to avoid stalling the player.
        let previous = links.last().map(|l| l.t);
        if (i == 0 && at != 0.)
            || previous.is_some_and(|t| at - t + 1e-12 < 1. / 60.)
            || seconds(m.frames) - at + 1e-12 < 1. / 60.
        {
            return Err(format!("sections[{i}].at {:?} expected zero first and at least one tick per section", s.at));
        }
        let next = m.sections.get(i + 1);
        if let Some(n) = s.loop_ticks {
            if n == 0 || s.repeat || next.is_none() {
                return Err(format!(
                    "sections[{i}].loop_ticks {n} needs positive time, no repeat and a following section"
                ));
            }
            budgets.insert(s.name.clone(), Value::Num(f64::from(n)));
        }
        if s.repeat
            && !m
                .jumps
                .iter()
                .any(|j| m.windows.get(&j.window).is_some_and(|&[a, b]| a.at(m.frames) < end && b.at(m.frames) > at))
            && m.hold.is_none()
        {
            eprintln!("{} sections[{i}] {} repeats without a section jump", m.name, s.name);
        }
        let to = if s.repeat || s.loop_ticks.is_some() { Some(s.name.clone()) } else { next.map(|s| s.name.clone()) };
        links.push(Link { name: s.name.clone(), t: at, next: to });
    }
    if !budgets.is_empty() {
        events[0].p.insert("@loop_ticks".into(), Value::Obj(budgets));
    }
    let mut spans = Vec::new();
    for (i, j) in m.jumps.iter().enumerate() {
        let n = j.install(d, m, &links).map_err(|why| format!("jumps[{i}].{why}"))?;
        let [a, b] = m.window(&j.window)?;
        spans.push((a.to_bits(), mvs_math::js::min(a + n.dur, b).to_bits(), i));
        events.push(n);
    }
    spans.sort_unstable();
    for pair in spans.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(format!("jumps[{}].window conflicts with jumps[{}].window", pair[1].2, pair[0].2));
        }
    }
    if let Some(h) = &m.hold {
        events.push(charge::install(m, h, &links, d)?);
    }
    Ok(links)
}

/// A finite link counts its ticks on the montage age clock from the tick its section was entered, by play or by a
/// jump. Looping or jumping inside the section keeps the count; leaving it and coming back starts a new one.
/// Input transitions take precedence.
pub(crate) fn finish_tick(w: &mut World, f: FighterId, uid: u32, previous: f64) -> Option<f64> {
    let data = w.data.clone();
    let fi = w.fighter(f);
    let s = fi.montages.montage.as_ref().filter(|s| s.montage.uid == uid && !s.ended && !s.terminated)?;
    let m = data.chars.get(w.names.str(fi.ch))?.fighter.montages.get(w.names.str(s.montage.name))?;
    let (pos, age) = (s.pos, s.age);
    // A window that ends where the loop starts still jumps there on each pass: no move, so not a jump.
    let jumped = ((pos - previous).abs() > 1e-6).then_some(pos);
    let Some(budgets) = m.notifies.iter().find_map(|n| n.p.get("@loop_ticks")).and_then(Value::as_obj) else {
        return jumped;
    };
    let i = s.section_index_at(m, pos);
    let section = &m.sections[i];
    let Some(ticks) = budgets.get(&section.name).and_then(Value::as_f64) else {
        w.fighter_mut(f).montages.timed_loop = None;
        return jumped;
    };
    let index = u32::try_from(i).expect("section count");
    let running = fi.montages.timed_loop.as_ref().filter(|t| t.uid == uid && t.section == index);
    // Play enters a section part way into a tick, a jump at its start.
    let end = running.map_or_else(|| age - (pos - section.t) * 60. + ticks, |t| t.end);
    if running.is_none() {
        w.fighter_mut(f).montages.timed_loop = Some(TimedLoop { uid, section: index, end });
    }
    if jumped.is_some() || age + 1e-6 < end {
        return jumped;
    }
    let next = m.sections.get(i + 1)?;
    let s = w.fighter_mut(f).montages.montage.as_mut()?;
    s.jump_to_section(m, &next.name);
    Some(s.pos)
}
#[path = "charge.rs"]
pub(crate) mod charge;
pub(crate) use charge::charged;
