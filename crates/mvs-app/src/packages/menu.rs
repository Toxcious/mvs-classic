//! Keep menu metadata independent of loading a mesh, script or playable definition.
mod preview;
use super::{Info, Plan};
use mvs_render::menuscene::package::Loaded;
pub(super) use mvs_render::menuscene::package::MenuPoses;
use mvs_ui::{
    bundle::{FighterInfo, SkinInfo, SkinRef},
    menu::{
        MenuView,
        custom_content::{CustomInfo, decorate},
    },
};
pub(crate) use preview::Cache as PreviewVoices;
use std::path::Path;

pub(super) fn by_input(file: &Path) -> Vec<Info> {
    let Some(doc) = mvs_fighter_format::author::load(file).ok().and_then(|(_, s)| s.parse::<toml::Table>().ok()) else {
        return Vec::new();
    };
    let mut rows = std::collections::BTreeMap::new();
    for m in doc.get("moves").and_then(toml::Value::as_array).into_iter().flatten() {
        let text = |field: &str| m.get(field).and_then(toml::Value::as_str).unwrap_or_default();
        let kind = match text("button") {
            "attack" => "Normal",
            "special" => "Special",
            _ => continue,
        };
        let air = if m.get("air").and_then(toml::Value::as_bool) == Some(true) { "Air" } else { "Ground" };
        let dir = match text("direction") {
            "up" => "Up",
            "down" => "Down",
            "forward" | "back" | "side" => "Side",
            _ => "Neutral",
        };
        let id = format!("{kind}{air}{dir}");
        let row = rows.entry(id.clone()).or_insert_with(|| Info {
            id,
            name: format!("{air} {dir} {kind}"),
            description: String::new(),
            icon: String::new(),
        });
        if !row.description.is_empty() {
            row.description.push_str(", ");
        }
        row.description.push_str(text("name"));
    }
    rows.into_values().collect()
}

fn picture(slug: &str, icon: &str, fallback: &str, available: impl FnOnce(&str) -> bool) -> String {
    let key = if icon == "portrait" { slug.to_owned() } else { format!("{slug}#{icon}") };
    if !icon.is_empty() && available(&key) { key } else { fallback.to_owned() }
}

fn skin_info(
    slug: &str,
    id: &str,
    name: &str,
    is_default: bool,
    pictures: &super::SkinPictures,
    available: impl Fn(&str) -> bool,
) -> SkinInfo {
    let icon = picture(slug, &pictures.icon, slug, &available);
    let resolve = |name: &str| picture(slug, name, &icon, &available);
    SkinInfo {
        name: id.into(),
        path: id.into(),
        slug: id.into(),
        display_name: name.into(),
        is_default,
        rarity: pictures.rarity.as_deref().unwrap_or("None").into(),
        thumb: Some(resolve(&pictures.thumb)),
        local_play_portrait: Some(resolve(&pictures.local_play_portrait)),
        icon,
        character: Some(slug.into()),
        ..Default::default()
    }
}

pub(crate) fn menu_view(data: &Path, lab: bool, ui: &mut crate::app::UiShared, view: &mut MenuView) -> PreviewVoices {
    let Some(menu) = ui.menu.menu.as_ref() else { return PreviewVoices::default() };
    let plan = Plan::installed(data, lab).unwrap_or_default();
    ui.list.lab_portraits = plan.portraits();
    let mut rows = Vec::new();
    for (mut row, h) in plan.roster().into_iter().zip(&plan.1.rows) {
        let slug = h.id.clone();
        let available = |key: &str| ui.list.lab_portraits.contains_key(key);
        row.collections_portrait = available(&slug).then(|| slug.clone());
        let base = skin_info(&slug, "default", &h.name, true, &h.default_skin, available);
        let skin = SkinRef {
            name: base.name.clone(),
            slug: base.slug.clone(),
            display_name: base.display_name.clone(),
            icon: base.icon.clone(),
        };
        let mut skins = vec![base];
        skins.extend(h.costumes.iter().map(|c| skin_info(&slug, &c.id, &c.name, false, &c.pictures, available)));
        let mut info = FighterInfo {
            slug: slug.clone(),
            display_name: h.name.clone(),
            background_color: row.background_color.clone(),
            collections_portrait: row.collections_portrait.clone(),
            skin,
            skins,
            ..Default::default()
        };
        let custom = |i: &Info, fallback: &str| CustomInfo {
            id: i.id.clone(),
            name: i.name.clone(),
            description: i.description.clone(),
            icon: picture(&slug, &i.icon, fallback, available),
        };
        let moves = h.move_rows();
        decorate(
            &mut info,
            h.perks.iter().map(|p| custom(p, &slug)).collect(),
            moves.iter().map(|m| custom(m, "")).collect(),
            menu,
            h.recommended.as_deref(),
        );
        rows.push((row, info));
    }
    view.set_packages(rows);
    let voices = PreviewVoices::default();
    let previews = voices.clone();
    mvs_render::menuscene::package::catalog(std::sync::Arc::new(move |store, key, skin| {
        let h = plan.1.rows.iter().find(|h| h.id == key).ok_or("fighter unavailable")?;
        let look = h.costumes.iter().find(|c| c.id == skin).map(|c| c.id.clone());
        let entry = h.load_slots(false, vec![look.clone()])?;
        if entry.presentation.is_some() {
            return previews.open(store, entry, look.as_deref().unwrap_or_default());
        }
        let rig = look.and_then(|id| entry.looks.get(&id).cloned()).or(entry.rig).ok_or("no model")?;
        rig.mount(store)?;
        Ok(Loaded::Rig(Box::new(move |clip, time, world, slot| rig.menu_pose(clip, time, world, slot))))
    }));
    voices
}

#[test]
fn only_skins_and_perks_fall_back_to_the_fighter_picture() {
    let has = |key: &str| matches!(key, "fighter" | "fighter#red");
    for fallback in ["", "fighter"] {
        assert_eq!(picture("fighter", "red", fallback, has), "fighter#red");
        assert_eq!(picture("fighter", "portrait", fallback, has), "fighter");
        assert_eq!(picture("fighter", "missing", fallback, has), fallback);
        assert_eq!(picture("fighter", "", fallback, has), fallback);
    }
    assert_eq!(picture("other", "red", "other", has), "other");
}

#[test]
fn costumes_resolve_each_picture_and_fall_back_to_the_icon() {
    let has = |key: &str| matches!(key, "fighter" | "fighter#face" | "fighter#body" | "fighter#seat");
    let costume: super::Look = serde_json::from_str(
        r#"{"id":"red","name":"Red","icon":"face","thumb":"body","local_play_portrait":"seat","rarity":"Legendary"}"#,
    )
    .unwrap();
    let mut pictures = costume.pictures;
    let resolve = |p: &super::SkinPictures| skin_info("fighter", "red", "Red", false, p, has);
    let skin = resolve(&pictures);
    assert_eq!(skin.icon, "fighter#face");
    assert_eq!(skin.rarity, "Legendary");
    assert_eq!(skin.thumb.as_deref(), Some("fighter#body"));
    assert_eq!(skin.local_play_portrait.as_deref(), Some("fighter#seat"));
    pictures.thumb.clear();
    pictures.local_play_portrait = "missing".into();
    let skin = resolve(&pictures);
    assert_eq!(skin.thumb.as_deref(), Some("fighter#face"));
    assert_eq!(skin.local_play_portrait.as_deref(), Some("fighter#face"));
    pictures.local_play_portrait = "portrait".into();
    assert_eq!(resolve(&pictures).local_play_portrait.as_deref(), Some("fighter"));
    let base = skin_info("fighter", "default", "Fighter", true, &Default::default(), has);
    assert_eq!(base.icon, "fighter");
    assert_eq!(base.rarity, "None");
    assert!(base.is_default);
}
