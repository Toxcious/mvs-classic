//! A change to one field retains the other scopes, match rules and fighter settings.
use super::{Entry, OptionKey, OptionValue, Tab, text, words};
use mvs_mutators::Physics;

pub(super) fn reset(p: Physics, tab: Tab, scope: u8) -> Physics {
    match tab {
        Tab::Fighters => p.reset_scope(scope),
        Tab::Match => p.reset_match(),
        _ => p,
    }
}

/// The picker numbers teams from one. The match setup numbers teams from zero.
pub(super) fn entries(p: Physics, scope: u8, team: u8) -> Vec<Entry> {
    rows(p, Tab::Fighters, scope, team.wrapping_sub(1))
}

pub(super) fn match_entries(p: Physics) -> Vec<Entry> {
    rows(p, Tab::Match, 0, u8::MAX)
}

fn rows(source: Physics, tab: Tab, scope: u8, team: u8) -> Vec<Entry> {
    let p = source.scoped(scope, team);
    // Compare each override to what it inherits, rather than counting a global change once per fighter.
    let base = reset(source, tab, scope).scoped(scope, team);
    let mut list = Vec::new();
    let mut push = |section, label: &str, current, standard, prev, next, binary| {
        let request = |v| (OptionKey::Physics, OptionValue::Physics(source.with_scope(scope, team, v)));
        list.push(Entry {
            section: Some(section),
            tab,
            label: label.into(),
            current,
            standard,
            prev: request(prev),
            next: request(next),
            binary,
        });
    };
    macro_rules! step {
        ($group:expr, $name:expr, $field:ident, $min:expr, $max:expr, $step:expr, $format:expr) => {{
            let n = p.$field;
            push(
                $group,
                $name,
                $format(n),
                $format(base.$field),
                Physics { $field: n.saturating_sub($step).clamp($min, $max), ..p },
                Physics { $field: n.saturating_add($step).clamp($min, $max), ..p },
                false,
            );
        }};
    }
    macro_rules! percent {
        ($group:expr, $name:expr, $field:ident, $min:expr, $max:expr) => {
            step!($group, $name, $field, $min, $max, 25, words::percent)
        };
    }
    macro_rules! toggle {
        ($group:expr, $name:expr, $field:ident) => {
            push(
                $group,
                $name,
                if p.$field { text::ON } else { text::OFF }.into(),
                if base.$field { text::ON } else { text::OFF }.into(),
                Physics { $field: false, ..p },
                Physics { $field: true, ..p },
                true,
            )
        };
    }
    macro_rules! choice {
        ($group:expr, $name:expr, $field:ident, $names:expr) => {
            step!($group, $name, $field, 0, 2, 1, |n: u8| $names[usize::from(n)].to_owned())
        };
    }
    if tab == Tab::Match {
        let duration = |n: u8, first: &str| match n {
            0 => words::DEFAULT.to_owned(),
            1 => first.to_owned(),
            _ => words::seconds(n - 1),
        };
        step!(words::RESPAWNS, words::DELAY, respawn_delay, 0, 6, 1, |n| duration(n, words::INSTANT));
        step!(words::RESPAWNS, words::PROTECTION, respawn_protection, 0, 6, 1, |n| duration(n, text::OFF));
        toggle!(words::RESPAWNS, words::RANDOM_FIGHTER, random_fighter);
        toggle!(words::RESPAWNS, words::SUDDEN_DEATH, sudden_death);
        percent!(words::ARENA, words::BLAST_ZONE, blast_zone, 25, 200);
        toggle!(words::ARENA, words::SHRINKING_ARENA, shrinking_arena);
        toggle!(words::ARENA, words::RANDOM_GRAVITY, random_gravity);
        toggle!(words::ARENA, words::EXPLOSIVE_RINGOUTS, explosive_ringouts);
        return list;
    }

    use words::{COMBAT, FAST, MOVEMENT, NORMAL, SLOW};
    percent!(MOVEMENT, words::GRAVITY, gravity, 25, 200);
    percent!(MOVEMENT, words::SIZE, size, 50, 200);
    percent!(MOVEMENT, words::JUMP, jump, 50, 200);
    percent!(MOVEMENT, words::SPEED, speed, 50, 200);
    // Keep the original fighter's jump count distinct from an explicit number of additional air jumps.
    let jump_index = |v: Physics| match (v.unlimited_jumps, v.air_jumps) {
        (true, _) => 7,
        (_, 6) => 0,
        (_, n) => n + 1,
    };
    let air_count = |n: u8| if n == 6 { words::UNLIMITED.to_owned() } else { n.to_string() };
    let jump_label = |n: u8| if n == 0 { words::DEFAULT.to_owned() } else { air_count(n - 1) };
    let jumps = |n: u8| Physics { unlimited_jumps: n == 7, air_jumps: if n == 0 { 6 } else { n - 1 }, ..p };
    let at = jump_index(p);
    push(
        MOVEMENT,
        words::AIR_JUMPS,
        jump_label(at),
        jump_label(jump_index(base)),
        jumps(at.saturating_sub(1)),
        jumps((at + 1).min(7)),
        false,
    );
    step!(MOVEMENT, words::AIR_SPECIALS, air_specials, 0, 6, 1, air_count);
    percent!(MOVEMENT, words::FAST_FALL, fast_fall, 25, 200);
    choice!(MOVEMENT, words::WALL_FATIGUE, wall_fatigue, [NORMAL, text::OFF, FAST]);

    percent!(COMBAT, words::KNOCKBACK, knockback, 25, 300);
    percent!(COMBAT, words::DAMAGE, damage, 0, 300);
    percent!(COMBAT, words::PROJECTILE_SPEED, projectile_speed, 25, 300);
    step!(COMBAT, words::STARTING_DAMAGE, starting_damage, 0, 300, 25, |n: u16| n.to_string());
    percent!(COMBAT, words::ATTACK_SPEED, attack_speed, 25, 200);
    percent!(COMBAT, words::WEIGHT, weight, 25, 200);
    percent!(COMBAT, words::HITSTUN, hitstun, 25, 200);
    percent!(COMBAT, words::HITSTOP, hitstop, 25, 200);
    choice!(COMBAT, words::ATTACK_DECAY, attack_decay, [NORMAL, text::OFF, words::STRONG]);
    let cooldown = |v: Physics| {
        if v.instant_cooldowns { words::INSTANT.to_owned() } else { words::percent(v.cooldown_speed) }
    };
    push(
        COMBAT,
        words::COOLDOWN_SPEED,
        cooldown(p),
        cooldown(base),
        Physics {
            instant_cooldowns: false,
            cooldown_speed: if p.instant_cooldowns { 200 } else { p.cooldown_speed.saturating_sub(25).max(25) },
            ..p
        },
        Physics {
            instant_cooldowns: p.instant_cooldowns || p.cooldown_speed == 200,
            cooldown_speed: (p.cooldown_speed + 25).min(200),
            ..p
        },
        false,
    );
    toggle!(COMBAT, words::UNLIMITED_AMMO, unlimited_ammo);
    let heal = |n: u8| if n == 0 { text::OFF.to_owned() } else { n.to_string() };
    let amounts = [0, 10, 25, 50];
    let less = amounts.into_iter().rev().find(|&n| n < p.heal_on_ko).unwrap_or(0);
    let more = amounts.into_iter().find(|&n| n > p.heal_on_ko).unwrap_or(50);
    push(
        COMBAT,
        words::HEAL_ON_KO,
        heal(p.heal_on_ko),
        heal(base.heal_on_ko),
        Physics { heal_on_ko: less, ..p },
        Physics { heal_on_ko: more, ..p },
        false,
    );
    choice!(COMBAT, words::REGENERATION, regeneration, [text::OFF, SLOW, FAST]);
    toggle!(COMBAT, words::GROW_ON_KO, grow_on_ko);

    toggle!(text::SECTION_DEFENSE, words::UNLIMITED_DODGES, unlimited_dodges);
    choice!(text::SECTION_DEFENSE, words::RECHARGE_SPEED, recharge_speed, [NORMAL, FAST, SLOW]);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(row: &Entry, increase: bool) -> Physics {
        let OptionValue::Physics(p) = (if increase { row.next } else { row.prev }).1 else { unreachable!() };
        assert!(p.valid(), "{}", row.label);
        p
    }

    #[test]
    fn steps_stop_at_both_ends_and_change_one_field() {
        for (tab, scope) in [(Tab::Fighters, 0), (Tab::Fighters, 12), (Tab::Match, 0)] {
            let build = |p| rows(p, tab, scope, u8::MAX);
            for i in 0..build(Physics::default()).len() {
                let mut p = Physics::default();
                for increase in [true, false] {
                    let mut stopped = false;
                    for _ in 0..40 {
                        let before = build(p);
                        let next = edit(&before[i], increase);
                        if p == next {
                            stopped = true;
                            break;
                        }
                        for (j, (old, new)) in before.iter().zip(build(next)).enumerate() {
                            assert_eq!(i == j, old.current != new.current, "{}", old.label);
                        }
                        p = next;
                    }
                    assert!(stopped);
                }
            }
        }
    }

    #[test]
    fn reset_keeps_the_other_tab_and_inherits_the_team() {
        let defaults = Physics::default();
        let everyone = edit(&entries(defaults, 0, 0)[0], false);
        let team = edit(&entries(everyone, 1, 0)[0], false);
        let player = edit(&entries(team, 5, 1)[0], true);
        let game = edit(&match_entries(player)[0], true);
        let row = &entries(game, 5, 1)[0];
        assert_eq!(row.standard, words::percent(50));
        assert_eq!(row.current, words::percent(75));
        assert_eq!(reset(game, Tab::Match, 0), player);
        assert_eq!(reset(player, Tab::Fighters, 5), team);
        assert_eq!(edit(row, false), reset(game, Tab::Fighters, 5));
        assert_eq!(entries(team, 6, 2)[0].current, words::percent(75));
        assert_eq!(reset(everyone, Tab::Fighters, 0), defaults);
    }
}
