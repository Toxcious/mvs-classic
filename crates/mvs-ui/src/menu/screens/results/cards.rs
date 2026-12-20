//! The port's duel and team cards. The backdrop is cached in the podium's
//! world widget. The nameplates and stats stay in screen space above the actors.
mod duel;
mod highlights;
mod sheet;
use super::*;
use crate::bundle::Rgba;
use crate::menu::screens::{
    results_list::card_toast,
    stage_select::tree::{FACE, FACE_NAME, alpha, col, panel, picture, text},
};
use crate::menu::widgets::{profile::character_of, toast_button::square_look};
use crate::menu::{custom_text as words, hydra};
use crate::results::{TEXT_DAMAGE, TEXT_KOS, stat_rows};
use crate::slate::{HAlign, Margin, StretchDir, VAlign};
pub(super) use duel::Entrance;
pub(super) use sheet::Sheet;

const WHITE: Rgba = [1.; 4];
const GOLD: Rgba = [1., 0.59, 0., 1.];
const WIDTH: f64 = 400.;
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

// Keep the lower inside corners apart as the banners grow taller.
fn lean(center: f64) -> [f64; 2] {
    [if center == 960. { 0. } else { (960. - center).signum() * 0.97 }, 0.]
}

fn team(cx: &Cx<'_>, d: &EndOfGame, i: usize) -> Rgba {
    if d.many_teams() {
        return crate::menu::widgets::common::color_for_index(cx, d.team_colour(i));
    }
    if d.team_style == 2 && (d.spectator || i != d.me) {
        return col(if d.players[i].is_winner { 0xac6410 } else { 0x394975 });
    }
    col(if d.team_colour(i) == 0 { 0x0096ff } else { 0xd92f47 })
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
    image(cx, plate, [0., 3., 62., 41.], None, col(0x060c20));
    image(cx, plate, [0., 0., 62., 41.], None, face);
    image(cx, plate, [0., 0., 62., 2.], None, alpha(WHITE, 0.45));
    label(cx, badge, [0., 0., 62., 41.], &format!("#{rank}"), 31., ink);
}

fn banner(view: &MenuView, d: &EndOfGame, i: usize) -> Option<String> {
    let info = d.info(i);
    let art = &view.bundle.result_art;
    if let Some(slug) = &info.banner
        && let Some(c) = hydra::cosmetics(view)
        && let Some(icon) =
            c.banner.iter().find(|it| &it.slug == slug).and_then(|it| it.icon.as_deref()).and_then(hydra::picture_name)
    {
        return Some(art.get(&icon.replace("_Thumbnail", "_Full")).cloned().unwrap_or(icon));
    }
    // Local players and bots can lack an equipped banner.
    let key = match info.character.as_str() {
        "batman" => "WayneTower",
        "finn" => "TreeFort",
        "bugs" => "LooneyTunes",
        "jake" => "LadyRainicorn",
        "harley" => "HarleyTime",
        "shaggy" => "Groovy",
        "taz" => "Hyenas",
        "superman" => "FortressSolitude",
        "irongiant" => "IronGiantBlueprint",
        "arya" => "Stark",
        "blackadam" => "HighVoltage",
        "creature" => "SparkleFalls",
        "steven" => "C011Planets",
        "garnet" => "LunarSpire",
        "wonderwoman" => "Themiscyra",
        "tomandjerry" => "CheesyTemptations",
        "velma" => "HauntedMansion",
        "gizmo" | "stripe" => "MogwaiKnit",
        "lebron" => "ExtremeVoltage",
        "marvin" => "Opera",
        "morty" | "rick" => "SpaceReward",
        _ => "Default",
    };
    art.get(&format!("UI_Banner_{key}_Full")).cloned()
}

fn profile(view: &MenuView, d: &EndOfGame, i: usize) -> Option<String> {
    let info = d.info(i);
    let c = hydra::cosmetics(view)?;
    let items = &c.profile_icon;
    let f = view.fighters().get(&info.character)?;
    let native = items.iter().find(|it| {
        it.icon.is_some()
            && (it.char_slug.as_ref() == Some(&f.slug)
                || it.fighter.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&info.character)))
    });
    native?.icon.as_deref().and_then(hydra::picture_name)
}

fn profile_icon(cx: &mut Cx<'_>, parent: WidgetId, d: &EndOfGame, i: usize, y: f64, size: f64) {
    if let Some(t) = profile(cx.view, d, i).or_else(|| character_of(cx.view, &d.info(i).character).map(|r| r.portrait))
    {
        image(cx, parent, [0., y, size, size], Some(&t), WHITE);
    }
}

fn ramp(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, tint: Rgba) {
    image(cx, parent, rect, Some(crate::menu::weather::RAMP), tint);
}

fn surface(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect, top: u32, bottom: u32) {
    image(cx, parent, rect, None, col(top));
    ramp(cx, parent, rect, col(bottom));
}

fn shadow(cx: &mut Cx<'_>, parent: WidgetId, [x, y, w, h]: Rect, strength: f64) {
    // A soft edge outside the card, strongest just below it.
    for i in 1..=8 {
        let pad = (2. + strength) * f64::from(i);
        image(
            cx,
            parent,
            [x - pad, y + 10. * strength - pad, w + 2. * pad, h + 2. * pad],
            None,
            alpha(col(0x020416), strength * 0.025 * f64::from(9 - i)),
        );
    }
}

// Both pages use the same lighting. The sheet covers the live podium below the headline.
fn stage(cx: &mut Cx<'_>, parent: WidgetId, top: f64) {
    let bg = panel(cx, "CanvasPanel", "ResultsStage");
    wd(cx, bg).clip = true;
    place(cx, parent, bg, [0., top, 1920., 963. - top]);
    let full = [0., -top, 1920., 1080.];
    // The podium texture is composited in the scene. The sheet draws directly to the screen.
    let (blue, purple) = if top == 0. { (0x18487b, 0x413354) } else { (0x0b356e, 0x302049) };
    image(cx, bg, full, None, col(blue));
    let wash = picture(cx, "StageLight", Some(crate::menu::weather::RAMP), [1080., 1920.], col(purple));
    wd(cx, wash).transform.angle = -90.;
    place(cx, bg, wash, [420., -420. - top, 1080., 1920.]);
    ramp(cx, bg, full, col(0x060e20));
    for i in 0..=4 {
        let stripe = picture(cx, "StageStripe", None, [225., 1080.], alpha(col(0x529bff), 0.032));
        wd(cx, stripe).transform.shear = [-17., 0.];
        place(cx, bg, stripe, [i as f64 * 480. - 170., -top, 225., 1080.]);
    }
}

fn award_surface(cx: &mut Cx<'_>, parent: WidgetId, rect: Rect) {
    surface(cx, parent, rect, 0x192e50, 0x0e1e3a);
    image(cx, parent, [rect[0], rect[1], rect[2], 2.], None, alpha(WHITE, 0.09));
}

pub(super) fn backdrop(cx: &mut Cx<'_>, d: &EndOfGame, order: &[usize], entrance: &mut Entrance) -> WidgetId {
    let (size, bg) = canvas(cx, 1920., 1080.);
    stage(cx, bg, 0.);
    for (j, &i) in order.iter().enumerate() {
        let [center, dy] = d.card_position(order, j);
        let (x, width, height) = if d.duel() {
            (duel::LEFT[j], duel::WIDTH, duel::HEIGHT)
        } else {
            (center - WIDTH / 2., WIDTH, if d.compact_cards() { ROW_HEIGHT } else { HEIGHT })
        };
        let edge = team(cx, d, i);
        let row = panel(cx, "CanvasPanel", "ResultBanner");
        wd(cx, row).transform.shear = if d.duel() {
            entrance.banner(cx, row, j);
            duel::lean(j)
        } else {
            entrance.rise(cx, row, [center, dy], d.compact_cards());
            lean(center)
        };
        place(cx, bg, row, [x, TOP + dy, width, height]);
        shadow(cx, row, [0., 0., width, height], 1.);
        image(cx, row, [-3., -3., width + 6., height + 6.], None, if d.duel() { edge } else { col(0x050f24) });
        image(cx, row, [0., 0., width, height], None, col(0x11182e));
        let clip = panel(cx, "CanvasPanel", "BannerWindow");
        wd(cx, clip).clip = true;
        let fill = [
            0.,
            0.,
            width,
            if d.duel() {
                duel::ART
            } else if d.compact_cards() {
                ROW_ART
            } else {
                PLATE - TOP
            },
        ];
        place(cx, row, clip, fill);
        image(cx, clip, fill, None, alpha(edge, 0.58));
        if let Some(t) = banner(cx.view, d, i) {
            let crop = if d.duel() {
                [-1.1 * width, if j == 0 { -100. } else { -210. }, width * 3.2, 1450.]
            } else {
                [-430., if d.compact_cards() { -215. } else { [-63., -130., -157., -94.][j] }, 1260., 960.]
            };
            image(cx, clip, crop, Some(&t), WHITE);
        } else if let Some(r) = character_of(cx.view, &d.info(i).character) {
            image(cx, clip, [-120., -50., 640., 640.], Some(&r.portrait), alpha(WHITE, 0.33));
        }
        ramp(cx, clip, fill, alpha(col(0x071537), 0.78));
        image(cx, clip, [0., 0., width, 3.], None, if d.duel() { alpha(WHITE, 0.25) } else { edge });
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

/// Reuse the inventory label so the normal toast events update it.
pub(crate) fn toast_stock(cx: &mut Cx<'_>, row: WidgetId, count: WidgetId, icon: &str) {
    for old in wd(cx, row).children.clone() {
        wd(cx, old).vis = crate::slate::Vis::Collapsed;
    }
    let r = wd(cx, row);
    r.pad = Margin { l: 0., t: 36., r: 38., b: 0. };
    r.vis = crate::slate::Vis::HitTestInvisible;
    let (size, plate) = canvas(cx, 142., 60.);
    wd(cx, plate).transform.shear = [-9., 0.];
    image(cx, plate, [0., 0., 142., 60.], None, col(0x101932));
    image(cx, plate, [0., 0., 62., 60.], None, col(0x222f53));
    image(cx, plate, [0., 57., 142., 3.], None, GOLD);
    image(cx, plate, [11., 9., 40., 40.], Some(icon), col(0x84e7dd));
    let fit = panel(cx, "ScaleBox", "ToastStockFit");
    wd(cx, fit).stretch_dir = StretchDir::DownOnly;
    place(cx, plate, fit, [67., 0., 68., 56.]);
    let amount = wd(cx, count);
    amount.pad = Margin::default();
    amount.h_align = HAlign::Center;
    amount.v_align = VAlign::Center;
    amount.font_size = crate::menu::screens::stage_select::tree::pt(40.);
    amount.typeface = Some(FACE_NAME.into());
    amount.color = WHITE;
    cx.view.tree_mut().add(fit, count);
    cx.view.tree_mut().add(row, size);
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
    image(cx, canvas_root, [0., 963., 1920., 117.], None, col(0x020616));
    let summary = panel(cx, "CanvasPanel", "MatchSummary");
    place(cx, canvas_root, summary, [0., 0., 1920., 1080.]);
    let mut buttons = Vec::new();
    let mut records = Vec::new();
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
            if let Some(toast) = duel::plate(cx, summary, d, i, j, entrance) {
                buttons.push((i, toast));
                records.push(player);
            }
            continue;
        }
        let c = panel(cx, "CanvasPanel", "ResultCard");
        let compact = d.compact_cards();
        let height = if compact { ROW_HEIGHT } else { HEIGHT };
        let y = if compact { ROW_ART } else { PLATE - TOP };
        wd(cx, c).transform.shear = lean(center);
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
        image(cx, c, [0., y, WIDTH, bar], None, edge);
        surface(cx, c, [0., y + bar, WIDTH, metrics], 0x162b4c, 0x0b1730);
        let me = !d.spectator && i == d.me;
        let fallback = character_of(cx.view, &player.info.character);
        let mut name = player.info.local_name.as_deref().unwrap_or(&player.username);
        if name.is_empty() {
            name = fallback.as_ref().map_or(&player.info.character, |c| &c.display_name);
        }
        profile_icon(cx, c, d, i, y, bar);
        label(cx, c, [66., y, WIDTH - 132., bar], name, 34., if me { GOLD } else { WHITE });
        if card_toast(d, i) {
            let box_id = panel(cx, "ScaleBox", "ResultToastFit");
            place(cx, c, box_id, [340., y + (bar - 56.) / 2., 56., 56.]);
            let toast = MenuView::create(cx, TOAST_BUTTON);
            cx.view.tree_mut().add(box_id, toast);
            buttons.push((i, toast));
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
            if k > 0 {
                image(cx, basic, [x, top + 17., 1.5, metrics - 34.], None, alpha(col(0xa5cbff), 0.14));
            }
            label(
                cx,
                basic,
                [x + 2., top + metrics * 0.36 - 24., 96., 48.],
                &values[k],
                if compact { 37. } else { 41. },
                if hot[k] { GOLD } else { WHITE },
            );
            label(cx, basic, [x + 2., top + metrics * 0.76 - 16., 96., 32.], &titles[k], 22., col(0xd7eaff));
        }
        if !compact && let Some(award) = awards[i] {
            let slot = panel(cx, "CanvasPanel", "CardHighlight");
            place(cx, c, slot, [0., y + bar + metrics, WIDTH, 77.]);
            let rect = [0., 0., WIDTH, 77.];
            award_surface(cx, slot, rect);
            highlights::draw(cx, slot, award, rect);
        }
        image(cx, c, [0., height - 2., WIDTH, 2.], None, edge);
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
    for (&(i, w), p) in buttons.iter().zip(records) {
        square_look(cx, w);
        cx.visit::<EOGToastButton, _>(w, |c, cx| c.populate(cx, p, d.your_team(i), false));
    }
    buttons
}
