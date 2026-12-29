//! The Sandbox panel and stage guides. Layout and hit tests share coordinates in
//! a 1600 × 900 frame centred in the actual viewport.

mod art;
mod build;
mod canvas;
mod controls;
mod cursor;
mod dropdown;
mod overlay;

use super::SandboxMenu;
use crate::bundle::Bundle;
use crate::element::ElementList;
use crate::menu::custom_text::sandbox::paint as words;
use crate::text::Fonts;
pub(super) use art::spawn_icon;
use canvas::{Canvas, Frame};

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Tabs(Vec<String>, usize),
    Hero {
        name: String,
        tag: String,
        fighter: String,
        enemy: bool,
    },
    Heading(String),
    Toggle(String, bool, Option<u32>),
    Step(String, String),
    Pick(String, String),
    /// The last button is the main action if the flag is true.
    Buttons(Vec<String>, bool),
    Text(String),
    Summary([String; 4]),
    /// Labels and picture names, in reading order, and the selected cell.
    Grid(Vec<(String, String)>, usize),
    Feature(String, String, String),
    Track(usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Page(usize),
    Row(usize, i32),
    Back,
    Choice(usize),
    Dismiss,
    Scrollbar,
}

type Rect = [f64; 4];
const LEFT: f64 = 681.;
const WIDTH: f64 = 597.;
const TOP: f64 = 93.;
const BODY: f64 = 718.;
const BACK: Rect = [304., 759., 230., 41.];

fn page_button(i: usize, selected: bool) -> Rect {
    [306., 188. + 64. * i as f64, if selected { 244. } else { 233. }, 56.]
}

pub(super) fn columns(menu: &SandboxMenu) -> usize {
    if menu.saving_preset { 10 } else { 2 }
}

fn tile_height(menu: &SandboxMenu) -> f64 {
    if menu.saving_preset {
        return (WIDTH + 6.) / columns(menu) as f64 - 6.;
    }
    match menu.page {
        2 => 35.,
        6 => 60.,
        _ => 54.,
    }
}

fn cells([x, y, w, h]: Rect, count: usize, gap: f64) -> impl Iterator<Item = Rect> {
    let pitch = (w + gap) / count.max(1) as f64;
    (0..count).map(move |i| [x + pitch * i as f64, y, pitch - gap, h])
}

fn tiles(menu: &SandboxMenu, [x, y, w, _]: Rect, count: usize) -> impl Iterator<Item = Rect> + use<> {
    let h = tile_height(menu);
    let cols = columns(menu);
    let pitch = (w + 6.) / cols as f64;
    (0..count).map(move |i| [x + (i % cols) as f64 * pitch, y + (i / cols) as f64 * (h + 6.), pitch - 6., h])
}

fn contains([x, y, w, h]: Rect, [u, v]: [f64; 2]) -> bool {
    u >= x && u < x + w && v >= y && v < y + h
}

struct Layout {
    rects: Vec<Rect>,
    height: f64,
}

impl Layout {
    fn new(menu: &SandboxMenu) -> Self {
        let mut y = 0.;
        let mut rects = Vec::with_capacity(menu.rows.len());
        for (i, row) in menu.rows.iter().enumerate() {
            let previous = i.checked_sub(1).map(|p| &menu.rows[p]);
            let (margin, height) = match row {
                Row::Heading(_) => {
                    let gap = if matches!(previous, Some(Row::Tabs(..) | Row::Hero { .. } | Row::Feature(..))) {
                        5.
                    } else {
                        18.
                    };
                    (gap, 43.)
                }
                Row::Tabs(..) => (if previous.is_some() { 14. } else { 0. }, 44.),
                Row::Hero { .. } => (0., 132.),
                Row::Feature(..) => (0., 133.),
                Row::Buttons(_, primary) => {
                    let gap = match previous {
                        Some(Row::Buttons(..)) => 9.,
                        Some(Row::Heading(_)) => 3.,
                        _ => 13.,
                    };
                    (gap, if *primary { 49. } else { 41. })
                }
                Row::Grid(items, _) => (
                    if menu.page == 2 { 10. } else { 0. },
                    (items.len().div_ceil(columns(menu)) as f64 * (tile_height(menu) + 6.) - 6.).max(0.),
                ),
                Row::Track(..) => (0., 79.),
                Row::Summary(_) => (0., 49.),
                Row::Text(text) => (0., if text.chars().count() > 68 { 68. } else { 47. }),
                Row::Step(..) | Row::Pick(..) if menu.page == 2 => (0., 49.),
                _ => (0., 59.),
            };
            if matches!(previous, Some(Row::Tabs(..))) && !matches!(row, Row::Heading(_)) {
                y += 13.;
            }
            if i > 0 {
                y += margin;
            }
            rects.push([LEFT, y, WIDTH, height]);
            y += height;
        }
        Self { rects, height: y }
    }

    fn offset(&self, menu: &SandboxMenu) -> f64 {
        menu.scroll.clamp(0., (self.height - BODY).max(0.))
    }

    fn visible(&self, offset: f64) -> impl Iterator<Item = (usize, Rect)> + '_ {
        self.rects.iter().enumerate().filter_map(move |(i, &[x, y, w, h])| {
            let y = y + TOP - offset;
            (y < TOP + BODY && y + h > TOP).then_some((i, [x, y, w, h]))
        })
    }
}

/// Keep the focused control fully in view. A large grid scrolls one line at a time.
pub fn ensure_visible(menu: &mut SandboxMenu) {
    let layout = Layout::new(menu);
    menu.scroll = layout.offset(menu);
    if !menu.free_scroll
        && !menu.reset_focus
        && let Some(&rect) = layout.rects.get(menu.focus)
    {
        let [_, top, _, height] = match menu.rows.get(menu.focus) {
            Some(Row::Grid(items, _)) if rect[3] > BODY || menu.page == 2 => {
                tiles(menu, rect, items.len()).nth(menu.index.min(items.len().saturating_sub(1))).unwrap_or(rect)
            }
            _ => rect,
        };
        let mut start = top;
        if rect[3] <= BODY && menu.focus > 0 && matches!(menu.rows[menu.focus - 1], Row::Heading(_)) {
            start = layout.rects[menu.focus - 1][1];
        }
        menu.scroll = menu.scroll.min(start).max(top + height - BODY).max(0.);
    }
    layout.reveal_dropdown(menu);
}

pub fn hit(menu: &SandboxMenu, size: [f32; 2], cursor: [f32; 2]) -> Option<Hit> {
    let p = Frame::new(size).local(cursor);
    if menu.placing || menu.free || !menu.open {
        return None;
    }
    let layout = Layout::new(menu);
    if let Some(hit) = layout.list_hit(menu, p) {
        return Some(hit);
    }
    if contains(BACK, p) {
        return Some(Hit::Back);
    }
    for i in 0..words::PAGES.len() {
        if contains(page_button(i, i == menu.page), p) {
            return Some(Hit::Page(i));
        }
    }
    if !contains([LEFT, TOP, WIDTH, BODY], p) {
        return None;
    }
    for (i, r) in layout.visible(layout.offset(menu)) {
        if !contains(r, p) {
            continue;
        }
        let at = |r: Rect| contains(r, p);
        let value = match &menu.rows[i] {
            Row::Tabs(names, _) => cells(r, names.len(), 4.).position(at)? as i32,
            Row::Buttons(names, _) => cells(r, names.len(), 9.).position(at)? as i32,
            Row::Grid(items, _) => tiles(menu, r, items.len()).position(at)? as i32,
            Row::Heading(_) | Row::Summary(_) | Row::Text(_) | Row::Track(..) | Row::Feature(..) => return None,
            Row::Step(..) => {
                let right = LEFT + WIDTH - if r[3] > 59. { 15. } else { 0. };
                if (right - 200. ..right - 152.).contains(&p[0]) {
                    -1
                } else if (right - 152. ..right - 40.).contains(&p[0]) {
                    0
                } else if (right - 40. ..=right).contains(&p[0]) {
                    1
                } else {
                    return None;
                }
            }
            Row::Pick(..) | Row::Hero { .. } | Row::Toggle(..) => 0,
        };
        return Some(Hit::Row(i, value));
    }
    None
}

/// The normal Lab menu stays up while Lab Tools prepares its copy of the fight.
pub(in crate::menu) fn preparing(view: &crate::menu::view::MenuView, fonts: &mut Fonts, list: &mut ElementList) {
    let size = view.size().map(|n| n as f32);
    Canvas::new(size, &view.bundle, fonts, list, false, false).notice(
        crate::menu::custom_text::LAB_TOOLS_LOADING,
        true,
        0.,
    );
}

pub fn draw(menu: &SandboxMenu, bundle: &Bundle, fonts: &mut Fonts, list: &mut ElementList, size: [f32; 2]) {
    if size.into_iter().any(|d| !d.is_finite() || d < 1.) {
        return;
    }
    let mut c = Canvas::new(size, bundle, fonts, list, menu.pad, menu.sony);
    if menu.build.active {
        c.build_editor(menu);
    } else if menu.placing || menu.free {
        c.placement(menu);
    } else if menu.open {
        let layout = Layout::new(menu);
        let offset = layout.offset(menu);
        c.panel(menu);
        c.clip(Some([LEFT - 6., TOP - 6., WIDTH + 12., BODY + 12.]));
        for (i, r) in layout.visible(offset) {
            c.row(menu, i, r);
        }
        c.clip(None);
        layout.paint_lists(&mut c, menu);
    } else {
        c.tools_prompt(menu);
    }
    if !menu.build.active && (menu.loading || !menu.notice.is_empty()) {
        c.notice(
            if menu.loading { words::LOADING } else { super::words::feedback::notice(&menu.notice) },
            menu.open && !menu.placing && !menu.free,
            menu.notice_pulse,
        );
    }
    if menu.pad
        && menu.open
        && !menu.free
        && !menu.placing
        && !menu.build.active
        && menu.typing.is_none()
        && let Some(point) = menu.pad_cursor
    {
        c.pad_cursor(point, hit(menu, size, point).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_follow_centered_panel_and_placement() {
        let mut menu = SandboxMenu {
            open: true,
            rows: vec![Row::Tabs(vec![String::new(); 3], 0), Row::Step(String::new(), String::new())],
            ..SandboxMenu::default()
        };
        // At 1920 × 720, the 1280 × 720 panel design is centred between wide margins.
        let click = |m: &SandboxMenu, x: f32, y: f32| hit(m, [1920., 720.], [320. + 0.8 * x, 0.8 * y]);
        assert_eq!(click(&menu, 1120., 115.), Some(Hit::Row(0, 2)));
        assert_eq!(click(&menu, 879., 115.), None);
        assert_eq!(click(&menu, 823., 179.), None);
        assert_eq!(click(&menu, 1104., 179.), Some(Hit::Row(1, -1)));
        assert_eq!(click(&menu, 1182., 179.), Some(Hit::Row(1, 0)));
        assert_eq!(click(&menu, 1260., 179.), Some(Hit::Row(1, 1)));
        assert_eq!(click(&menu, 363., 536.), Some(Hit::Page(5)));
        assert_eq!(click(&menu, 363., 600.), Some(Hit::Page(6)));
        assert_eq!(click(&menu, 360., 773.), Some(Hit::Back));
        menu.placing = true;
        assert_eq!(click(&menu, 360., 773.), None);
    }

    #[test]
    fn tall_grids_keep_last_cell_and_following_action_reachable() {
        let mut menu = SandboxMenu {
            open: true,
            page: 2,
            rows: vec![
                Row::Heading(String::new()),
                Row::Grid(vec![Default::default(); 40], 39),
                Row::Buttons(vec![String::new()], true),
            ],
            focus: 1,
            index: 39,
            ..SandboxMenu::default()
        };
        let bottom = |m: &SandboxMenu| hit(m, [1600., 900.], [1160., 795.]);
        ensure_visible(&mut menu);
        assert_eq!(bottom(&menu), Some(Hit::Row(1, 39)));
        menu.focus = 2;
        ensure_visible(&mut menu);
        assert_eq!(bottom(&menu), Some(Hit::Row(2, 0)));
        menu.focus = 1;
        menu.index = 0;
        ensure_visible(&mut menu);
        assert_eq!(hit(&menu, [1600., 900.], [735., 119.]), Some(Hit::Row(1, 0)));
    }
}
