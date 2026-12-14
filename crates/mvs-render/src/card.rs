//! (the port's own, dev) Pictures standing in the stage, for a filmed clip (`mvs --film`, its `cards`): a PNG on a
//! rectangle in the world, so a title stands behind the fighters and shifts with the camera as the stage does.
//!
//! A card is a look's shape (`look/card.hlsl`) drawn after the lighting and the fog (which would haze it by the depth of
//! what stands behind it) and before the weather, the translucent effects and the post chain, which take it as they
//! take the stage.
//! It is hidden where the scene stands in front of it, a fighter or a platform, by the scene's depth
//! (`Renderer::cards_over` draws it after the translucent scenery instead, which is laid over the scene whatever
//! its distance). It is
//! not lit: its colour is the picture's, times its `gain` (over 1 it blooms).

use std::path::Path;
use std::sync::Arc;

use crate::gpu::Gpu;
use crate::look::{Look, LookFile, Placed, Shape};
use crate::renderer::Frame;
use crate::{Error, Result};

const SHADER: &str = include_str!("look/card.hlsl");

/// A card of one frame: the picture `image` (`Cards::load`'s) on the rectangle of centre `center` and half axes `u`
/// (its right edge) and `v` (its top edge), world cm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub image: usize,
    pub center: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    /// How much of it shows, 0..1.
    pub alpha: f32,
    /// Its brightness: 1 is the picture's own colour before the post chain.
    pub gain: f32,
    /// How much of it shows from its left edge, 0..1 (a wipe), and the wipe's soft edge as a share of its width.
    pub wipe: [f32; 2],
}

/// The pictures loaded and the cards of the frame.
#[derive(Debug, Default)]
pub struct Cards {
    looks: Vec<Look>,
    shown: Vec<Card>,
    placed: Vec<Placed>,
}

pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(("card.hlsl", SHADER)))
}

pub(crate) fn look_file() -> LookFile {
    let shape = Shape {
        entry: "Card".to_owned(),
        center: [0.0; 3],
        u: [0.0; 3],
        v: [0.0; 3],
        blend: crate::look::Blend::Alpha,
        velocity: [0.0; 3],
        params: Vec::new(),
    };
    LookFile { shapes: vec![shape], ..LookFile::default() }
}

impl Cards {
    /// The PNG at `path` loaded: its index for `Card::image` and its size.
    pub(crate) fn load(&mut self, gpu: &Gpu, assets: &crate::assets::Assets, path: &Path) -> Result<(usize, [u32; 2])> {
        let name = path.display().to_string();
        let bytes = std::fs::read(path).map_err(|e| Error::Format { what: name.clone(), why: e.to_string() })?;
        let texture = crate::assets::png_texture(gpu, &bytes, &name)?;
        let size = [texture.desc.size[0], texture.desc.size[1]];
        let mut look = Look::build(gpu, assets, look_file(), Some(("card.hlsl", SHADER)), Path::new("card"))?;
        look.reads_copy = vec![false];
        look.set_texture(0, Arc::new(texture));
        self.looks.push(look);
        Ok((self.looks.len() - 1, size))
    }

    /// The cards the next frames draw.
    pub(crate) fn set(&mut self, cards: &[Card]) {
        self.shown.clear();
        self.shown.extend_from_slice(cards);
    }

    /// The frame's cards into SceneColor.
    pub(crate) fn draw(&mut self, fr: &Frame) -> Result<()> {
        for c in self.shown.iter().filter(|c| c.alpha > 0.0) {
            let Some(look) = self.looks.get_mut(c.image) else { continue };
            self.placed.clear();
            self.placed.push(Placed {
                shape: 0,
                center: c.center,
                u: c.u,
                v: c.v,
                params: vec![[c.alpha, c.gain, c.wipe[0], c.wipe[1]]],
            });
            look.draw_placed(fr, &self.placed, false)?;
        }
        Ok(())
    }
}
