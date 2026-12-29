//! Local Play perk selection. The four saved slots belong to the controller,
//! independently of where the fighter's card is on the board.
use super::{Cx, lobby::Seat};
use crate::bundle::{FighterPerks, PerkInfo};
use crate::menu::input::LocalInput;
use crate::menu::lobby::loadout::simulate_perk_unlock;

pub(super) type Rect = [f64; 4];
pub(super) const AUTO: Rect = [825., 917., 255., 68.];
pub(super) const CLEAR: Rect = [1100., 917., 246., 68.];
pub(super) const DONE: Rect = [1370., 917., 350., 68.];

pub(super) fn tab(i: usize) -> Rect {
    [196. + 384. * i as f64, 201., 374., 112.]
}

#[derive(Debug)]
pub(super) struct Tile {
    pub perk: PerkInfo,
    pub rect: Rect,
    pub ally: bool,
}

#[derive(Debug)]
pub(super) struct Picker {
    pub owner: usize,
    pub tiles: Vec<Tile>,
    pub focus: usize,
    pub slot: usize,
    pub hover: Option<[f64; 2]>,
    pub rows: Vec<std::ops::Range<usize>>,
    defaults: [String; 4],
    held: [i8; 2],
    delay: f64,
}

pub(super) fn inside([x, y, w, h]: Rect, [u, v]: [f64; 2]) -> bool {
    (x..x + w).contains(&u) && (y..y + h).contains(&v)
}

/// A fresh seat and Auto Equip use the same four slots. Packages already put
/// their signature first, including the renamed signature of a variant.
pub(super) fn default_perks(cx: &Cx<'_>, key: &str, data: &FighterPerks) -> [String; 4] {
    let unlocked;
    let ids = if mvs_data::is_package_key(key) {
        &data.recommended
    } else {
        let Some(menu) = cx.view.bundle.menu.as_ref() else { return Default::default() };
        unlocked = simulate_perk_unlock(menu, key, 8);
        &unlocked
    };
    std::array::from_fn(|j| {
        ids.get(j)
            .and_then(|id| crate::menu::widgets::perks::perk_info(cx.view, id))
            .map(|p| p.slug.clone())
            .unwrap_or_default()
    })
}

impl Picker {
    pub fn new(cx: &Cx<'_>, owner: usize, seats: &[Seat], i: usize) -> Option<Self> {
        let seat = &seats[i];
        let key = cx.view.local_roster()[seat.fighter?].fighter.as_ref()?;
        let data = cx.view.fighters().get(key)?.perks.as_ref()?;
        let defaults = default_perks(cx, key, data);
        let mut tiles = Vec::new();
        let mut rows = Vec::new();
        for cat in [3, 0, 1, 2] {
            let start = tiles.len();
            for id in data.lists.get(cat).into_iter().flatten() {
                let Some(perk) = crate::menu::widgets::perks::perk_info(cx.view, id) else { continue };
                let ally = cx.prefs.local_play.team_style == 1
                    && seats
                        .iter()
                        .enumerate()
                        .any(|(j, s)| i != j && s.locked && s.team == seat.team && s.perks.contains(&perk.slug));
                tiles.push(Tile { perk: perk.clone(), rect: [0.; 4], ally });
            }
            for first in (start..tiles.len()).step_by(10) {
                rows.push(first..(first + 10).min(tiles.len()));
            }
        }
        if tiles.is_empty() {
            return None;
        }
        let height = 548. / rows.len() as f64;
        for (r, row) in rows.iter().enumerate() {
            let step = 81.6_f64.min(height);
            for (j, t) in tiles[row.clone()].iter_mut().enumerate() {
                t.rect = [404. + j as f64 * step, 335. + (r as f64 + 0.5) * height - step / 2., step, step];
            }
        }
        let mut picker = Self { owner, tiles, rows, defaults, slot: 0, focus: 0, hover: None, held: [0; 2], delay: 0. };
        picker.select_slot(seat, 0);
        Some(picker)
    }

    fn select_slot(&mut self, seat: &Seat, slot: usize) {
        self.slot = slot;
        if let Some(i) = self
            .tiles
            .iter()
            .position(|t| t.perk.slug == seat.perks[slot])
            .or_else(|| self.tiles.iter().position(|t| (t.perk.category == 3) == (slot == 0)))
        {
            self.focus = i;
        }
    }

    pub fn target(&self, seat: &Seat) -> usize {
        let p = &self.tiles[self.focus].perk;
        if p.category == 3 {
            return 0;
        }
        seat.perks.iter().position(|s| s == &p.slug).unwrap_or(self.slot.max(1))
    }

    fn equip(&mut self, seat: &mut Seat) {
        let s = self.target(seat);
        let p = &self.tiles[self.focus].perk;
        if seat.perks[s] == p.slug {
            seat.perks[s].clear();
            self.slot = s;
        } else {
            seat.perks[s].clone_from(&p.slug);
            self.slot = 1 + s % 3;
        }
    }

    fn navigate(&mut self, axis: [f64; 2], dt: f64) {
        let [x, y] = axis;
        let dir = if x.abs() > y.abs() {
            [x.signum() as i8, 0]
        } else if y != 0. {
            [0, y.signum() as i8]
        } else {
            [0, 0]
        };
        self.delay -= dt;
        let fresh = dir != self.held;
        self.held = dir;
        if dir == [0, 0] || (!fresh && self.delay > 0.) {
            return;
        }
        self.hover = None;
        self.delay = if fresh { 0.32 } else { 0.12 };
        let r = self.rows.iter().position(|row| row.contains(&self.focus)).unwrap_or(0);
        let row = &self.rows[r];
        if dir[0] != 0 {
            self.focus =
                row.start + ((self.focus - row.start) as i32 + i32::from(dir[0])).rem_euclid(row.len() as i32) as usize;
        } else {
            let next = &self.rows[(r as i32 + i32::from(dir[1])).rem_euclid(self.rows.len() as i32) as usize];
            self.focus = (next.start + self.focus - row.start).min(next.end - 1);
        }
    }

    /// Done and Back both keep the current loadout, like the other player editors.
    pub fn update(&mut self, seat: &mut Seat, k: LocalInput, dt: f64) -> bool {
        if k.back || k.start || k.perks {
            return true;
        }
        self.navigate(k.axis, dt);
        if k.prev || k.next {
            self.select_slot(seat, (self.slot + if k.next { 1 } else { 3 }) % 4);
            self.hover = None;
        }
        if let Some(pos) = k.mouse {
            self.hover = Some(pos);
            if let Some(j) = self.tiles.iter().position(|t| inside(t.rect, pos)) {
                self.focus = j;
                if k.click {
                    self.equip(seat);
                }
            } else if k.click {
                if let Some(s) = (0..4).find(|&s| inside(tab(s), pos)) {
                    self.select_slot(seat, s);
                } else if inside(DONE, pos) {
                    return true;
                } else if inside(AUTO, pos) {
                    seat.perks.clone_from(&self.defaults);
                    self.select_slot(seat, 0);
                } else if inside(CLEAR, pos) {
                    seat.perks = Default::default();
                    self.select_slot(seat, 0);
                }
            }
        }
        if k.options {
            seat.perks.clone_from(&self.defaults);
            self.select_slot(seat, 0);
        }
        if k.rules {
            seat.perks = Default::default();
            self.select_slot(seat, 0);
        }
        if k.accept {
            self.equip(seat);
        }
        false
    }
}
