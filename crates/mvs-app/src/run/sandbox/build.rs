//! Offline Lab construction. Paired objects commit together. Only a release or
//! a discrete edit may change collision, and history stores accepted layouts only.
mod geometry;
use super::{Action, Command, Input, MatchLoop, Session, Shell, Update};
use mvs_sim::{
    World,
    sandbox::build::{self, Block, Kind, blocks},
};
use mvs_ui::{
    canvas::project,
    menu::screens::sandbox::{BuildInput as Key, BuildView},
};
use mvs_view::free_cam::FreeCam;

#[derive(Default)]
pub(super) struct Editor {
    cursor: [f32; 2],
    index: Option<usize>,
    edge: Option<usize>,
    start: Option<[f32; 2]>,
    camera: Option<FreeCam>,
    undo: Vec<Vec<Block>>,
    redo: Vec<Vec<Block>>,
    rejected: Option<Block>,
    // The first portal or tunnel stays in the editor until its partner is placed.
    first: Option<Block>,
    // Orientation for new pieces. Editing an existing piece leaves this alone.
    turns: u8,
    // A blocked turn stays attached to the pointer until placed or cancelled.
    turning: Option<(Block, [f32; 2])>,
    reaim: bool,
}

impl Editor {
    fn layout(&self, current: &[Block], b: Block) -> Vec<Block> {
        let mut next = current.to_vec();
        if let Some(i) = self.index {
            next[i] = b;
        } else {
            next.extend(self.first);
            next.push(b);
        }
        next
    }

    fn remove(current: &[Block], i: usize) -> Vec<Block> {
        let mut next = current.to_vec();
        let other = build::peer(current, i).unwrap_or(i);
        next.drain(i.min(other)..=i.max(other));
        next
    }
}

fn handle(b: Block, edge: Option<usize>) -> [f32; 2] {
    match edge {
        Some(0) => [b.x - b.w / 2., b.y],
        Some(1) => [b.x, b.y + b.h / 2.],
        Some(2) => [b.x + b.w / 2., b.y],
        Some(3) => [b.x, b.y - b.h / 2.],
        _ => [b.x, b.y],
    }
}

impl Session {
    pub(super) fn reset_build(&mut self, m: &mut MatchLoop) {
        if self.menu.build.active {
            m.cam.free = self.editor.camera.take();
        }
        m.poser.hide_build_block(None);
        m.poser.editing_build(false);
        self.editor = Editor::default();
        let snap = self.menu.build.snap;
        self.menu.build = Default::default();
        self.menu.build.snap = snap;
    }

    pub(super) fn enter_build(&mut self, m: &mut MatchLoop) {
        m.poser.editing_build(true);
        self.menu.build.picker = None;
        self.menu.build.active = true;
        self.editor.reaim = false;
        self.menu.build.erase_progress = 0.;
        self.editor.camera = m.cam.free.clone();
        if m.cam.free.is_none() {
            self.stage.hold(m);
        }
        self.editor.cursor = [0.5, 0.5];
        self.select_block(&m.world, self.editor.index, None);
        if self.editor.index.is_none() {
            self.aim(&m.world, self.editor.cursor);
        }
    }

    fn screen(&self, [x, y]: [f32; 2]) -> Option<[f32; 2]> {
        let p = project(self.stage.drawn.as_ref()?, self.menu.size.map(|v| v as u32), x.into(), y.into(), 0.)?;
        Some(p.map(|v| v as f32))
    }

    fn select_block(&mut self, w: &World, index: Option<usize>, edge: Option<usize>) {
        self.editor.index = index.filter(|&i| i < blocks(w).len());
        self.editor.edge = edge;
        if let Some(i) = self.editor.index
            && let Some(p) = self.screen(handle(blocks(w)[i], edge))
        {
            self.editor.cursor = [0, 1].map(|j| p[j] / self.menu.size[j].max(1.));
        }
    }

    fn aim(&mut self, w: &World, uv: [f32; 2]) {
        self.editor.cursor = uv.map(|n| n.clamp(0., 1.));
        if self.editor.start.is_some() || self.editor.turning.is_some() || self.editor.first.is_some() {
            return;
        }
        let Some([x, y]) = self.stage.plane(self.editor.cursor) else { return };
        self.editor.edge = None;
        if let Some(i) = self.editor.index
            && let Some(&b) = blocks(w).get(i)
            && b.kind == Kind::Block
            && !self.menu.pad
            // Allow rounding to the nearest pixel without swallowing a new start outside the face.
            && (x - b.x).abs() <= b.w / 2. + 2.
            && (y - b.y).abs() <= b.h / 2. + 2.
        {
            // Preserve a draggable middle even on half-size pieces at wide zoom.
            let center = self.screen([b.x, b.y]).unwrap_or_default();
            let radius = (self.menu.size[1] / 62.).max(6.);
            for edge in 0..4 {
                if let Some(p) = self.screen(handle(b, Some(edge)))
                    && (0..2).all(|j| {
                        let reach = if j == edge % 2 { radius.min((p[j] - center[j]).abs() * 0.65) } else { radius };
                        (p[j] - self.editor.cursor[j] * self.menu.size[j]).abs() < reach
                    })
                {
                    self.editor.edge = Some(edge);
                    return;
                }
            }
        }
        // Leave room to begin a new piece flush against the face of an existing one.
        let margin = if self.menu.build.snap { geometry::INSIDE } else { 0. };
        self.editor.index = blocks(w)
            .iter()
            .rposition(|b| (x - b.x).abs() <= b.w / 2. - margin && (y - b.y).abs() <= b.h / 2. - margin);
    }

    fn candidate(&self, w: &World) -> Option<Block> {
        let end = self.stage.plane(self.editor.cursor)?;
        let start = self.editor.start.unwrap_or(end);
        let snap = self.menu.build.snap;
        let Some(i) = self.editor.index else {
            return Some(geometry::draw(w, self.menu.build.kind, self.editor.turns, start, end, snap));
        };
        if let Some((b, origin)) = self.editor.turning {
            let center = [b.x + (end[0] - origin[0]), b.y + (end[1] - origin[1])];
            return Some(geometry::snap_center(w, i, b, center, snap));
        }
        let b = *blocks(w).get(i)?;
        if self.editor.start.is_none() {
            return Some(b);
        }
        let [dx, dy] = [0, 1].map(|j| end[j] - start[j]);
        Some(if let Some(e) = self.editor.edge {
            geometry::resize(w, i, e, [dx, dy], snap)
        } else {
            geometry::move_to(w, i, [b.x + dx, b.y + dy], snap)
        })
    }

    fn project_piece(&self, b: Block) -> Option<[f32; 4]> {
        let [x, y] = self.screen([b.x - b.w / 2., b.y + b.h / 2.])?;
        let [r, d] = self.screen([b.x + b.w / 2., b.y - b.h / 2.])?;
        Some([x, y, r - x, d - y])
    }

    pub(super) fn build_overlay(&mut self, w: &World) {
        // Pan and zoom change the ray only once the next camera has been drawn.
        if std::mem::take(&mut self.editor.reaim) {
            self.aim(w, self.editor.cursor);
        }
        if self.menu.notice.is_empty() {
            self.editor.rejected = None;
        }
        let cursor = [0, 1].map(|i| self.editor.cursor[i] * self.menu.size[i]);
        self.menu.build.first = self.editor.first.and_then(|b| self.project_piece(b));
        self.menu.build.pending = self.editor.first.is_some();
        self.menu.build.first_turns = self.editor.first.map_or(0, |b| b.turns);
        let Some(b) = self.editor.rejected.or_else(|| self.candidate(w)) else {
            self.menu.build.rect = None;
            return;
        };
        // Until the pointer leaves the first end, show just its confirmed marker.
        let at_first = self.editor.first == Some(b) && self.editor.rejected.is_none();
        let rect = if at_first { None } else { self.project_piece(b) };
        let invalid = self.editor.rejected.is_some()
            || self.editor.first.is_some_and(|first| build::overlaps(first, b))
            || ((self.editor.index.is_none() || self.editor.start.is_some() || self.editor.turning.is_some())
                && build::validate_piece(w, self.editor.index, b).is_err());
        let v = &mut self.menu.build;
        v.preview_kind = b.kind;
        v.turns = b.turns;
        v.cursor = cursor;
        v.rect = rect;
        v.invalid = invalid && !at_first;
        v.dims = [b.w / build::UNIT, b.h / build::UNIT];
        v.count = blocks(w).len();
        v.selected = self.editor.index.is_some();
        v.dragging = self.editor.start.is_some();
        v.turning = self.editor.turning.is_some();
        v.edge = self.editor.edge;
    }

    pub(super) fn build_action(&mut self, m: &mut MatchLoop, sh: &mut Shell, action: Action) -> Update {
        let next = match action {
            Action::UndoBuild => self.editor.undo.last().cloned(),
            Action::RedoBuild => self.editor.redo.last().cloned(),
            _ => Some(Vec::new()),
        };
        let Some(next) = next else { return Update::None };
        let index = next.iter().enumerate().find(|(i, b)| blocks(&m.world).get(*i) != Some(b)).map(|(i, _)| i);
        self.commit_build(m, sh, next, index, Some(action))
    }

    fn commit_build(
        &mut self,
        m: &mut MatchLoop,
        sh: &mut Shell,
        next: Vec<Block>,
        index: Option<usize>,
        action: Option<Action>,
    ) -> Update {
        let old = blocks(&m.world).to_vec();
        if next == old {
            return Update::None;
        }
        let update = self.apply(m, sh, &Command::Build(next));
        if matches!(update, Update::Place) {
            match action {
                Some(Action::UndoBuild) => {
                    self.editor.undo.pop();
                    self.editor.redo.push(old);
                }
                _ => {
                    if matches!(action, Some(Action::RedoBuild)) {
                        self.editor.redo.pop();
                    } else {
                        self.editor.redo.clear();
                    }
                    if self.editor.undo.len() >= 64 {
                        self.editor.undo.remove(0);
                    }
                    self.editor.undo.push(old);
                }
            }
            self.editor.first = None;
            self.menu.build.can_undo = !self.editor.undo.is_empty();
            self.menu.build.can_redo = !self.editor.redo.is_empty();
            self.select_block(&m.world, index, None);
        } else {
            self.blocked_sound(sh, m.real);
        }
        update
    }

    fn choose(&mut self, m: &mut MatchLoop, kind: Kind) {
        if self.menu.build.kind != kind {
            self.menu.build.kind = kind;
            self.editor.turns = 0;
            self.editor.first = None;
            self.editor.start = None;
            self.editor.turning = None;
            self.editor.index = None;
            self.editor.edge = None;
            m.poser.hide_build_block(None);
        }
    }

    pub(super) fn build_event(&mut self, m: &mut MatchLoop, sh: &mut Shell, event: Input) -> Update {
        self.menu.notice.clear();
        self.notice_time = 0.;
        self.editor.rejected = None;
        if event == Input::Back && self.menu.build.picker.take().is_some() {
            return Update::None;
        }
        if matches!(event, Input::Back | Input::Toggle) {
            self.menu.build.picker = None;
            let pending = self.editor.first.take().is_some();
            let held = self.editor.turning.take().is_some();
            m.poser.hide_build_block(None);
            if (self.editor.start.take().is_none() && !held && !pending) || event == Input::Toggle {
                self.menu.open = event == Input::Back;
                self.menu.build.active = false;
                m.poser.editing_build(false);
                m.cam.free = self.editor.camera.take();
            } else {
                self.select_block(&m.world, self.editor.index, None);
            }
            return Update::None;
        }
        let Input::Build(key) = event else { return Update::None };
        let w = &m.world;
        let e = &mut self.editor;
        let snap = self.menu.build.snap;
        match key {
            Key::Choose(kind) => self.choose(m, kind),
            Key::Switch(change) => self.choose(m, BuildView::cycle(self.menu.build.kind, change)),
            Key::Pointer(p) => self.aim(w, [0, 1].map(|i| p[i] / self.menu.size[i].max(1.))),
            Key::Move(d) => {
                let uv = [0, 1].map(|i| e.cursor[i] + d[i]);
                self.aim(w, uv);
            }
            Key::Pan([dx, dy]) => {
                if let Some(cam) = &mut m.cam.free {
                    e.reaim = true;
                    cam.pan_by(&m.cam.game_pov, dx.into(), -f64::from(dy));
                    cam.pan[0] = 0.;
                    for v in &mut cam.pan {
                        *v = v.clamp(-50000., 50000.);
                    }
                }
            }
            Key::Zoom(n) => {
                if let Some(cam) = &mut m.cam.free {
                    e.reaim = true;
                    cam.zoom_by(n.into());
                    cam.zoom = cam.zoom.clamp(0.1, 5.);
                }
            }
            Key::Snap => self.menu.build.snap = !snap,
            Key::Press => e.start = self.stage.plane(e.cursor),
            Key::Release => {
                if e.start.is_none() {
                    return Update::None;
                }
                let b = self.candidate(w);
                self.editor.start = None;
                if let Some(b) = b {
                    if self.editor.index.is_none() && b.kind.paired() && self.editor.first.is_none() {
                        if let Err(why) = build::validate_piece(w, None, b) {
                            self.editor.rejected = Some(b);
                            self.menu.notice = why;
                            self.blocked_sound(sh, m.real);
                        } else {
                            self.editor.first = Some(b);
                        }
                        return Update::None;
                    }
                    let next = self.editor.layout(blocks(w), b);
                    let index = self.editor.index.unwrap_or(next.len() - 1);
                    let update = self.commit_build(m, sh, next, Some(index), None);
                    if self.editor.turning.is_some() {
                        if self.menu.notice.is_empty() {
                            self.editor.turning = None;
                            m.poser.hide_build_block(None);
                        }
                    } else if !self.menu.notice.is_empty() {
                        self.editor.rejected = Some(b);
                    }
                    return update;
                }
            }
            Key::Nudge([x, y]) => {
                let step = if snap { 25. } else { 5. };
                let delta = [x as f32 * step, -(y as f32) * step];
                if e.start.is_none()
                    && e.turning.is_none()
                    && let Some(i) = e.index
                {
                    let edge = e.edge;
                    let mut next = blocks(w).to_vec();
                    let b = &mut next[i];
                    if let Some(edge) = edge {
                        *b = geometry::resize(w, i, edge, delta, false);
                    } else {
                        b.x += delta[0];
                        b.y += delta[1];
                    }
                    let update = self.commit_build(m, sh, next, Some(i), None);
                    self.select_block(&m.world, Some(i), edge);
                    return update;
                }
                if let Some([x, y]) = self.stage.plane(e.cursor)
                    && let Some(p) = self.screen([x + delta[0], y + delta[1]])
                {
                    self.aim(w, [0, 1].map(|i| p[i] / self.menu.size[i].max(1.)));
                }
            }
            Key::Rotate if e.index.is_none() && self.menu.build.kind != Kind::Block => {
                e.turns = (e.turns + 1) & 3;
            }
            Key::Rotate if e.index.is_some() && (e.turning.is_some() || e.start.is_some()) => {
                // Turn the visible preview at its current position, including after a blocked turn.
                if let Some(b) = self.candidate(w)
                    && let Some(origin) = self.stage.plane(self.editor.cursor)
                {
                    self.editor.turning = Some((b.turned(), origin));
                    self.editor.edge = None;
                    m.poser.hide_build_block(self.editor.index);
                }
            }
            _ if e.start.is_some() || e.turning.is_some() => {}
            Key::Undo | Key::Delete if e.first.is_some() => e.first = None,
            _ if e.first.is_some() => {}
            Key::Undo => return self.build_action(m, sh, Action::UndoBuild),
            Key::Redo => return self.build_action(m, sh, Action::RedoBuild),
            Key::Cycle => {
                let i = e.index.map_or(0, |i| (i + 1) % blocks(w).len().max(1));
                self.select_block(w, Some(i), None);
            }
            Key::Resize => {
                let edge = match e.edge {
                    Some(3) => None,
                    Some(j) => Some(j + 1),
                    None => Some(0),
                };
                let index = e.index;
                if index.is_some_and(|i| blocks(w)[i].kind == Kind::Block) {
                    self.select_block(w, index, edge);
                }
            }
            Key::Delete => {
                let Some(i) = e.index else { return Update::None };
                return self.commit_build(m, sh, Editor::remove(blocks(w), i), None, None);
            }
            Key::Rotate | Key::Duplicate => {
                let Some(i) = e.index else { return Update::None };
                let b = blocks(w)[i];
                if key == Key::Duplicate && b.kind.paired() {
                    return Update::None;
                }
                let mut next = blocks(w).to_vec();
                let index = match key {
                    Key::Rotate => {
                        next[i] = geometry::rotate(w, i, snap);
                        if build::validate_piece(w, Some(i), next[i]).is_err()
                            && let Some(origin) = self.stage.plane(e.cursor)
                        {
                            e.turning = Some((next[i], origin));
                            e.edge = None;
                            m.poser.hide_build_block(Some(i));
                            return Update::None;
                        }
                        Some(i)
                    }
                    _ => {
                        next.push(b);
                        let j = next.len() - 1;
                        for [dx, dy] in [[b.w, 0.], [-b.w, 0.], [0., b.h], [0., -b.h]] {
                            next[j] = Block { x: b.x + dx, y: b.y + dy, ..b };
                            if build::validate_piece(w, None, next[j]).is_ok() {
                                break;
                            }
                        }
                        Some(j)
                    }
                };
                let candidate = index.map(|i| next[i]);
                let update = self.commit_build(m, sh, next, index, None);
                if !self.menu.notice.is_empty() {
                    self.editor.rejected = candidate;
                }
                return update;
            }
        }
        Update::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_pairs_together_move_endpoints_alone_and_remove_only_the_selected_pair() {
        for kind in [Kind::Portal, Kind::Tunnel] {
            let [w, h] = kind.size();
            let at = |x| Block { kind, turns: 0, x, y: 0., w, h };
            let existing = [at(0.), at(500.)];
            let mut editor = Editor { first: Some(at(1000.)), ..Default::default() };
            let second = at(1500.).turned();
            let next = editor.layout(&existing, second);
            assert_eq!(next, [at(0.), at(500.), at(1000.), second]);
            editor.first = None;
            editor.index = Some(2);
            let moved = editor.layout(&next, at(900.));
            assert_eq!(moved, [at(0.), at(500.), at(900.), second]);
            assert_eq!(Editor::remove(&moved, 2), existing);
            assert_eq!(Editor::remove(&moved, 3), existing);
            assert_eq!(Editor::remove(&moved, 1), [at(900.), second]);
        }
    }
}
