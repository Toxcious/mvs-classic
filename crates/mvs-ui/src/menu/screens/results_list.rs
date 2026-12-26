//! (the port's own big matches) The results of the players the podium has no place for. The podium stands the first
//! four of its order (`podium_lists`: the winners on its winner places, then the next on its losers' places, as the
//! build's 2v2 and free-for-all podiums stand theirs), and the rest line up as the standings: a strip of small
//! banners under the winner's title, each a fighter's portrait on its team's colour with the build's own end-of-game
//! name plate (UI_EOG_Nametag) and stat lines (UI_EOG_StatItem), grouped by team under the team's place (by player
//! in free for all). The podium's camera stands back for it (`PodiumStart::standings`). The strip shows with the stat
//! sheets ("ShowStats"). A human's card has a toast button (`pocket_toast`: the build's UI_EOG_ToastButton drawn as a
//! small square) right of its name plate, shown by the toast step as the podium's (`card_toast`): nobody in a big match is
//! left out of the toasts.
// Deviation: (the port's own) the build's results never have more than four players: this strip, its cards and its
// places are the port's own layout in the build's end-of-game pieces.

use serde_json::{Map, Value, json};

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::screens::lab_tools::find_node;
use crate::menu::view::MenuView;
use crate::menu::widgets::common::color_for_index;
use crate::menu::widgets::controls::wd;
use crate::menu::widgets::end_of_game::{EOGNametag, EOGStatItem};
use crate::menu::widgets::lobby_chat::plain;
use crate::menu::widgets::profile::character_of;
use crate::menu::widgets::toast_button::EOGToastButton;
use crate::results::{EndOfGame, PODIUM_PLACES, stat_rows};
use crate::slate::{HAlign, Margin, VAlign, WidgetId};

/// The strip's top in the 2560 x 1440 canvas: under the winner's title, the mode label and the toast counter.
const TOP: f64 = 150.0;
/// A card's size, the space between two cards of a group and between two groups.
const CARD_W: f64 = 470.0;
const CARD_H: f64 = 196.0;
const CARD_GAP: f64 = 18.0;
const GROUP_GAP: f64 = 56.0;
/// The card's slant (the share of its width its top stands right of its bottom, as the podium's banners lean) and
/// the width of its edge in the team's colour.
const SLANT: f64 = 0.08;
const EDGE: f64 = 5.0;
/// The share of the team's colour in the card's dark fill, and the fill's opacity.
const FILL_SHARE: f64 = 0.28;
const FILL_ALPHA: f64 = 0.92;
/// The portrait's square and its place from the card's left.
const PORTRAIT: f64 = 188.0;
const PORTRAIT_LEFT: f64 = 22.0;
/// The name plate's box (UI_EOG_Nametag, 500 x 125, scaled down into it) and its place under the card's bottom edge.
const PLATE_W: f64 = 372.0;
const PLATE_H: f64 = 93.0;
const PLATE_DOWN: f64 = 30.0;
/// The stat lines' box at the card's top right, right of the portrait and over the name plate.
const STATS_W: f64 = 236.0;
const STATS_H: f64 = 116.0;
const STATS_RIGHT: f64 = 28.0;

/// The toast button's square in a card's bottom right corner (`pocket_toast`): its face's side (about the name
/// plate's colour band), its gap to the card's right edge and to its bottom, and the button's own room round its face
/// as a share of the face (UI_ButtonToast's Overlay_0 slot pads its face by 12, the square face is 48).
const TOAST_FACE: f64 = 50.0;
const TOAST_GAP: f64 = 6.0;
const TOAST_GAP_DOWN: f64 = 10.0;
const TOAST_ROOM: f64 = 0.25;
/// The place label over a group: its height and text size.
const LABEL_H: f64 = 58.0;
const LABEL_TEXT: f64 = 46.0;
/// The place over a podium name plate: its text size and how far it stands above the plate's top and right of its
/// left, in the plate's own units.
const PLATE_PLACE_TEXT: f64 = 40.0;
const PLATE_PLACE_UP: f64 = 52.0;
const PLATE_PLACE_LEFT: f64 = 24.0;

/// The classic Versus podium has two winner and two loser places. A side of three needs the big
/// layout whichever side won, even when the four records fit the podium in total.
pub fn is_big(eog: &EndOfGame) -> bool {
    let n = eog.players.len();
    let winners = eog.players.iter().filter(|p| p.is_winner).count();
    n > PODIUM_PLACES || eog.many_teams() || (eog.team_style == 1 && winners.max(n - winners) > PODIUM_PLACES / 2)
}

/// The podium's lists of a big match from the podium's order (`podium_order`: the winners first): the sequence's
/// winner places take the first winners (two, one in free for all), its losers' places (two, three in free for all)
/// the records after them, and the rest go to the standings. The last value is how many of the losers' places hold a
/// winner.
pub fn podium_lists(team_style: u8, order: &[usize], winners: usize) -> (Vec<usize>, Vec<usize>, Vec<usize>, usize) {
    let (first, second) = if team_style == 2 { (1, 3) } else { (2, 2) };
    let a = winners.min(first).min(order.len());
    let b = (a + second).min(order.len());
    let extra = winners.min(b) - a;
    (order[..a].to_vec(), order[a..b].to_vec(), order[b..].to_vec(), extra)
}

/// The standings' groups of `rest` (record indices in the podium's order) with their places: one group a team in a
/// match of teams, one a player in free for all.
pub fn groups(eog: &EndOfGame, rest: &[usize], places: &[Option<usize>]) -> Vec<(Option<usize>, Vec<usize>)> {
    let mut out: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    for (&i, &place) in rest.iter().zip(places) {
        let team = eog.players[i].team_index;
        match out.last_mut() {
            Some((_, g)) if eog.team_style != 2 && eog.players[g[0]].team_index == team => g.push(i),
            _ => out.push((place, vec![i])),
        }
    }
    out
}

/// Whether record `i`'s card has a toast button: a human's that is not your own (a bot's toast reaches no one, as on
/// the podium's banners; your own banner's button is never seen, IsOwningPlayer).
pub fn card_toast(eog: &EndOfGame, i: usize) -> bool {
    !eog.info(i).bot && (eog.spectator || i != eog.me)
}

/// Builds the standings of `rest` (record indices in the podium's order, `places` theirs) under the progression's
/// steps of `container` (UI_CanvasProgressionContainer); the cards' toast buttons (UI_EOG_ToastButton, populated),
/// by record.
pub fn show_standings(
    cx: &mut Cx<'_>,
    container: WidgetId,
    eog: &EndOfGame,
    rest: &[usize],
    places: &[Option<usize>],
) -> Vec<(usize, WidgetId)> {
    let mut toasts = Vec::new();
    if rest.is_empty() {
        return toasts;
    }
    let overlay = cx.view.tree().find_in(container, "MainOverlay");
    let strip = plain(cx, "HorizontalBox", "BigMatchStandings", json!({}), json!({}), "OverlaySlot");
    {
        let w = wd(cx, strip);
        w.pad = Margin { l: 0.0, t: TOP, r: 0.0, b: 0.0 };
        w.h_align = HAlign::Center;
        w.v_align = VAlign::Top;
    }
    MenuView::add_child(cx, overlay, strip, Some(0));
    let groups = groups(eog, rest, places);
    let labelled = groups.iter().any(|g| g.0.is_some());
    for (k, (place, members)) in groups.iter().enumerate() {
        let last = k + 1 == groups.len();
        let group = plain(
            cx,
            "VerticalBox",
            "BigMatchStandingsGroup",
            json!({}),
            json!({ "Padding": { "Right": if last { 0.0 } else { GROUP_GAP } } }),
            "HorizontalBoxSlot",
        );
        MenuView::add_child(cx, strip, group, None);
        if labelled {
            label(cx, group, place.map(crate::menu::custom_text::place).unwrap_or_default());
        }
        let row = plain(cx, "HorizontalBox", "BigMatchStandingsCards", json!({}), json!({}), "VerticalBoxSlot");
        MenuView::add_child(cx, group, row, None);
        for (n, &i) in members.iter().enumerate() {
            let gap = if n + 1 == members.len() { 0.0 } else { CARD_GAP };
            if let Some(t) = card(cx, row, eog, i, gap) {
                toasts.push((i, t));
            }
        }
    }
    toasts
}

/// A group's place over its cards.
fn label(cx: &mut Cx<'_>, group: WidgetId, text: String) {
    let size = plain(
        cx,
        "SizeBox",
        "BigMatchStandingsLabelSize",
        json!({ "HeightOverride": LABEL_H, "bOverride_HeightOverride": true }),
        json!({ "Padding": { "Left": CARD_W * SLANT } }),
        "VerticalBoxSlot",
    );
    let t = plain(
        cx,
        "TextBlock",
        "BigMatchStandingsLabel",
        json!({
            "Text": { "CultureInvariantString": text },
            "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": LABEL_TEXT },
            "ColorAndOpacity": { "SpecifiedColor": linear([1.0; 4]) },
            "ShadowOffset": { "X": 2, "Y": 2 },
            "ShadowColorAndOpacity": linear([0.0, 0.0, 0.0, 0.6]),
            "TextTransformPolicy": "ETextTransformPolicy::ToUpper",
        }),
        json!({ "VerticalAlignment": "VAlign_Bottom", "HorizontalAlignment": "HAlign_Left" }),
        "SizeBoxSlot",
    );
    cx.view.tree_mut().add(size, t);
    MenuView::add_child(cx, group, size, None);
}

/// (the port's own big matches) Place `n` over a podium name plate (UI_EOG_Nametag `plate`), in the standings'
/// label's style: drawn above the plate, at its left, without changing its size (the podium centres the plate on its
/// point).
// Deviation: (the port's own) the build's podium shows no places.
pub fn plate_place(cx: &mut Cx<'_>, plate: WidgetId, n: usize) {
    let over = cx.view.tree().find_in(plate, "Overlay_6");
    let t = plain(
        cx,
        "TextBlock",
        "BigMatchPodiumPlace",
        json!({
            "Text": { "CultureInvariantString": crate::menu::custom_text::place(n) },
            "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": PLATE_PLACE_TEXT },
            "ColorAndOpacity": { "SpecifiedColor": linear([1.0; 4]) },
            "ShadowOffset": { "X": 2, "Y": 2 },
            "ShadowColorAndOpacity": linear([0.0, 0.0, 0.0, 0.6]),
            "TextTransformPolicy": "ETextTransformPolicy::ToUpper",
        }),
        json!({ "VerticalAlignment": "VAlign_Top", "HorizontalAlignment": "HAlign_Left" }),
        "OverlaySlot",
    );
    let w = wd(cx, t);
    w.transform.translation = [PLATE_PLACE_LEFT, -PLATE_PLACE_UP];
    cx.view.tree_mut().add(over, t);
}

/// One player's card: its banner (an edge in the team's colour around a dark fill, leaning as the podium's banners
/// do), its fighter's portrait standing on the bottom edge, its stat lines at the top right and its name plate
/// across the bottom edge; a human's its toast button under the stat lines (`card_toast`), returned.
fn card(cx: &mut Cx<'_>, row: WidgetId, eog: &EndOfGame, i: usize, gap: f64) -> Option<WidgetId> {
    let p = eog.player(i);
    let colour = color_for_index(cx, eog.team_colour(i));
    let size = plain(
        cx,
        "SizeBox",
        "BigMatchStandingsCard",
        json!({
            "WidthOverride": CARD_W, "bOverride_WidthOverride": true,
            "HeightOverride": CARD_H + PLATE_DOWN, "bOverride_HeightOverride": true,
        }),
        json!({ "Padding": { "Right": gap } }),
        "HorizontalBoxSlot",
    );
    MenuView::add_child(cx, row, size, None);
    let over = plain(cx, "Overlay", "BigMatchStandingsCardOverlay", json!({}), json!({}), "SizeBoxSlot");
    cx.view.tree_mut().add(size, over);
    let bottom = Margin { l: 0.0, t: 0.0, r: 0.0, b: PLATE_DOWN };
    let edge = quad(cx, "BigMatchStandingsEdge", colour, 0.0);
    wd(cx, edge).pad = bottom;
    cx.view.tree_mut().add(over, edge);
    let dark: Rgba = [colour[0] * FILL_SHARE, colour[1] * FILL_SHARE, colour[2] * FILL_SHARE, FILL_ALPHA];
    let fill = quad(cx, "BigMatchStandingsFill", dark, EDGE);
    wd(cx, fill).pad = Margin { l: EDGE, t: EDGE, r: EDGE, b: EDGE + PLATE_DOWN };
    cx.view.tree_mut().add(over, fill);
    // the fighter's portrait (the roster's), standing on the bottom edge
    if let Some(tex) = character_of(cx.view, &p.info.character).map(|c| c.portrait).filter(|t| !t.is_empty()) {
        cx.view.load_texture(&tex);
        let img = plain(cx, "Image", "BigMatchStandingsPortrait", json!({}), json!({}), "OverlaySlot");
        let w = wd(cx, img);
        w.tex = Some(tex);
        w.brush_w = PORTRAIT;
        w.brush_h = PORTRAIT;
        w.brush_tint = [1.0; 4];
        w.h_align = HAlign::Left;
        w.v_align = VAlign::Bottom;
        w.pad = Margin { l: PORTRAIT_LEFT, t: 0.0, r: 0.0, b: PLATE_DOWN + EDGE };
        cx.view.tree_mut().add(over, img);
    }
    // the stat sheet's lines side by side at the top right, scaled into their box
    let ssize = plain(
        cx,
        "SizeBox",
        "BigMatchStandingsStatsSize",
        json!({
            "WidthOverride": STATS_W, "bOverride_WidthOverride": true,
            "HeightOverride": STATS_H, "bOverride_HeightOverride": true,
        }),
        json!({
            "Padding": { "Top": EDGE + 6.0, "Right": STATS_RIGHT },
            "HorizontalAlignment": "HAlign_Right", "VerticalAlignment": "VAlign_Top",
        }),
        "OverlaySlot",
    );
    cx.view.tree_mut().add(over, ssize);
    let sscale = plain(
        cx,
        "ScaleBox",
        "BigMatchStandingsStatsScale",
        json!({ "Stretch": "EStretch::ScaleToFit", "StretchDirection": "EStretchDirection::DownOnly" }),
        json!({ "HorizontalAlignment": "HAlign_Right", "VerticalAlignment": "VAlign_Top" }),
        "SizeBoxSlot",
    );
    cx.view.tree_mut().add(ssize, sscale);
    let stats = plain(cx, "HorizontalBox", "BigMatchStandingsStats", json!({}), json!({}), "ScaleBoxSlot");
    cx.view.tree_mut().add(sscale, stats);
    for (k, r) in stat_rows(eog, i).into_iter().enumerate() {
        let w = MenuView::create(cx, "UI_EOG_StatItem");
        wd(cx, w).pad = Margin { l: if k == 0 { 0.0 } else { 12.0 }, t: 0.0, r: 0.0, b: 0.0 };
        MenuView::add_child(cx, stats, w, None);
        let colour = r.highlight.map_or([0.0; 4], |h| color_for_index(cx, h));
        let title = cx.view.game_text(r.title).to_string();
        cx.visit::<EOGStatItem, _>(w, |c, cx| c.init(cx, &title, &r.value, colour));
    }
    // the build's name plate across the bottom edge, at its own size scaled into the box
    let psize = plain(
        cx,
        "SizeBox",
        "BigMatchStandingsPlateSize",
        json!({
            "WidthOverride": PLATE_W, "bOverride_WidthOverride": true,
            "HeightOverride": PLATE_H, "bOverride_HeightOverride": true,
        }),
        json!({ "HorizontalAlignment": "HAlign_Left", "VerticalAlignment": "VAlign_Bottom" }),
        "OverlaySlot",
    );
    MenuView::add_child(cx, over, psize, None);
    let pscale = plain(
        cx,
        "ScaleBox",
        "BigMatchStandingsPlateScale",
        json!({ "Stretch": "EStretch::ScaleToFit" }),
        json!({ "HorizontalAlignment": "HAlign_Fill", "VerticalAlignment": "VAlign_Fill" }),
        "SizeBoxSlot",
    );
    MenuView::add_child(cx, psize, pscale, None);
    let plate = MenuView::create(cx, "UI_EOG_Nametag");
    // (its balloon, hidden, would keep its room under the plate)
    let balloon = cx.view.tree().find_in(plate, "UI_BalloonMessage");
    wd(cx, balloon).vis = crate::slate::Vis::Collapsed;
    MenuView::add_child(cx, pscale, plate, None);
    let your_team = eog.your_team(i);
    let is_me = !eog.spectator && i == eog.me;
    cx.visit::<EOGNametag, _>(plate, |c, cx| c.populate(cx, &p, your_team, is_me));
    // (the plate's render scale is the podium's, in screen space: here the box sizes it)
    wd(cx, plate).transform.scale = [1.0, 1.0];
    card_toast(eog, i).then(|| pocket_toast(cx, over, eog, i))
}

/// (the port's own) The toast button of record `i`'s card (its overlay `over`): the build's UI_EOG_ToastButton drawn
/// as a small square (`toast_button::square_look`: the toast icon on its teal face) in the card's open bottom right
/// corner, right of the name plate and under the stat lines, sheared to the card's lean and `TOAST_GAP` in from its
/// edges; populated as the banner's (BPI_ShowNametag's ToastButton Populate).
// Deviation: the build's toast button is a wide "GIVE TOAST +1" button over the banner (BP_Banner_PM ToastButton).
pub fn pocket_toast(cx: &mut Cx<'_>, over: WidgetId, eog: &EndOfGame, i: usize) -> WidgetId {
    let p = eog.player(i);
    // (the card's right edge leans this far left a unit down; the face's bottom stands TOAST_GAP_DOWN over the fill's)
    let lean = SLANT * CARD_W / CARD_H;
    let room = TOAST_FACE * TOAST_ROOM;
    let side = TOAST_FACE + 2.0 * room;
    let bottom = CARD_H - EDGE - TOAST_GAP_DOWN;
    // (the box is sheared about its centre: the face's bottom right corner TOAST_GAP in from the fill's edge there)
    let right = lean * bottom + EDGE + TOAST_GAP - TOAST_FACE / 2.0 * lean - room;
    let size = plain(
        cx,
        "SizeBox",
        "CardToastSize",
        json!({
            "WidthOverride": side, "bOverride_WidthOverride": true,
            "HeightOverride": side, "bOverride_HeightOverride": true,
        }),
        json!({
            "Padding": { "Right": right, "Bottom": CARD_H + PLATE_DOWN - bottom - room },
            "HorizontalAlignment": "HAlign_Right", "VerticalAlignment": "VAlign_Bottom",
        }),
        "OverlaySlot",
    );
    wd(cx, size).transform.shear = [-lean.atan().to_degrees(), 0.0];
    MenuView::add_child(cx, over, size, None);
    let scale = plain(
        cx,
        "ScaleBox",
        "CardToastScale",
        json!({ "Stretch": "EStretch::ScaleToFit" }),
        json!({ "HorizontalAlignment": "HAlign_Fill", "VerticalAlignment": "VAlign_Fill" }),
        "SizeBoxSlot",
    );
    MenuView::add_child(cx, size, scale, None);
    let w = MenuView::create(cx, "UI_EOG_ToastButton");
    MenuView::add_child(cx, scale, w, None);
    crate::menu::widgets::toast_button::square_look(cx, w);
    let your_team = eog.your_team(i);
    let is_me = !eog.spectator && i == eog.me;
    cx.visit::<EOGToastButton, _>(w, |c, cx| c.populate(cx, p, your_team, is_me));
    w
}

/// A quad of the name plate's (UI_EOG_Nametag teamColorBG: its material and sharpness) as a slanted card of
/// `colour`, filling its slot.
fn quad(cx: &mut Cx<'_>, name: &str, colour: Rgba, inset: f64) -> WidgetId {
    let mut props: Map<String, Value> = cx
        .view
        .bundle
        .widgets
        .get("UI_EOG_Nametag")
        .and_then(|c| find_node(&c.root, "teamColorBG"))
        .and_then(|n| n.p.as_object().cloned())
        .unwrap_or_default();
    // (the fill's slant is the edge's over the fill's own width)
    let s = SLANT * CARD_W / (CARD_W - 2.0 * inset);
    let s = s.min(0.5);
    props.insert("TopLeft".into(), json!({ "X": s, "Y": 0 }));
    props.insert("TopRight".into(), json!({ "X": 1, "Y": 0 }));
    props.insert("BottomLeft".into(), json!({ "X": 0, "Y": 1 }));
    props.insert("BottomRight".into(), json!({ "X": 1.0 - s, "Y": 1 }));
    props.insert("Color".into(), linear(colour));
    props.insert("SizeOverride".into(), json!({ "X": 0, "Y": 0 }));
    let q = plain(
        cx,
        "WBP_Quadrilateral",
        name,
        Value::Object(props),
        json!({ "HorizontalAlignment": "HAlign_Fill", "VerticalAlignment": "VAlign_Fill" }),
        "OverlaySlot",
    );
    let w = wd(cx, q);
    w.brush_w = 0.0;
    w.brush_h = 0.0;
    q
}

fn linear(c: Rgba) -> Value {
    json!({ "R": c[0], "G": c[1], "B": c[2], "A": c[3] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::{EndOfGame, places, podium_order};
    use mvs_sim::world::flow::PodiumEntry;

    fn entry(i: i32, team: i32, score: f32, damage: f32, winner: bool) -> PodiumEntry {
        PodiumEntry {
            player_index: i,
            team_index: team,
            ring_outs: 0,
            damage_dealt: mvs_sim::math::narrow(f64::from(damage)),
            falls: 0,
            score: mvs_sim::math::narrow(f64::from(score)),
            is_winner: winner,
            assists: 0,
            off_platform_ring_outs: 0,
            assisted: 0,
            doubles: 0,
            dodges: 0,
        }
    }

    #[test]
    fn three_against_one_keeps_every_record_on_the_classic_results() {
        for teams in [[0, 1, 0, 0], [1, 0, 1, 1]] {
            for winning_team in [0, 1] {
                for me in 0..4 {
                    let players = (0..4).zip(teams).map(|(i, t)| entry(i, t, 0.0, 0.0, t == winning_team)).collect();
                    let eog = EndOfGame { team_style: 1, me, players, cards_off: true, ..EndOfGame::default() };
                    assert!(is_big(&eog) && !eog.result_cards());
                    let order = podium_order(&eog);
                    let winners = eog.players.iter().filter(|p| p.is_winner).count();
                    let (first, second, rest, extra) = podium_lists(1, &order, winners);
                    if winners == 3 {
                        assert_eq!((first.len(), second.len(), rest.len(), extra), (2, 2, 0, 1));
                    } else {
                        assert_eq!((first.len(), second.len(), rest.len(), extra), (1, 2, 1, 0));
                    }
                    assert_eq!([first, second, rest].concat(), order);
                    assert!(EndOfGame { cards_off: false, ..eog }.result_cards());
                }
            }
        }
    }

    /// The podium's four places take the order's first four: two winners and two more in a match of teams, one
    /// winner and three more in free for all; the rest go to the standings.
    #[test]
    fn the_podium_takes_the_first_four() {
        let order: Vec<usize> = (0..8).collect();
        // 4v4: the four winners on the podium, two of them on the losers' places
        assert_eq!(podium_lists(1, &order, 4), (vec![0, 1], vec![2, 3], vec![4, 5, 6, 7], 2));
        // 3v3: three winners and the first other
        assert_eq!(podium_lists(1, &order[..6], 3), (vec![0, 1], vec![2, 3], vec![4, 5], 1));
        // four teams of two: the winning pair and the second team
        assert_eq!(podium_lists(1, &order, 2), (vec![0, 1], vec![2, 3], vec![4, 5, 6, 7], 0));
        // free for all of eight: the winner and the next three
        assert_eq!(podium_lists(2, &order, 1), (vec![0], vec![1, 2, 3], vec![4, 5, 6, 7], 0));
        // free for all of five
        assert_eq!(podium_lists(2, &order[..5], 1), (vec![0], vec![1, 2, 3], vec![4], 0));
    }

    /// Free for all of eight: the others by Score, then damage; equal ranks share a place; the standings a group each.
    #[test]
    fn free_for_all_places() {
        let scores = [3.0, 1.0, 2.0, 0.0, 2.0, 1.0, 0.0, 1.0];
        let damage = [90.0, 50.0, 40.0, 10.0, 40.0, 70.0, 20.0, 50.0];
        let players: Vec<PodiumEntry> =
            (0..8).map(|i| entry(i, i, scores[i as usize], damage[i as usize], i == 0)).collect();
        let eog = EndOfGame { team_style: 2, me: 3, players, ..EndOfGame::default() };
        let order = podium_order(&eog);
        assert_eq!(order, vec![0, 2, 4, 5, 1, 7, 6, 3]);
        let p = places(&eog, &order);
        assert_eq!(p, vec![Some(1), Some(2), Some(2), Some(4), Some(5), Some(5), Some(7), Some(8)]);
        let (_, _, rest, _) = podium_lists(2, &order, 1);
        let g = groups(&eog, &rest, &p[4..]);
        assert_eq!(g, vec![(Some(5), vec![1]), (Some(5), vec![7]), (Some(7), vec![6]), (Some(8), vec![3])]);
    }

    /// Four teams of two: the third and fourth teams in the standings, a group each under its place.
    #[test]
    fn more_teams_places() {
        let lives = [0.0, 1.0, 2.0, 0.0];
        let players: Vec<PodiumEntry> =
            (0..8).map(|i| entry(i, i % 4, lives[(i % 4) as usize], 10.0, i % 4 == 2)).collect();
        let eog = EndOfGame { team_style: 1, me: 0, teams: 4, players, ..EndOfGame::default() };
        let order = podium_order(&eog);
        assert_eq!(order, vec![2, 6, 1, 5, 0, 4, 3, 7]);
        let p = places(&eog, &order);
        assert_eq!(p, vec![Some(1), Some(1), Some(2), Some(2), Some(3), Some(3), Some(3), Some(3)]);
        let (_, _, rest, _) = podium_lists(1, &order, 2);
        assert_eq!(groups(&eog, &rest, &p[4..]), vec![(Some(3), vec![0, 4]), (Some(3), vec![3, 7])]);
    }

    /// Four teams out one after another: the one out latest is second whatever its lives; two out on one tick tie.
    #[test]
    fn more_teams_places_by_out_order() {
        let lives = [0.0, 0.0, 2.0, 0.0];
        let players: Vec<PodiumEntry> =
            (0..8).map(|i| entry(i, i % 4, lives[(i % 4) as usize], 10.0, i % 4 == 2)).collect();
        // team 3 out first, then team 0, team 1 last
        let eog = EndOfGame {
            team_style: 1,
            me: 0,
            teams: 4,
            teams_out: vec![200, 300, -1, 100],
            players,
            ..EndOfGame::default()
        };
        let order = podium_order(&eog);
        assert_eq!(order, vec![2, 6, 1, 5, 0, 4, 3, 7]);
        let p = places(&eog, &order);
        assert_eq!(p, vec![Some(1), Some(1), Some(2), Some(2), Some(3), Some(3), Some(4), Some(4)]);
        // teams 0 and 3 out on one tick: they share the third place, by index
        let tie = EndOfGame { teams_out: vec![100, 300, -1, 100], ..eog };
        let order = podium_order(&tie);
        assert_eq!(order, vec![2, 6, 1, 5, 0, 4, 3, 7]);
        assert_eq!(places(&tie, &order)[4..], [Some(3); 4]);
        // a team still in at the clock's end ranks above one out, whatever their lives
        let clock = EndOfGame { teams_out: vec![-1, 300, -1, -1], ..tie };
        assert_eq!(places(&clock, &podium_order(&clock))[2..], [Some(2), Some(2), Some(2), Some(2), Some(4), Some(4)]);
    }

    /// A card's toast button: a human's, not your own; a spectator's view gives every human one.
    #[test]
    fn who_gets_a_card_toast() {
        use crate::results::EogPlayer;
        let players: Vec<PodiumEntry> = (0..6).map(|i| entry(i, i, 0.0, 0.0, i == 0)).collect();
        let info = (0..6).map(|i| EogPlayer { bot: i % 2 == 1, ..EogPlayer::default() }).collect();
        let eog = EndOfGame { team_style: 2, me: 2, players, info, ..EndOfGame::default() };
        assert_eq!((0..6).map(|i| card_toast(&eog, i)).collect::<Vec<_>>(), [true, false, false, false, true, false]);
        let watch = EndOfGame { spectator: true, me: 6, ..eog };
        assert_eq!((0..6).map(|i| card_toast(&watch, i)).collect::<Vec<_>>(), [true, false, true, false, true, false]);
    }

    /// The places' words.
    #[test]
    fn place_words() {
        let w: Vec<String> = [1, 2, 3, 4, 8, 11, 12, 13, 21].map(crate::menu::custom_text::place).to_vec();
        assert_eq!(w, ["1st", "2nd", "3rd", "4th", "8th", "11th", "12th", "13th", "21st"]);
    }

    /// Two teams: one group, no place.
    #[test]
    fn two_teams_have_no_places() {
        let players: Vec<PodiumEntry> = (0..8).map(|i| entry(i, i % 2, 0.0, 10.0, i % 2 == 0)).collect();
        let eog = EndOfGame { team_style: 1, me: 0, players, ..EndOfGame::default() };
        let order = podium_order(&eog);
        let p = places(&eog, &order);
        assert!(p.iter().all(Option::is_none));
        let (_, _, rest, _) = podium_lists(1, &order, 4);
        assert_eq!(groups(&eog, &rest, &p[4..]), vec![(None, vec![1, 3, 5, 7])]);
    }
}
