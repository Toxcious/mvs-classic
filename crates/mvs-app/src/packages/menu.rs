//! Keep menu metadata independent of loading a mesh, script or playable definition.
mod preview;
use super::{Info, Plan};
use mvs_render::menuscene::package::Loaded;
pub(super) use mvs_render::menuscene::package::MenuPoses;
use mvs_ui::{
    bundle::{FighterInfo, MenuData, RosterEntry, SkinInfo, SkinRef},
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

/// The imported menu remains untouched. A signature goes over the wire as
/// this package's choice, then resolves back to the imported key at bind.
pub(super) fn variant_menu(
    menu: &MenuData,
    h: &super::catalog::Header,
    row: &mut RosterEntry,
    available: impl Fn(&str) -> bool,
) -> Option<FighterInfo> {
    let base = h.base.as_deref()?;
    let native = menu.roster.iter().find(|r| r.fighter.as_deref() == Some(base))?;
    let mut info = menu.fighters.get(base)?.clone();
    if !available(&h.id) {
        row.portrait.clone_from(&native.portrait);
        row.collections_portrait.clone_from(&native.collections_portrait);
    }
    if row.class.is_empty() {
        row.class.clone_from(&native.class);
    }
    if row.kind.is_empty() {
        row.kind.clone_from(&native.kind);
    }
    if row.property.is_empty() {
        row.property.clone_from(&native.property);
    }
    if h.roster.difficulty.is_none() {
        row.difficulty.clone_from(&native.difficulty);
    }
    if h.roster.background.is_none() {
        row.background_color.clone_from(&native.background_color);
    }
    row.bio.clone_from(&native.bio);
    info.slug.clone_from(&h.id);
    info.display_name.clone_from(&h.name);
    info.background_color.clone_from(&row.background_color);
    info.collections_portrait.clone_from(&row.collections_portrait);
    if let Some(perks) = &mut info.perks {
        let mut signature = String::new();
        let mut general = Vec::new();
        for id in &perks.recommended {
            if menu.perks.get(id).is_some_and(|p| p.category == 3) {
                signature = format!("{}#{id}", h.id);
            } else {
                general.push(id.clone());
            }
        }
        perks.recommended = std::iter::once(signature).chain(general).collect();
        if let Some(list) = perks.lists.get_mut(3) {
            for id in list {
                if let Some(mut perk) = menu.perks.get(id).cloned() {
                    *id = format!("{}#{id}", h.id);
                    perk.slug.clone_from(id);
                    perk.fighter = Some(h.id.clone());
                    info.signatures.push(perk);
                }
            }
        }
    }
    for m in &h.moves {
        let icon = picture(&h.id, &m.icon, "", &available);
        info.moves[&m.id] = serde_json::json!({"title":m.name,"description":m.description,"icon":icon});
    }
    Some(info)
}

impl Plan {
    /// A spectator joining a match needs only the already selected fighters and their pinned pictures.
    pub(crate) fn fill_menu_rows(&self, ui: &crate::app::UiShared, view: &mut MenuView) {
        if let Some(menu) = ui.menu.menu.as_ref() {
            set_rows(self, menu, ui, view, true);
        }
    }
}

fn set_rows(plan: &Plan, menu: &MenuData, ui: &crate::app::UiShared, view: &mut MenuView, selected_only: bool) {
    let mut rows = Vec::new();
    for (mut row, h) in plan.roster().into_iter().zip(&plan.1.rows) {
        if selected_only && !plan.contains(&h.id) {
            continue;
        }
        let slug = h.id.clone();
        let available = |key: &str| ui.list.lab_portraits.contains_key(key);
        row.collections_portrait = available(&slug).then(|| slug.clone());
        if h.base.is_some() {
            if let Some(info) = variant_menu(menu, h, &mut row, available) {
                rows.push((row, info));
            }
            continue;
        }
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
        // A missing move list can trigger a read of the fighter's source. Only the picker needs those rows.
        if selected_only {
            rows.push((row, info));
            continue;
        }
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
}

pub(crate) fn menu_view(data: &Path, lab: bool, ui: &mut crate::app::UiShared, view: &mut MenuView) -> PreviewVoices {
    let Some(menu) = ui.menu.menu.as_ref() else { return PreviewVoices::default() };
    let plan = Plan::installed(data, lab).unwrap_or_default();
    ui.list.lab_portraits = plan.portraits();
    set_rows(&plan, menu, ui, view, false);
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
