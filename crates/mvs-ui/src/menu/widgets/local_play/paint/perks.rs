//! Perk tiles, current loadout and the selected perk's effect, all in one panel.
use super::super::picker::{AUTO, CLEAR, DONE, Picker, Tile, inside, tab};
use super::*;
use crate::menu::widgets::perks::{T_CATEGORY, T_ON_STACKED, T_STACKED};
use crate::slate::Justify;

const COLORS: [u32; 4] = [0xff7185, 0x55bcff, 0x61e5b3, GOLD];

impl Frame<'_, '_> {
    fn diamond(&mut self, x: f64, y: f64, d: f64, c: Rgba) {
        let s = d * std::f64::consts::FRAC_1_SQRT_2;
        let id = self.image([x - s / 2., y - s / 2., s, s], None, c);
        wd(self.cx, id).transform.angle = 45.;
    }

    fn perk_icon(&mut self, t: &Tile, x: f64, y: f64, d: f64) {
        self.diamond(x, y, d, col(COLORS[t.perk.category.min(3) as usize]));
        if let Some(icon) = &t.perk.icon {
            self.image([x - d / 2., y - d / 2., d, d], Some(icon), WHITE);
            self.paint.textures.push(icon.clone());
        }
    }

    fn description(&mut self, r: Rect, s: &str) {
        // The bundle stores rich text with colour spans. Keep the localized wording.
        let mut tag = false;
        let plain: String = s
            .chars()
            .filter(|&ch| match ch {
                '<' => {
                    tag = true;
                    false
                }
                '>' => {
                    tag = false;
                    false
                }
                _ => !tag,
            })
            .collect();
        self.label(r, plain.trim(), 27., WHITE);
        let (_, id) = self.paint.layers[self.paint.used - 1].label.unwrap();
        let w = wd(self.cx, id);
        w.upper = false;
        w.wrap_at = r[2] * self.layout.scale;
        w.justify = Justify::Center;
        w.typeface = Some("Norms-Bold".into());
    }

    pub(super) fn perk_picker(&mut self, p: &Picker) {
        let Some(i) = self.board.index(p.owner) else { return };
        let seat = &self.board.seats[i];
        let Some(entry) = seat.fighter.map(|f| &self.cx.view.local_roster()[f]) else { return };
        let name = entry.display_name.clone();
        let portrait = seat.skin.as_ref().map(|s| &s.icon).filter(|s| !s.is_empty()).unwrap_or(&entry.portrait).clone();
        let pad = self.cx.view.manager.last_interaction_type[p.owner] == 0;
        let accent = player_color(p.owner);
        self.image(self.layout.backdrop(), None, alpha(col(NAVY), 0.83));
        self.shadow([162., 75., 1596., 940.]);
        self.image([162., 75., 1596., 940.], None, col(0x101f46));
        let header = [162., 75., 1596., 105.];
        self.image(header, None, col(0x293968));
        self.plate([184., 94., 96., 70.], accent);
        self.label([184., 94., 96., 70.], &words::player(p.owner), 42., col(NAVY));
        self.image([291., 91., 89., 89.], Some(&portrait), WHITE);
        self.paint.textures.push(portrait);
        self.label([392., 88., 460., 83.], &name, 47., WHITE);
        let title = self.beta(beta_text::EDIT_PERKS);
        self.label([1370., 88., 350., 83.], &title, 43., WHITE);
        let categories = T_CATEGORY.map(|k| self.beta(k));
        let empty = self.beta(beta_text::EMPTY);
        for (s, slug) in seat.perks.iter().enumerate() {
            let [x, y, w, h] = tab(s);
            let active = p.target(seat) == s;
            let perk = p.tiles.iter().find(|t| t.perk.slug == *slug);
            let c = if s == 0 { col(GOLD) } else { col(MINT) };
            let hot = p.hover.is_some_and(|pos| inside(tab(s), pos));
            self.image(tab(s), None, col(if active || hot { 0x394f84 } else { 0x202f58 }));
            if active {
                self.image([x, y + h - 6., w, 6.], None, c);
            }
            if let Some(t) = perk {
                self.perk_icon(t, x + 57., y + 55., 68.);
            } else {
                self.diamond(x + 57., y + 55., 72., col(NAVY));
                self.label([x + 21., y + 19., 72., 72.], "+", 40., c);
            }
            let caption = if s == 0 { categories[3].clone() } else { format!("{:02}", s) };
            self.label([x + 110., y + 14., w - 124., 32.], &caption, 23., c);
            self.label([x + 110., y + 43., w - 124., 48.], perk.map_or(&empty, |t| &t.perk.name), 28., WHITE);
        }
        let t = &p.tiles[p.focus];
        let color = col(COLORS[t.perk.category.min(3) as usize]);
        let equipped = seat.perks.contains(&t.perk.slug);
        let height = 548. / p.rows.len() as f64;
        for (row, range) in p.rows.iter().enumerate() {
            let y = 335. + row as f64 * height;
            let cat = p.tiles[range.start].perk.category.min(3) as usize;
            let tint = col(COLORS[cat]);
            if row == 0 || p.tiles[range.start - 1].perk.category != cat as u32 {
                let band = height
                    * p.rows[row..].iter().take_while(|r| p.tiles[r.start].perk.category == cat as u32).count() as f64;
                self.image([196., y + 3., 1028., band - 6.], None, col(0x172b56));
                self.image([196., y + 3., 6., band - 6.], None, tint);
                self.label([213., y, 174., band], &categories[cat], 28., tint);
            }
            for j in range.clone() {
                let tile = &p.tiles[j];
                let [l, top, d, _] = tile.rect;
                let x = l + d / 2.;
                let y = top + d / 2.;
                let active = j == p.focus;
                let used = seat.perks.iter().position(|v| *v == tile.perk.slug);
                let rim = if active {
                    WHITE
                } else if used.is_some() {
                    col(MINT)
                } else {
                    [0.; 4]
                };
                self.diamond(x, y, d * 0.91, rim);
                self.diamond(x, y, d * 0.8, if active || used.is_some() { col(NAVY) } else { [0.; 4] });
                self.perk_icon(tile, x, y, d * 0.72);
                if let Some(slot) = used {
                    let tag = [x + d * 0.12, y + d * 0.11, 26., 23.];
                    self.plate(tag, col(MINT));
                    self.label(tag, if slot == 0 { "S" } else { ["", "1", "2", "3"][slot] }, 19., col(NAVY));
                }
                if tile.ally {
                    self.diamond(x - d * 0.3, y + d * 0.26, 16., accent);
                }
            }
        }
        self.image([1246., 338., 476., 542.], None, col(0x202f58));
        self.image([1246., 338., 476., 5.], None, color);
        self.perk_icon(t, 1484., 433., 116.);
        self.label([1265., 514., 438., 57.], &t.perk.name, 36., WHITE);
        let stacked = !t.perk.stacked.is_empty();
        self.description([1272., 574., 424., if stacked { 125. } else { 257. }], &t.perk.description);
        if stacked {
            let tag = if t.ally && equipped {
                self.beta(T_STACKED)
            } else if t.ally {
                words::ALLY.to_owned()
            } else {
                self.beta(T_ON_STACKED)
            };
            self.plate([1344., 710., 280., 38.], color);
            self.label([1344., 710., 280., 38.], &tag, 23., col(NAVY));
            self.description([1272., 757., 424., 108.], &t.perk.stacked);
        }
        let keys = if pad { ["LB / RB", "A", "Y", "View", "Start"] } else { ["Q / E", "V", "Y", "Tab", "G"] };
        let toggle = self.beta(if equipped { beta_text::REMOVE } else { beta_text::EQUIP });
        let [clear, done] = [beta_text::CLEAR, beta_text::DONE].map(|k| self.beta(k));
        for (x, key, label) in [(196., keys[0], words::SLOT), (510., keys[1], toggle.as_str())] {
            self.prompt([x, 917., 275., 68.], key, pad, label, if key == keys[0] { 154. } else { 100. }, WHITE);
        }
        for (r, key, label) in
            [(AUTO, keys[2], words::RECOMMEND), (CLEAR, keys[3], clear.as_str()), (DONE, keys[4], done.as_str())]
        {
            let hot = p.hover.is_some_and(|pos| inside(r, pos));
            if r == DONE {
                self.primary(r, hot, true);
            } else {
                self.secondary(r, hot, true);
            }
            self.prompt(r, key, pad, label, if r == DONE { 70. } else { 134. }, WHITE);
        }
        if let Some(pos) = p.hover {
            self.pointer(p.owner, pos);
        }
    }
}
