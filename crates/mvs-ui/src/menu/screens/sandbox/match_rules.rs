//! Offline Lab counterparts of the custom lobby's defense, camera and wheel choices.
//! Every edit applies to the live fork, including changes while the match is frozen.
use super::{
    Command, Control, Edit, Row, SandboxMenu, World,
    sim::{
        defense::{self, Defense},
        mutators::{self, WheelOptions},
    },
    words::{self, sections},
};
use crate::menu::{
    custom_text as text,
    widgets::custom_settings::{WheelPick, wheel_after},
};
use mvs_protocol::lobby_rules::{self as rules, DODGE_COUNT_CHOICES, WHEEL_SECONDS_CHOICES, WHEEL_WARN_CHOICES};

impl SandboxMenu {
    fn rule_pick<T: Copy + PartialEq, const N: usize>(
        &mut self,
        label: &str,
        current: T,
        choices: [T; N],
        names: [impl AsRef<str>; N],
        apply: impl Fn(T) -> Command,
    ) {
        let i = choices.iter().position(|&value| value == current).unwrap_or_default();
        let row = Row::Pick(label.into(), names[i].as_ref().into());
        self.cycle(row, i, names, |j| apply(choices[j]).into());
    }

    pub(super) fn defense_rows(&mut self, w: &World) {
        let d = defense::options(w);
        self.heading(text::SECTION_DEFENSE);
        self.check(text::PARRY, d.parry, Command::Defense(Defense { parry: !d.parry, ..d }));
        self.rule_pick(text::DODGE_METER, d.on, [false, true], [text::DODGE_BETA, text::DODGE_CUSTOM], |on| {
            Command::Defense(Defense { on, ..d })
        });
        if !d.on {
            return;
        }
        let counts = DODGE_COUNT_CHOICES.map(|n| text::dodge_count(n, rules::BETA_DODGES));
        self.rule_pick(text::DODGES, d.count, DODGE_COUNT_CHOICES, counts, |count| {
            Command::Defense(Defense { count, ..d })
        });
        self.rule_pick(text::DODGE_RECHARGE, d.recharge, [0, 1, 2, 3, 4], text::DODGE_RATES, |recharge| {
            Command::Defense(Defense { recharge, ..d })
        });
        self.check(text::DODGE_ON_HITS, d.on_hits, Command::Defense(Defense { on_hits: !d.on_hits, ..d }));
        self.rule_pick(
            text::DODGE_INVULNERABILITY,
            d.steady,
            [false, true],
            [text::DODGE_FADES, text::DODGE_STEADY],
            |steady| Command::Defense(Defense { steady, ..d }),
        );
    }

    pub(super) fn ko_zoom_row(&mut self, w: &World) {
        let d = defense::options(w);
        self.check(text::KO_ZOOM, d.ko_zoom, Command::Defense(Defense { ko_zoom: !d.ko_zoom, ..d }));
    }

    pub(super) fn mutator_rows(&mut self, w: &World) {
        self.heading(text::MUTATOR);
        let keys = mutators::keys().collect::<Vec<_>>();
        let names = keys.iter().map(|key| text::wheel_name(key)).collect::<Vec<_>>();
        let i = self.pick(words::MUTATOR, &names, |d| &mut d.mutator);
        if let Some(&key) = keys.get(i) {
            let active = mutators::pinned(w, key);
            self.check(words::PIN, active, Command::Mutator(key.into(), !active));
            self.buttons(
                [
                    (words::APPLY, Command::Spin(key.into()).into()),
                    (words::CLEAR_ALL, Command::Mutator("all".into(), false).into()),
                ],
                false,
            );
        }
        // The Lab's original random selector is a rule of its own, outside the wheel pool.
        let random = mutators::SILLY;
        let active = mutators::pinned(w, random);
        self.check(text::MUTATORS[1], active, Command::Mutator(random.into(), !active));

        self.heading(sections::WHEEL);
        self.buttons(
            [
                (words::SPIN, Command::Spin("random".into()).into()),
                (words::STOP_WHEEL, Command::Spin("off".into()).into()),
            ],
            false,
        );
        let o = mutators::options(w);
        self.check(sections::AUTO_SPIN, o.on, Command::Wheel(WheelOptions { on: !o.on, ..o }));
        self.rule_pick(
            text::WHEEL_TIME,
            o.seconds,
            WHEEL_SECONDS_CHOICES,
            WHEEL_SECONDS_CHOICES.map(text::seconds),
            |seconds| Command::Wheel(WheelOptions { seconds, ..o }),
        );
        self.rule_pick(
            text::WHEEL_WARNING,
            o.warn,
            WHEEL_WARN_CHOICES,
            WHEEL_WARN_CHOICES.map(text::seconds),
            |warn| Command::Wheel(WheelOptions { warn, ..o }),
        );
        self.rule_pick(text::WHEEL_EVENTS, o.chaos, [0, 1, 2, 3], text::WHEEL_RATES, |chaos| {
            Command::Wheel(WheelOptions { chaos, ..o })
        });
        self.check(text::WHEEL_TWO, o.two, Command::Wheel(WheelOptions { two: !o.two, ..o }));
        self.wheel_pool(o);
    }

    fn wheel_pool(&mut self, o: WheelOptions) {
        // Use the lobby's pool checks and quick picks. A last checked entry cannot be removed.
        let pool = rules::WheelOptions { off: o.off, ..Default::default() };
        let change = |pick| wheel_after(pool, pick).map(|p| Command::Wheel(WheelOptions { off: p.off, ..o }));
        self.heading(text::WHEEL_POOL);
        let quick = [
            (text::POOL_ALL, WheelPick::All),
            (text::POOL_MILD, WheelPick::Mild),
            (text::POOL_NO_CHAOS, WheelPick::NoChaos),
        ];
        self.buttons(quick.map(|(label, pick)| (label, change(pick).expect("a nonempty pool").into())), false);
        let count = (0..mvs_mutators::ALL.len()).filter(|&i| pool.has(i)).count();
        self.check(sections::show_pool(count), self.draft.show_pool, Edit::Toggle(|d| &mut d.show_pool));
        if !self.draft.show_pool {
            return;
        }
        for (i, entry) in mvs_mutators::ALL.iter().enumerate() {
            let name = sections::pool_entry(text::wheel_name(entry.key), text::tier_name(entry.tier));
            if let Some(cmd) = change(WheelPick::Mutator(i)) {
                self.check(name, pool.has(i), cmd);
            } else {
                self.row(Row::Toggle(name, true, None), Control::Passive);
            }
        }
    }
}
