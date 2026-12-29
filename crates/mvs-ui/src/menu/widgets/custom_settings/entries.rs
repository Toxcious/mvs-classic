//! The built-in lobby options as two-way controls. Keep the same choices, defaults and
//! visibility rules in the host editor and the guest's overview.

use super::*;

pub(super) fn entries(cx: &Cx<'_>, view: LobbyView, scope: u8, team: u8) -> Vec<Entry> {
    let mut list = physics::entries(view.options.physics, scope, team);
    if scope != 0 {
        return list;
    }
    let defaults = LobbyOptions::default();
    let options = &view.options;
    let room = room_page().rows.into_iter().filter(|_| view.online);
    let mut rows = experimental_page().rows;
    rows.sort_by_key(|row| match row.key {
        OptionKey::Teams => 0,
        OptionKey::Stocks => 1,
        OptionKey::FriendlyFire => 2,
        OptionKey::Rotation => 3,
        _ => 4,
    });
    for row in room.chain(rows) {
        if row.when.is_some_and(|show| !show(options))
            || (row.key == OptionKey::Rotation && !view.online)
            || (row.key == OptionKey::Teams && view.team_style == 2)
        {
            continue;
        }
        if row.key == OptionKey::KoCam {
            list.extend(physics::match_entries(options.physics));
        }
        let tab = match row.key {
            OptionKey::Public | OptionKey::InvitedOnly => Tab::Overview,
            OptionKey::Parry | OptionKey::Dodge => Tab::Fighters,
            OptionKey::Mutators => Tab::Mutators,
            OptionKey::Wheel => Tab::Wheel,
            _ => Tab::Match,
        };
        if row.multi {
            if row.key == OptionKey::Wheel && view.leader {
                list.push(pool(options.wheel));
            }
            for (pick, label) in row.values {
                if let Some(item) = toggle(options, &defaults, pick, tab, CustomGameSettings::words(cx, &label)) {
                    list.push(item);
                }
            }
        } else {
            let at = selection(&row, options);
            let name = |i: usize| CustomGameSettings::words(cx, &row.values[i].1);
            // Some pairs have their own names, e.g. Beta / Custom and Off / Final KO.
            let n = row.values.len();
            let binary = n == 2 && name(0) == text::OFF && name(1) == text::ON;
            let request = |i: usize| (row.key, after(options, row.values[i].0));
            list.push(Entry {
                section: Some(match tab {
                    Tab::Overview => words::ACCESS,
                    Tab::Fighters => text::SECTION_DEFENSE,
                    Tab::Match if matches!(row.key, OptionKey::KoCam | OptionKey::KoZoom | OptionKey::PlayOfMatch) => {
                        words::HIGHLIGHTS
                    }
                    Tab::Match => words::GAME,
                    Tab::Wheel => words::WHEEL,
                    _ => tab.name(),
                }),
                tab,
                label: if matches!(row.values[0].0, Pick::Dodge(DodgePick::Recharge(_))) {
                    words::BASE_RECHARGE.into()
                } else {
                    CustomGameSettings::words(cx, &row.label)
                },
                current: name(at),
                standard: name(selection(&row, &defaults)),
                prev: request(if binary { 0 } else { (at + n - 1) % n }),
                next: request(if binary { 1 } else { (at + 1) % n }),
                binary,
            });
        }
    }
    list
}

fn selection(row: &Row, options: &LobbyOptions) -> usize {
    let now = match row.values[0].0 {
        Pick::Value(_) => Pick::Value(options.get(row.key)),
        Pick::Wheel(p) => Pick::Wheel(wheel_now(p, options.wheel)),
        Pick::Dodge(p) => Pick::Dodge(dodge_now(p, options.dodge)),
    };
    row.values.iter().position(|(p, _)| *p == now).unwrap_or(0)
}

fn after(options: &LobbyOptions, pick: Pick) -> OptionValue {
    match pick {
        Pick::Value(v) => v,
        Pick::Wheel(p) => OptionValue::Wheel(wheel_after(options.wheel, p).unwrap_or(options.wheel)),
        Pick::Dodge(p) => OptionValue::Dodge(dodge_after(options.dodge, p)),
    }
}

/// A quick pick updates the same bits as the individual switches. Only the switches
/// count as changes in Overview.
fn pool(wheel: WheelOptions) -> Entry {
    let choices = [
        (WheelPick::All, text::POOL_ALL),
        (WheelPick::Mild, text::POOL_MILD),
        (WheelPick::NoChaos, text::POOL_NO_CHAOS),
    ];
    let value = |i: usize| wheel_after(wheel, choices[i].0).unwrap_or(wheel);
    let at = (0..choices.len()).find(|&i| value(i) == wheel);
    let current = at.map_or_else(|| pool_label(wheel), |i| choices[i].1.to_string());
    let request = |i| (OptionKey::Wheel, OptionValue::Wheel(value(i)));
    Entry {
        section: Some(Tab::Mutators.name()),
        tab: Tab::Wheel,
        label: text::WHEEL_POOL.into(),
        standard: current.clone(),
        current,
        prev: request(at.map_or(2, |i| (i + 2) % 3)),
        next: request(at.map_or(0, |i| (i + 1) % 3)),
        binary: false,
    }
}

/// A second press on the selected side stays put. The last pool member cannot be disabled.
fn toggle(options: &LobbyOptions, defaults: &LobbyOptions, pick: Pick, tab: Tab, label: String) -> Option<Entry> {
    let (key, active, standard) = match pick {
        Pick::Value(OptionValue::Set(one)) if !one.is_empty() => {
            (OptionKey::Mutators, options.mutators.0 & one.0 != 0, defaults.mutators.0 & one.0 != 0)
        }
        Pick::Wheel(WheelPick::Mutator(i)) => (OptionKey::Wheel, options.wheel.has(i), defaults.wheel.has(i)),
        _ => return None,
    };
    let other = match pick {
        Pick::Value(OptionValue::Set(one)) => OptionValue::Set(toggled(options.mutators, one)),
        _ => after(options, pick),
    };
    let current = options.get(key);
    let name = |on| if on { text::ON.to_string() } else { text::OFF.to_string() };
    Some(Entry {
        section: Some(Tab::Mutators.name()),
        tab,
        label,
        current: name(active),
        standard: name(standard),
        prev: (key, if active { other } else { current }),
        next: (key, if active { current } else { other }),
        binary: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_switches_keep_other_choices_and_the_last_pool_member() {
        let defaults = LobbyOptions::default();
        let mut options = defaults;
        options.mutators = options.mutators.with(2, true).with(4, true);
        let pick = Pick::Value(OptionValue::Set(MutatorSet::default().with(2, true)));
        let entry = toggle(&options, &defaults, pick, Tab::Mutators, String::new()).unwrap();
        assert_eq!(entry.next.1, OptionValue::Set(options.mutators));
        assert_eq!(entry.prev.1, OptionValue::Set(options.mutators.with(2, false)));
        for i in 1..mvs_mutators::ALL.len() {
            options.wheel = options.wheel.with(i, false);
        }
        let pick = Pick::Wheel(WheelPick::Mutator(0));
        let entry = toggle(&options, &defaults, pick, Tab::Wheel, String::new()).unwrap();
        assert_eq!(entry.prev.1, OptionValue::Wheel(options.wheel));
        assert_eq!(pool(options.wheel).next.1, OptionValue::Wheel(defaults.wheel));
    }
}
