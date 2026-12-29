//! Row actions and navigation shared by keyboard, mouse and controller.
use super::{
    Action, Command, Draft, Input, Row, SandboxMenu, Target, Train,
    paint::{self, Hit},
    sim, words,
};

pub(super) type Selection = fn(&mut Draft) -> &mut usize;
#[derive(Clone)]
pub(super) enum Edit {
    App(Action),
    Select(Selection, usize),
    Toggle(fn(&mut Draft) -> &mut bool),
    Target(Target),
    Page(usize, usize),
    Place(Option<Command>, &'static str),
    IncludeTracks,
    SettingsOnly,
    Rename,
    SaveDrill,
    CreatePreset,
    CancelPreset,
    CancelExit,
}

impl From<Command> for Edit {
    fn from(cmd: Command) -> Self {
        Self::App(Action::Sim(cmd))
    }
}
impl From<Train> for Edit {
    fn from(train: Train) -> Self {
        Self::App(Action::Train(train))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Number {
    Local(fn(&mut Draft) -> &mut f32),
    Set(fn(f32) -> sim::Setting),
    Damage,
    Shots,
    WorldGravity(sim::Environment),
    WorldShots(sim::Environment),
    Ability(usize, bool),
    Speed,
    Delay,
    Dodge,
}
#[derive(Clone, Copy)]
pub(super) enum Scale {
    Times(f32, f32),
    Integer(f32, f32),
    Degrees,
    Seconds,
    Frames,
    Interval,
}

impl Scale {
    fn range(self) -> (f32, f32, f32, &'static str) {
        match self {
            Self::Times(lo, hi) => (lo, hi, 0.1, "×"),
            Self::Integer(lo, hi) => (lo, hi, 1., ""),
            Self::Degrees => (0., 360., 5., "°"),
            Self::Seconds => (0., 3600., 0.5, words::SECONDS),
            Self::Frames => (0., 600., 1., words::FRAMES),
            Self::Interval => (1. / 60., 60., 0.05, words::SECONDS),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Grid {
    Featured,
    /// Index of the first command and readback for this section.
    Effects(usize),
}

#[derive(Clone)]
pub(super) enum Control {
    Passive,
    Tabs(usize),
    Grid(usize, Grid),
    Buttons(Vec<Edit>),
    Choice { selected: usize, options: Vec<(String, Edit)> },
    Number(f32, Scale, Number),
}

/// Moving through a context list never changes the underlying row until confirmation.
#[derive(Clone, Copy, Default)]
pub(super) struct Dropdown {
    pub cursor: usize,
    pub scroll: f64,
    pub free_scroll: bool,
}

fn adjacent(i: usize, count: usize, delta: i32) -> usize {
    if count == 0 {
        return 0;
    }
    (i as i64 + delta as i64).rem_euclid(count as i64) as usize
}

impl SandboxMenu {
    pub(super) fn row(&mut self, row: Row, control: Control) {
        self.rows.push(row);
        self.controls.push(control);
    }
    pub(super) fn heading(&mut self, label: impl Into<String>) {
        self.row(Row::Heading(label.into()), Control::Passive);
    }
    pub(super) fn text(&mut self, label: impl Into<String>) {
        self.row(Row::Text(label.into()), Control::Passive);
    }
    pub(super) fn tabs(&mut self, names: &[&str]) -> usize {
        let selected = self.tabs[self.page].min(names.len() - 1);
        self.tabs[self.page] = selected;
        self.row(Row::Tabs(names.iter().map(|s| (*s).into()).collect(), selected), Control::Tabs(names.len()));
        selected
    }
    pub(super) fn check(&mut self, label: impl Into<String>, current: bool, action: impl Into<Edit>) {
        self.row(Row::Toggle(label.into(), current, None), Control::Buttons(vec![action.into()]));
    }
    pub(super) fn buttons<const N: usize>(&mut self, buttons: [(&str, Edit); N], primary: bool) {
        let (labels, actions) = buttons.into_iter().map(|(name, edit)| (name.to_string(), edit)).unzip();
        self.row(Row::Buttons(labels, primary), Control::Buttons(actions));
    }
    pub(super) fn cycle(
        &mut self,
        row: Row,
        selected: usize,
        names: impl IntoIterator<Item = impl AsRef<str>>,
        change: impl Fn(usize) -> Edit,
    ) {
        let options: Vec<_> =
            names.into_iter().enumerate().map(|(i, name)| (name.as_ref().to_owned(), change(i))).collect();
        let control = if options.is_empty() {
            Control::Passive
        } else {
            Control::Choice { selected: selected.min(options.len() - 1), options }
        };
        self.row(row, control);
    }
    pub(super) fn pick<S: AsRef<str>>(&mut self, label: &str, names: &[S], field: Selection) -> usize {
        let i = field(&mut self.draft);
        *i = (*i).min(names.len().saturating_sub(1));
        let i = *i;
        let name = names.get(i).map_or(words::NONE, AsRef::as_ref);
        self.cycle(Row::Pick(label.into(), name.into()), i, names, |j| Edit::Select(field, j));
        i
    }
    pub(super) fn number(&mut self, label: &str, value: f32, scale: Scale, edit: Number) {
        let (lo, hi, _, unit) = scale.range();
        let value = value.clamp(lo, hi);
        let text = if self.rows.len() == self.focus
            && !self.typing_name
            && let Some(s) = &self.typing
        {
            format!("{s}_ {unit}")
        } else if matches!(scale, Scale::Frames) {
            words::delay(value as u32)
        } else {
            format!("{}{unit}", (value * 1000.).round() / 1000.)
        };
        self.row(Row::Step(label.into(), text), Control::Number(value, scale, edit));
    }
    pub(super) fn local(&mut self, label: &str, scale: Scale, field: fn(&mut Draft) -> &mut f32) {
        let value = field(&mut self.draft);
        let (lo, hi, _, _) = scale.range();
        *value = value.clamp(lo, hi);
        let current = *value;
        self.number(label, current, scale, Number::Local(field));
    }

    fn set_number(&mut self, edit: Number, v: f32) -> Option<Action> {
        let target = self.target;
        let cmd = match edit {
            Number::Local(field) => {
                *field(&mut self.draft) = v;
                return None;
            }
            Number::Set(setting) => Command::Set(target, setting(v)),
            Number::Damage => Command::Damage(target, v),
            Number::Shots => Command::Set(target, sim::Setting::Shots(v as usize)),
            Number::WorldGravity(mut env) => {
                env.gravity = v;
                Command::World(env)
            }
            Number::WorldShots(mut env) => {
                env.shot_speed = v;
                Command::World(env)
            }
            Number::Ability(slot, lock) => Command::Ability { target, slot, scale: v, seconds: None, lock },
            Number::Speed => return Some(Action::Speed(v)),
            Number::Dodge => return Some(Action::Train(Train::Dodge(target, v as u32))),
            Number::Delay => return Some(Action::Train(Train::Delay(v as u32))),
        };
        Some(Action::Sim(cmd))
    }

    pub(super) fn change(&mut self, edit: Edit) -> Option<Action> {
        match edit {
            Edit::App(a) => return Some(a),
            Edit::Select(field, value) => *field(&mut self.draft) = value,
            Edit::Toggle(field) => {
                let b = field(&mut self.draft);
                *b = !*b;
            }
            Edit::Target(t) => {
                self.target = t;
                self.draft.ability = 0;
            }
            Edit::Page(p, t) => self.set_page(p, t),
            Edit::Place(cmd, label) => {
                self.pending.clear();
                self.notice.clear();
                if matches!(cmd, Some(Command::Spawn(_) | Command::Stream(..))) && self.placement_limit == 0 {
                    return Some(Action::SpawnBlocked(Some(words::NO_SLOTS)));
                }
                self.placing = true;
                self.placement_action = label;
                if !matches!(cmd, Some(Command::Spawn(_) | Command::Stream(..))) {
                    self.placement_name = label.into();
                    self.placement_fighter.clear();
                }
                self.placing_command = cmd;
            }
            Edit::SaveDrill => {
                self.include_tracks = true;
                self.begin_save();
            }
            Edit::CreatePreset => self.begin_save(),
            Edit::CancelPreset => self.set_page(6, 0),
            Edit::Rename => {
                self.typing_name = true;
                self.typing = Some(self.name.clone());
                self.notice = words::TYPE_NAME.into();
            }
            Edit::IncludeTracks => self.include_tracks = !self.include_tracks,
            Edit::SettingsOnly => self.settings_only = !self.settings_only,
            Edit::CancelExit => self.leave_prompt = false,
        }
        None
    }

    fn switch(&mut self, delta: i32) {
        let page = adjacent(self.page, self.tabs.len(), delta);
        self.set_page(page, self.tabs[page]);
    }

    fn focus_row(&mut self, i: usize) {
        self.rail = false;
        self.reset_focus = false;
        self.free_scroll = false;
        if self.focus != i {
            self.focus = i;
            self.index = match self.rows.get(i) {
                Some(Row::Tabs(_, n) | Row::Grid(_, n)) => *n,
                Some(Row::Buttons(labels, true)) => labels.len().saturating_sub(1),
                _ => 0,
            };
        }
    }

    fn move_focus(&mut self, delta: i32) {
        if self.reset_focus {
            let mut rows = self.controls.iter().enumerate().filter(|(_, r)| !matches!(r, Control::Passive));
            let idx = if delta < 0 { rows.next_back() } else { rows.next() }.map(|(i, _)| i);
            if let Some(i) = idx {
                self.focus_row(i);
            }
            self.fix_focus();
            return;
        }
        // Exit the grid only from its first or last line.
        let columns = paint::columns(self);
        if let Some(Control::Grid(len, grid)) = self.controls.get(self.focus)
            && let Some(line) = (self.index / columns).checked_add_signed(delta as isize)
            && line * columns < *len
        {
            self.index = (line * columns + self.index % columns).min(len - 1);
            if matches!(grid, Grid::Featured) {
                self.select_preset_tile();
            }
            return;
        }
        let len = self.controls.len();
        for n in 1..=len {
            let i = adjacent(self.focus, len, delta * n as i32);
            if !matches!(self.controls[i], Control::Passive) {
                if !self.leave_prompt && ((delta > 0 && i <= self.focus) || (delta < 0 && i >= self.focus)) {
                    self.reset_focus = true;
                    return;
                }
                let column = self.index % 2;
                self.focus_row(i);
                // Across headings, enter the nearest line and keep the same column if it exists.
                if let Control::Grid(count, Grid::Effects(_)) = self.controls[i] {
                    let last = count - 1;
                    let line = if delta < 0 { last / 2 } else { 0 };
                    self.index = (line * 2 + column).min(last);
                }
                break;
            }
        }
        self.fix_focus();
    }

    pub(super) fn fix_focus(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.focus = self.focus.min(self.rows.len() - 1);
        if matches!(self.controls[self.focus], Control::Passive)
            && let Some(i) = self
                .controls
                .iter()
                .enumerate()
                .cycle()
                .skip(self.focus)
                .take(self.controls.len())
                .find_map(|(i, c)| (!matches!(c, Control::Passive)).then_some(i))
        {
            self.focus_row(i);
        }
        self.index = match &self.rows[self.focus] {
            Row::Tabs(_, i) => *i,
            Row::Grid(items, _) => self.index.min(items.len().saturating_sub(1)),
            Row::Buttons(names, _) => self.index.min(names.len().saturating_sub(1)),
            _ => 0,
        };
        if self.dropdown.is_some() && !matches!(self.controls.get(self.focus), Some(Control::Choice { .. })) {
            self.dropdown = None;
            self.drag_offset = None;
        }
        paint::ensure_visible(self);
    }

    fn activate(&mut self, delta: i32, clicked: Option<i32>) -> Option<Action> {
        match self.controls.get(self.focus)?.clone() {
            Control::Passive => None,
            Control::Tabs(len) | Control::Grid(len, _) => {
                let n = if let Some(i) = clicked {
                    i.max(0) as usize
                } else if delta == 0 && matches!(self.controls[self.focus], Control::Grid(..)) {
                    self.index
                } else {
                    adjacent(self.index, len, if delta == 0 { 1 } else { delta })
                };
                self.index = n.min(len.saturating_sub(1));
                match self.controls[self.focus] {
                    Control::Grid(_, Grid::Featured) => {
                        self.select_preset_tile();
                        // Confirm a tile without walking through every row below it.
                        if delta == 0 && clicked.is_none() && self.focus + 1 < self.controls.len() {
                            self.focus_row(self.focus + 1);
                        }
                    }
                    Control::Grid(_, Grid::Effects(_)) if delta == 0 => {
                        let tile = self.effect_tile(self.focus, self.index)?;
                        return tile.status.available.then(|| Action::Sim(tile.toggle.clone()));
                    }
                    Control::Tabs(_) => {
                        self.tabs[self.page] = self.index;
                        self.scroll = 0.;
                    }
                    _ => {}
                }
                None
            }
            Control::Buttons(actions) => {
                if delta != 0 && actions.len() > 1 {
                    self.index = adjacent(self.index, actions.len(), delta);
                    return None;
                }
                if let Some(i) = clicked {
                    self.index = i.max(0) as usize;
                }
                // Holding a direction repeats. Keep a switch in the chosen state on repeats.
                if delta != 0 && !matches!(self.rows[self.focus], Row::Toggle(_, on, _) if on != (delta>0)) {
                    return None;
                }
                self.change(actions.get(self.index)?.clone())
            }
            Control::Choice { selected, options } => {
                let direction = clicked.unwrap_or(delta);
                if direction == 0 {
                    self.dropdown = Some(Dropdown { cursor: selected, ..Default::default() });
                    paint::ensure_visible(self);
                    return None;
                }
                let index = adjacent(selected, options.len(), direction);
                self.change(options.get(index)?.1.clone())
            }
            Control::Number(value, scale, edit) => {
                let (lo, hi, step, _) = scale.range();
                if clicked == Some(0) {
                    self.typing_name = false;
                    self.typing = Some(String::new());
                    self.notice = words::type_number(lo, hi);
                    return None;
                }
                let direction = clicked.unwrap_or(delta);
                let d = if direction < 0 { -1. } else { 1. };
                let step = if hi >= 100. && value > 10. && step < 1. { 1. } else { step };
                let next = (((value + d * step) * 1000.).round() / 1000.).clamp(lo, hi);
                self.set_number(edit, next)
            }
        }
    }

    fn edit_text(&mut self, input: Input) -> Option<Action> {
        let text = self.typing.as_mut()?;
        match input {
            Input::Back | Input::Toggle => {
                self.typing = None;
                self.notice.clear();
            }
            Input::Accept => {
                let text = self.typing.take()?;
                self.notice.clear();
                if self.typing_name {
                    self.name = text.trim().to_owned();
                } else if let Control::Number(_, scale, edit) = *self.controls.get(self.focus)? {
                    let (lo, hi, step, _) = scale.range();
                    if let Ok(v) = text.parse::<f32>()
                        && v.is_finite()
                        && (lo..=hi).contains(&v)
                    {
                        return self.set_number(edit, if step >= 1. { v.round() } else { v });
                    }
                    self.notice = words::range(lo, hi);
                }
            }
            Input::Delete => {
                text.pop();
            }
            Input::Text(c) => {
                if self.typing_name {
                    if !c.is_control() && text.chars().count() < 32 {
                        text.push(c);
                    }
                } else if text.len() < 12 && (c.is_ascii_digit() || c == '-' || c == '.') {
                    text.push(c);
                }
            }
            _ => {}
        }
        None
    }

    fn point(&mut self, xy: [f32; 2]) {
        for (i, p) in xy.iter().enumerate() {
            if p.is_finite() {
                self.placement[i] = (p / self.size[i].max(1.)).clamp(0., 1.);
            }
        }
    }

    fn place_input(&mut self, input: Input) -> Option<Action> {
        match input {
            Input::Back | Input::Toggle => {
                self.placing = false;
                if let Some(Command::Spawn(request)) = self.placing_command.take()
                    && !self.pending.is_empty()
                {
                    return Some(Action::FinishPlacement(std::mem::take(&mut self.pending), request));
                }
            }
            Input::Delete => {
                self.pending.pop();
            }
            Input::Accept | Input::Click(_) => {
                if let Input::Click(p) = input {
                    self.point(p);
                }
                if matches!(self.placing_command, Some(Command::Spawn(_))) {
                    if self.pending.len() >= self.placement_limit {
                        return Some(Action::SpawnBlocked(None));
                    }
                    self.pending.push(self.placement);
                    return None;
                }
                self.placing = false;
                return Some(if let Some(cmd) = self.placing_command.take() {
                    Action::Place(cmd, self.placement)
                } else {
                    Action::Pick(self.placement)
                });
            }
            Input::Pointer(p) => self.point(p),
            Input::Left => self.placement[0] = (self.placement[0] - 0.02).max(0.),
            Input::Right => self.placement[0] = (self.placement[0] + 0.02).min(1.),
            Input::Down => self.placement[1] = (self.placement[1] + 0.03).min(1.),
            Input::Up => self.placement[1] = (self.placement[1] - 0.03).max(0.),
            _ => {}
        }
        None
    }

    pub(super) fn close_lists(&mut self) {
        self.dropdown = None;
        self.free_scroll = false;
        self.reset_focus = false;
        self.drag_offset = None;
    }

    fn dropdown_input(&mut self, input: Input) -> Option<Action> {
        let mut dd = self.dropdown?;
        let Control::Choice { selected, options } = self.controls.get(self.focus)? else {
            self.close_lists();
            return None;
        };
        let mut commit = false;
        match input {
            Input::Back | Input::Toggle => {
                self.close_lists();
                return None;
            }
            Input::Up | Input::Down | Input::Left | Input::Right | Input::Previous | Input::Next | Input::Accept => {
                if dd.free_scroll {
                    self.resume_dropdown(matches!(input, Input::Up | Input::Previous | Input::Left));
                    return None;
                }
                let delta = match input {
                    Input::Up | Input::Left => -1,
                    Input::Down | Input::Right => 1,
                    Input::Previous => -6,
                    Input::Next => 6,
                    _ => {
                        commit = true;
                        0
                    }
                };
                dd.cursor = adjacent(dd.cursor, options.len(), delta);
            }
            Input::Click(p) | Input::Pointer(p) => {
                let click = matches!(input, Input::Click(_));
                match paint::hit(self, self.size, p) {
                    Some(Hit::Scrollbar) if click => {
                        self.drag_bar(p, true);
                        return None;
                    }
                    Some(Hit::Choice(i)) => {
                        dd.cursor = i;
                        dd.free_scroll = false;
                        commit = click;
                    }
                    _ if click => {
                        self.close_lists();
                        return None;
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
        if commit {
            let next = if dd.cursor == *selected { None } else { options.get(dd.cursor).map(|(_, edit)| edit.clone()) };
            self.close_lists();
            return next.and_then(|edit| self.change(edit));
        }
        self.dropdown = Some(dd);
        if !matches!(input, Input::Pointer(_)) {
            paint::ensure_visible(self);
        }
        None
    }

    pub fn input(&mut self, input: Input) -> Option<Action> {
        if let Input::Pad(pad) = input {
            self.pad = pad;
            return None;
        }
        if input == Input::Reset {
            return Some(Action::Reset);
        }
        if self.loading {
            return (input == Input::Back).then_some(Action::Exit);
        }
        if self.placing {
            return self.place_input(input);
        }
        if self.typing.is_some() {
            return self.edit_text(input);
        }
        // Wheel and right stick move the viewport only. A thumb owns the pointer through release,
        // even while crossing a button or the dismiss target of a dropdown.
        match input {
            Input::Release => {
                self.drag_offset = None;
                return None;
            }
            Input::Pointer(p) if self.drag_offset.is_some() => {
                self.drag_bar(p, false);
                return None;
            }
            Input::Scroll(distance) if self.open => {
                self.scroll_list(distance);
                return None;
            }
            Input::Pointer(_) => {}
            _ => self.drag_offset = None,
        }
        if self.dropdown.is_some() {
            return self.dropdown_input(input);
        }
        if !self.open {
            match input {
                Input::Freeze => return Some(Action::Freeze),
                Input::Spawn => return Some(Action::Sim(Command::Spawn(self.spawn.clone()))),
                Input::Refill => {
                    return Some(Action::Sim(Command::Refill { target: self.target, slot: None, empty: false }));
                }
                _ => {}
            }
        }
        if input == Input::Toggle {
            self.reset_focus = false;
            self.leave_prompt = false;
            self.open = !self.open;
            return None;
        }
        if !self.open {
            return None;
        }
        if self.free_scroll && matches!(input, Input::Up | Input::Down | Input::Left | Input::Right | Input::Accept) {
            // A hidden row can never be edited by a blind press after free scrolling.
            if let Some((i, tile)) = self.visible_row(input == Input::Up) {
                self.focus_row(i);
                if let Some(tile) = tile {
                    self.index = tile;
                }
            } else {
                self.free_scroll = false;
            }
            self.fix_focus();
            return None;
        }
        if self.reset_focus && matches!(input, Input::Left | Input::Right | Input::Accept) {
            if input == Input::Accept {
                return Some(Action::Reset);
            }
            self.reset_focus = false;
            self.fix_focus();
            return None;
        }
        match input {
            Input::Back if self.leave_prompt => self.leave_prompt = false,
            Input::Back if self.saving_preset => self.set_page(6, 0),
            Input::Back => {
                self.reset_focus = false;
                self.open = false;
            }
            Input::Previous => self.switch(-1),
            Input::Next => self.switch(1),
            Input::Subtab(delta) => {
                if let Some((row, Control::Tabs(count))) =
                    self.controls.iter().enumerate().find(|(_, control)| matches!(control, Control::Tabs(_)))
                {
                    let tab = adjacent(self.tabs[self.page], *count, delta);
                    self.set_page(self.page, tab);
                    self.focus = row;
                    self.index = tab;
                }
            }
            Input::Up => self.move_focus(-1),
            Input::Down => self.move_focus(1),
            Input::Left => return self.activate(-1, None),
            Input::Right => return self.activate(1, None),
            Input::Accept => return self.activate(0, None),
            Input::Pointer(p) | Input::Click(p) => {
                let click = matches!(input, Input::Click(_));
                self.reset_focus = false;
                match paint::hit(self, self.size, p)? {
                    Hit::Back if click && !self.leave_prompt => return Some(Action::Reset),
                    Hit::Back if !self.leave_prompt => self.reset_focus = true,
                    Hit::Scrollbar if click => self.drag_bar(p, true),
                    Hit::Page(i) if click && i < self.tabs.len() => self.set_page(i, self.tabs[i]),
                    Hit::Row(i, sub) if !matches!(self.controls.get(i), None | Some(Control::Passive)) => {
                        self.focus_row(i);
                        if matches!(self.controls[i], Control::Buttons(_) | Control::Grid(..)) {
                            self.index = sub.max(0) as usize;
                        }
                        if click {
                            return self.activate(0, Some(sub));
                        }
                    }
                    _ => {}
                }
            }
            Input::Text(c)
                if !self.reset_focus
                    && !self.free_scroll
                    && (c.is_ascii_digit() || c == '-' || c == '.')
                    && matches!(self.controls.get(self.focus), Some(Control::Number(..))) =>
            {
                self.typing_name = false;
                self.typing = Some(c.to_string());
                if let Some(Control::Number(_, scale, _)) = self.controls.get(self.focus) {
                    let (lo, hi, _, _) = scale.range();
                    self.notice = words::type_number(lo, hi);
                }
            }
            _ => {}
        }
        None
    }
}
