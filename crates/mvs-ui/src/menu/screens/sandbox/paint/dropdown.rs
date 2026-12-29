//! Context menus mirror UI_DropMenuRework. Paint and hit testing share the same clipped lists,
//! scroll distances, and draggable thumbs in the panel's design units.
use super::super::controls::Control;
use super::{BODY, Hit, LEFT, Layout, Rect, Row, SandboxMenu, TOP, WIDTH, canvas::*, contains};

const ITEM_HEIGHT: f64 = 44.;
const PAD: f64 = 5.;
const MAX_VISIBLE: usize = 8;
const TRACK: Rect = [1304., TOP, 12., BODY];

#[derive(Clone, Copy)]
struct Bar {
    track: Rect,
    max: f64,
    thumb_height: f64,
    offset: f64,
}

impl Bar {
    fn new(track: Rect, content: f64, offset: f64) -> Self {
        let height = track[3];
        let max = (content - height).max(0.);
        Self {
            track,
            max,
            thumb_height: (height * height / content.max(height)).clamp(22., height),
            offset: offset.clamp(0., max),
        }
    }
    fn thumb(self) -> Rect {
        let [x, y, w, h] = self.track;
        let traveled = if self.max > 0. { self.offset / self.max * (h - self.thumb_height) } else { 0. };
        [x, y + traveled, w, self.thumb_height]
    }
    fn hit(self, p: [f64; 2]) -> bool {
        self.max > 0. && contains(inset(self.track, -5.), p)
    }
    fn paint(self, c: &mut Canvas, dragging: bool) {
        if self.max <= 0. {
            return;
        }
        c.rect(self.track, 0x263552);
        c.rect(self.thumb(), if dragging { MINT } else { 0x77bad1 });
    }
    fn at(self, y: f64, grab: f64) -> f64 {
        ((y - self.track[1] - grab) / (self.track[3] - self.thumb_height).max(1.)).clamp(0., 1.) * self.max
    }
}

struct Popup<'a> {
    area: Rect,
    bar: Bar,
    selected: usize,
    options: &'a [(String, super::super::Edit)],
}

impl Layout {
    fn page_bar(&self, menu: &SandboxMenu) -> Bar {
        Bar::new(TRACK, self.height, menu.scroll)
    }

    /// Open toward the larger free space when all choices do not fit below the control.
    fn popup<'a>(&self, menu: &'a SandboxMenu) -> Option<Popup<'a>> {
        let dropdown = menu.dropdown?;
        let Control::Choice { selected, options } = menu.controls.get(menu.focus)? else { return None };
        let [x, y, w, h] = *self.rects.get(menu.focus)?;
        let top = y + TOP - self.offset(menu);
        let (right, above, below, base) = match menu.rows.get(menu.focus)? {
            Row::Hero { .. } => (x + w, top, top + h, w),
            Row::Pick(..) => (x + w, top + (h - 41.) / 2., top + (h + 41.) / 2., 254.),
            _ => return None,
        };
        let longest = options.iter().map(|(name, _)| name.chars().count()).max().unwrap_or_default();
        let width = (longest as f64 * 12. + 62.).min(480.).max(base);
        let left = (right - width).clamp(LEFT, LEFT + WIDTH - width);
        let down = TOP + BODY - below;
        let up = above - TOP;
        let needed = options.len().min(MAX_VISIBLE) as f64 * ITEM_HEIGHT + 2. * PAD;
        let upwards = down < needed && up > down;
        let available = if upwards { up } else { down };
        let rows =
            ((available - 2. * PAD) / ITEM_HEIGHT).floor().clamp(1., MAX_VISIBLE as f64).min(options.len() as f64);
        let height = rows * ITEM_HEIGHT;
        let y = if upwards { above - height - PAD } else { below + PAD };
        let bar =
            Bar::new([left + width - PAD - 10., y, 10., height], options.len() as f64 * ITEM_HEIGHT, dropdown.scroll);
        let width = width - 2. * PAD - if bar.max > 0. { 20. } else { 0. };
        Some(Popup { area: [left + PAD, y, width, height], bar, selected: *selected, options })
    }

    fn active_bar(&self, menu: &SandboxMenu) -> Bar {
        self.popup(menu).map_or_else(|| self.page_bar(menu), |popup| popup.bar)
    }

    pub(super) fn list_hit(&self, menu: &SandboxMenu, p: [f64; 2]) -> Option<Hit> {
        if let Some(popup) = self.popup(menu) {
            if popup.bar.hit(p) {
                return Some(Hit::Scrollbar);
            }
            if contains(popup.area, p) {
                let index = ((p[1] - popup.area[1] + popup.bar.offset) / ITEM_HEIGHT).floor() as usize;
                if index < popup.options.len() {
                    return Some(Hit::Choice(index));
                }
            }
            return Some(Hit::Dismiss);
        }
        self.page_bar(menu).hit(p).then_some(Hit::Scrollbar)
    }

    pub(super) fn paint_lists(&self, c: &mut Canvas, menu: &SandboxMenu) {
        self.page_bar(menu).paint(c, menu.dropdown.is_none() && menu.drag_offset.is_some());
        let Some(popup) = self.popup(menu) else { return };
        let Some(dd) = menu.dropdown else { return };
        let [x, y, w, h] = popup.area;
        let outer = inset([x, y, w + if popup.bar.max > 0. { 20. } else { 0. }, h], -PAD);
        c.fill(inset(outer, -6.), alpha(col(0x04081b), 0.38));
        c.rect(outer, 0x14162a);
        c.frame(outer, 2., CYAN);
        c.clip(Some(popup.area));
        let first = (popup.bar.offset / ITEM_HEIGHT).floor() as usize;
        for (i, (name, _)) in popup.options.iter().enumerate().skip(first).take(MAX_VISIBLE + 1) {
            let top = y + i as f64 * ITEM_HEIGHT - popup.bar.offset;
            let focused = !dd.free_scroll && i == dd.cursor;
            let selected = i == popup.selected;
            let color = if focused {
                0x14162a
            } else if selected {
                PAPER
            } else {
                0x7ac7c4
            };
            if focused {
                c.rect([x, top, w, ITEM_HEIGHT], MINT);
            } else if selected {
                c.rect([x, top, w, ITEM_HEIGHT], ITEM);
            }
            if selected {
                c.icon([x + 9., top + 13., 18., 18.], "ui_icons_checkmark", color);
            }
            c.label([x + 34., top, w - 46., ITEM_HEIGHT], name, 21., color, 0.);
        }
        c.clip(None);
        popup.bar.paint(c, menu.drag_offset.is_some());
    }

    pub(super) fn reveal_dropdown(&self, menu: &mut SandboxMenu) {
        let Some(popup) = self.popup(menu) else { return };
        let n = popup.options.len();
        let bar = popup.bar;
        if let Some(dd) = &mut menu.dropdown {
            dd.cursor = dd.cursor.min(n.saturating_sub(1));
            dd.scroll = bar.offset;
            if !dd.free_scroll {
                let top = dd.cursor as f64 * ITEM_HEIGHT;
                dd.scroll = dd.scroll.max(top + ITEM_HEIGHT - bar.track[3]).min(top).clamp(0., bar.max);
            }
        }
    }
}

impl SandboxMenu {
    fn set_scroll_offset(&mut self, offset: f64) {
        if let Some(dd) = &mut self.dropdown {
            dd.scroll = offset;
            dd.free_scroll = true;
        } else {
            self.scroll = offset;
            self.free_scroll = true;
            self.reset_focus = false;
        }
    }

    pub(in crate::menu::screens::sandbox) fn scroll_list(&mut self, distance: f32) {
        if !distance.is_finite() || self.drag_offset.is_some() {
            return;
        }
        let bar = Layout::new(self).active_bar(self);
        let offset = (bar.offset - f64::from(distance)).clamp(0., bar.max);
        if offset != bar.offset {
            self.set_scroll_offset(offset);
        }
    }

    pub(in crate::menu::screens::sandbox) fn drag_bar(&mut self, point: [f32; 2], press: bool) {
        let y = Frame::new(self.size).local(point)[1];
        if !y.is_finite() {
            return;
        }
        let bar = Layout::new(self).active_bar(self);
        if press {
            let [_, top, _, h] = bar.thumb();
            // A track click jumps to that position. A thumb press keeps the exact grip point.
            self.drag_offset = Some(if (top..top + h).contains(&y) { y - top } else { h / 2. });
        }
        if let Some(grab) = self.drag_offset {
            self.set_scroll_offset(bar.at(y, grab));
        }
    }

    pub(in crate::menu::screens::sandbox) fn resume_dropdown(&mut self, up: bool) {
        let layout = Layout::new(self);
        let bar = layout.active_bar(self);
        if let Some(dd) = &mut self.dropdown {
            dd.cursor = if up {
                ((bar.offset + bar.track[3]) / ITEM_HEIGHT).floor() as usize - 1
            } else {
                (bar.offset / ITEM_HEIGHT).ceil() as usize
            };
            dd.free_scroll = false;
        }
    }

    // A tall perk grid can fill the entire viewport. Focus its nearest visible cell without
    // changing the selected perk or scrolling back to an off-screen cell.
    pub(in crate::menu::screens::sandbox) fn visible_row(&self, up: bool) -> Option<(usize, Option<usize>)> {
        let layout = Layout::new(self);
        let fits = |r: Rect| r[1] >= TOP && r[1] + r[3] <= TOP + BODY;
        let mut visible = layout.visible(layout.offset(self)).filter_map(|(i, r)| match self.controls.get(i)? {
            Control::Passive => None,
            Control::Grid(n, _) => {
                let mut cells = super::tiles(self, r, *n).enumerate().filter(|(_, tile)| fits(*tile));
                if up { cells.last() } else { cells.next() }.map(|(tile, _)| (i, Some(tile)))
            }
            _ => fits(r).then_some((i, None)),
        });
        if up { visible.last() } else { visible.next() }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Action, Input, controls::Grid, words};
    use super::*;

    fn menu() -> SandboxMenu {
        let mut menu = SandboxMenu { open: true, focus: 0, ..Default::default() };
        menu.pick(words::ITEM, &words::ITEMS, |d| &mut d.item);
        for _ in 0..28 {
            menu.check(words::FREEZE, false, super::super::super::Edit::App(Action::Freeze));
        }
        menu
    }

    #[test]
    fn dropdown_is_modal_and_commits_only_on_selection() {
        let mut m = menu();
        assert_eq!(m.input(Input::Click([1200., 124.])), None);
        assert!(m.dropdown.is_some());
        m.input(Input::Down);
        assert_eq!(m.draft.item, 0);
        // Dismiss over the Reset button without activating it.
        assert_eq!(m.input(Input::Click([366., 772.])), None);
        assert!(m.dropdown.is_none());
        assert_eq!(m.draft.item, 0);
        m.input(Input::Accept);
        m.input(Input::Down);
        m.input(Input::Accept);
        assert_eq!(m.draft.item, 1);
        assert!(m.dropdown.is_none());
        assert_eq!(m.input(Input::Click([366., 772.])), Some(Action::Reset));
        m.input(Input::Up);
        assert!(m.reset_focus);
        assert_eq!(m.input(Input::Accept), Some(Action::Reset));
    }

    #[test]
    fn long_choices_have_a_separate_scrollbar_and_pointer_hit_map() {
        let mut m = menu();
        m.input(Input::Accept);
        let bar = Layout::new(&m).active_bar(&m);
        let [x, y, _, h] = bar.track;
        m.input(Input::Scroll(-73.5));
        assert_eq!(m.dropdown.unwrap().scroll, 73.5);
        assert_eq!(m.scroll, 0.);
        m.input(Input::Click([(x + 3.) as f32, (y + h - 2.) as f32]));
        m.input(Input::Release);
        assert_eq!(m.dropdown.unwrap().scroll, bar.max);
        assert_eq!(m.draft.item, 0);
        let end = [1200., (y + h - 20.) as f32];
        assert_eq!(super::super::hit(&m, m.size, end), Some(Hit::Choice(words::ITEMS.len() - 1)));
        assert_eq!(m.input(Input::Click(end)), None);
        assert_eq!(m.draft.item, words::ITEMS.len() - 1);
        assert!(m.dropdown.is_none());
    }

    #[test]
    fn dpad_finds_a_visible_tile_without_equipping_it() {
        let mut menu = SandboxMenu { open: true, focus: 0, ..Default::default() };
        menu.row(Row::Grid(vec![Default::default(); 64], 0), Control::Grid(64, Grid::Featured));
        menu.input(Input::Scroll(-630.));
        menu.input(Input::Down);
        menu.fix_focus();
        assert_eq!(menu.index, 22);
        assert_eq!(menu.draft.featured, 0);
        assert_eq!(menu.scroll, 630.);
        menu.input(Input::Accept);
        assert_eq!(menu.draft.featured, 22);
    }

    #[test]
    fn wheel_and_thumb_scroll_without_edits_and_dpad_recovers_visible_focus() {
        let mut m = menu();
        let bar = Layout::new(&m).active_bar(&m);
        m.input(Input::Scroll(-112.5));
        m.fix_focus();
        assert_eq!(m.scroll, 112.5);
        assert_eq!(m.focus, 0);
        assert!(m.free_scroll);
        let y = Layout::new(&m).active_bar(&m).thumb()[1] as f32;
        m.input(Input::Click([1310., y + 5.]));
        m.input(Input::Pointer([1000., 900.]));
        assert_eq!(m.scroll, bar.max);
        m.input(Input::Release);
        assert!(m.drag_offset.is_none());
        assert_eq!(m.focus, 0);
        assert_eq!(m.input(Input::Up), None);
        assert!(!m.free_scroll);
        assert_eq!(m.focus, m.rows.len() - 1);
        assert_eq!(m.draft.item, 0);
        m.input(Input::Scroll(850.));
        assert_eq!(m.input(Input::Accept), None);
        assert!(!m.free_scroll);
        assert_ne!(m.focus, m.rows.len() - 1);
    }
}
