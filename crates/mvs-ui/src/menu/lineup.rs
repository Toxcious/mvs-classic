//! The lineup shared by spectators and players whose fighters do not fit the pre-match scene.
//! Keep the cards in presentation order, but accept picks and loadouts by their original selection index.
mod card;
mod plan;
mod portrait;

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text::{self as words, lineup as labels};
use crate::menu::screens::pre_match::header::{SCALE, line, place};
use crate::menu::screens::stage_select::tree::{alpha, col, panel, picture, pt};
use crate::menu::widgets::{controls::wd, end_of_game::MR_TEAM_N};
use crate::slate::{HAlign, Margin, Vis, WidgetId};

use self::card::Card;
use self::portrait::Portrait;

type Rect = [f64; 4];
const WHITE: Rgba = [1.; 4];
const GOLD: u32 = 0xffdd39;
const INK: u32 = 0x0b152d;
const PICTURES: &str = "lineup";

/// Display name and full pose for a fighter outside the lineup, with the same variant and package fallbacks.
pub(crate) fn fighter_art(
    view: &crate::menu::view::MenuView,
    key: &str,
    skin: Option<&str>,
) -> Option<(String, String)> {
    Portrait::of(view, Some(key), skin).map(|p| (p.fighter, p.tex))
}

#[derive(Debug)]
pub(crate) struct Player {
    pub sel: usize,
    pub team: u8,
    pub name: String,
    pub color: Rgba,
    pub bot: bool,
    pub level: Option<u32>,
    pub local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Fighters,
    FaceOff,
    Perks,
    Reveal,
    CatchUp,
}

impl Phase {
    fn perks_visible(self) -> bool {
        matches!(self, Self::Perks | Self::Reveal)
    }

    fn choosing(self) -> bool {
        matches!(self, Self::Fighters | Self::Perks)
    }
}

#[derive(Debug)]
pub(crate) struct Lineup {
    cards: Vec<Card>,
    counts: Vec<usize>,
    bands: Vec<Band>,
    vs: Option<WidgetId>,
    ffa: bool,
    player: bool,
    phase: Phase,
}

#[derive(Debug)]
struct Band {
    root: WidgetId,
    name: WidgetId,
}

/// Preserve the order of the first appearance of each team. A player's view can lead with their team
/// while a spectator sees the lobby order, even when the match slots alternate between teams.
fn groups(players: &[Player], ffa: bool) -> Vec<Vec<&Player>> {
    let mut groups: Vec<Vec<&Player>> = Vec::new();
    for p in players {
        if let Some(group) = groups.iter_mut().find(|g| ffa || g[0].team == p.team) {
            group.push(p);
        } else {
            groups.push(vec![p]);
        }
    }
    groups
}

impl Lineup {
    /// The caller provides a 2560 × 1440 Slate canvas and the heading and actions around it.
    pub(crate) fn new(cx: &mut Cx<'_>, board: WidgetId, players: &[Player], ffa: bool, phase: Phase) -> Self {
        let player = players.iter().any(|p| p.local);
        let mut cards = Vec::with_capacity(players.len());
        let mut counts = Vec::new();
        let mut bands = Vec::new();
        for group in groups(players, ffa) {
            counts.push(group.len());
            for p in &group {
                cards.push(Card::new(cx, board, p, ffa, player));
            }
            if !ffa {
                bands.push(Band::new(cx, board, group[0]));
            }
        }
        let vs = (bands.len() == 2).then(|| {
            // UI_DetailedText_VS_PM.Text. Only its letters and outline sit between the two teams.
            let s = cx.view.game_text("A23F333A4142AF122D2C009CD99BCC22").to_string();
            let id = line(cx, board, [0.; 4], &s, 90., col(0xfffef0), HAlign::Center);
            let w = wd(cx, id);
            w.outline = 3.5 * SCALE;
            w.outline_color = col(0x101734);
            w.shadow_offset = [0., 6. * SCALE];
            w.letter_spacing = -40.;
            id
        });
        let mut out = Self { cards, counts, bands, vs, ffa, player, phase };
        out.phase(cx, phase, false);
        out
    }

    pub(crate) fn phase(&mut self, cx: &mut Cx<'_>, phase: Phase, compact: bool) {
        self.phase = phase;
        let p = plan::plan(&self.counts, self.ffa, phase, compact, self.player);
        let duel = !self.ffa && self.counts == [1, 1];
        for (c, rect) in self.cards.iter().zip(p.cards) {
            c.place(cx, rect, phase, duel);
        }
        for (band, [x, y, w, h]) in self.bands.iter().zip(p.bands) {
            at(cx, band.root, [x, y, w, h]);
            label(cx, band.name, [17., 0., w - 34., h], 25.);
        }
        if let (Some(vs), Some(r)) = (self.vs, p.vs) {
            label(cx, vs, r, 0.8 * r[2]);
        }
    }

    pub(crate) fn set_pick(&mut self, cx: &mut Cx<'_>, sel: usize, character: Option<&str>, skin: Option<&str>) {
        let Some(c) = self.cards.iter_mut().find(|c| c.sel == sel) else { return };
        let pick = Portrait::of(cx.view, character, skin);
        c.set_pick(cx, pick);
        // Replace the previous set on every preview. Keeping every variant in a long selection session
        // would retain full-size portraits the spectator no longer sees.
        cx.view.hold_pictures(PICTURES, self.cards.iter().filter_map(Card::texture));
    }

    pub(crate) fn release(&self, cx: &mut Cx<'_>) {
        cx.view.release_pictures(PICTURES);
    }

    pub(crate) fn ready(&self, cx: &mut Cx<'_>, sel: usize, ready: bool) {
        if let Some(c) = self.cards.iter().find(|c| c.sel == sel) {
            c.ready(cx, self.phase, ready);
        }
    }

    /// The loadout's four slots in display order, signature first. Missing or undisclosed perks keep their diamond.
    pub(crate) fn perks(&self, cx: &mut Cx<'_>, sel: usize, ids: &[Option<String>]) {
        if let Some(c) = self.cards.iter().find(|c| c.sel == sel) {
            c.perks(cx, ids);
        }
    }

    /// The reveal's interactors use the exact same canvas slots as the perk pictures.
    pub(crate) fn slots(&self) -> impl Iterator<Item = (usize, usize, WidgetId)> + '_ {
        self.cards.iter().flat_map(|c| c.slots())
    }

    pub(crate) fn focus(&self, cx: &mut Cx<'_>, active: Option<(usize, usize)>) {
        for c in &self.cards {
            c.focus(cx, active.filter(|&(sel, _)| sel == c.sel).map(|(_, i)| i));
        }
    }

    pub(crate) fn enter(&self, cx: &mut Cx<'_>, progress: impl Fn(usize) -> f64) {
        for (i, c) in self.cards.iter().enumerate() {
            let t = progress(i);
            let w = wd(cx, c.root);
            w.opacity = t;
            w.transform.translation = [0., 50. * (1. - t)];
        }
        let mut first = 0;
        for (band, count) in self.bands.iter().zip(&self.counts) {
            wd(cx, band.root).opacity = progress(first);
            first += count;
        }
    }
}

impl Band {
    fn new(cx: &mut Cx<'_>, board: WidgetId, player: &Player) -> Self {
        let root = canvas(cx, board, "LineupTeam");
        for (offset, color) in [(4., alpha(col(INK), 0.45)), (0., player.color)] {
            let bg = image(cx, root, None, color);
            fill(cx, bg);
            let t = &mut wd(cx, bg).transform;
            t.shear = [-6., 0.];
            t.translation[1] = offset * SCALE;
        }
        let s = cx.view.game_text(MR_TEAM_N).replace("{id}", &(u16::from(player.team) + 1).to_string());
        let name = line(cx, root, [0.; 4], &s, 25., WHITE, HAlign::Left);
        wd(cx, name).upper = true;
        Self { root, name }
    }
}

fn canvas(cx: &mut Cx<'_>, parent: WidgetId, name: &str) -> WidgetId {
    let w = panel(cx, "CanvasPanel", name);
    place(cx, parent, w, [0.; 4]);
    w
}

fn image(cx: &mut Cx<'_>, parent: WidgetId, tex: Option<&str>, tint: Rgba) -> WidgetId {
    let id = picture(cx, "LineupArt", tex, [1.; 2], tint);
    place(cx, parent, id, [0.; 4]);
    id
}

fn fill(cx: &mut Cx<'_>, id: WidgetId) {
    let x = wd(cx, id);
    x.anchors = [0., 0., 1., 1.];
    x.offsets = Margin::default();
}

fn at(cx: &mut Cx<'_>, id: WidgetId, rect: Rect) {
    let [l, t, r, b] = rect.map(|v| SCALE * v);
    wd(cx, id).offsets = Margin { l, t, r, b };
}

fn visible(cx: &mut Cx<'_>, w: WidgetId, show: bool) {
    wd(cx, w).vis = if show { Vis::HitTestInvisible } else { Vis::Collapsed };
}

fn label(cx: &mut Cx<'_>, id: WidgetId, r: Rect, px: f64) {
    let fit = cx.view.tree().widget(id).parent.expect("a lineup line has a ScaleBox");
    at(cx, fit, r);
    wd(cx, id).font_size = pt(px * SCALE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_slots_keep_their_team_and_free_for_all_keeps_the_match_order() {
        let players: Vec<_> = [2, 0, 1, 2, 0, 1]
            .into_iter()
            .enumerate()
            .map(|(sel, team)| Player {
                sel,
                team,
                name: String::new(),
                color: WHITE,
                bot: false,
                level: None,
                local: sel == 0,
            })
            .collect();
        let order = |ffa| {
            groups(&players, ffa).into_iter().map(|g| g.iter().map(|p| p.sel).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(order(false), [vec![0, 3], vec![1, 4], vec![2, 5]]);
        assert_eq!(order(true), [vec![0, 1, 2, 3, 4, 5]]);
    }
}
