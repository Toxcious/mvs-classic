//! (the port's own) Winner Stays On on the results screen: who plays next. A rotation's match is a 1 vs 1; at its
//! result the host core rotates the seats and the lobby's state goes to every member with the stop naming the next
//! pair (`LobbyData::stop`). The screen shows that pair, its two names on their teams' bars (the big match row's name
//! bars) with the beta's "VS" between them (UI_DetailedText_VS_PM, the pre-match's), beside "Next Game",
//! and a numbered line below them. It shows with the stat sheets ("ShowStats") and follows the lobby's later states: a
//! change in the stop (a step out, a leave) names the new pair, and the rotation ending (fewer than three in it, the
//! leader's switch) takes the line away.

use mvs_protocol::lobby_rules::{LobbyData, ROTATION_MIN};
use serde_json::json;

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text as text;
use crate::menu::view::MenuView;
use crate::menu::widgets::common::color_for_index;
use crate::menu::widgets::controls::wd;
use crate::menu::widgets::lobby_chat::{linear, plain};
use crate::slate::{HAlign, Margin, VAlign, WidgetId};

/// The box's place in the 2560 x 1440 canvas: centred at the bottom, under the name plates and clear of the NEXT
/// button and the stat sheets.
const BOTTOM: f64 = 36.0;
/// A name bar and its text, the "VS" between two, the header's and the line's text.
const NAME_W: f64 = 400.0;
const NAME_H: f64 = 60.0;
const NAME_TEXT: f64 = 30.0;
const VS_W: f64 = 100.0;
const VS_H: f64 = 66.0;
const LINE_TEXT: f64 = 24.0;
const GOLD: Rgba = [1.0, 0.74, 0.025, 1.0];
const AQUA: Rgba = [0.28, 0.77, 0.74, 1.0];
const SLANT: f64 = 9.0;

/// A name the line shows, and whether it is the local player's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextName {
    pub name: String,
    pub me: bool,
}

/// The next game of a rotation: its pair in team order (the seats'), then the line behind it in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextUp {
    pub pair: [NextName; 2],
    pub line: Vec<NextName>,
}

/// What the lobby's last state says to the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextNews {
    Show(NextUp),
    /// No rotation (any other match, the rule off, fewer than three in it): no line.
    Hide,
    /// The rotation goes on with no stop to read (its result not in yet, or its next game begun): as it is.
    Keep,
}

/// The news of the lobby's last state for the player `me` (an account id).
pub fn news(lobby: Option<&LobbyData>, me: &str) -> NextNews {
    let Some(l) = lobby else { return NextNews::Hide };
    let seated = l.teams.iter().flatten().filter(|p| !p.is_bot).count();
    let in_line = l.spectators.iter().filter(|p| !p.sits_out).count();
    if !l.options.rotation || seated + in_line < ROTATION_MIN {
        return NextNews::Hide;
    }
    // (a stop with one seat waiting for the line names no pair yet)
    let Some([a, b]) = l.stop.as_ref().map(|s| s.pair.as_slice()) else { return NextNews::Keep };
    let named = |id: &str| {
        let p = l.teams.iter().flatten().chain(&l.spectators).find(|p| p.account_id == id);
        NextName { name: p.map_or_else(String::new, |p| p.username.clone()), me: id == me }
    };
    let line = l
        .spectators
        .iter()
        .filter(|p| !p.sits_out && p.account_id != *a && p.account_id != *b)
        .map(|p| named(&p.account_id))
        .collect();
    NextNews::Show(NextUp { pair: [named(a), named(b)], line })
}

/// The screen's line: what it shows and its widget.
#[derive(Debug, Default)]
pub struct NextLine {
    up: Option<NextUp>,
    widget: Option<WidgetId>,
    /// `up` changed since the widget was made.
    changed: bool,
}

impl NextLine {
    /// The lobby's news taken in; the widget follows at the next `draw`. True: what the line shows changed.
    pub fn hear(&mut self, news: NextNews) -> bool {
        let up = match news {
            NextNews::Show(n) => Some(n),
            NextNews::Hide => None,
            NextNews::Keep => return false,
        };
        if up == self.up {
            return false;
        }
        self.up = up;
        self.changed = true;
        true
    }

    /// What the line shows now.
    pub fn shown(&self) -> Option<&NextUp> {
        self.up.as_ref()
    }

    /// The widget made again under `container`'s overlay (UI_CanvasProgressionContainer's MainOverlay) after a
    /// change, or taken away.
    pub fn draw(&mut self, cx: &mut Cx<'_>, container: WidgetId) {
        if !self.changed {
            return;
        }
        self.changed = false;
        if let Some(w) = self.widget.take() {
            MenuView::discard(cx, w);
        }
        if let Some(up) = self.up.clone() {
            self.widget = Some(build(cx, container, &up));
        }
    }
}

fn build(cx: &mut Cx<'_>, container: WidgetId, up: &NextUp) -> WidgetId {
    let overlay = cx.view.tree().find_in(container, "MainOverlay");
    let col = plain(cx, "VerticalBox", "RotationNext", json!({}), json!({}), "OverlaySlot");
    {
        let w = wd(cx, col);
        w.pad = Margin { l: 0.0, t: 0.0, r: 0.0, b: BOTTOM };
        w.h_align = HAlign::Center;
        w.v_align = VAlign::Bottom;
    }
    MenuView::add_child(cx, overlay, col, Some(0));
    let row = plain(cx, "HorizontalBox", "RotationNextPair", json!({}), json!({}), "VerticalBoxSlot");
    wd(cx, row).h_align = HAlign::Center;
    MenuView::add_child(cx, col, row, None);
    let header = label(cx, "RotationNextHeader", &text::NEXT_GAME.to_uppercase(), 27.0, GOLD);
    wd(cx, header).pad.r = 22.0;
    cx.view.tree_mut().add(row, header);

    // Keep team order even when the local player is on the right or in line.
    for (k, n) in up.pair.iter().enumerate() {
        let team = u8::try_from(k).unwrap_or(0);
        let colour = color_for_index(cx, i32::try_from(mvs_view::skins::team_index_palette(team)).unwrap_or(0));
        let bar = name_bar(cx, n, colour);
        cx.view.tree_mut().add(row, bar);
        if k == 0 {
            let vs = vs(cx);
            MenuView::add_child(cx, row, vs, None);
        }
    }
    if !up.line.is_empty() {
        let width = plain(
            cx,
            "SizeBox",
            "RotationQueue",
            json!({ "WidthOverride": 1480, "bOverride_WidthOverride": true,
                    "HeightOverride": 48, "bOverride_HeightOverride": true }),
            json!({ "Padding": { "Top": 10 }, "HorizontalAlignment": "HAlign_Center" }),
            "VerticalBoxSlot",
        );
        cx.view.tree_mut().add(col, width);
        let line = fitted_row(cx, width, "RotationNextLine");
        let head = label(cx, "RotationNextLineLabel", &text::IN_LINE.to_uppercase(), LINE_TEXT, AQUA);
        cx.view.tree_mut().add(line, head);
        for (k, n) in up.line.iter().enumerate() {
            let badge = plain(
                cx,
                "Border",
                "RotationPlace",
                json!({ "Background": {}, "BrushColor": linear([0.025, 0.053, 0.119, 1.0]) }),
                json!({ "VerticalAlignment": "VAlign_Center", "Padding": { "Left": 28, "Right": 14 } }),
                "HorizontalBoxSlot",
            );
            wd(cx, badge).transform.shear[0] = -SLANT;
            let number = label(cx, "RotationNextNumber", &(k + 1).to_string(), LINE_TEXT, GOLD);
            wd(cx, number).pad = Margin { l: 12.0, t: 1.0, r: 12.0, b: 1.0 };
            wd(cx, number).transform.shear[0] = SLANT;
            cx.view.tree_mut().add(badge, number);
            cx.view.tree_mut().add(line, badge);
            add_name(cx, line, n, LINE_TEXT);
        }
    }
    col
}

fn label(cx: &mut Cx<'_>, name: &str, t: &str, size: f64, colour: Rgba) -> WidgetId {
    plain(
        cx,
        "TextBlock",
        name,
        json!({
            "Text": { "CultureInvariantString": t },
            "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": size },
            "ColorAndOpacity": { "SpecifiedColor": linear(colour) },
            "ShadowOffset": { "X": 0, "Y": 3 },
            "ShadowColorAndOpacity": linear([0.005, 0.009, 0.02, 1.0]),
        }),
        json!({ "VerticalAlignment": "VAlign_Center" }),
        "HorizontalBoxSlot",
    )
}

/// Fit a whole group, including the local tag, inside a seat or the space between the two footer controls.
fn fitted_row(cx: &mut Cx<'_>, parent: WidgetId, name: &str) -> WidgetId {
    let fit = plain(
        cx,
        "ScaleBox",
        "RotationNextScale",
        json!({ "Stretch": "EStretch::ScaleToFit", "StretchDirection": "EStretchDirection::DownOnly" }),
        json!({}),
        "BorderSlot",
    );
    wd(cx, fit).pad = Margin { l: 12.0, r: 12.0, ..Margin::default() };
    let row = plain(cx, "HorizontalBox", name, json!({}), json!({}), "ScaleBoxSlot");
    cx.view.tree_mut().add(parent, fit);
    cx.view.tree_mut().add(fit, row);
    row
}

fn add_name(cx: &mut Cx<'_>, row: WidgetId, n: &NextName, size: f64) {
    let name = label(cx, "RotationNextNameLabel", &n.name, size, [1.0; 4]);
    cx.view.tree_mut().add(row, name);
    if n.me {
        let tag = label(cx, "RotationNextYou", text::seats::YOU, 21.0, GOLD);
        let w = wd(cx, tag);
        w.pad.l = 12.0;
        w.outline = 2.0;
        w.outline_color = [0.005, 0.009, 0.02, 1.0];
        cx.view.tree_mut().add(row, tag);
    }
}

fn name_bar(cx: &mut Cx<'_>, n: &NextName, colour: Rgba) -> WidgetId {
    let size = plain(
        cx,
        "SizeBox",
        "RotationNextName",
        json!({
            "WidthOverride": NAME_W, "bOverride_WidthOverride": true,
            "HeightOverride": NAME_H, "bOverride_HeightOverride": true,
        }),
        json!({ "VerticalAlignment": "VAlign_Center" }),
        "HorizontalBoxSlot",
    );
    let bar = plain(
        cx,
        "Border",
        "RotationNextNameBar",
        json!({ "Background": {}, "BrushColor": linear(colour) }),
        json!({}),
        "SizeBoxSlot",
    );
    wd(cx, bar).transform.shear[0] = -SLANT;
    cx.view.tree_mut().add(size, bar);
    let row = fitted_row(cx, bar, "RotationNextPlayer");
    wd(cx, row).transform.shear[0] = SLANT;
    add_name(cx, row, n, NAME_TEXT);
    size
}

/// The pre-match's "VS" (UI_DetailedText_VS_PM, its text the beta's line), scaled into its box.
fn vs(cx: &mut Cx<'_>) -> WidgetId {
    let size = plain(
        cx,
        "SizeBox",
        "RotationNextVS",
        json!({
            "WidthOverride": VS_W, "bOverride_WidthOverride": true,
            "HeightOverride": VS_H, "bOverride_HeightOverride": true,
        }),
        json!({}),
        "HorizontalBoxSlot",
    );
    wd(cx, size).v_align = VAlign::Center;
    let fit = plain(
        cx,
        "ScaleBox",
        "RotationNextVSScale",
        json!({ "Stretch": "EStretch::ScaleToFit", "StretchDirection": "EStretchDirection::DownOnly" }),
        json!({ "VerticalAlignment": "VAlign_Center", "HorizontalAlignment": "HAlign_Center" }),
        "SizeBoxSlot",
    );
    cx.view.tree_mut().add(size, fit);
    let w = MenuView::create(cx, "UI_DetailedText_VS_PM");
    MenuView::add_child(cx, fit, w, None);
    size
}

#[cfg(test)]
mod tests {
    use mvs_protocol::lobby_rules::{LobbyPlayer, RotationStop};

    use super::*;

    fn row(id: &str) -> LobbyPlayer {
        LobbyPlayer { account_id: id.into(), username: format!("N{id}"), ..LobbyPlayer::default() }
    }

    fn lobby(line: &[&str]) -> LobbyData {
        let mut l = LobbyData {
            teams: vec![vec![row("a")], vec![row("c")]],
            spectators: line.iter().map(|id| row(id)).collect(),
            ..LobbyData::default()
        };
        l.options.rotation = true;
        l.stop = Some(RotationStop { pair: vec!["a".into(), "c".into()], ms: 10_000 });
        l
    }

    fn name(n: &str, me: bool) -> NextName {
        NextName { name: n.into(), me }
    }

    /// The stop's pair in team order, the line behind it (one sitting out skipped), the local player marked.
    #[test]
    fn the_stop_names_the_pair_and_the_line() {
        let mut l = lobby(&["d", "b"]);
        l.spectators.insert(1, LobbyPlayer { sits_out: true, ..row("e") });
        let NextNews::Show(up) = news(Some(&l), "b") else { panic!("a line") };
        assert_eq!(up.pair, [name("Na", false), name("Nc", false)]);
        assert_eq!(up.line, [name("Nd", false), name("Nb", true)]);
    }

    /// No lobby, the rule off or fewer than three in it: nothing; the rule on with no stop: as it is.
    #[test]
    fn a_rotation_that_ends_shows_nothing() {
        assert_eq!(news(None, "a"), NextNews::Hide);
        let mut l = lobby(&["b"]);
        l.options.rotation = false;
        assert_eq!(news(Some(&l), "a"), NextNews::Hide);
        let mut l = lobby(&["b"]);
        l.spectators[0].sits_out = true;
        assert_eq!(news(Some(&l), "a"), NextNews::Hide);
        let mut l = lobby(&["b"]);
        l.stop = None;
        assert_eq!(news(Some(&l), "a"), NextNews::Keep);
    }

    /// The line keeps what it shows through `Keep` and drops it on `Hide`.
    #[test]
    fn the_line_follows_the_news() {
        let mut n = NextLine::default();
        let NextNews::Show(up) = news(Some(&lobby(&["b"])), "a") else { panic!("a line") };
        assert!(n.hear(NextNews::Show(up.clone())));
        assert!(!n.hear(NextNews::Show(up.clone())), "the same pair again changes nothing");
        assert!(!n.hear(NextNews::Keep));
        assert_eq!(n.shown(), Some(&up));
        assert!(n.hear(NextNews::Hide));
        assert_eq!(n.shown(), None);
    }
}
