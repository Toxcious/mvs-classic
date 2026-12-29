//! Stage building controls and the projected, paused editor preview.
use super::{Action, Edit, SandboxMenu, World, sim, words};
use mvs_sim::sandbox::build::Kind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BuildInput {
    Choose(Kind),
    Switch(i32),
    Pointer([f32; 2]),
    Move([f32; 2]),
    Nudge([i32; 2]),
    Press,
    Release,
    Resize,
    Delete,
    Rotate,
    Cycle,
    Duplicate,
    Undo,
    Redo,
    Snap,
    Pan([f32; 2]),
    Zoom(f32),
}

#[derive(Default)]
pub struct BuildView {
    pub kind: Kind,
    pub picker: Option<Kind>,
    pub pending: bool,
    pub first: Option<[f32; 4]>,
    pub preview_kind: Kind,
    pub turns: u8,
    pub first_turns: u8,
    pub active: bool,
    pub cursor: [f32; 2],
    pub rect: Option<[f32; 4]>,
    pub dims: [f32; 2],
    pub count: usize,
    pub selected: bool,
    pub dragging: bool,
    pub turning: bool,
    pub invalid: bool,
    pub edge: Option<usize>,
    pub snap: bool,
    pub erase_progress: f32,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl BuildView {
    pub fn cycle(kind: Kind, delta: i32) -> Kind {
        let i = Kind::ALL.iter().position(|&k| k == kind).unwrap_or_default();
        let n = Kind::ALL.len() as i32;
        Kind::ALL[(i as i32 + delta % n).rem_euclid(n) as usize]
    }
}

impl SandboxMenu {
    pub(super) fn build_rows(&mut self, w: &World) {
        let n = sim::build::blocks(w).len();
        self.heading(words::object_count(n));
        self.buttons([(words::BUILD, Edit::App(Action::Build))], true);
        self.check(words::SNAP, self.build.snap, Edit::App(Action::Snap));
        if n > 0 || self.build.can_undo || self.build.can_redo {
            self.heading(words::paint::PAGES[4]);
            let undo = (words::paint::UNDO, Edit::App(Action::UndoBuild));
            let redo = (words::REDO_BUILD, Edit::App(Action::RedoBuild));
            match (self.build.can_undo, self.build.can_redo) {
                (true, true) => self.buttons([undo, redo], false),
                (true, false) => self.buttons([undo], false),
                (false, true) => self.buttons([redo], false),
                (false, false) => {}
            }
            if n > 0 {
                self.buttons([(words::CLEAR_BUILD, Edit::App(Action::ClearBuild))], false);
            }
        }
    }
}
