//! Large custom-game lineups use the spectator's cards, with the local player's team first.
//! Keep the 3D scene's timing, the live perk editor and the final handoff to the map.

use mvs_view::skins::team_index_palette;

use super::header::{Header, Labels, line};
use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text;
use crate::menu::lineup::{Lineup, Phase, Player};
use crate::menu::screens::stage_select::tree::{FACE_NAME, col, flat, panel};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::color_for_index;
use crate::menu::widgets::controls::{interactor, wd};
use crate::menu::widgets::perks::{Perk, PerksLoadout, perk_data, validated_perk_ordering};
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

mod inspect;
use inspect::Inspection;

const DIM: f64 = 0.61;
const DIP: f64 = 0.92;
const SETTLE_S: f64 = 0.4;
const CARD_IN_S: f64 = 0.3;
const STAGGER_S: f64 = 0.04;
const REVEAL_DIM: f64 = 0.35;
const REVEAL_FADE_S: f64 = 1.0;
/// Seq_Clash and Seq_Clash_FFA_New: the banners' BannerMask, the slants' OffsetX, then Fade to black.
const BANNERS_OUT_S: [f64; 2] = [2.1, 2.25];
const WHITE_S: [f64; 2] = [2.1, 2.5];
const BLACK_S: [f64; 2] = [2.5, 62800.0 / 24000.0];

#[derive(Debug)]
pub struct CardRow {
    root: WidgetId,
    dim: WidgetId,
    white: WidgetId,
    board: WidgetId,
    header: Header,
    clock: WidgetId,
    timer: WidgetId,
    lineup: Lineup,
    count: usize,
    /// The page's other widgets and their opacity when the map's reveal started.
    page: Vec<(WidgetId, f64)>,
    inspect: Option<Inspection>,
    /// Mirror the editor on the local card without changing the saved or submitted choices.
    preview: [Option<String>; 4],
}

fn layer(cx: &mut Cx<'_>, root: WidgetId, w: WidgetId) {
    wd(cx, w).h_align = HAlign::Fill;
    wd(cx, w).v_align = VAlign::Fill;
    cx.view.tree_mut().add(root, w);
}

impl CardRow {
    pub(super) fn new(
        cx: &mut Cx<'_>,
        under: WidgetId,
        state: WidgetId,
        players: &[Player],
        labels: Labels<'_>,
        ffa: bool,
    ) -> Self {
        let canvas = cx.view.tree().widget(under).parent.expect("the scene's cards sit in the screen's canvas");
        let root = panel(cx, "Overlay", "BigMatchCards");
        wd(cx, root).anchors = [0., 0., 1., 1.];
        wd(cx, root).offsets = Margin::default();
        let dim = flat(cx, "BigMatchCardsDim", [1.; 2], col(0x0b1c48));
        layer(cx, root, dim);
        let white = flat(cx, "BigMatchCardsWhite", [1.; 2], [1.; 4]);
        wd(cx, white).opacity = 0.;
        layer(cx, root, white);
        let board = panel(cx, "CanvasPanel", "BigMatchCardBoard");
        layer(cx, root, board);
        let header = Header::new(cx, board, labels, players, ffa);
        // The collection's Fighters heading.
        let title = cx.view.game_text("5FFAD569440C4B371EB440BC2D10A1F0").to_owned();
        header.title(cx, &title, false);
        let clock = line(cx, header.root, [955., 79., 200., 62.], "", 42., [1.; 4], HAlign::Center);
        wd(cx, clock).typeface = Some(FACE_NAME.into());
        wd(cx, clock).vis = Vis::Collapsed;
        let timer = cx.view.tree().find_in(state, "timerLabel");
        // UI_PM_StateInfo still owns the timer, warning sounds and expiry event.
        wd(cx, state).opacity = 0.;
        let lineup = Lineup::new(cx, board, players, ffa, Phase::FaceOff);
        // Keep the screen's lower gradient (VerticalBox_1) behind the cards,
        // and leave the perk editor in front of them.
        let at = cx.view.tree().widget(canvas).children.iter().position(|&w| w == under);
        MenuView::add_child(cx, canvas, root, at);
        Self {
            root,
            dim,
            white,
            board,
            header,
            clock,
            timer,
            lineup,
            count: players.len(),
            page: Vec::new(),
            inspect: None,
            preview: Default::default(),
        }
    }

    pub(super) fn pick(&mut self, cx: &mut Cx<'_>, sel: usize, fighter: Option<&str>, skin: &str) {
        self.lineup.set_pick(cx, sel, fighter, (!skin.is_empty()).then_some(skin));
    }

    pub const CUT_S: f64 = 0.2;

    /// The screen darkens before the scene cuts. Stagger the team's cards as it settles.
    pub fn enter(&self, cx: &mut Cx<'_>, t: f64) -> bool {
        let out = |k: f64| 1.0 - (1.0 - k).powi(3);
        let dim = if t < Self::CUT_S {
            DIP * out(t / Self::CUT_S)
        } else {
            let k = ((t - Self::CUT_S) / SETTLE_S).clamp(0.0, 1.0);
            DIP + (DIM - DIP) * k * k * (3.0 - 2.0 * k)
        };
        wd(cx, self.dim).opacity = dim;
        let card_at = |i: usize| out(((t - Self::CUT_S - i as f64 * STAGGER_S) / CARD_IN_S).clamp(0.0, 1.0));
        self.lineup.enter(cx, card_at);
        wd(cx, self.header.root).opacity = card_at(0);
        let last = self.count.saturating_sub(1) as f64 * STAGGER_S + CARD_IN_S;
        t < Self::CUT_S + SETTLE_S.max(last)
    }

    /// Compact cards beside the open editor. Once locked only the local loadout is visible.
    pub(super) fn perk_phase(&mut self, cx: &mut Cx<'_>, picking: bool, title: &str) {
        self.lineup.phase(cx, Phase::Perks, picking);
        self.header.title(cx, title, picking);
        wd(cx, self.clock).vis = if picking { Vis::HitTestInvisible } else { Vis::Collapsed };
    }

    pub(super) fn picker(&mut self, cx: &mut Cx<'_>, editor: WidgetId, local: usize) {
        if wd(cx, self.clock).vis == Vis::Collapsed {
            return;
        }
        let timer = &cx.view.tree().widget(self.timer).text;
        if *timer != cx.view.tree().widget(self.clock).text {
            let text = timer.clone();
            wd(cx, self.clock).color = if text.parse::<u32>().is_ok_and(|t| t < 10) { col(0xffda25) } else { [1.; 4] };
            wd(cx, self.clock).text = text;
        }
        let lo = cx.view.tree().find_in(editor, "UI_Perks_Loadout");
        let Some(loadout) = cx.view.controller_ref::<PerksLoadout>(lo) else { return };
        let perks = loadout.perks();
        if self.preview.iter().zip(perks).any(|(a, b)| a.as_deref() != b.as_ref().map(|p| p.id.as_str())) {
            self.preview = perks.each_ref().map(|p| p.as_ref().map(|p| p.id.clone()));
            self.lineup.perks(cx, local, &self.preview);
        }
    }

    pub(super) fn ready(&self, cx: &mut Cx<'_>, sel: usize, ready: bool) {
        self.lineup.ready(cx, sel, ready);
    }

    pub(super) fn waiting(&self, cx: &mut Cx<'_>, n: usize) {
        if n == self.count {
            // All players have locked before the two-second countdown to the reveal.
            self.header.title(cx, custom_text::lineup::LOCKED, false);
        }
        self.header.progress(cx, n, true);
    }

    pub(super) fn loadout(&self, cx: &mut Cx<'_>, sel: usize, ids: &[Option<String>]) -> Vec<Option<Perk>> {
        let perks: Vec<_> = ids.iter().take(4).map(|id| perk_data(cx.view, id.as_deref())).collect();
        let perks = validated_perk_ordering(&perks);
        let slots: Vec<_> = perks.iter().map(|p| p.as_ref().map(|p| p.id.clone())).collect();
        self.lineup.perks(cx, sel, &slots);
        perks
    }

    pub(super) fn reveal_perks<'a>(
        &mut self,
        cx: &mut Cx<'_>,
        title: &str,
        players: impl Iterator<Item = (usize, u8, Option<&'a str>, &'a [Option<String>])>,
        ffa: bool,
    ) {
        self.header.hide_progress(cx);
        self.header.title(cx, title, false);
        self.lineup.phase(cx, Phase::Reveal, false);
        let mut inspect = Inspection::default();
        let players: Vec<_> = players.collect();
        for &(sel, team, fighter, ids) in &players {
            let perks = self.loadout(cx, sel, ids);
            let ally_equipped = |id: &str| {
                !ffa && players.iter().any(|&(other, side, _, slots)| {
                    other != sel && side == team && slots.iter().flatten().any(|s| s == id)
                })
            };
            inspect.add_player(cx, &self.lineup, sel, fighter, &perks, ally_equipped);
        }
        self.inspect = Some(inspect);
    }

    pub(super) fn title(&self, cx: &mut Cx<'_>, title: &str) {
        self.header.title(cx, title, false);
    }

    pub(super) fn release(&self, cx: &mut Cx<'_>) {
        self.lineup.release(cx);
    }

    pub(super) fn update_context(&self, cx: &mut Cx<'_>, guid: &str) {
        if let Some(inspection) = &self.inspect {
            for target in &inspection.targets {
                interactor::set_context(cx, target.interactor, guid);
            }
        }
    }

    pub(super) fn inspect(&mut self, cx: &mut Cx<'_>) {
        if let Some(inspection) = &mut self.inspect {
            inspection.tick(cx, &self.lineup);
        }
    }

    /// The page fades with the header. The fighter cards stay over the map.
    pub fn begin_reveal(&mut self, cx: &mut Cx<'_>) {
        let canvas = cx.view.tree().widget(self.root).parent.expect("the cards sit in the screen's canvas");
        let others: Vec<WidgetId> =
            cx.view.tree().widget(canvas).children.iter().copied().filter(|&w| w != self.root).collect();
        self.page = others.into_iter().map(|w| (w, cx.view.tree().widget(w).opacity)).collect();
        if let Some(inspect) = self.inspect.take() {
            inspect.dismiss(cx, &self.lineup);
        }
    }

    /// After UI_PreMatch FadeOut the banners disappear into the clash's white flash.
    pub fn reveal(&self, cx: &mut Cx<'_>, t: f64) -> bool {
        let at = |span: [f64; 2]| ((t - span[0]) / (span[1] - span[0])).clamp(0.0, 1.0);
        let a = (t / REVEAL_FADE_S).clamp(0.0, 1.0);
        for &(w, o) in &self.page {
            wd(cx, w).opacity = o * (1.0 - a);
        }
        wd(cx, self.header.root).opacity = 1. - a;
        let black = at(BLACK_S);
        let dim = DIM + (REVEAL_DIM - DIM) * a;
        wd(cx, self.dim).opacity = dim + (DIM - dim) * black;
        wd(cx, self.board).opacity = 1.0 - at(BANNERS_OUT_S);
        wd(cx, self.white).opacity = at(WHITE_S) * (1.0 - black);
        black < 1.0
    }
}

/// For multiple teams, keep the same colors as the lobby and match HUD. Solo cards use a neutral frame.
pub fn card_color(cx: &Cx<'_>, by_team: bool, mine: u8, team: u8) -> Rgba {
    if by_team {
        color_for_index(cx, team_index_palette(team) as i32)
    } else {
        color_for_index(cx, i32::from(team != mine))
    }
}
