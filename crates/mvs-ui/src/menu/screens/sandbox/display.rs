//! One set of visibility switches for the running Lab and the paused editor.
use super::{Action, Control, Edit, Row, SandboxMenu, words::display as words};
use crate::bundle::Bundle;
use crate::menu::{screens::find_node, training_config::LabToggles, widgets::common};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub shapes: [bool; 6],
    pub combos: LabToggles,
    pub hide_hud: bool,
    pub hide_fx: bool,
}

#[derive(Default)]
pub(super) struct Labels {
    pub(super) categories: [String; 4],
    pub(super) perks: std::collections::BTreeMap<String, u32>,
    shapes: [String; 6],
    colors: [u32; 6],
    hitstun: String,
    juggle: String,
}

impl SandboxMenu {
    /// Keep the imported Lab labels and the overlay's own colors, even if the player hides the HUD.
    pub fn prepare_display(&mut self, bundle: &Bundle, text: &crate::GameText, colors: [[u8; 3]; 6]) {
        let name = |key| {
            common::text(
                bundle
                    .widgets
                    .get("UI_LAB_Panel")
                    .and_then(|c| find_node(&c.root, key))
                    .and_then(|node| node.p.get("LabelText")),
            )
        };
        self.display_labels = Labels {
            categories: crate::menu::widgets::perks::T_CATEGORY.map(|key| {
                bundle.texts.get(key).map(String::as_str).or_else(|| text.get("", key)).unwrap_or_default().into()
            }),
            perks: bundle.menu.iter().flat_map(|m| &m.perks).map(|(id, p)| (id.clone(), p.category)).collect(),
            shapes: [
                name("toggleHitboxes"),
                name("toggleHurtboxes"),
                words::CAPSULES.into(),
                words::PROJECTILES.into(),
                words::STAGE.into(),
                words::STATES.into(),
            ],
            colors: colors.map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])),
            hitstun: name("toggleHitstunCombo"),
            juggle: name("toggleJuggleCombo"),
        };
    }

    pub(super) fn display_rows(&mut self) {
        let current = self.display;
        let set = |value| Edit::App(Action::Display(value));
        self.heading(words::COLLISION);
        for (i, on) in current.shapes.into_iter().enumerate() {
            if i == 5 {
                self.heading(words::READOUTS);
            }
            let mut next = current;
            next.shapes[i] = !on;
            self.row(
                Row::Toggle(self.display_labels.shapes[i].clone(), on, Some(self.display_labels.colors[i])),
                Control::Buttons(vec![set(next)]),
            );
        }
        let combo = current.combos;
        self.check(
            self.display_labels.hitstun.clone(),
            combo.hitstun_combo,
            set(Display { combos: LabToggles { hitstun_combo: !combo.hitstun_combo, ..combo }, ..current }),
        );
        self.check(
            self.display_labels.juggle.clone(),
            combo.juggle_combo,
            set(Display { combos: LabToggles { juggle_combo: !combo.juggle_combo, ..combo }, ..current }),
        );
        self.heading(words::SCREEN);
        self.check(words::HUD, current.hide_hud, set(Display { hide_hud: !current.hide_hud, ..current }));
        self.check(words::FX, current.hide_fx, set(Display { hide_fx: !current.hide_fx, ..current }));
    }
}
