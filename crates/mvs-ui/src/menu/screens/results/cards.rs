//! The port's duel and team cards. The backdrop is cached in the podium's
//! world widget. The nameplates and stats stay in screen space above the actors.
mod duel;
mod highlights;
mod sheet;
use super::*;
use crate::bundle::Rgba;
use crate::menu::custom_text as words;
use crate::menu::screens::{
    results_list::card_toast,
    stage_select::tree::{FACE, FACE_NAME, alpha, col, panel, picture, text},
};
use crate::menu::widgets::{profile::character_of, toast_button::square_look};
use crate::results::{PodiumPlayer, TEXT_DAMAGE, TEXT_KOS, stat_rows};
use crate::slate::{HAlign, Margin, StretchDir, VAlign};
pub(super) use duel::Entrance;
pub(super) use sheet::Sheet;

const WHITE: Rgba = [1.; 4];
const GOLD: Rgba = [1., 0.59, 0., 1.];
const WIDTH: f64 = 400.;
const PLATE_WIDTH: f64 = 440.;
// Leave one header row for the result and the two scores.
const TOP: f64 = 138.;
const SCORE_WIDTH: f64 = 96.;
const SCORE_GAP: f64 = 38.;
// The italic face's visible letters sit slightly right of the centred advance.
const SCORE_CENTER: f64 = 960. + 7.;
const HEADLINE_WIDTH: f64 = 560.;
const PLATE: f64 = 678.;
const HEIGHT: f64 = PLATE - TOP + 247.;
const ROW_ART: f64 = 236.;
const ROW_HEIGHT: f64 = ROW_ART + 152.;
type Rect = [f64; 4];

// The podium banners' slant, one for every card and the duel's stats between them.
const LEAN: [f64; 2] = [-3.5, 0.];
/// The panel's outline.
const EDGE: f64 = 4.;
/// The panel's face as a share of the team's colour.
const FACE_SHARE: f64 = 0.24;

fn team(cx: &Cx<'_>, d: &EndOfGame, i: usize) -> Rgba {
    crate::menu::widgets::common::color_for_index(cx, d.team_colour(i))
}

/// A podium panel's dark face of the team's `edge` colour.
fn face(edge: Rgba, share: f64) -> Rgba {
    [edge[0] * share, edge[1] * share, edge[2] * share, 1.]
}

/// The same face as the level's tonemapper shows it, for the part drawn over the fighters.
fn face_over(edge: Rgba) -> Rgba {
    let lost = edge[0].max(edge[1]).max(edge[2]) * 0.17;
    let c = |k: usize| (edge[k] - lost).max(0.) * FACE_SHARE;
    [c(0), c(1), c(2), 1.]
}

/// A name plate to fill once the page is in the tree.
type Plate = (WidgetId, PodiumPlayer, usize);

/// The podium's own name plate, `width` wide about `center`.
fn nameplate(cx: &mut Cx<'_>, parent: WidgetId, center: [f64; 2], width: f64) -> WidgetId {
    let fit = panel(cx, "ScaleBox", "ResultPlateFit");
    place(cx, parent, fit, [center[0] - width / 2., center[1] - width / 8., width, width / 4.]);
    let plate = MenuView::create(cx, NAMETAG);
    // (its balloon, hidden, would keep its room under the plate)
    let balloon = cx.view.tree().find_in(plate, "UI_BalloonMessage");
    wd(cx, balloon).vis = crate::slate::Vis::Collapsed;
    cx.view.tree_mut().add(fit, plate);
    plate
}

fn toast_square(cx: &mut Cx<'_>, card: WidgetId) -> WidgetId {
    let fit = panel(cx, "ScaleBox", "ResultToastFit");
    place(cx, card, fit, [12., 12., 56., 56.]);
    let toast = MenuView::create(cx, TOAST_BUTTON);
    cx.view.tree_mut().add(fit, toast);
    toast
}

/// The stat sheet's tilted tile behind a leading value.
fn stat_tile(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, edge: Rgba) {
    let w = picture(cx, "StatTile", None, [rect[2], rect[3]], edge);
    wd(cx, w).transform.angle = 4.;
    place(cx, parent, w, rect);
}

fn stat_value(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, s: &str, size: f64) {
    let id = label(cx, parent, rect, s, size, WHITE);
    let w = wd(cx, id);
    w.outline = 3.;
    w.outline_color = col(0x0c1530);
}

fn canvas(cx: &mut Cx<'_>, width: f64, height: f64) -> (WidgetId, WidgetId) {
    let size = panel(cx, "SizeBox", "CardSize");
    let w = wd(cx, size);
    w.w_override = width;
    w.h_override = height;
    w.h_align = HAlign::Center;
    w.v_align = VAlign::Center;
    let c = panel(cx, "CanvasPanel", "CardCanvas");
    wd(cx, c).h_align = HAlign::Fill;
    wd(cx, c).v_align = VAlign::Fill;
    cx.view.tree_mut().add(size, c);
    (size, c)
}

fn place(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId, [l, t, r, b]: Rect) {
    let w = wd(cx, child);
    w.anchors = [0.; 4];
    w.align = [0.; 2];
    w.auto_size = false;
    w.offsets = Margin { l, t, r, b };
    cx.view.tree_mut().add(parent, child);
}

fn image(cx: &mut Cx<'_>, c: WidgetId, rect: Rect, tex: Option<&str>, color: Rgba) {
    if let Some(t) = tex {
        cx.view.load_texture(t);
    }
    let w = picture(cx, "ResultArt", tex, [rect[2], rect[3]], color);
    place(cx, c, w, rect);
}

fn label(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, s: &str, size: f64, color: Rgba) -> WidgetId {
    let room = panel(cx, "ScaleBox", "ResultLabelSize");
    wd(cx, room).stretch_dir = StretchDir::DownOnly;
    place(cx, parent, room, rect);
    let id = text(cx, "ResultLabel", s, if size >= 37. { FACE_NAME } else { FACE }, size, 0., color);
    let w = wd(cx, id);
    w.upper = false;
    w.h_align = HAlign::Center;
    w.v_align = VAlign::Center;
    cx.view.tree_mut().add(room, id);
    id
}

// Slant the medal backing separately so the italic number keeps its own angle.
fn placement_badge(cx: &mut Cx<'_>, summary: WidgetId, rank: usize) {
    let navy = col(0x101833);
    let (face, ink) = match rank {
        1 => (GOLD, navy),
        2 => (col(0xd5e6f8), navy),
        3 => (col(0xff9d60), navy),
        _ => (navy, WHITE),
    };
    let badge = panel(cx, "CanvasPanel", "PlacementBadge");
    place(cx, summary, badge, [WIDTH - 76., 10., 62., 44.]);
    let plate = panel(cx, "CanvasPanel", "PlacementPlate");
    wd(cx, plate).transform.shear = [-10., 0.];
    place(cx, badge, plate, [0., 0., 62., 44.]);
    image(cx, plate, [0., 0., 62., 41.], None, face);
    label(cx, badge, [0., 0., 62., 41.], &format!("#{rank}"), 31., ink);
}

fn banner(view: &MenuView, d: &EndOfGame, i: usize) -> Option<String> {
    let info = d.info(i);
    crate::menu::pictures::fighter_banner(view, &info.character, info.banner.as_deref())
}

fn ramp(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, tint: Rgba) {
    image(cx, parent, rect, Some(crate::menu::weather::RAMP), tint);
}

const PANEL: u32 = 0x14274b;
/// The panel's dots, dark at the top and thinning out downwards, by the build's dotted quad.
fn dots(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, base: Rgba, dark: Rgba) {
    let Some(path) = cx.view.bundle.material_path("MI_Quad_ShopCell").map(str::to_string) else { return };
    let mut mid = crate::slate::Mid::of(&path);
    for (k, v) in [
        ("TopLeft_X", 0.),
        ("TopLeft_Y", 0.),
        ("TopRight_X", 1.),
        ("TopRight_Y", 0.),
        ("BottomLeft_X", 0.),
        ("BottomLeft_Y", 1.),
        ("BottomRight_X", 1.),
        ("BottomRight_Y", 1.),
        ("EdgeFalloff", 0.001),
    ] {
        mid.set_scalar(k, v);
    }
    for (k, c) in [("ColorA", dark), ("ColorB", dark), ("HalftoneColor", base)] {
        mid.set_vector(k, c.map(|v| v as f32));
    }
    let w = picture(cx, "PanelDots", None, [rect[2], rect[3]], WHITE);
    let x = wd(cx, w);
    x.tex = Some(path);
    x.mid = Some(mid);
    place(cx, parent, w, rect);
}

pub(super) fn backdrop(cx: &mut Cx<'_>, d: &EndOfGame, order: &[usize], entrance: &mut Entrance) -> WidgetId {
    let (size, bg) = canvas(cx, 1920., 1080.);
    for (j, &i) in order.iter().enumerate() {
        let [center, dy] = d.card_position(order, j);
        let (x, width, height) = if d.duel() {
            (duel::LEFT[j], duel::WIDTH, duel::HEIGHT)
        } else {
            (center - WIDTH / 2., WIDTH, if d.compact_cards() { ROW_HEIGHT } else { HEIGHT })
        };
        let edge = team(cx, d, i);
        let row = panel(cx, "CanvasPanel", "ResultBanner");
        wd(cx, row).transform.shear = LEAN;
        if d.duel() {
            entrance.banner(cx, row, j);
        } else {
            entrance.rise(cx, row, [center, dy], d.compact_cards());
        }
        place(cx, bg, row, [x, TOP + dy, width, height]);
        image(cx, row, [0., 0., width, height], None, edge);
        let inner = [EDGE, EDGE, width - 2. * EDGE, height - 2. * EDGE];
        image(cx, row, inner, None, face(edge, FACE_SHARE));
        dots(cx, row, [inner[0], inner[1], inner[2], inner[3].min(420.)], face(edge, FACE_SHARE), face(edge, 0.12));
    }
    MenuView::add_target_widget(cx, size);
    size
}

fn detail_values(d: &EndOfGame, i: usize) -> [f64; 9] {
    let s = d.player_stats.get(i).copied().unwrap_or_default();
    [
        f64::from(s.hits),
        (s.biggest_hit * 10.).round() / 10.,
        f64::from(s.combo),
        f64::from(s.juggle),
        (f64::from(d.players[i].damage_dealt) * 600. / f64::from(d.seconds.max(1))).round() / 10.,
        f64::from(s.taken),
        f64::from(s.armored),
        f64::from(s.jumps),
        f64::from(s.air_jumps),
    ]
}

fn missing(d: &EndOfGame, k: usize) -> bool {
    if k == 4 { d.seconds == 0 } else { d.player_stats.len() != d.players.len() }
}

/// A bot or a player with no name goes by the fighter's.
fn named(cx: &Cx<'_>, mut p: PodiumPlayer) -> PodiumPlayer {
    if p.username.is_empty() {
        p.username =
            character_of(cx.view, &p.info.character).map_or_else(|| p.info.character.clone(), |c| c.display_name);
    }
    p
}

pub(super) fn show(
    cx: &mut Cx<'_>,
    root: WidgetId,
    d: &EndOfGame,
    sheet: &mut Option<Sheet>,
    pages: &mut Vec<[WidgetId; 2]>,
    entrance: &mut Entrance,
) -> Vec<(usize, WidgetId)> {
    let over = cx.view.tree().find_in(root, "MainOverlay");
    let scale = panel(cx, "ScaleBox", "ResultsScale");
    wd(cx, scale).h_align = HAlign::Fill;
    wd(cx, scale).v_align = VAlign::Fill;
    let (size, canvas_root) = canvas(cx, 1920., 1080.);
    cx.view.tree_mut().add(scale, size);
    let order = podium_order(d);
    let order = order.as_slice();
    let summary = panel(cx, "CanvasPanel", "MatchSummary");
    place(cx, canvas_root, summary, [0., 0., 1920., 1080.]);
    let mut buttons = Vec::new();
    let mut records = Vec::new();
    let mut plates: Vec<Plate> = Vec::new();
    let awards = crate::results::awards::select(d);
    let ffa = d.team_style == 2;
    let winners = d.players.iter().filter(|p| p.is_winner).count();
    let ffa_places = ffa.then(|| crate::results::places(d, order));
    let titles = [
        cx.view.game_text(if ffa && !d.stocks { crate::results::TEXT_SCORE } else { TEXT_KOS }).to_owned(),
        if !ffa {
            words::ASSISTS.into()
        } else if d.stocks {
            words::DODGES.into()
        } else {
            cx.view.game_text(TEXT_KOS).to_owned()
        },
        words::FALLS.into(),
        cx.view.game_text(TEXT_DAMAGE).to_owned(),
    ];
    let mut scores = [None; 2];
    let queue = cx.view.session.eog.queue_set();
    for (j, &i) in order.iter().enumerate() {
        let [center, dy] = d.card_position(order, j);
        let player = d.player(i);
        let edge = team(cx, d, i);
        if !ffa && !d.many_teams() && (j == 0 || j == winners) {
            let score = if queue {
                // In a set the score counts games, following the original round visibility.
                let set = &cx.view.session.eog;
                let (ours, theirs) = set.set_scores();
                (set.cache.len() > 1 && !d.local_play)
                    .then(|| if d.team_colour(i) == 0 { ours } else { theirs }.to_string())
            } else {
                usize::try_from(player.entry.team_index).ok().and_then(|k| d.scores.get(k)).cloned()
            };
            if let Some(s) = score {
                let b = panel(cx, "CanvasPanel", "TeamScore");
                wd(cx, b).transform.shear = [-9., 0.];
                entrance.reveal(cx, b, if d.compact_cards() { 0.76 } else { 0.38 });
                scores[usize::from(j != 0)] = Some(b);
                place(cx, canvas_root, b, [0., 28., SCORE_WIDTH, 62.]);
                image(cx, b, [0., 0., SCORE_WIDTH, 62.], None, edge);
                label(cx, b, [5., 0., 86., 62.], &s, 49., WHITE);
            }
        }
        if d.duel() {
            if let Some(toast) = duel::plate(cx, summary, d, i, j, entrance, &mut plates) {
                buttons.push((i, toast));
                records.push(player);
            }
            continue;
        }
        let c = panel(cx, "CanvasPanel", "ResultCard");
        let compact = d.compact_cards();
        let height = if compact { ROW_HEIGHT } else { HEIGHT };
        let y = if compact { ROW_ART } else { PLATE - TOP };
        wd(cx, c).transform.shear = LEAN;
        if compact && dy == 0. {
            // The winners travel up through this row. Reveal the plate below
            // them rather than sweeping it down across their faces.
            entrance.reveal(cx, c, 0.59);
        } else {
            entrance.rise(cx, c, [center, dy], compact);
        }
        place(cx, summary, c, [center - WIDTH / 2., TOP + dy, WIDTH, height]);
        let bar = if compact { 57. } else { 62. };
        let metrics = if compact { 95. } else { 108. };
        // The panel goes on under the plate, in front of the fighter.
        image(cx, c, [0., y, WIDTH, height - y], None, edge);
        image(cx, c, [EDGE, y, WIDTH - 2. * EDGE, height - y - EDGE], None, face_over(edge));
        let plate = nameplate(cx, c, [WIDTH / 2., y + 14.], PLATE_WIDTH);
        plates.push((plate, named(cx, player.clone()), i));
        if card_toast(d, i) {
            buttons.push((i, toast_square(cx, c)));
            records.push(player.clone());
        }
        let rows = stat_rows(d, i);
        let p = player.entry;
        let second = |p: &mvs_sim::world::flow::PodiumEntry| {
            if !ffa {
                p.assists
            } else if d.stocks {
                p.dodges
            } else {
                p.ring_outs
            }
        };
        let values = [rows[0].value.clone(), second(&p).to_string(), p.falls.to_string(), rows[1].value.clone()];
        let hot = [
            rows[0].highlight.is_some(),
            second(&p) > 0 && d.players.iter().all(|q| second(q) <= second(&p)),
            d.players.iter().all(|q| q.falls >= p.falls) && d.players.iter().any(|q| q.falls > p.falls),
            rows[1].highlight.is_some(),
        ];
        let basic = panel(cx, "CanvasPanel", "CoreStats");
        place(cx, c, basic, [0., 0., WIDTH, height]);
        entrance.reveal(cx, basic, 0.56 + (center - 960.).abs() * 0.00014 + dy * 0.0002);
        if let Some(rank) = ffa_places.as_ref().and_then(|places| places[j]) {
            placement_badge(cx, basic, rank);
        }
        for k in 0..4 {
            let x = k as f64 * WIDTH / 4.;
            let top = y + bar;
            if hot[k] {
                stat_tile(cx, basic, [x + 8., top + 3., 84., metrics - 8.], edge);
            }
            stat_value(
                cx,
                basic,
                [x + 2., top + metrics * 0.36 - 24., 96., 48.],
                &values[k],
                if compact { 37. } else { 41. },
            );
            label(cx, basic, [x + 2., top + metrics * 0.76 - 16., 96., 32.], &titles[k], 22., WHITE);
        }
        if !compact && let Some(award) = awards[i] {
            let slot = panel(cx, "CanvasPanel", "CardHighlight");
            place(cx, c, slot, [0., y + bar + metrics, WIDTH, 77.]);
            let rect = [0., 0., WIDTH, 77.];
            image(cx, slot, [EDGE, 0., WIDTH - 2. * EDGE, 77. - EDGE], None, alpha(col(0), 0.35));
            highlights::draw(cx, slot, award, rect);
        }
    }
    // Personal duel text is already on the 1920-wide canvas. The build's
    // header uses viewport units, including for a local winner's name.
    let mut headline = if d.duel() {
        duel::comparison(cx, canvas_root, d, order, summary, entrance, &awards).map(|id| (id, 1.))
    } else {
        None
    };
    cx.visit::<CanvasProgressionContainer, _>(root, |controller, cx| {
        if let Some(header) = controller.card_header(cx) {
            if headline.is_none() && !ffa && !d.many_teams() {
                let [w, h] = cx.view.viewport_size();
                headline = Some((cx.view.tree().find_in(header, "teamLabel"), (w / 1920.).min(h / 1080.)));
            }
            entrance.reveal(cx, header, if d.compact_cards() { 0.67 } else { 0.21 });
        }
    });
    if let Some((title, scale)) = headline {
        let width = cx.view.desired_size(cx.fonts, title)[0] / scale.max(f64::EPSILON);
        if width > HEADLINE_WIDTH {
            wd(cx, title).transform.scale = [HEADLINE_WIDTH / width; 2];
        }
        let offset = width.min(HEADLINE_WIDTH) / 2. + SCORE_GAP;
        for (score, x) in scores.into_iter().zip([SCORE_CENTER - offset - SCORE_WIDTH, SCORE_CENTER + offset]) {
            if let Some(score) = score {
                wd(cx, score).offsets.l = x;
            }
        }
    }
    let details = panel(cx, "CanvasPanel", "MatchDetails");
    place(cx, canvas_root, details, [0., 0., 1920., 1080.]);
    wd(cx, details).vis = crate::slate::Vis::Hidden;
    pages.push([summary, details]);
    *sheet = Some(sheet::draw(cx, details, d, order, &awards));
    let hints = words::DETAILS_HINT;
    let width = 265.;
    let hints = hints.map(|s| {
        let p = panel(cx, "CanvasPanel", "DetailsHint");
        place(cx, canvas_root, p, [80., 976., width + 80., 60.]);
        let cap = panel(cx, "CanvasPanel", "StatsKey");
        place(cx, p, cap, [0., 12., 62., 36.]);
        image(cx, cap, [0., 0., 62., 36.], None, WHITE);
        label(cx, cap, [0., 0., 62., 36.], words::DETAILS_KEY, 22., col(0x12152a));
        if let Some(icon) = cx.view.input_icon("Gamepad_Special_Left").map(str::to_owned) {
            cx.view.load_texture(&icon);
            let pad = picture(cx, "StatsPad", Some(&icon), [52., 52.], WHITE);
            place(cx, p, pad, [5., 4., 52., 52.]);
            wd(cx, pad).vis = crate::slate::Vis::Collapsed;
            entrance.shortcuts.push([cap, pad]);
        }
        let room = panel(cx, "ScaleBox", "DetailsLabel");
        wd(cx, room).stretch_dir = StretchDir::DownOnly;
        place(cx, p, room, [78., 0., width, 60.]);
        let caption = text(cx, "DetailsCaption", s, FACE, 25., 0., WHITE);
        wd(cx, caption).h_align = HAlign::Left;
        wd(cx, caption).v_align = VAlign::Center;
        cx.view.tree_mut().add(room, caption);
        p
    });
    entrance.reveal(cx, hints[0], 0.86);
    wd(cx, hints[1]).vis = crate::slate::Vis::Hidden;
    pages.push(hints);
    MenuView::add_child(cx, over, scale, Some(0));
    for (w, p, i) in plates {
        let me = !d.spectator && i == d.me;
        cx.visit::<EOGNametag, _>(w, |c, cx| c.populate(cx, &p, d.your_team(i), me));
        // (the render scale is the podium's, in screen space: here the box sizes it)
        wd(cx, w).transform.scale = [1.; 2];
    }
    for (&(i, w), p) in buttons.iter().zip(records) {
        square_look(cx, w);
        cx.visit::<EOGToastButton, _>(w, |c, cx| c.populate(cx, p, d.your_team(i), false));
    }
    buttons
}
