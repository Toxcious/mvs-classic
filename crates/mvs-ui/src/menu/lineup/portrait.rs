//! Fighter and variant pictures for the line-up. SkinData's RewardThumbnail
//! points at the full, square pose before the picker crops it into a tile.

use crate::bundle::SkinInfo;
use crate::menu::lobby::loadout::{default_skin, skin_by_name};
use crate::menu::screens::results::cards::sheet::portrait;
use crate::menu::view::MenuView;
use crate::slate::resolve;

#[derive(Debug)]
pub(super) struct Portrait {
    pub(super) fighter: String,
    pub(super) variant: String,
    pub(super) tex: String,
    /// The face in texture coordinates and the scale of the full pose.
    /// Package icons and other pre-cropped pictures fit as they come.
    crop: Option<[f64; 3]>,
    blank_top: f64,
}

impl Portrait {
    pub(super) fn of(view: &MenuView, character: Option<&str>, skin: Option<&str>) -> Option<Self> {
        let key = character.filter(|key| !key.is_empty())?;
        let info = view.fighters().get(key)?;
        let row = view.local_roster().iter().find(|r| r.fighter.as_deref() == Some(key));
        let skin = skin_by_name(Some(info), skin.unwrap_or_default()).or_else(|| default_skin(Some(info)));
        let fighter = row.map_or(&info.display_name, |r| &r.display_name).clone();
        let variant = skin.filter(|s| !s.is_default).map(|s| s.display_name.clone()).unwrap_or_default();
        let base = row.and_then(|r| r.variant_base.as_deref()).unwrap_or(key);
        let pose = portrait(base);
        let tex = if base != key && row.is_some_and(|r| r.portrait == key) && skin.is_none_or(|s| s.is_default) {
            // A custom version of a fighter can supply its own portrait and inherit the base's SkinData.
            key.to_owned()
        } else if let Some(s) = skin
            && let Some(thumb) = s.thumb.as_deref().filter(|n| !n.is_empty())
        {
            thumbnail(view, s, thumb)
        } else if let Some((name, ..)) = pose
            && let Some(tex) = view.bundle.result_art.get(&format!("FullPortrait_{name}"))
        {
            tex.clone()
        } else {
            let icon = skin.map_or(info.skin.icon.as_str(), |s| s.icon.as_str());
            resolve(&view.bundle, if icon.is_empty() { &row?.portrait } else { icon })
        };
        let name = skin.map_or("", |s| s.name.as_str());
        let crop = pose.map(|(_, x, y, z)| framing(name, [x, y, z])).filter(|_| tex.contains("FullPortrait_"));
        Some(Self { fighter, variant, tex, crop, blank_top: blank_top(name) })
    }

    pub(super) fn rect(&self, w: f64, h: f64, raised: bool) -> [f64; 4] {
        let Some([x, y, z]) = self.crop else {
            let side = w.min(h);
            return [(w - side) / 2., (h - side) / 2., side, side];
        };
        // A short row shows more of the face than a tall duel card.
        let wide = ((w / h.max(1.) - 1.) / 1.4).clamp(0., 1.);
        let mut side = h * z * (1.05 + 0.43 * wide);
        if raised {
            // A silhouette above the rim has no frame to hide a cut through the hair or a raised hand.
            // Fit everything above the eyes into the upper half, leaving the nameplate clear of the face.
            side = side.min(h * 0.54 / (y - self.blank_top).max(0.01));
        }
        let mut top = (h * 0.39 - y * side).min(h * 0.07);
        if raised {
            top = top.max(4. - self.blank_top * side);
        }
        [w * 0.5 - x * side, top, side, side]
    }
}

/// Transparent space above the raised pose, as a fraction of the full texture.
/// Most poses have hair, hands or props right against the upper edge.
fn blank_top(skin: &str) -> f64 {
    match skin {
        "C005_S05" => 0.50,
        "Creature_S07" => 0.25,
        "TomAndJerry_S01" => 0.21,
        "C004_S05" | "C015_S01" => 0.17,
        "C023A_S02" => 0.14,
        "C018_S01" | "C018_S02" | "C018_S03" | "Creature_S04" => 0.12,
        "C013_S04" | "TomAndJerry_S05" => 0.10,
        "Batman_S02" | "Creature_S02" | "C018_S00" | "C023A_S00" | "C023B_S03" => 0.08,
        "Creature_S08" | "C018_S04" | "Finn_S02" => 0.07,
        "BugsBunny_S01" | "C012_S06" | "Creature_S05" | "Jake_S01" | "Steven" | "TomAndJerry_S02" => 0.05,
        "Harley_S01" => 0.04,
        "C009_S09" | "Creature" => 0.03,
        "BugsBunny" | "Creature_S03" => 0.02,
        _ => 0.,
    }
}

fn thumbnail(view: &MenuView, skin: &SkinInfo, name: &str) -> String {
    // Batman's S05 and S06 both have a FullPortrait_C004_S05. The short
    // bundle name selects just one of them. Use each SkinData's own folder.
    if name == "FullPortrait_C004_S05"
        && let Some((folder, _)) = skin.path.rsplit_once('/')
    {
        return format!("{folder}/{name}.{name}");
    }
    resolve(&view.bundle, name)
}

/// The results sheet centres the upper body. The shortest line-up cards
/// need the eyes instead, especially for Taz and the two faces on Tom & Jerry.
fn framing(skin: &str, stock: [f64; 3]) -> [f64; 3] {
    match skin {
        "Arya_S02" => [0.29, 0.16, 1.85],
        "C006_S05" => [0.51, 0.16, 2.26],
        "Batman_S01" => [0.33, 0.12, 2.35],
        "Batman_S02" => [0.64, 0.30, 1.80],
        "C004_S05" => [0.74, 0.40, 1.80],
        "C004_S06" => [0.54, 0.29, 1.72],
        "BugsBunny_S03" | "BugsBunny_S05" => [0.53, 0.21, 1.62],
        "C015_Default" => [0.54, 0.25, 1.42],
        "C015_S01" => [0.42, 0.34, 1.40],
        "C015_S02" => [0.46, 0.34, 1.19],
        "C015_S03" => [0.48, 0.25, 1.35],
        "C017_S00" => [0.55, 0.12, 1.90],
        "C017_S01" => [0.51, 0.26, 1.94],
        "C017_S04" => [0.57, 0.16, 2.00],
        "C018_S04" => [0.60, 0.38, 1.45],
        "C019_S00" => [0.54, 0.20, 1.39],
        "C019_S01" => [0.49, 0.20, 1.39],
        "C019_S02" => [0.62, 0.23, 1.34],
        "C020_S02" => [0.49, 0.16, 2.12],
        "C021_S00" | "C021_S02" => [0.52, 0.13, 2.00],
        "C021_S01" => [0.47, 0.29, 2.02],
        "C021_S03" => [0.56, 0.16, 2.00],
        "C023A_S02" => [0.54, 0.52, 1.42],
        "C023B_S00" => [0.37, 0.43, 1.76],
        "C023B_S03" => [0.41, 0.32, 1.65],
        "Creature" => [0.35, 0.39, 1.30],
        "C009_S01" => [0.58, 0.46, 1.31],
        "Creature_S02" | "Creature_S03" | "Creature_S05" | "Creature_S08" => [0.50, 0.34, 1.48],
        "Creature_S07" => [0.55, 0.54, 1.73],
        "C009_S09" => [0.56, 0.49, 1.42],
        "Finn_S01" | "Finn_S02" => [0.51, 0.28, 1.81],
        "C013_S04" => [0.54, 0.36, 2.05],
        "C012_S06" => [0.50, 0.34, 2.05],
        "Harley_S01" => [0.49, 0.28, 1.88],
        "C008_S02" => [0.48, 0.21, 1.90],
        "C008_S05" => [0.49, 0.21, 2.20],
        "C005_S03" => [0.63, 0.73, 1.49],
        "C005_S05" => [0.63, 0.66, 1.65],
        "Shaggy" => [0.47, 0.18, 1.65],
        "Shaggy_S01" => [0.49, 0.13, 1.95],
        "C002_S02" => [0.54, 0.21, 1.65],
        "C002_S03" => [0.41, 0.19, 1.95],
        "C002_S05" => [0.56, 0.16, 2.10],
        "C011_S02" => [0.51, 0.22, 1.70],
        "C003_S02" => [0.52, 0.23, 1.96],
        "C003_S05" => [0.43, 0.30, 2.00],
        "TomAndJerry_S00" => [0.36, 0.18, 1.48],
        "TomAndJerry_S01" => [0.58, 0.53, 1.28],
        "TomAndJerry_S02" => [0.42, 0.39, 1.25],
        "TomAndJerry_S04" => [0.50, 0.36, 1.13],
        "TomAndJerry_S05" => [0.58, 0.41, 1.36],
        "C014_S03" => [0.48, 0.24, 1.95],
        "C016_S02" => [0.43, 0.13, 1.91],
        _ => stock,
    }
}
