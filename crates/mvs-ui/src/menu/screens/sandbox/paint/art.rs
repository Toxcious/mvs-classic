//! Portraits from the mastery and results screens, and the icons on selectable cards.

use super::{Rect, canvas::*};
use crate::bundle::Rgba;

/// Mastery supplies a close-up. The remaining characters use their end-of-match pose.
fn portraits(key: &str) -> (&'static str, &'static str) {
    match key {
        "arya" => ("UI_C006_EoGMastery_Icon", "FullPortrait_Arya"),
        "batman" => ("UI_C004_EoGMastery_Icon", "FullPortrait_Batman"),
        "blackadam" => ("", "FullPortrait_C021_S00"),
        "bugs" => ("UI_C007_EoGMastery_Icon", "FullPortrait_Bugs"),
        "creature" => ("UI_C009_EoGMastery_Icon", "FullPortrait_Reindog"),
        "finn" => ("UI_C013_EoGMastery_Icon", "FullPortrait_Finn"),
        "garnet" => ("portrait_mastery_garnet", "FullPortrait_Garnet"),
        "gizmo" => ("", "FullPortrait_C023A_S00"),
        "harley" => ("UI_C008_EoGMastery_Icon", "FullPortrait_HarleyQuinn"),
        "irongiant" => ("portrait_mastery_c017", "FullPortrait_C017_S00"),
        "jake" => ("UI_C005_EoGMastery_Icon", "FullPortrait_C005_S00"),
        "lebron" => ("portrait_mastery_C016", "FullPortrait_C016_S00"),
        "marvin" => ("", "FullPortrait_C018_S00"),
        "morty" => ("portrait_mastery_c019", "FullPortrait_C019_S00"),
        "rick" => ("UI_C020_EoGMastery_Icon", "FullPortrait_C020"),
        "shaggy" => ("UI_C002_EoGMastery_Icon", "FullPortrait_Shaggy"),
        "steven" => ("UI_C011_EoGMastery_Icon", "FullPortrait_Steven"),
        "stripe" => ("", "FullPortrait_C023B_S00"),
        "superman" => ("UI_C003_EoGMastery_Icon", "FullPortrait_Superman"),
        "taz" => ("UI_C015_EoGMastery_Icon", "FullPortrait_C015_S00"),
        "tomandjerry" => ("UI_C010_EoGMastery_Icon", "FullPortrait_TomAndJerry"),
        "velma" => ("portrait_mastery_Velma", "FullPortrait_Velma"),
        "wonderwoman" => ("UI_C001_EoGMastery_Icon", "FullPortrait_WW"),
        "random" => ("", "ui_icons_dice"),
        _ => ("", "ui_icons_party"),
    }
}

/// Keep the spawn ID until paint time so the picker and its placement marks
/// can share both the imported brushes and the layouts for upgraded versions.
pub(in super::super) fn spawn_icon(kind: &mvs_sim::sandbox::SpawnKind) -> &str {
    use mvs_sim::sandbox::SpawnKind;
    match kind {
        SpawnKind::Bot(fighter) => portraits(fighter).1,
        SpawnKind::Item(name) | SpawnKind::Projectile(name) => name,
    }
}

impl Canvas<'_> {
    pub(super) fn symbol(&mut self, r: Rect, name: &str, tint: Rgba) {
        let [x, y, w, h] = r;
        let part = |u: f64, v: f64, size: f64| [x + w * u, y + h * v, w * size, h * size];
        let uv = [0., 0., 1., 1.];
        let texture = match name {
            "Random" => "ui_icons_dice",
            "Dynamite" => "UI_AbilityIcons_TJ_Dynamite",
            "Bounce pad" => {
                self.image([x + 0.21 * w, y, 0.58 * w, 0.73 * h], "T_ArrowUP_01", tint, uv);
                self.image([x, y + 0.57 * h, w, 0.49 * h], "ui_icons_minus", tint, uv);
                return;
            }
            "Proximity mine" => "UI_AbilityIcons_C020_Fartbomb",
            "Snowball" | "Super snowball" | "Drumstick" => {
                let state = if name == "Drumstick" { "Chicken" } else { "ChillRadial" };
                if name == "Super snowball" {
                    self.tinted_state_icon(part(0.55, 0., 0.43), state, tint);
                    self.tinted_state_icon(part(0.70, 0.48, 0.32), state, tint);
                }
                let area = if name == "Super snowball" { part(0., 0.27, 0.72) } else { r };
                if self.tinted_state_icon(area, state, tint) {
                    return;
                }
                "ui_icons_box"
            }
            "Rock" => "C017_Plasma_UI",
            "Pie" => "UI_AbilityIcons_Bugs_Pie",
            "Small heal" | "Medium heal" | "Large heal" => {
                let heart = "UI_AbilityIcons_Bugs_Heart";
                if name == "Small heal" {
                    self.image(r, heart, tint, uv);
                } else {
                    let top = if name == "Large heal" { 0.04 } else { 0.19 };
                    self.image(part(0., top, 0.61), heart, tint, uv);
                    self.image(part(0.39, top, 0.61), heart, tint, uv);
                    if name == "Large heal" {
                        self.image(part(0.195, 0.40, 0.61), heart, tint, uv);
                    }
                }
                return;
            }
            "Armor token" => "UI_AbilityIcons_WW_Shield",
            "Mystery" => "UI_AbilityIcons_Bugs_AcmeBox",
            "Safe" => "UI_AbilityIcons_Bugs_Safe",
            "Meeseeks" => "UI_AbilityIcons_C020_Meeseeks",
            "Helper" => "ui_icons_botpc",
            "Car wheel" => "UI_AbilityIcons_C023A_Car",
            "Rocket" => "UI_AbilityIcons_Bugs_Rocket",
            "Up rocket" => return self.up_rocket(r, tint),
            "Fireball" => "UI_AbilityIcons_Reindog_Fireball",
            "Sandwich" => "T_ShaggySandwich02",
            "Rage sandwich" => "sandwich2",
            "Grenade" => "UI_AbilityIcons_C019_Grenade",
            "Splitter" => "UI_AbilityIcons_C018_Swap",
            "Arrow" => "UI_AbilityIcons_C023A_BowAndArrow",
            "Blaster" => "UI_AbilityIcons_C019_Blaster",
            // Presets and fighter placeholders already supply a texture name.
            _ => name,
        };
        let image = if self.picture(texture).is_some() { texture } else { "ui_icons_star" };
        self.image(r, image, tint, uv);
    }

    pub fn hero(&mut self, [x, y, w, h]: Rect, name: &str, tag: &str, fighter: &str, enemy: bool) {
        let (wash, accent, sub) = if enemy { (0x892d4b, 0xf14260, 0xffc1ce) } else { (0x0d609d, 0x10aafa, 0x97efff) };
        let top = [x, y, w, h - 5.];
        self.gradient(top, [col(wash), col(0x222d49), col(if enemy { 0x552442 } else { 0x0e4572 }), col(0x222d49)]);
        self.dots(top, 5., |_| w, |u, v| ((v - u * 0.4).max(0.) * 0.58).min(0.53));
        self.quad([[x, y], [x + 201., y], [x, y + h - 5.], [x + 169., y + h - 5.]], alpha(col(0x080919), 0.20));
        self.quad(
            [[x + 201., y], [x + 214., y], [x + 169., y + h - 5.], [x + 182., y + h - 5.]],
            alpha(col(0xffffff), 0.07),
        );
        let (head, pose) = portraits(fighter);
        if self.picture(head).is_some() {
            // The original square extends above the top edge of the card.
            self.image([x + 33., y, 149., 127.], head, col(0xffffff), [0., 22. / 149., 1., 1.]);
        } else if pose.starts_with("FullPortrait_") {
            self.icon([x + 42., y, 127., 127.], pose, 0xffffff);
        } else if !self.package_portrait([x + 42., y, 127., 127.], fighter) {
            self.icon([x + 67., y + 26., 76., 76.], pose, 0xffffff);
        }
        self.rect([x, y + h - 5., w, 5.], accent);
        self.text([x + 184., y + 27., w - 227., 24.], &tag.to_uppercase(), BOLD, 15., sub, 0.);
        let name = name.to_uppercase();
        self.text([x + 184., y + 54., w - 227., 42.], &name, FACE_NAME, 33., 0x081630, 0.);
        self.text([x + 184., y + 52., w - 227., 42.], &name, FACE_NAME, 33., PAPER, 0.);
        self.icon([x + w - 35., y + h / 2. - 9., 18., 18.], "ui_icons_downarrow", 0xffffff);
    }

    pub fn feature(&mut self, r: Rect, tag: &str, title: &str, icon: &str) {
        let [x, y, w, _] = r;
        self.gradient(r, [col(0x384ab3), col(0x1d2b58), col(0x303f98), col(0x18264c)]);
        self.dots(r, 6., |_| w, |u, _| (u - 0.5).abs() * 0.8);
        self.text([x + 20., y + 28., w - 185., 24.], &tag.to_uppercase(), BOLD, 15., SUN, 0.);
        self.text([x + 20., y + 58., w - 185., 48.], title, FACE_NAME, 37., 0x0e143d, 0.);
        self.text([x + 20., y + 55., w - 185., 48.], title, FACE_NAME, 37., PAPER, 0.);
        self.symbol([x + w - 136., y + 13., 113., 113.], icon, col(0x161c39));
        self.symbol([x + w - 138., y + 10., 113., 113.], icon, col(0xffffff));
    }

    pub fn tile_icon(&mut self, r: Rect, icon: &str) {
        let [x, y, w, h] = r;
        if let Some(state) = icon.strip_prefix("UI_Buff_").or_else(|| icon.strip_prefix("UI_Debuff_")) {
            let hue = match state {
                "Weak" => 0xb6365b,
                "Ignite" => 0xe26521,
                "Chill" => 0x1094d5,
                "Armor" | "ProjectileArmor" | "Block" => 0x188774,
                "DodgeBurst" => 0xe6ae10,
                _ => 0x8641b1,
            };
            self.quad([[x, y + h / 2.], [x + w / 2., y], [x + w / 2., y + h], [x + w, y + h / 2.]], col(hue));
            if state == "Stun" {
                // There is no MI_State_Stun brush. A spiral distinguishes it from silence.
                self.spiral(x + w * 0.5, y + h * 0.5, w * 0.29);
                return;
            }
            if self.state_icon(r, if state == "Chill" { "ChillRadial" } else { state }) {
                return;
            }
        }
        // The picker only imports the small tier of sized perks. Share its art
        // with the same perk's stronger tiers without changing their IDs.
        let bundle = self.bundle;
        let perk = bundle.menu.as_ref().and_then(|menu| {
            menu.perks.get(icon).or_else(|| {
                let base = icon.strip_suffix("_Medium").or_else(|| icon.strip_suffix("_Large"))?;
                menu.perks.get(&format!("{base}_Small"))
            })
        });
        let name = perk.and_then(|p| p.icon.as_deref()).unwrap_or(icon);
        if self.picture(name).is_some() {
            self.icon(r, name, 0xffffff);
        } else {
            self.icon(r, "ui_icons_beaker", SUN);
        }
    }
}
