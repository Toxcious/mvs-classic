//! Menu rows owned by a local package. Unloading its FighterInfo drops the
//! choices too, without replacing an entry in the shared menu bundle.
use super::view::MenuView;
use crate::bundle::{FighterInfo, FighterPerks, MenuData, PerkInfo};
use serde_json::json;

pub struct CustomInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
}

pub fn decorate(
    info: &mut FighterInfo,
    perks: Vec<CustomInfo>,
    moves: Vec<CustomInfo>,
    menu: &MenuData,
    recommended: Option<&[String]>,
) {
    let mut groups = FighterPerks { lists: vec![Vec::new(); 4], recommended: vec![String::new(); 4] };
    // Omitted recommendations keep the first general perk per category
    // from the catalog, independently of the order on the screen.
    for (id, p) in &menu.perks {
        if p.category < 3 && p.fighter.as_deref().is_none_or(str::is_empty) {
            let i = p.category as usize;
            groups.lists[i].push(id.clone());
        }
    }
    info.signatures = perks
        .into_iter()
        .map(|p| {
            let slug = format!("{}#{}", info.slug, p.id);
            groups.lists[3].push(slug.clone());
            PerkInfo {
                slug,
                name: p.name,
                description: p.description,
                icon: (!p.icon.is_empty()).then_some(p.icon),
                category: 3,
                fighter: Some(info.slug.clone()),
                ..Default::default()
            }
        })
        .collect();
    if let Some(picks) = recommended {
        // Auto Equip uses the same four slots as a saved loadout. Keep
        // empty slots and check against the actual menu on this machine.
        for (i, id) in picks.iter().take(4).enumerate() {
            if id.is_empty() {
                continue;
            }
            if i == 0 {
                let signature = format!("{}#{id}", info.slug);
                if groups.lists[3].contains(&signature) {
                    groups.recommended[0] = signature;
                }
            } else if groups.lists[..3].iter().any(|list| list.contains(id)) {
                groups.recommended[i].clone_from(id);
            } else {
                eprintln!("menu: {} recommended[{i}] is not an available general perk: {id}", info.slug);
            }
        }
    } else {
        for (slot, category) in [3, 0, 1, 2].into_iter().enumerate() {
            if let Some(first) = groups.lists[category].first() {
                groups.recommended[slot].clone_from(first);
            }
        }
    }
    // The catalog is keyed by ID. The fighter lists keep the imported
    // display order. Use the fullest list, as some omit an offline perk.
    for (i, list) in groups.lists[..3].iter_mut().enumerate() {
        let order = menu.fighters.values().filter_map(|f| f.perks.as_ref()?.lists.get(i)).max_by_key(|ids| ids.len());
        if let Some(order) = order {
            list.sort_by_key(|id| order.iter().position(|k| k == id).unwrap_or(usize::MAX));
        }
    }
    info.perks = Some(groups);
    // The native widget stops at the first missing pair. A partial set of
    // authored inputs must still show every subsequent attack.
    let mut table = serde_json::Map::new();
    for kind in ["Normal", "Special"] {
        for position in ["Ground", "Air"] {
            for direction in ["Neutral", "Side", "Up", "Down"] {
                table.insert(format!("{kind}{position}{direction}"), json!({}));
            }
        }
    }
    for m in moves {
        if table.contains_key(&m.id) || m.id == "DashAttack" || m.id.starts_with("Passives") {
            let name = if m.name.is_empty() { m.id.clone() } else { m.name };
            table.insert(m.id, json!({"title":name,"description":m.description,"icon":m.icon}));
        }
    }
    info.moves = table.into();
}

pub fn perk_by_slug<'a>(view: &'a MenuView, slug: &str) -> Option<&'a PerkInfo> {
    if let Some((owner, _)) = slug.split_once('#')
        && mvs_data::is_package_key(owner)
    {
        return view.fighters().get(owner)?.signatures.iter().find(|p| p.slug == slug);
    }
    view.bundle.menu.as_ref()?.perks.values().find(|p| p.slug == slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_cannot_replace_a_general_perk_or_leak_into_another_list() {
        let mut menu = MenuData::default();
        menu.perks.insert("speed".into(), PerkInfo::default());
        menu.perks.insert("unique".into(), PerkInfo { category: 3, ..Default::default() });
        let mut info = FighterInfo { slug: "mod.test.unit".into(), ..Default::default() };
        let row = |id: &str| CustomInfo {
            id: id.into(),
            name: "Unit".into(),
            description: String::new(),
            icon: "test".into(),
        };
        decorate(&mut info, vec![row("speed")], vec![row("SpecialAirDown"), row("DashAttack")], &menu, None);
        let groups = info.perks.unwrap();
        assert_eq!(groups.lists[0], ["speed"]);
        assert_eq!(groups.lists[3], ["mod.test.unit#speed"]);
        assert_eq!(groups.recommended, ["mod.test.unit#speed", "speed", "", ""]);
        assert_eq!(info.moves.as_object().unwrap().len(), 17);
        assert_eq!(info.moves["DashAttack"]["title"], "Unit");
        assert_eq!(info.moves["SpecialAirDown"]["icon"], "test");
        assert_eq!(menu.perks.len(), 2);
    }

    #[test]
    fn general_perks_use_the_fullest_imported_order_without_adding_foreign_perks() {
        let mut menu = MenuData::default();
        for id in ["a", "b", "c"] {
            menu.perks.insert(id.into(), PerkInfo::default());
        }
        let fighter = |list: &[&str]| FighterInfo {
            perks: Some(FighterPerks {
                lists: vec![list.iter().map(|id| id.to_string()).collect()],
                recommended: vec!["b".into()],
            }),
            ..Default::default()
        };
        menu.fighters.insert("one".into(), fighter(&["b", "a"]));
        menu.fighters.insert("two".into(), fighter(&["c", "b", "unknown", "a"]));
        let mut info = FighterInfo::default();
        decorate(&mut info, Vec::new(), Vec::new(), &menu, None);
        let groups = info.perks.unwrap();
        assert_eq!(groups.lists[0], ["c", "b", "a"]);
        assert_eq!(groups.recommended, ["", "a", "", ""]);
    }

    #[test]
    fn auto_equip_respects_empty_slots_and_scopes_the_signature() {
        let mut menu = MenuData::default();
        for id in ["first", "second"] {
            menu.perks.insert(id.into(), PerkInfo::default());
        }
        menu.perks.insert("unique".into(), PerkInfo { category: 3, ..Default::default() });
        menu.perks.insert("other".into(), PerkInfo { fighter: Some("other".into()), ..Default::default() });
        let picks = |ids: &[&str]| {
            let mut info = FighterInfo { slug: "mod.test.unit".into(), ..Default::default() };
            let signatures = ["a", "second"].map(|id| CustomInfo {
                id: id.into(),
                name: id.into(),
                description: String::new(),
                icon: String::new(),
            });
            let ids: Vec<_> = ids.iter().map(|id| id.to_string()).collect();
            decorate(&mut info, signatures.into(), Vec::new(), &menu, Some(&ids));
            info.perks.unwrap().recommended
        };
        assert_eq!(picks(&[]), ["", "", "", ""]);
        assert_eq!(picks(&["second", "second", "", "first"]), ["mod.test.unit#second", "second", "", "first"]);
        assert_eq!(picks(&["first", "unique", "other", "missing"]), ["", "", "", ""]);
    }
}
