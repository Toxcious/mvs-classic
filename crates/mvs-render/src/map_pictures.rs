//! (the port's own) The pictures of the port's custom maps (`mvs_stage::shipped`): each a shot of the composed stage
//! the game takes once on the player's machine and keeps beside the store (`mvs_app::map_pictures`), never one of the
//! build's files. A map's picture is named `port_map_picture_<map>` wherever a brush names a texture; until its shot
//! is made the name draws its base map's picture ([`Assets::set_map_picture`](crate::assets::Assets)).
//!
//! The holidays' news card has one too (`NEWS_HOLIDAYS`): a beta stage with its Christmas decorations, wide.

/// The start of every map picture's name.
pub const PREFIX: &str = "port_map_picture_";

/// The side of a picture (square, as the build's MapBG_* pictures, which are 2048 x 2048).
// Deviation: half the build's side: a card or a tile draws it at a few hundred pixels, and the picture is kept on the
// GPU for the program's life (`Assets` images).
pub const SIZE: u32 = 1024;

/// The holidays' news card's picture (the menus' `promo`): a shot of `NEWS_STAGE` with its decorations on.
pub const NEWS_HOLIDAYS: &str = "port_map_picture_news_holidays";

/// The stage of `NEWS_HOLIDAYS`: Sky Arena (its standard layout) at night in the snow (`mvs_app::map_pictures`).
pub const NEWS_STAGE: &str = "m011";

/// The size of `NEWS_HOLIDAYS`: the news page's picture is 1920 x 1080 and its card's 500 x 275.
// Deviation: under the page's size, as the maps' pictures are: the picture is kept on the GPU for the program's life.
pub const NEWS_SIZE: [u32; 2] = [1600, 900];

/// The picture name of the menus' map `map` (`map_custom_<key>`).
pub fn name(map: &str) -> String {
    format!("{PREFIX}{map}")
}

/// Whether `name` is a map picture's name.
pub fn is_map_picture(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// An sRGB RGBA8 picture's mips below `px` (`w` x `h`, rows top first), each 2 x 2 texels averaged in linear light,
/// down to 1 x 1: the picture drawn small on a card samples a mip and does not shimmer.
pub fn mips(px: &[u8], w: u32, h: u32) -> Vec<(u32, u32, Vec<u8>)> {
    rgba_mips(px, w, h, true)
}

/// Normal, metallic and roughness maps store linear data in every channel.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn rgba_mips(px: &[u8], w: u32, h: u32, srgb: bool) -> Vec<(u32, u32, Vec<u8>)> {
    let to_linear: Vec<f32> = (0..256)
        .map(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
        .collect();
    let to_srgb = |l: f32| {
        let c = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    };
    let mut out = Vec::new();
    let (mut cw, mut ch) = (w, h);
    let mut cur = px.to_vec();
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let at = |dx: u32, dy: u32| {
                    let (sx, sy) = ((2 * x + dx).min(cw - 1), (2 * y + dy).min(ch - 1));
                    ((sy * cw + sx) * 4) as usize
                };
                let corners = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                let o = ((y * nw + x) * 4) as usize;
                for c in 0..4 {
                    next[o + c] = if srgb && c < 3 {
                        let l: f32 = corners.iter().map(|&i| to_linear[cur[i + c] as usize]).sum::<f32>() / 4.0;
                        to_srgb(l)
                    } else {
                        let sum: u32 = corners.iter().map(|&i| u32::from(cur[i + c])).sum();
                        ((sum + 2) / 4) as u8
                    };
                }
            }
        }
        out.push((nw, nh, next.clone()));
        cur = next;
        (cw, ch) = (nw, nh);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_known_as_a_map_picture() {
        let n = name("map_custom_rising");
        assert_eq!(n, "port_map_picture_map_custom_rising");
        assert!(is_map_picture(&n));
        assert!(!is_map_picture("port_icon_eye"));
    }

    #[test]
    fn the_mips_go_down_to_one_texel() {
        // a 4 x 2 picture: black and white halves
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 0 } else { 255 };
                px.extend([v, v, v, 255]);
            }
        }
        let m = mips(&px, 4, 2);
        let sizes: Vec<(u32, u32)> = m.iter().map(|(w, h, _)| (*w, *h)).collect();
        assert_eq!(sizes, [(2, 1), (1, 1)]);
        assert_eq!(&m[0].2[..4], &[0, 0, 0, 255]);
        assert_eq!(&m[0].2[4..8], &[255, 255, 255, 255]);
        // half black, half white in linear light is mid grey in sRGB (188), not 128
        assert_eq!(m[1].2[0], 188);
        assert_eq!(rgba_mips(&px, 4, 2, false)[1].2, [128, 128, 128, 255]);
    }
}
