//! Actor and object selection, placement and cleanup.
use super::{
    Action, Command, Edit, Row, SandboxMenu, Target, World,
    controls::{Control, Scale},
    sim::{self, Behavior, Facing, Formation, Side, Spawn, SpawnKind},
    words::{self, sections},
};

pub(super) const BEHAVIORS: [Behavior; 9] = [
    Behavior::Fight,
    Behavior::Recover,
    Behavior::Idle,
    Behavior::AttackPlayer,
    Behavior::Copy,
    Behavior::Expert,
    Behavior::Recorded,
    Behavior::Jump,
    Behavior::Dodge,
];
const SIDES: [Side; 7] =
    [Side::Enemy, Side::Ally, Side::FreeForAll, Side::Team(0), Side::Team(1), Side::Team(2), Side::Team(3)];

impl SandboxMenu {
    pub(super) fn spawn_rows(&mut self, w: &World, roster: &[(String, String)]) {
        let kind = self.tabs(&words::SPAWN_TABS);
        let bot = kind == 0;
        let (kind_key, name) = if bot {
            self.draft.bot = self.draft.bot.min(roster.len() + 1);
            let (key, name) = match roster.get(self.draft.bot) {
                Some((k, n)) => (k.clone(), n.clone()),
                None if self.draft.bot == roster.len() => ("copy".into(), words::COPY.into()),
                None => ("random".into(), words::RANDOM.into()),
            };
            let hero = Row::Hero {
                name: name.clone(),
                fighter: key.clone(),
                enemy: self.draft.side == 0,
                tag: words::SIDE_TAG[self.draft.side].into(),
            };
            self.cycle(
                hero,
                self.draft.bot,
                roster.iter().map(|(_, name)| name.as_str()).chain([words::COPY, words::RANDOM]),
                |i| Edit::Select(|d| &mut d.bot, i),
            );
            (SpawnKind::Bot(key), name)
        } else {
            let (name, spawn) = if kind == 1 {
                let name = words::ITEMS[self.draft.item];
                (name, SpawnKind::Item(name.into()))
            } else {
                let name = words::PROJECTILES[self.draft.shot];
                (name, SpawnKind::Projectile(name.into()))
            };
            let icon = super::paint::spawn_icon(&spawn);
            self.row(Row::Feature(words::SPAWN.into(), name.into(), icon.into()), Control::Passive);
            if kind == 1 {
                self.pick(words::ITEM, &words::ITEMS, |d| &mut d.item);
            } else {
                self.pick(words::PROJECTILE, &words::PROJECTILES, |d| &mut d.shot);
            }
            (spawn, name.into())
        };
        self.heading(words::PLACEMENT);
        let auto = self.pick(words::MODE, &words::SPAWN_MODES, |d| &mut d.mode) == 1;
        let running = sim::stream::saved_stream(w);
        let copy = matches!(&kind_key, SpawnKind::Bot(key) if key == "copy");
        if bot {
            if copy {
                self.target_pick(w, roster, words::TARGET);
            }
            self.pick(words::TEAM, &words::SIDES, |d| &mut d.side);
            self.pick(words::BEHAVIOR, &words::BEHAVIORS, |d| &mut d.behavior);
        } else {
            self.target_pick(w, roster, words::OWNER);
        }
        let d = &self.draft;
        self.spawn = Spawn {
            kind: kind_key,
            count: 1,
            side: SIDES[d.side],
            formation: Formation::Stack,
            behavior: BEHAVIORS[d.behavior],
            position: None,
            spacing: 0.,
            damage: if bot { d.damage } else { 0. },
            size: if bot { d.size } else { 1. },
            endless: bot && d.endless,
            replacements: if bot { d.replacements as usize } else { 0 },
            facing: [Facing::Toward, Facing::Away, Facing::Left, Facing::Right][d.facing],
            owner: if bot && !copy { Target::Me } else { self.target },
        };
        self.placement_name = name;
        self.placement_fighter = match &self.spawn.kind {
            SpawnKind::Bot(key) => key.clone(),
            _ => String::new(),
        };
        self.placement_limit = match kind {
            0 => {
                let batch = Spawn { count: sim::BATCH_LIMIT, ..self.spawn.clone() };
                sim::crowd::preview(w, &batch).len()
            }
            1 => sim::shots::ITEM_LIMIT.saturating_sub(w.actors.items.len()),
            _ => sim::shots::SHOT_LIMIT.saturating_sub(w.actors.projectiles.len()).min(sim::BATCH_LIMIT),
        };
        let mut place = if auto {
            self.local(words::PERIOD, Scale::Interval, |d| &mut d.period);
            self.local(words::QUOTA, Scale::Integer(0., 9999.), |d| &mut d.quota);
            self.text(words::AUTO_HELP);
            let ticks = (self.draft.period * 60.).round().clamp(1., 3600.) as u32;
            let cmd = Command::Stream(self.spawn.clone(), ticks, self.draft.quota as usize);
            let button = if running.is_some() { words::CHANGE_POINT } else { words::AUTO_POINT };
            (button, Edit::Place(Some(cmd), words::START_AUTO))
        } else {
            let cmd = Command::Spawn(self.spawn.clone());
            (words::PLACE[kind], Edit::Place(Some(cmd), words::ADD))
        };

        if let Some(Command::Stream(s, period, quota)) = &running {
            self.heading(sections::AUTO);
            let fighter = match &s.kind {
                SpawnKind::Bot(key) => roster.iter().find(|(k, _)| k == key).map(|(_, n)| n.as_str()),
                _ => None,
            };
            self.row(Row::Summary(words::stream(s, fighter, *period, *quota)), Control::Passive);
            self.buttons([(words::STOP_AUTO, Command::Stream(s.clone(), 0, 0).into())], false);
        }

        if bot {
            self.heading(words::SETUP);
            self.local(words::START_DAMAGE, Scale::Integer(0., 9999.), |d| &mut d.damage);
            self.local(words::SIZE, Scale::Times(0.1, 10.), |d| &mut d.size);
            self.pick(words::FACING, &words::DIRECTIONS, |d| &mut d.facing);

            self.heading(sections::RESPAWNS);
            self.check(words::ENDLESS, self.draft.endless, Edit::Toggle(|d| &mut d.endless));
            if !self.draft.endless {
                self.local(words::REPLACEMENTS, Scale::Integer(0., 9999.), |d| &mut d.replacements);
            }
        }

        if bot
            && self.placement_limit == 0
            && self.spawn.behavior == Behavior::Expert
            && self.extras + w.players.len() < sim::MAX_TARGETS
        {
            place.1 = Edit::App(Action::SpawnBlocked(Some(words::EXPERT_FULL)));
        }
        self.buttons([place], true);
        self.heading(sections::CLEANUP);
        if bot && self.extras > 0 {
            self.target_pick(w, roster, words::TARGET);
            let pick = (words::PICK, Edit::Place(None, words::PICK));
            if let Some((label, remove)) = self.remove_bot(w) {
                self.buttons([pick, (&label, remove)], false);
            } else {
                self.buttons([pick], false);
            }
        }
        self.buttons(
            [
                (words::CLEAR_KIND[kind], Command::Clear { bots: bot, items: kind == 1, shots: kind == 2 }.into()),
                (words::CLEAR_EXTRAS, Command::Clear { bots: true, items: true, shots: true }.into()),
            ],
            false,
        );
    }
}
