//! (the port's own big matches) The pre-match's cards. The build's scene has four fighter points; past four players
//! (`setup::is_big`) the screen shows no line-up and lays the players out as cards over a dimmed scene, grouped as
//! `card_plan` places them: each card the player's name on its team's colour over the fighter's portrait (the
//! character select's tile, UI_PM_CharacterItem) and its perk card beside it (UI_Perks_Loadout, the scene's cards'
//! class), whose perks show from its lock or the reveal on; each team's cards under a band of its colour; between
//! two teams the mode label's VS. The cards make room for the perk page while it is up.

use serde_json::{Value, json};

use mvs_view::skins::{ffa_team_palette, team_index_palette};

use crate::bundle::{Rgba, RosterEntry};
use crate::menu::controller::Cx;
use crate::menu::screens::lab_selectors::{Tile, TileData};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::color_for_index;
use crate::menu::widgets::controls::grid_item::GridItem;
use crate::menu::widgets::controls::{find, wd};
use crate::menu::widgets::lobby_chat::plain;
use crate::menu::widgets::perks::PerksLoadout;
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

use super::card_plan::{self, Grouping, Rect};
use super::child_widgets::PMCharacterItem;

/// The screen's canvas, and the cards' room in it: its sides, its top under the state header and the map's name,
/// its bottom over the input labels.
const CANVAS: [f64; 2] = [2560.0, 1440.0];
const SIDE: f64 = 80.0;
const TOP: f64 = 250.0;
const BOTTOM: f64 = 1290.0;
/// The room's left side while the perk page (UI_Perks_Equipper_P0, 620 pixels of 1920) is up.
const LEFT_BESIDE_PAGE: f64 = 860.0;
/// The name's text at full size, and the space at its ends.
const NAME_TEXT: f64 = 30.0;
const NAME_PAD: f64 = 14.0;
/// The scene behind the cards: black at this opacity.
const DIM: f64 = 0.7;
/// The entrance (`CardRow::enter`): the fighter select darkens to `DIP` over `CardRow::CUT_S`, the scene cuts under
/// it, the dark settles to `DIM` over `SETTLE_S`, and each card fades in rising `RISE` canvas units over `CARD_IN_S`,
/// one `STAGGER_S` after the one before.
const DIP: f64 = 0.92;
const SETTLE_S: f64 = 0.4;
const CARD_IN_S: f64 = 0.3;
const STAGGER_S: f64 = 0.04;
const RISE: f64 = 50.0;
/// The map behind the cards once it is revealed: black at this opacity, evenly over it.
const REVEAL_DIM: f64 = 0.35;
/// UI_PreMatch FadeOut's length (ScaleBox_0 RenderOpacity 1 -> 0).
const REVEAL_FADE_S: f64 = 1.0;
/// Seq_Clash's (and Seq_Clash_FFA_New's) times, from the clash's start: the banners' BannerMask 0 -> 1 (2.1 to
/// 2.25 s), the slants' OffsetX to their white end (2.1 to 2.5 s), the Fade track to black (2.5 to 2.6167 s: ticks
/// 60000 and 62800 of 24000).
const BANNERS_OUT_S: [f64; 2] = [2.1, 2.25];
const WHITE_S: [f64; 2] = [2.1, 2.5];
const BLACK_S: [f64; 2] = [2.5, 62800.0 / 24000.0];

/// A player's card.
#[derive(Debug)]
struct Card {
    /// The player's index in the screen's selections.
    sel: usize,
    /// The card's box on the canvas.
    cell: WidgetId,
    name: WidgetId,
    label: WidgetId,
    tile: WidgetId,
    /// The perk card's box.
    perks: WidgetId,
    loadout: WidgetId,
}

/// The cards over the screen's canvas.
#[derive(Debug)]
pub struct CardRow {
    root: WidgetId,
    dim: WidgetId,
    /// The clash's white over the map, between the dim and the cards.
    white: WidgetId,
    board: WidgetId,
    /// The page's other widgets and their opacity when the map's reveal started (`begin_reveal`).
    page: Vec<(WidgetId, f64)>,
    cards: Vec<Card>,
    /// A band per team block (none in free for all).
    bands: Vec<WidgetId>,
    grouping: Grouping,
    /// Each team's card count, in the cards' order.
    teams: Vec<usize>,
    /// The mode label, whose VS stands between two teams.
    vs: Option<WidgetId>,
    left: f64,
}

/// What a card shows of its player.
pub struct CardPlayer<'a> {
    pub sel: usize,
    pub name: &'a str,
    pub character: Option<&'a RosterEntry>,
    pub color: Rgba,
    /// The next card is another team's.
    pub team_end: bool,
}

impl CardRow {
    /// The cards under every other widget of the canvas that holds the scene's cards (`under`: one of them), a card
    /// per player in `players`' order (a team's together), hidden until `show`. `vs`: the mode label, placed between
    /// the two sides of a Versus match.
    pub fn new(
        cx: &mut Cx<'_>,
        under: WidgetId,
        grouping: Grouping,
        players: &[CardPlayer<'_>],
        vs: Option<WidgetId>,
    ) -> CardRow {
        let canvas = cx.view.tree().widget(under).parent.expect("the scene's cards sit in the screen's canvas");
        let root = plain(cx, "Overlay", "BigMatchCards", json!({}), json!({}), "CanvasPanelSlot");
        {
            let w = wd(cx, root);
            w.anchors = [0.0, 0.0, 1.0, 1.0];
            w.offsets = Margin::default();
            w.vis = Vis::Collapsed;
        }
        let dim = plain(
            cx,
            "Border",
            "BigMatchCardsDim",
            json!({ "Background": {}, "BrushColor": linear([0.0, 0.0, 0.0, 1.0]) }),
            json!({}),
            "OverlaySlot",
        );
        {
            let w = wd(cx, dim);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
            w.opacity = DIM;
        }
        cx.view.tree_mut().add(root, dim);
        let white = plain(
            cx,
            "Border",
            "BigMatchCardsWhite",
            json!({ "Background": {}, "BrushColor": linear([1.0, 1.0, 1.0, 1.0]) }),
            json!({}),
            "OverlaySlot",
        );
        {
            let w = wd(cx, white);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
            w.opacity = 0.0;
        }
        cx.view.tree_mut().add(root, white);
        let board = plain(cx, "CanvasPanel", "BigMatchCardBoard", json!({}), json!({}), "OverlaySlot");
        {
            let w = wd(cx, board);
            w.h_align = HAlign::Fill;
            w.v_align = VAlign::Fill;
        }
        cx.view.tree_mut().add(root, board);
        MenuView::add_child(cx, canvas, root, Some(0));
        // the teams: their card counts, a band each in the first card's colour
        let mut teams = vec![0];
        let mut colors = vec![players.first().map_or([0.0; 4], |p| p.color)];
        for (i, p) in players.iter().enumerate() {
            *teams.last_mut().expect("a team") += 1;
            if p.team_end && grouping != Grouping::FreeForAll && i + 1 < players.len() {
                teams.push(0);
                colors.push(players[i + 1].color);
            }
        }
        let bands =
            if grouping == Grouping::Teams { colors.iter().map(|&c| band(cx, board, c)).collect() } else { Vec::new() };
        let font = name_font(cx);
        let like = Like::of(cx, under);
        let cards = players.iter().map(|p| card(cx, board, p, &font, &like)).collect();
        let mut r =
            CardRow { root, dim, white, board, page: Vec::new(), cards, bands, grouping, teams, vs, left: SIDE };
        r.place(cx);
        r
    }

    /// The cards shown or hidden.
    pub fn show(&self, cx: &mut Cx<'_>, shown: bool) {
        wd(cx, self.root).vis = if shown { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
    }

    /// The entrance's dark over the fighter select is full this long after its start: the scene cuts here.
    pub const CUT_S: f64 = 0.2;

    /// The entrance `t` seconds in: the dark rises over the fighter select to `DIP` (ease out) until `CUT_S`, then
    /// settles to `DIM` (ease in and out) while the cards, in order, fade in and rise into place (ease out); a team's
    /// band comes in with its first card. False once it is over.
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
        for (i, c) in self.cards.iter().enumerate() {
            let e = card_at(i);
            let w = wd(cx, c.cell);
            w.opacity = e;
            w.transform.translation = [0.0, RISE * (1.0 - e)];
        }
        let mut first = 0;
        for (b, &n) in self.bands.iter().zip(&self.teams) {
            wd(cx, *b).opacity = card_at(first);
            first += n;
        }
        let last = self.cards.len().saturating_sub(1) as f64 * STAGGER_S + CARD_IN_S;
        t < Self::CUT_S + SETTLE_S.max(last)
    }

    /// The cards beside the perk page while it is up, over the whole width when it is not.
    pub fn beside_page(&mut self, cx: &mut Cx<'_>, page: bool) {
        self.left = if page { LEFT_BESIDE_PAGE } else { SIDE };
        self.place(cx);
    }

    /// The map's reveal starts: the page's other widgets (the header, the labels, the backdrop) are noted to fade
    /// out while the cards stay, and every card's perk tooltip goes, as a scene card's Exit dismisses its own
    /// (UI_Perks_Loadout Exit @11295), with no fly-out: the perks stay on the cards.
    pub fn begin_reveal(&mut self, cx: &mut Cx<'_>) {
        let canvas = cx.view.tree().widget(self.root).parent.expect("the cards sit in the screen's canvas");
        let others: Vec<WidgetId> =
            cx.view.tree().widget(canvas).children.iter().copied().filter(|&w| w != self.root).collect();
        self.page = others.into_iter().map(|w| (w, cx.view.tree().widget(w).opacity)).collect();
        for c in &self.cards {
            cx.visit::<PerksLoadout, _>(c.loadout, |l, cx| {
                l.dismiss_tooltips(cx);
                l.allow_tooltips(cx, false);
            });
        }
    }

    /// The reveal `t` seconds into the clash: over the page's FadeOut (1.0 s) the page's other widgets fade out and
    /// the dim behind the cards goes from `DIM` down to `REVEAL_DIM`; then the clash's hand-off as the line-up has
    /// it: the cards go as the banners do (`BANNERS_OUT_S`), the screen turns white as the slants do (`WHITE_S`), and
    /// the white goes to black with the Fade track (`BLACK_S`; the scene under it fades on the post chain, the dim
    /// back up over it). False once it is over.
    pub fn reveal(&self, cx: &mut Cx<'_>, t: f64) -> bool {
        let at = |span: [f64; 2]| ((t - span[0]) / (span[1] - span[0])).clamp(0.0, 1.0);
        let a = (t / REVEAL_FADE_S).clamp(0.0, 1.0);
        for &(w, o) in &self.page {
            wd(cx, w).opacity = o * (1.0 - a);
        }
        let black = at(BLACK_S);
        let dim = DIM + (REVEAL_DIM - DIM) * a;
        wd(cx, self.dim).opacity = dim + (DIM - dim) * black;
        wd(cx, self.board).opacity = 1.0 - at(BANNERS_OUT_S);
        wd(cx, self.white).opacity = at(WHITE_S) * (1.0 - black);
        black < 1.0
    }

    /// The perk card of the player at `sel`.
    pub fn loadout(&self, sel: usize) -> Option<WidgetId> {
        self.cards.iter().find(|c| c.sel == sel).map(|c| c.loadout)
    }

    /// The perk cards with their players.
    pub fn loadouts(&self) -> Vec<(usize, WidgetId)> {
        self.cards.iter().map(|c| (c.sel, c.loadout)).collect()
    }

    /// The room's plan.
    fn plan(&self) -> card_plan::Plan {
        let area: Rect = [self.left, TOP, CANVAS[0] - SIDE - self.left, BOTTOM - TOP];
        card_plan::plan(self.grouping, &self.teams, area)
    }

    /// Every card, band and the VS at the plan's places and scale.
    fn place(&mut self, cx: &mut Cx<'_>) {
        let p = self.plan();
        let s = p.scale;
        for (c, r) in self.cards.iter().zip(&p.cards) {
            at(cx, c.cell, *r);
            wd(cx, c.name).h_override = card_plan::NAME_H * s;
            wd(cx, c.label).font_size = NAME_TEXT * s;
            wd(cx, c.perks).w_override = card_plan::PERKS_W * s;
            wd(cx, c.perks).h_override = card_plan::PORTRAIT_H * s;
            let body = cx.view.tree().widget(c.perks).parent.expect("the perk box sits in the card's body");
            wd(cx, body).pad = Margin { l: 0.0, t: card_plan::NAME_GAP * s, r: 0.0, b: 0.0 };
            wd(cx, c.perks).pad = Margin { l: card_plan::PERKS_GAP * s, t: 0.0, r: 0.0, b: 0.0 };
            let (w, h) = (card_plan::PORTRAIT_W * s, card_plan::PORTRAIT_H * s);
            cx.visit::<PMCharacterItem, _>(c.tile, |t, cx| {
                t.set_size(cx, w, h);
                #[cfg(feature = "custom-fighters")]
                t.fit(cx, w, 1.);
            });
        }
        for (b, r) in self.bands.iter().zip(&p.bands) {
            at(cx, *b, *r);
        }
        // the VS between the sides: the label's slot is at the canvas' centre (anchors and alignment 0.5)
        if let (Some(ml), Some([x, y])) = (self.vs, p.vs) {
            let o = &mut wd(cx, ml).offsets;
            o.l = x - CANVAS[0] / 2.0;
            o.t = y - CANVAS[1] / 2.0;
        }
    }
}

/// A widget of the board at `r`.
fn at(cx: &mut Cx<'_>, w: WidgetId, r: Rect) {
    let x = wd(cx, w);
    x.anchors = [0.0; 4];
    x.align = [0.0; 2];
    x.offsets = Margin { l: r[0], t: r[1], r: r[2], b: r[3] };
}

/// A team's band over its cards.
fn band(cx: &mut Cx<'_>, board: WidgetId, color: Rgba) -> WidgetId {
    let b = plain(
        cx,
        "Border",
        "BigMatchTeamBand",
        json!({ "Background": {}, "BrushColor": linear(color) }),
        json!({}),
        "CanvasPanelSlot",
    );
    MenuView::add_child(cx, board, b, None);
    b
}

/// A player's card on the board: the name over the portrait and the perk card.
fn card(cx: &mut Cx<'_>, board: WidgetId, p: &CardPlayer<'_>, font: &Value, like: &Like) -> Card {
    let cell = plain(cx, "SizeBox", "BigMatchCard", json!({}), json!({}), "CanvasPanelSlot");
    let col = plain(cx, "VerticalBox", "BigMatchCardColumn", json!({}), json!({}), "SizeBoxSlot");
    cx.view.tree_mut().add(cell, col);
    MenuView::add_child(cx, board, cell, None);
    // the name on the team's colour
    let name = plain(cx, "SizeBox", "BigMatchCardNameSize", json!({}), json!({}), "VerticalBoxSlot");
    let bar = plain(
        cx,
        "Border",
        "BigMatchCardName",
        json!({ "Background": {}, "BrushColor": linear(p.color), "Padding": { "Left": NAME_PAD, "Right": NAME_PAD } }),
        json!({}),
        "SizeBoxSlot",
    );
    wd(cx, bar).v_align = VAlign::Fill;
    let mut f = font.clone();
    f["Size"] = json!(NAME_TEXT);
    let label = plain(
        cx,
        "TextBlock",
        "BigMatchCardNameLabel",
        json!({
            "Text": { "CultureInvariantString": p.name },
            "Font": f,
            "ColorAndOpacity": { "SpecifiedColor": linear([1.0, 1.0, 1.0, 1.0]) },
        }),
        json!({}),
        "ScaleBoxSlot",
    );
    // (a long name shrinks to the card's width)
    let fit = plain(
        cx,
        "ScaleBox",
        "BigMatchCardNameScale",
        json!({ "Stretch": "EStretch::ScaleToFit", "StretchDirection": "EStretchDirection::DownOnly" }),
        json!({ "VerticalAlignment": "VAlign_Center", "HorizontalAlignment": "HAlign_Center" }),
        "BorderSlot",
    );
    cx.view.tree_mut().add(fit, label);
    cx.view.tree_mut().add(bar, fit);
    cx.view.tree_mut().add(name, bar);
    MenuView::add_child(cx, col, name, None);
    // the portrait and the perk card side by side
    let body = plain(cx, "HorizontalBox", "BigMatchCardBody", json!({}), json!({}), "VerticalBoxSlot");
    MenuView::add_child(cx, col, body, None);
    let tile = MenuView::create(cx, "UI_PM_CharacterItem");
    {
        let w = wd(cx, tile);
        w.v_align = VAlign::Top;
        w.h_align = HAlign::Left;
    }
    MenuView::add_child(cx, body, tile, None);
    let data = p.character.cloned().map(TileData::Roster);
    cx.visit::<PMCharacterItem, _>(tile, |t, cx| t.set_data(cx, data));
    // the perk card, scaled into its box
    let perks = plain(cx, "SizeBox", "BigMatchCardPerksSize", json!({}), json!({}), "HorizontalBoxSlot");
    wd(cx, perks).v_align = VAlign::Top;
    let scale = plain(
        cx,
        "ScaleBox",
        "BigMatchCardPerksScale",
        json!({ "Stretch": "EStretch::ScaleToFit", "StretchDirection": "EStretchDirection::DownOnly" }),
        json!({ "HorizontalAlignment": "HAlign_Center", "VerticalAlignment": "VAlign_Top" }),
        "SizeBoxSlot",
    );
    cx.view.tree_mut().add(perks, scale);
    MenuView::add_child(cx, body, perks, None);
    let loadout = MenuView::create(cx, "UI_Perks_Loadout");
    like.apply(cx, loadout);
    MenuView::add_child(cx, scale, loadout, None);
    Card { sel: p.sel, cell, name, label, tile, perks, loadout }
}

/// A scene card's settings, which a row's card takes: the instance's properties (read at its Construct) and what
/// its controller read of them when it was made.
struct Like {
    props: Value,
    fields: (f64, f64, bool, bool),
}

impl Like {
    fn of(cx: &mut Cx<'_>, card: WidgetId) -> Like {
        let props = cx.view.tree().props(card).clone();
        let fields = cx
            .visit::<PerksLoadout, _>(card, |l, _| {
                (l.large_perk_size, l.perk_margin, l.show_stacked_callouts, l.hide_tooltips)
            })
            .unwrap_or((200.0, 20.0, false, false));
        Like { props, fields }
    }

    fn apply(&self, cx: &mut Cx<'_>, card: WidgetId) {
        if let Value::Object(m) = &self.props {
            for (k, v) in m {
                cx.view.tree_mut().set_prop(card, k, v.clone());
            }
        }
        let (size, margin, stacked, tooltips) = self.fields;
        cx.visit::<PerksLoadout, _>(card, |l, _| {
            l.large_perk_size = size;
            l.perk_margin = margin;
            l.show_stacked_callouts = stacked;
            l.hide_tooltips = tooltips;
        });
    }
}

/// The name's font: the scene's name plates' (UI_PM_PlayerInfo's nameLabel).
fn name_font(cx: &Cx<'_>) -> Value {
    let plate = find(cx, "UI_PM_PlayerInfo_0");
    let label = cx.view.tree().find_in(plate, "nameLabel");
    cx.view.tree().props(label).get("Font").cloned().unwrap_or_else(
        || json!({ "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": NAME_TEXT }),
    )
}

/// The name bar's colour of a player on `team` seen from the local player's `mine` (UI_Functions "Color for Team":
/// the own team's colour, the other side's in teams; in free for all the others by their place among the teams, past
/// the build's four the opponent palettes in turn: mvs-view skins.rs `ffa_team_palette`). `by_place`: free for all.
/// `by_team` (the port's own): a match of more than two teams, each team its lobby column's colour whoever looks,
/// as the match's HUD has it.
pub fn card_color(cx: &Cx<'_>, by_place: bool, by_team: bool, mine: u8, team: u8) -> Rgba {
    if by_team {
        return color_for_index(cx, team_index_palette(team) as i32);
    }
    if !by_place {
        return color_for_index(cx, i32::from(team != mine));
    }
    color_for_index(cx, ffa_team_palette(team, mine) as i32)
}

fn linear(c: Rgba) -> Value {
    json!({ "R": c[0], "G": c[1], "B": c[2], "A": c[3] })
}
