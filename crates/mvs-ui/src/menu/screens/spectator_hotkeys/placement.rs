//! Spectator controls and hit boxes in a 1600 × 900 design. Keep the controls opposite the scoreboard.

use crate::spectator::stats::WatchPlayer;
use crate::spectator::{Action, Camera, Controls, Display, Panel};

pub(super) type Rect = [f64; 4];

fn inside([x, y, w, h]: Rect, [u, v]: [f64; 2]) -> bool {
    u >= x && u < x + w && v >= y && v < y + h
}

pub(super) struct Layout {
    pub scale: f64,
    pub center: f64,
    pub row: f64,
    pub panel: Option<Rect>,
    pub targets: Option<Rect>,
}

impl Layout {
    pub fn new(c: &Controls, players: &[WatchPlayer], [w, h]: [u32; 2], bottom: bool) -> Self {
        let count = players.len();
        let scale = (f64::from(w) / 1600.).min(f64::from(h) / 900.).max(1. / 1600.);
        let center = f64::from(w) / scale / 2.;
        let height = f64::from(h) / scale;
        let row = if bottom { 50. } else { height - 50. };
        let sheet = |x, w, h| [x, if bottom { 94. } else { height - 94. - h }, w, h];
        let panel = match c.panel {
            Some(Panel::Cameras) => Some(sheet(40., 361., if c.pad { 509. } else { 548. })),
            Some(Panel::Stats) if count > 2 => Some(sheet(40., 165. + 57. * count as f64, 292.)),
            Some(Panel::Stats) => Some(sheet(40., 358., 319.)),
            Some(Panel::Display) => Some(sheet(40., 290., 283.)),
            None => None,
        };
        let targets = (c.panel == Some(Panel::Cameras) && count > 2).then(|| {
            let order = players_in_order(players);
            let gaps = order.windows(2).filter(|pair| pair[0].team != pair[1].team).count();
            let w = 103. + count as f64 * 65. + gaps as f64 * 12.;
            sheet(center - w / 2., w, 101.)
        });
        Self { scale, center, row, panel, targets }
    }

    pub fn dock(&self) -> [(Action, Rect); 7] {
        let y = self.row - 24.;
        let x = self.center;
        [
            (Action::Panel(Panel::Stats), [40., y, 108., 48.]),
            (Action::Panel(Panel::Display), [154., y, 136., 48.]),
            (Action::Previous, [x - 96., y, 44., 48.]),
            (Action::Panel(Panel::Cameras), [x - 52., y, 104., 48.]),
            (Action::Next, [x + 52., y, 44., 48.]),
            (Action::Hide, [2. * x - 342., y, 201., 48.]),
            (Action::Exit, [2. * x - 136., y, 96., 48.]),
        ]
    }
}

pub(super) const DISPLAY: [Action; 4] = [
    Action::Display(Display::Auto),
    Action::Display(Display::Pinned),
    Action::Display(Display::Hidden),
    Action::Prompts,
];

pub(super) fn camera_rows([x, y, w, _]: Rect, c: &Controls) -> impl Iterator<Item = (usize, Camera, Rect, Rect)> {
    Camera::PRESETS.into_iter().enumerate().map(move |(i, camera)| {
        let top = y + 70. + 47. * i as f64;
        let key = if c.rebinding == Some(i) { 106. } else { 44. };
        let row = [x + 20., top, w - 40. - if c.pad { 0. } else { key }, 47.];
        (i, camera, row, [x + w - 20. - key, top, key, 47.])
    })
}

pub(super) fn settings([x, y, w, _]: Rect) -> impl Iterator<Item = (usize, Action, Rect)> {
    DISPLAY
        .into_iter()
        .enumerate()
        .map(move |(i, action)| (i, action, [x + 20., y + 70. + 53. * i as f64, w - 40., 53.]))
}

/// The scoreboard groups teammates even when the match interleaves them.
pub(super) fn players_in_order(players: &[WatchPlayer]) -> Vec<&WatchPlayer> {
    let mut group: Vec<_> = players.iter().collect();
    if group.iter().all(|p| p.rect.is_some_and(|[_, _, w, h]| w > 0. && h > 0.)) {
        group.sort_by(|a, b| a.rect.unwrap_or_default()[0].total_cmp(&b.rect.unwrap_or_default()[0]));
    } else {
        // Before the scoreboard fades in, follow UI_IGv3_Scoreboard's big_sides.
        // Teams 0 and 2 sit left of the clock. In a free-for-all each slot has its own team.
        group.sort_by_key(|p| (p.team % 2, p.team, p.slot));
    }
    group
}

pub(super) fn stat_header([x, y, w, _]: Rect, count: usize, i: usize) -> Rect {
    if count > 2 {
        [x + 157. + 57. * i as f64, y, 57., 76.]
    } else {
        let width = w / 2.;
        [x + width * i as f64, y + 43., width, 60.]
    }
}

pub(super) fn targets(r: Rect, players: &[WatchPlayer]) -> impl Iterator<Item = (Camera, Rect)> {
    let [x, y, _, h] = r;
    let mut items = vec![(Camera::Match, [x + 7., y, 81., h])];
    let mut left = x + 88.;
    let mut team = None;
    for p in players_in_order(players) {
        if team.is_some_and(|t| t != p.team) {
            left += 12.;
        }
        items.push((Camera::Follow(p.slot), [left, y, 65., h]));
        left += 65.;
        team = Some(p.team);
    }
    items.into_iter()
}

/// The larger comparison uses its top-left cell for the title and puts the close tab outside the last portrait.
pub(super) fn stats_close([x, y, w, _]: Rect, count: usize) -> Rect {
    if count > 2 { [x + w - 5., y, 44., 44.] } else { [x + 205., y, 44., 44.] }
}

fn panel_hit(c: &Controls, players: &[WatchPlayer], r: Rect, point: [f64; 2]) -> Action {
    let [x, y, w, h] = r;
    if c.panel != Some(Panel::Stats) && inside([x + w - 61., y + 10., 50., 50.], point) {
        return Action::Back;
    }
    match c.panel {
        Some(Panel::Cameras) => {
            for (i, camera, row, key) in camera_rows(r, c) {
                if inside(row, point) {
                    return Action::Camera(camera);
                }
                if !c.pad && inside(key, point) {
                    return Action::Bind(i);
                }
            }
            if !c.pad && inside([x + w - 125., y + h - 55., 105., 55.], point) {
                return if c.rebinding.is_some() { Action::Back } else { Action::ResetKeys };
            }
        }
        Some(Panel::Stats) => {
            for (i, p) in players_in_order(players).iter().enumerate() {
                if inside(stat_header(r, players.len(), i), point) {
                    return Action::Camera(Camera::Follow(p.slot));
                }
            }
        }
        Some(Panel::Display) => {
            for (_, action, row) in settings(r) {
                if inside(row, point) {
                    return action;
                }
            }
        }
        None => {}
    }
    Action::None
}

/// Map client pixels to the same controls drawn in `draw`. Portrait rectangles are already in pixels.
pub fn hit(
    controls: &Controls,
    players: &[WatchPlayer],
    size: [u32; 2],
    bottom: bool,
    point: [f64; 2],
) -> Option<Action> {
    if controls.is_hidden() || controls.leaving {
        return None;
    }
    let layout = Layout::new(controls, players, size, bottom);
    let at = point.map(|v| v / layout.scale);
    for (action, r) in layout.dock() {
        if inside(r, at) {
            return Some(action);
        }
    }
    if let Some(r) = layout.panel
        && controls.panel == Some(Panel::Stats)
        && inside(stats_close(r, players.len()), at)
    {
        return Some(Action::Back);
    }
    if let Some(r) = layout.panel
        && inside(r, at)
    {
        return Some(panel_hit(controls, players, r, at));
    }
    if let Some(r) = layout.targets
        && inside(r, at)
    {
        return Some(
            targets(r, players)
                .find(|(_, bounds)| inside(*bounds, at))
                .map_or(Action::None, |(camera, _)| Action::Camera(camera)),
        );
    }
    players.iter().find(|p| p.rect.is_some_and(|r| inside(r, point))).map(|p| Action::Camera(Camera::Follow(p.slot)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::input::MenuInput;

    #[test]
    fn the_camera_strip_groups_the_same_teammates_during_countdown() {
        let players: Vec<_> =
            (0..6).map(|slot| WatchPlayer { slot, team: (slot % 3) as u8, ..Default::default() }).collect();
        let actual: Vec<_> = players_in_order(&players).iter().map(|p| p.slot).collect();
        assert_eq!(actual, [0, 3, 2, 5, 1, 4]);
    }

    #[test]
    fn centered_switch_and_scoreboard_use_the_same_pixels_as_the_pointer() {
        let mut controls = Controls::default();
        let players = [
            WatchPlayer { slot: 2, rect: Some([212., 650., 50., 56.]), ..Default::default() },
            WatchPlayer { slot: 1, rect: Some([900., 650., 50., 56.]), ..Default::default() },
            WatchPlayer { slot: 0, rect: Some([403., 650., 50., 56.]), ..Default::default() },
        ];
        let at = |c: &Controls, x, y| hit(c, &players, [1600, 720], true, [x, y]);
        controls.versus_card = true;
        assert_eq!(at(&controls, 800., 40.), None);
        assert_eq!(at(&controls, 240., 680.), None);
        controls.versus_card = false;
        assert_eq!(at(&controls, 741., 40.), Some(Action::Previous));
        assert_eq!(at(&controls, 800., 40.), Some(Action::Panel(Panel::Cameras)));
        assert_eq!(at(&controls, 859., 40.), Some(Action::Next));
        assert_eq!(at(&controls, 240., 680.), Some(Action::Camera(Camera::Follow(2))));
        controls.panel = Some(Panel::Stats);
        assert_eq!(at(&controls, 179., 103.), Some(Action::Camera(Camera::Follow(2))));
        assert_eq!(at(&controls, 225., 103.), Some(Action::Camera(Camera::Follow(0))));
        assert_eq!(at(&controls, 315., 93.), Some(Action::Back));
        controls.panel = Some(Panel::Cameras);
        assert_eq!(at(&controls, 285., 150.), Some(Action::Bind(0)));
        assert_eq!(at(&controls, 110., 150.), Some(Action::Camera(Camera::Match)));
        let click = |c: &mut Controls, x, y| {
            let input = [
                MenuInput::MouseMove { x, y },
                MenuInput::MouseButton { button: 0, down: true },
                MenuInput::MouseButton { button: 0, down: false },
            ];
            c.frame(&input, 1., players.len(), |c, [x, y]| at(c, x, y))
        };
        assert!(!click(&mut controls, 285., 150.));
        assert_eq!(controls.rebinding, Some(0));
        assert!(!click(&mut controls, 270., 490.));
        assert_eq!(controls.rebinding, None);
        assert!(!click(&mut controls, 240., 680.));
        assert_eq!(controls.camera, Camera::Follow(2));
        assert!(!click(&mut controls, 800., 40.));
        assert_eq!(controls.panel, Some(Panel::Cameras));
        assert!(!click(&mut controls, 110., 150.));
        assert_eq!(controls.camera, Camera::Match);
        assert!(!click(&mut controls, 1400., 40.));
        assert_eq!(at(&controls, 800., 40.), None);
    }
}
