//! Card highlights assembled from the player's imported UI textures.
use super::*;
use crate::results::awards::Award::{self, *};

const CROWN: &str = "UI_Stat_RingoutLeader_Icon";
const KO: &str = "UI_Stat_Ringouts_Icon";
const PUNCH: &str = "UI_Stat_MaxDamage_Icon";
const ARM: &str = "UI_Stat_MaxCharacters_Icon";
const ASSIST: &str = "UI_Stat_Assists_Icon";
const DODGE: &str = "UI_Stat_Dodged_Icon";
const SHIELD: &str = "UI_Garnet_DefenseBuff";
const COMBO: &str = "UI_Garnet_AttackBuff";
const STAR: &str = "UI_Stat_TierStar_Badge";

enum Art {
    Single(&'static str),
    Leader(&'static str),
    Stars(&'static str),
    Pair(&'static str, &'static str),
    TripleKo,
    Rush,
}

fn art(a: Award) -> Art {
    use Art::*;
    match a {
        DoubleKo(_) => Single("UI_Stat_DoubleRingouts_Icon"),
        Flawless => Stars("UI_Stat_OverallWins_Icon"),
        HatTrick(_) => TripleKo,
        ComboMachine(_) => Rush,
        HeavyHitter(_) => Pair(ARM, PUNCH),
        IronDefense(_) => Stars(SHIELD),
        TeamPlayer(_) => Stars(ASSIST),
        MostDamage(_) => Single(PUNCH),
        MostKos(_) => Single(CROWN),
        MostAssists(_) => Leader(ASSIST),
        MostHits(_) => Leader("ui_roleicon_bruiser2"),
        LongestCombo(_) => Leader(COMBO),
        LongestJuggle(_) => Leader(KO),
        HardestHitter(_) => Leader(ARM),
        MostDodges(_) => Leader(DODGE),
        Untouchable(_) => Stars(DODGE),
        Offstage(_) => Single(KO),
        Assisted(_) => Pair(ASSIST, KO),
        HelpingHand(_) => Single(ASSIST),
        DamageDealer(_) => Pair(PUNCH, ASSIST),
        BestCombo(_) => Single(COMBO),
        BiggestHit(_) => Single(ARM),
        Armored(_) => Single(SHIELD),
        Dodged(_) => Single(DODGE),
    }
}

// Layer positions are percentages of the original 42 (team) or 50 (duel) square.
pub(super) fn draw(cx: &mut Cx<'_>, parent: WidgetId, award: Award, duel: bool) {
    let (x, y, size, left, width) = if duel { (11., 27., 50., 65., 188.) } else { (72., 6., 42., 115., 210.) };
    icon(cx, parent, award, x, y, size);
    let (title, value) = words::highlight(award);
    let mid = y + size / 2.;
    label(cx, parent, [left, mid - 26., width, 29.], title, 25., WHITE);
    label(cx, parent, [left, mid + 2., width, 23.], &value, 19., col(0x78dfed));
}

pub(super) fn icon(cx: &mut Cx<'_>, parent: WidgetId, award: Award, x: f64, y: f64, size: f64) {
    let mut layer = |key: &str, l: f64, t: f64, w: f64| {
        let Some(tex) = cx.view.bundle.result_art.get(key).cloned() else { return };
        let side = size * w / 100.;
        cx.view.load_texture(&tex);
        let id = picture(cx, "ResultArt", Some(&tex), [side, side], WHITE);
        if key == KO && matches!(award, LongestJuggle(_)) {
            wd(cx, id).transform.angle = -90.;
        }
        place(cx, parent, id, [x + size * l / 100., y + size * t / 100., side, side]);
    };
    match art(award) {
        Art::Single(n) => layer(n, 0., 0., 100.),
        Art::Leader(n) => {
            layer(n, 0., 12., 88.);
            layer(CROWN, 50., -5., 51.);
        }
        Art::Stars(n) => {
            layer(n, 2., 6., 94.);
            layer(STAR, 61., -4., 40.);
            layer(STAR, -3., 20., 26.);
        }
        Art::Pair(a, b) => {
            layer(a, 0., 0., 88.);
            layer(b, 48., 48., 54.);
        }
        Art::TripleKo => {
            layer(KO, 0., 21., 50.);
            layer(KO, 20., 35., 55.);
            layer(KO, 38., 44., 60.);
            layer(CROWN, 35., -6., 57.);
        }
        Art::Rush => {
            layer(COMBO, 0., 3., 56.);
            layer(COMBO, 19., 17., 66.);
            layer(COMBO, 31., 31., 70.);
        }
    }
}
