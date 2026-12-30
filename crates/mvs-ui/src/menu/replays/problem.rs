//! Replay requirements that can be explained before Watch. Keep the ID and revision
//! separate from the instructions so both stay readable even for long package IDs.

use super::{
    BODY_FACE, CREAM, Cx, ICON_WARNING, Margin, MenuView, PANEL_PAD, PANEL_W, ReplayRow, TITLE_FACE, VAlign, WARNING,
    WidgetId, add, block, custom_text, fit, label, plain, set, shadowed_icon, sized,
};
use custom_text::replays as words;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayProblem {
    Rule { id: String, revision: String, disabled: bool },
    Fighter { id: String, name: String, revision: String },
    Stage(String),
    Invalid(String),
}

impl From<String> for ReplayProblem {
    fn from(details: String) -> Self {
        Self::Invalid(details)
    }
}

impl From<&str> for ReplayProblem {
    fn from(details: &str) -> Self {
        Self::Invalid(details.to_owned())
    }
}

impl ReplayProblem {
    /// Full message if the file or a required mod changed after the list was read.
    pub fn message(&self) -> String {
        match self {
            Self::Rule { id, disabled: true, .. } => words::rule(id, true),
            Self::Rule { id, revision, .. } => custom_text::replay_rule_missing(id, revision),
            Self::Fighter { id, revision, .. } => custom_text::replay_fighter_missing(id, revision),
            Self::Stage(message) | Self::Invalid(message) => message.clone(),
        }
    }

    fn heading(&self) -> &'static str {
        match self {
            Self::Rule { disabled: true, .. } => words::DISABLED,
            Self::Rule { .. } => words::RULE,
            Self::Fighter { .. } => words::FIGHTER,
            Self::Stage(_) => words::STAGE,
            Self::Invalid(_) => custom_text::REPLAY_MOD_REQUIRED,
        }
    }

    fn advice(&self) -> String {
        match self {
            Self::Rule { id, disabled, .. } => words::rule(id, *disabled),
            Self::Fighter { name, .. } => words::fighter(name),
            Self::Stage(message) | Self::Invalid(message) => message.clone(),
        }
    }

    fn required(&self) -> Option<String> {
        match self {
            Self::Rule { id, revision, .. } | Self::Fighter { id, revision, .. } => Some(words::revision(id, revision)),
            Self::Stage(_) | Self::Invalid(_) => None,
        }
    }
}

impl ReplayRow {
    pub(super) fn unreadable(&self) -> bool {
        !self.playable && !self.map_gone && self.mod_problem.is_none()
    }

    pub(super) fn tag(&self) -> Option<&'static str> {
        if self.map_gone {
            Some(custom_text::REPLAY_MAP_GONE)
        } else {
            self.mod_problem.as_ref().map(ReplayProblem::heading)
        }
    }
}

/// Rebuilt only on a change of selection. The parent reserves all of the space
/// above the actions, even when the selected replay needs no warning.
pub(super) fn fill(cx: &mut Cx<'_>, area: WidgetId, row: Option<&ReplayRow>) {
    for child in cx.view.tree().widget(area).children.clone() {
        MenuView::discard(cx, child);
    }
    let Some(row) = row.filter(|r| !r.playable) else { return };
    let (heading, detail, revision) = if row.unreadable() {
        (words::UNREADABLE, words::NO_DETAILS.to_owned(), None)
    } else if row.map_gone {
        (custom_text::REPLAY_MAP_GONE, String::new(), None)
    } else if let Some(p) = &row.mod_problem {
        (p.heading(), p.advice(), p.required())
    } else {
        return;
    };

    let width = PANEL_W - 2.0 * PANEL_PAD;
    let card = sized(cx, "ProblemCard", width, f64::NAN);
    set(cx, card, |x| x.v_align = if row.unreadable() { VAlign::Center } else { VAlign::Top });
    add(cx, area, card);
    let layers = plain(cx, "Overlay", "ProblemLayers");
    add(cx, card, layers);
    let back = block(cx, "ProblemBack", [0.054, 0.035, 0.034, 1.0]);
    add(cx, layers, back);
    let edge = sized(cx, "ProblemEdge", 7.0, f64::NAN);
    set(cx, edge, |x| x.h_align = super::HAlign::Left);
    add(cx, layers, edge);
    let bar = block(cx, "ProblemBar", WARNING);
    add(cx, edge, bar);
    let col = plain(cx, "VerticalBox", "ProblemWords");
    let pad = Margin { l: 28.0, t: 17.0, r: 22.0, b: 19.0 };
    set(cx, col, |x| x.pad = pad);
    add(cx, layers, col);
    let line = plain(cx, "HorizontalBox", "ProblemHeading");
    add(cx, col, line);
    let icon = shadowed_icon(cx, "ProblemIcon", ICON_WARNING, 34.0, CREAM);
    set(cx, icon, |x| {
        x.v_align = VAlign::Center;
        x.pad = Margin { r: 14.0, ..Margin::default() };
    });
    add(cx, line, icon);
    let title = label(cx, "ProblemTitle", TITLE_FACE, 34.0, WARNING);
    set(cx, title, |x| {
        x.text = heading.to_owned();
        x.upper = true;
    });
    let fitted = fit(cx, title);
    set(cx, fitted, |x| x.fill = 1.0);
    add(cx, line, fitted);
    if !detail.is_empty() {
        let body = label(cx, "ProblemAdvice", BODY_FACE, 26.0, CREAM);
        set(cx, body, |x| {
            x.text = detail;
            x.wrap_at = width - pad.l - pad.r;
            x.pad = Margin { t: 7.0, ..Margin::default() };
        });
        add(cx, col, body);
    }
    if let Some(revision) = revision {
        let line = plain(cx, "HorizontalBox", "ProblemVersion");
        set(cx, line, |x| x.pad = Margin { t: 10.0, ..Margin::default() });
        add(cx, col, line);
        let key = label(cx, "VersionLabel", TITLE_FACE, 21.0, CREAM);
        set(cx, key, |x| {
            x.text = words::REQUIRED.to_owned();
            x.pad = Margin { r: 12.0, ..Margin::default() };
        });
        add(cx, line, key);
        let value = label(cx, "VersionValue", BODY_FACE, 21.0, [0.89, 0.70, 0.52, 1.0]);
        set(cx, value, |x| x.text = revision);
        let fitted = fit(cx, value);
        set(cx, fitted, |x| x.fill = 1.0);
        add(cx, line, fitted);
    }
}
