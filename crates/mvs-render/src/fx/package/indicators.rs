//! A persistent socket effect selected from the current fighter state.
//! Each slot owns one system. An unchanged selection preserves the clock
//! of an animated sheet, even across a move or locomotion change.

use super::{Arc, Deserialize, Fx, IDENTITY, IndexMap, PackageEffects, Serialize, SystemId, Systems, V3, World};
use mvs_sim::package::hud_condition;
use std::collections::BTreeMap;

const SLOTS: usize = 4;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Indicator {
    socket: String,
    #[serde(default)]
    location: V3,
    choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    windows: BTreeMap<String, Vec<Window>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Window {
    start: f64,
    end: f64,
    template: String,
    #[serde(default = "normal")]
    rate: f64,
}

fn normal() -> f64 {
    1.
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Choice(usize),
    Window(u32, usize),
}

#[derive(Clone, Copy)]
struct Selection<'a> {
    source: Source,
    template: &'a str,
    rate: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    conditions: Vec<String>,
    template: String,
}

impl Indicator {
    fn select(&self, active: impl Fn(&str) -> bool) -> Option<usize> {
        self.choices.iter().position(|row| row.conditions.iter().all(|c| active(c)))
    }

    fn current(&self, pose: Option<(&str, u32, f64)>, active: impl Fn(&str) -> bool) -> Option<Selection<'_>> {
        if let Some((name, uid, pos)) = pose
            && let Some(rows) = self.windows.get(name)
        {
            let i = rows.partition_point(|r| r.end <= pos);
            if let Some(row) = rows.get(i).filter(|r| r.start <= pos) {
                return Some(Selection { source: Source::Window(uid, i), template: &row.template, rate: row.rate });
            }
        }
        self.select(active).map(|i| Selection {
            source: Source::Choice(i),
            template: &self.choices[i].template,
            rate: 1.,
        })
    }
}

impl PackageEffects {
    pub(super) fn check_indicators(&self) -> Result<(), String> {
        if self.indicators.len() > SLOTS {
            return Err(format!("effects.indicators: at most {SLOTS} slots"));
        }
        for (i, slot) in self.indicators.iter().enumerate() {
            let at = format!("indicators[{i}]");
            super::asset(&at, &slot.socket)?;
            super::check_vector(&at, slot.location, -65535., 65535.)?;
            if slot.windows.len() > 32 {
                return Err(format!("effects.{at}: at most 32 montage tracks"));
            }
            for (name, rows) in &slot.windows {
                if name.is_empty()
                    || name.len() > 256
                    || name.chars().any(char::is_control)
                    || !(1..=128).contains(&rows.len())
                {
                    return Err(format!("effects.{at}: expected a montage with 1..128 windows"));
                }
                let mut end = 0.;
                for row in rows {
                    // Spawn and motion limits assume a step no longer than the ordinary particle tick.
                    if !(end..row.end).contains(&row.start) || row.end > 3600. || !(0.1..=1.).contains(&row.rate) {
                        return Err(format!(
                            "effects.{at}.{name}: expected ordered, disjoint windows and rates in 0.1..1"
                        ));
                    }
                    self.template(&at, &row.template)?;
                    end = row.end;
                }
            }
            if !(1..=32).contains(&slot.choices.len()) {
                return Err(format!("effects.{at}: expected 1..32 choices"));
            }
            for (j, choice) in slot.choices.iter().enumerate() {
                let row = format!("{at}.choices[{j}]");
                if choice.conditions.len() > 8
                    || (choice.conditions.is_empty() && j + 1 != slot.choices.len())
                    || choice
                        .conditions
                        .iter()
                        .any(|c| c.is_empty() || c.len() > 128 || c.chars().any(char::is_control))
                {
                    return Err(format!("effects.{row}: expected 1..8 conditions, or a final fallback"));
                }
                self.template(&row, &choice.template)?;
            }
        }
        Ok(())
    }

    pub(super) fn bind_indicators(
        &self,
        w: &World,
        key: &str,
        systems: &mut Systems,
    ) -> Result<Vec<Indicator>, String> {
        let mut slots = self.indicators.clone();
        if slots.is_empty() {
            return Ok(slots);
        }
        let fighter = w
            .players
            .iter()
            .copied()
            .find(|&f| w.char_data(f).key == key)
            .ok_or_else(|| format!("{key}.effects.indicators: missing fighter"))?;
        for slot in &mut slots {
            for (name, rows) in &mut slot.windows {
                let move_data = w
                    .char_data(fighter)
                    .fighter
                    .montages
                    .get(name)
                    .ok_or_else(|| format!("{key}.effects.indicators: unknown montage {name}"))?;
                for row in rows {
                    if row.end > move_data.length {
                        return Err(format!("{key}.effects.indicators: window past the end of {name}"));
                    }
                    row.template = systems.binding(&row.template, false);
                }
            }
            for row in &mut slot.choices {
                for c in &row.conditions {
                    if hud_condition(w, fighter, c).is_none() {
                        return Err(format!("{key}.effects.indicators: unknown HUD condition {c}"));
                    }
                }
                row.template = systems.binding(&row.template, false);
            }
        }
        Ok(slots)
    }
}

#[derive(Default)]
pub(super) struct Indicators {
    slots: IndexMap<String, Arc<Vec<Indicator>>>,
    live: IndexMap<(i32, usize), Live>,
}

struct Live {
    slots: Arc<Vec<Indicator>>,
    source: Source,
    system: SystemId,
}

impl Indicators {
    pub(super) fn install(&mut self, key: &str, slots: Vec<Indicator>) {
        if !slots.is_empty() {
            self.slots.insert(key.to_owned(), Arc::new(slots));
        }
    }
}

impl Fx {
    pub(super) fn place_indicators(&mut self, w: &World, id: i32) {
        if self.packages.indicators.slots.is_empty() {
            return;
        }
        let Some(f) = w.by_id(id) else { return };
        let key = w.char_data(f).key.as_str();
        let slots = self.packages.indicators.slots.get(key).cloned();
        if slots.is_none() && self.packages.indicators.live.is_empty() {
            return;
        }
        let hidden = super::super::mesh_hidden(w, f) || self.ghost_hidden(w, id);
        let pose = w
            .fighter(f)
            .montages
            .montage
            .as_ref()
            .filter(|m| !m.ended)
            .map(|m| (w.names.str(m.montage.name), m.montage.uid, m.pos));
        for i in 0..SLOTS {
            let next =
                slots.as_ref().and_then(|s| s.get(i)).filter(|_| !hidden).and_then(|slot| {
                    slot.current(pose, |c| hud_condition(w, f, c) == Some(true)).map(|sel| (slot, sel))
                });
            let live = &mut self.packages.indicators.live;
            if let (Some((_, j)), Some(old), Some(source)) = (next, live.get(&(id, i)), &slots)
                && old.source == j.source
                && Arc::ptr_eq(source, &old.slots)
            {
                continue;
            }
            if let Some(old) = live.shift_remove(&(id, i)) {
                self.player.kill(old.system);
            }
            let (Some((slot, choice)), Some(source)) = (next, &slots) else { continue };
            let params = [("Team", self.team(id))];
            self.player.spawn_package = true;
            let system =
                self.attach_socket(w, id, choice.template, &slot.socket, slot.location, &IDENTITY, [1.; 3], &params);
            self.player.spawn_package = false;
            if let Some(system) = system {
                self.player.set_time_dilation(system, choice.rate);
                let entry = Live { slots: source.clone(), source: choice.source, system };
                self.packages.indicators.live.insert((id, i), entry);
            }
        }
    }

    pub(super) fn clear_indicators(&mut self, fighter: Option<i32>) {
        self.packages.indicators.live.retain(|(id, _), live| {
            if fighter.is_none_or(|f| f == *id) {
                self.player.kill(live.system);
                false
            } else {
                true
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn motion_windows_override_the_regular_choice_until_the_end() {
        let mut effects: PackageEffects = serde_json::from_value(json!({"indicators":[{
            "socket":"Root","choices":[{"conditions":[],"template":"idle"}],
            "windows":{"hold":[
                {"start":0.1,"end":0.3,"template":"half","rate":0.5},
                {"start":0.3,"end":0.4,"template":"full"}
            ]}
        }]}))
        .unwrap();
        effects.validate().unwrap();
        let at = |t| effects.indicators[0].current(Some(("hold", 1, t)), |_| true).unwrap();
        assert_eq!(at(0.09).template, "idle");
        assert_eq!(at(0.1).rate, 0.5);
        assert_eq!(at(0.299).template, "half");
        assert_eq!(at(0.3).template, "full");
        assert_eq!(at(0.4).template, "idle");
        effects.indicators[0].windows.get_mut("hold").unwrap()[0].rate = 1.01;
        assert!(effects.validate().is_err());
        effects.indicators[0].windows.get_mut("hold").unwrap()[0].rate = 1.;
        effects.indicators[0].windows.get_mut("hold").unwrap()[0].end = 0.31;
        assert!(effects.validate().is_err());
    }

    #[test]
    fn indicators_choose_the_first_matching_row_with_an_optional_fallback() {
        let row = json!({"socket":"Root","location":[1,2,-3],"choices":[
            {"conditions":["a","b"],"template":"two"},
            {"conditions":["b"],"template":"one"},
            {"conditions":[],"template":"none"}
        ]});
        let parse = |slots| serde_json::from_value::<PackageEffects>(json!({"indicators":slots})).unwrap();
        let mut effects = parse(json!([row.clone()]));
        effects.validate().unwrap();
        let slot = &mut effects.indicators[0];
        assert_eq!(slot.select(|_| true), Some(0));
        assert_eq!(slot.select(|s| s == "b"), Some(1));
        assert_eq!(slot.select(|_| false), Some(2));
        slot.choices.pop();
        assert_eq!(slot.select(|_| false), None);
        for choices in [
            json!([]),
            json!(vec![row["choices"][0].clone(); 33]),
            json!([{"conditions":[],"template":"$missing"}]),
            json!([{"conditions":vec!["c";9],"template":"x"}]),
            json!([{"conditions":[],"template":"x"},{"conditions":[],"template":"y"}]),
        ] {
            let bad = parse(json!([{"socket":"Root","choices":choices}]));
            assert!(bad.validate().is_err());
        }
        assert!(parse(json!(vec![row; SLOTS + 1])).validate().is_err());
    }
}
