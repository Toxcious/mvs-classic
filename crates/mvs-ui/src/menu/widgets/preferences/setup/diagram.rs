//! Controller Setup's live device drawing. Hardware determines the case and control placement.
//! The icon preference changes the legends, never the positions of the reported buttons.
mod art;
mod controls;

use super::{Cx, Device, WidgetId, block, node, place, text, visible, wd};
use crate::bindings::PAD_BUTTONS;
use crate::controllers::{Model, NINTENDO_FACES, Style};
use crate::prompts;
use art::*;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Diagram {
    canvas: WidgetId,
    image: WidgetId,
    labels: [WidgetId; 10],
    last: Option<Look>,
}

#[derive(Debug, PartialEq)]
struct Look {
    matrix: [f64; 6],
    model: Model,
    style: Style,
    /// The game's button for the bottom, right, left and top one, where they go by letter.
    letters: Option<[usize; 4]>,
    touch: bool,
    buttons: u16,
    axes: [f32; 6],
    target: Option<usize>,
}

pub(super) fn exit_labels(d: &Device) -> [&'static str; 2] {
    [8, 9].map(|i| prompts::label(d.style.effective(d.detected), PAD_BUTTONS[i]).unwrap_or_default())
}

impl Diagram {
    pub(super) fn make(cx: &mut Cx<'_>, root: WidgetId) -> Self {
        let canvas = node(cx, "CanvasPanel", "PadDiagram");
        place(cx, root, canvas, [0., 107., 700., 269.]);
        let image = block(cx, canvas, [0., 0., 700., 269.], [1.; 4]);
        wd(cx, image).name = "PadArt".into();
        wd(cx, image).mesh = Some(Arc::default());
        let labels = std::array::from_fn(|i| {
            text(cx, canvas, "PadLegend", [0., 0., 30., 26.], if i < 4 { 22. } else { 16. }, true)
        });
        Self { canvas, image, labels, last: None }
    }

    pub(super) fn refresh(&mut self, cx: &mut Cx<'_>, device: Option<&Device>, target: Option<usize>) {
        visible(cx, self.canvas, device.is_some());
        let Some(d) = device else { return };
        let Some(p) = cx.view.tree().painted(self.image) else { return };
        let mut matrix = p.transform;
        let shake = if d.vibrating { (cx.view.now() * 145.).sin() * 2.6 } else { 0. };
        matrix[4] += shake * matrix[0];
        let look = Look {
            matrix,
            model: d.model,
            style: d.style.effective(d.detected),
            // (the wizard draws a whole upright pad for a single Joy-Con)
            letters: (d.detected == Style::NintendoLetters)
                .then(|| if target.is_some() { Some(NINTENDO_FACES) } else { d.model.letters() })
                .flatten(),
            touch: matches!(d.detected, Style::Ps4 | Style::Ps5),
            buttons: d.buttons,
            axes: d.axes,
            target,
        };
        if self.last.as_ref() == Some(&look) {
            return;
        }
        let mut pad =
            Preview { art: Art { matrix, quads: Vec::with_capacity(4000) }, look: &look, legends: [None; 10] };
        pad.draw();
        wd(cx, self.image).mesh = Some(Arc::new(pad.art.quads));
        for (i, (w, legend)) in self.labels.into_iter().zip(pad.legends).enumerate() {
            let fit = cx.view.tree().widget(w).parent.unwrap();
            visible(cx, fit, legend.is_some());
            if let Some(([x, y], width, tint)) = legend {
                let pos = &mut wd(cx, fit).offsets;
                pos.l = x + shake - width / 2.;
                pos.t = y - 13.;
                pos.r = width;
                let label = wd(cx, w);
                label.color = rgb(tint);
                // The right Joy-Con rotates clockwise into SDL's sideways layout.
                let key = if let Some(letters) = look.letters.filter(|_| i < 4) {
                    letters[i]
                } else if look.model == Model::JoyRight && target.is_none() && look.style == Style::Nintendo && i < 4 {
                    [1, 3, 0, 2][i]
                } else {
                    i
                };
                let name = prompts::label(look.style, PAD_BUTTONS[key]).unwrap_or_default();
                if label.text != name {
                    label.text = name.into();
                }
            }
        }
        self.last = Some(look);
    }
}

struct Preview<'a> {
    art: Art,
    look: &'a Look,
    legends: [Option<(Point, f64, u32)>; 10],
}

impl Preview<'_> {
    fn down(&self, i: usize) -> bool {
        self.look.target.map_or(self.look.buttons & (1 << i) != 0, |step| step == i)
    }

    fn draw(&mut self) {
        use Model::*;
        let model = self.look.model;
        let sony = matches!(model, Ps4 | Ps5);
        let pair = model == JoyPair;
        let single = matches!(model, JoyLeft | JoyRight);
        // A custom mapping can assign controls a sideways Joy-Con doesn't normally have.
        // Show the full logical pad while teaching those controls.
        if single && self.look.target.is_none() {
            self.sideways();
            return;
        }
        let offset = if pair { 116. } else { 134. };
        for i in 0..2 {
            let x = 350. + if i == 0 { -offset } else { offset };
            self.shoulder(i, x);
        }
        if pair {
            self.art.plate([350., 147.], [162., 178.], 18., 0x38435c, 0x151b32);
            for (x, a, b) in [(234., 0x39e3fa, 0x0594bb), (466., 0xff6760, 0xcc304a)] {
                self.art.plate([x, 150.], [121., 230.], 42., INK, INK);
                self.art.plate([x, 148.], [115., 223.], 39., a, b);
            }
            for i in 0..4 {
                self.art.disc([311., 118. + 10. * i as f64], 3., if i == 0 { MINT } else { INK }, INK);
            }
        } else {
            self.art.shell(model);
        }
        let symmetric = sony || model == Generic;
        let (left, right, dpad, face) = if pair {
            ([234., 105.], [466., 205.], [234., 202.], [466., 105.])
        } else if symmetric {
            ([285., 168.], [415., 168.], [216., 106.], [484., 106.])
        } else {
            ([222., 103.], [411., 156.], [293., 155.], [478., 103.])
        };
        if sony {
            for x in [285., 415.] {
                self.art.disc([x, 168.], 43., DARK, INK);
            }
            self.art.plate([350., 81.], [136., 72.], 15., MINT, INK);
            let active = self.look.touch && self.down(8);
            self.art.plate(
                [350., 81.],
                [131., 66.],
                13.,
                if active { YELLOW } else { 0x3c486b },
                if active { 0xff9f14 } else { DARK },
            );
            for row in 0..4 {
                for col in 0..14 {
                    self.art.disc([298. + col as f64 * 8., 68. + row as f64 * 8.], 1.2, DARK, DARK);
                }
            }
            if !self.look.touch {
                self.small(8, [263., 62.]);
            }
            self.small(9, [437., 62.]);
            for i in 0..5 {
                self.art.disc([334. + 8. * i as f64, 128.], 2., MINT, MINT);
            }
        } else {
            let gap = if pair { 84. } else { 45. };
            for i in 0..2 {
                self.small(8 + i, [350. + if i == 0 { -gap } else { gap }, if pair { 59. } else { 86. }]);
            }
            if !pair {
                self.art.disc([350., 68.], 15., INK, DARK);
                self.art.disc([350., 68.], 10., RIM, DARK);
                self.art.plate([350., 68.], [11., 4.], 2., MINT, MINT);
            }
        }
        self.dpad(dpad, pair);
        self.face(face);
        self.stick(0, left);
        self.stick(1, right);
    }

    fn sideways(&mut self) {
        let left = self.look.model == Model::JoyLeft;
        let (top, base) = if left { (0x43e8fc, 0x098ead) } else { (0xff7770, 0xd13646) };
        self.art.plate([350., 131.], [286., 144.], 26., INK, INK);
        for (i, x) in [262., 438.].into_iter().enumerate() {
            let c = if self.down(4 + i) { YELLOW } else { RIM };
            self.art.plate([x, 60.], [68., 20.], 8., c, c);
        }
        self.art.plate([350., 146.], [396., 158.], 62., INK, INK);
        self.art.plate([350., 143.], [389., 147.], 60., top, base);
        self.stick(0, [238., 145.]);
        if left && self.look.style == Style::Nintendo {
            self.dpad([462., 145.], true);
        } else {
            self.face([462., 145.]);
        }
        // Both mini pads report their system button as Start, including the minus key.
        self.small(9, [350., 113.]);
        self.art.plate([350., 174.], [27., 27.], if left { 4. } else { 13. }, DARK, INK);
    }
}
