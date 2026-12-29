//! Opt-in fighter packages. Read bounded package folders, never paths supplied by a manifest.
//! Keep the validated definitions and the identity of their exact bytes together.
mod catalog;
mod menu;
pub(crate) use menu::{PreviewVoices, menu_view};
pub(crate) mod install;
mod library;
mod portrait;
mod presentation;
use catalog::Catalog;
mod rig;
pub(crate) use rig::Samples;
pub(crate) mod inspector;
pub(crate) mod online;
pub(crate) mod preflight;
pub(crate) mod replay;
pub(crate) mod time;
pub(crate) mod trial;
use crate::app::{MatchKind, Shell};
use mvs_sim::{MatchSetup, package::Definition};
use mvs_view::ghost::Ghost;
use serde::Deserialize;

use std::{path::Path, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default)]
    creator: String,
    #[serde(default)]
    page: String,
    #[serde(default)]
    roster: RosterDetails,
    #[serde(default)]
    default_skin: SkinPictures,
    #[serde(default)]
    costumes: Vec<Look>,
    #[serde(default)]
    perks: Vec<Info>,
    #[serde(default)]
    recommended: Option<Vec<String>>,
    #[serde(default)]
    move_list: Vec<Info>,
    format: u32,
    id: String,
    version: u32,
    name: String,
    #[serde(default)]
    guards: Vec<mvs_sim::package::Guard>,
    #[serde(default)]
    state: Vec<mvs_sim::package::Slot>,
    #[serde(default)]
    moves: bool,
    #[serde(default)]
    simulation: Option<u8>,
    #[serde(default)]
    variant: Option<mvs_sim::package::Variant>,
    #[serde(default)]
    presentation: Option<u8>,
    #[serde(default)]
    rig: bool,
    #[serde(default)]
    script: Option<mvs_sim::package::script::Config>,
    #[serde(default)]
    bindings: std::collections::BTreeMap<String, String>,
    #[serde(flatten)]
    profile: mvs_sim::package::Profile,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RosterDetails {
    class: String,
    #[serde(rename = "type")]
    kind: String,
    property: String,
    difficulty: Option<String>,
    experimental: bool,
    background: Option<[f64; 4]>,
}

impl RosterDetails {
    fn tile(&self, id: &str, name: &str) -> mvs_ui::bundle::RosterEntry {
        mvs_ui::bundle::RosterEntry {
            slug: id.into(),
            fighter: Some(id.into()),
            display_name: name.into(),
            portrait: id.into(),
            class: self.class.clone(),
            kind: self.kind.clone(),
            property: self.property.clone(),
            difficulty: self.difficulty.as_deref().unwrap_or("Medium").into(),
            experimental: self.experimental,
            background_color: self
                .background
                .map_or(serde_json::Value::Null, |[r, g, b, a]| serde_json::json!({"R":r, "G":g, "B":b, "A":a})),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SkinPictures {
    icon: String,
    thumb: String,
    local_play_portrait: String,
    rarity: Option<String>,
}

impl SkinPictures {
    fn names(&self) -> [&str; 3] {
        [&self.icon, &self.thumb, &self.local_play_portrait]
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Look {
    #[serde(flatten)]
    pictures: SkinPictures,
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Info {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Clone, Debug)]
struct Entry {
    looks: std::collections::BTreeMap<String, rig::Rig>,
    slots: Vec<Option<String>>,
    play: [u8; 32],
    visual: [u8; 32],
    pictures: std::collections::BTreeMap<String, Arc<mvs_ui::element::LabAtlas>>,
    id: String,
    name: String,
    file: std::path::PathBuf,
    definition: Definition,
    presentation: Option<Arc<presentation::Presentation>>,
    rig: Option<rig::Rig>,
    debug_moves: Option<Arc<mvs_sim::package::debug::Moves>>,
    digest: [u8; 32],
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan(Arc<[Arc<Entry>]>, Arc<Catalog>);

impl PartialEq for Plan {
    fn eq(&self, other: &Self) -> bool {
        self.0.iter().map(|e| e.digest).eq(other.0.iter().map(|e| e.digest))
    }
}

pub(crate) fn offline(sh: &Shell) -> bool {
    !sh.online.as_ref().is_some_and(|h| h.borrow().lab_queue().is_some())
}

impl Entry {
    fn revision(&self) -> String {
        let [a, b, c, d, e, f, ..] = self.digest;
        format!("{a:02x}{b:02x}{c:02x}{d:02x}{e:02x}{f:02x}")
    }
}

impl Plan {
    #[cfg(test)]
    fn read(root: &Path) -> Result<Self, String> {
        Self::read_with_moves(root, inspector::enabled())
    }

    #[cfg(test)]
    fn read_with_moves(root: &Path, describe_moves: bool) -> Result<Self, String> {
        let catalog = Catalog::strict(root)?;
        let entries =
            catalog.rows.iter().map(|r| r.load(describe_moves).map(Arc::new)).collect::<Result<Vec<_>, _>>()?;
        Ok(Self(entries.into(), Arc::new(catalog)))
    }

    /// Online starts use the agreed roster, including a one-player lobby's
    /// Default match. Playback uses only the picks verified against its file.
    pub fn for_start(
        sh: &Shell,
        kind: &MatchKind,
        setup: &MatchSetup,
        held: Option<&online::Held>,
    ) -> Result<Self, String> {
        let picked = setup.players.iter().any(|p| p.character.as_deref().is_some_and(mvs_data::is_package_key));
        let allowed = matches!(kind, MatchKind::Lab { .. } | MatchKind::LocalPlay | MatchKind::Custom { .. });
        if !allowed {
            if let Some(held) = held
                .filter(|_| matches!(kind, MatchKind::Online { .. } | MatchKind::Default | MatchKind::Playback { .. }))
            {
                return held.select(setup);
            }
            if picked {
                return Err("custom fighters need a compatible match".into());
            }
            return Ok(Self::default());
        }
        // An ordinary Lab restart keeps the revision selected at entry or by a successful reload.
        if let MatchKind::Lab { carry: Some(carry) } = kind {
            return carry.packages.select(setup);
        }
        // Waiting in the Lab must use the installed roster, never the developer override.
        let authoring = matches!(kind, MatchKind::Lab { .. }) && offline(sh);
        let plan = match Self::installed(&sh.data, authoring) {
            Ok(plan) => plan,
            Err(e) if !picked => {
                eprintln!("Lab fighters: {e}");
                return Ok(Self(Arc::default(), Arc::new(Catalog { warnings: vec![e], ..Default::default() })));
            }
            Err(e) => return Err(e),
        };
        plan.select(setup)
    }

    pub(crate) fn playing(&self, world: &mvs_sim::World) -> String {
        self.0
            .iter()
            .filter(|e| world.players.iter().any(|&f| mvs_sim::package::roster_key(world, f) == e.id))
            .map(|e| format!("{} {}", e.id, e.revision()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(crate) fn validate(&self, setup: &MatchSetup) -> Result<(), String> {
        for p in &setup.players {
            if let Some(k) = p.character.as_deref().filter(|k| mvs_data::is_package_key(k))
                && (p.bot || !self.contains(k))
            {
                if !self.contains(k) && !self.warnings().is_empty() {
                    return Err(format!("{k} unavailable. {}", self.warnings().join("\n")));
                }
                return Err(format!("{k} needs an installed package and a human slot"));
            }
        }
        Ok(())
    }
    fn rig_for(&self, key: &str, slot: usize) -> Option<&rig::Rig> {
        let entry = self.0.iter().find(|e| e.id == key)?;
        entry.slots.get(slot).and_then(Option::as_ref).and_then(|s| entry.looks.get(s)).or(entry.rig.as_ref())
    }

    pub(crate) fn active(&self) -> bool {
        !self.0.is_empty()
    }
    pub fn contains(&self, k: &str) -> bool {
        self.0.iter().any(|e| e.id == k)
    }
    /// Resolve a selected variant for the store without changing the pick sent on the wire.
    pub(crate) fn base_key(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|e| e.id == k)?.definition.variant().map(|v| v.base.as_str())
    }
    pub fn definitions(
        &self,
        setup: &MatchSetup,
        store: &mvs_store::Store,
        data: &mut mvs_data::GameData,
    ) -> Result<Vec<Definition>, String> {
        if !setup.players.iter().any(|p| p.character.as_deref().is_some_and(|k| self.contains(k))) {
            return Ok(Vec::new());
        }
        if self.0.iter().all(|e| e.definition.variant().is_some()) {
            return Ok(self.0.iter().map(|e| e.definition.clone()).collect());
        }
        self.mount_models(store)?;
        let base = store.base();
        let path = mvs_data::path::BUFF_DEFAULTS;
        if base.kind(mvs_data::KIND).map_err(|why| why.to_string())?.has(path) {
            data.buff_defaults = Some(mvs_data::shared(&base, path).map_err(|why| why.to_string())?);
        }
        let sources = self
            .0
            .iter()
            .any(|e| e.definition.needs_contacts())
            .then(|| mvs_data::ContactSources::read(&base))
            .transpose()
            .map_err(|e| e.to_string())?;
        self.0
            .iter()
            .map(|e| {
                let mut definition = e.definition.clone();
                if let Some(s) = &sources {
                    definition
                        .resolve_contacts(data, s)
                        .map_err(|why| format!("{} {}: {why}", e.id, e.file.with_extension("toml").display()))?;
                }
                definition.validate_buffs(data).map_err(|why| format!("{} {}: {why}", e.id, e.file.display()))?;
                definition
                    .validate_effects(data)
                    .map_err(|why| format!("{} {}: {why}", e.id, e.file.with_extension("toml").display()))?;
                Ok(definition)
            })
            .collect()
    }
    pub fn roster(&self) -> Vec<mvs_ui::bundle::RosterEntry> {
        self.1
            .rows
            .iter()
            .map(|e| {
                let mut row = e.roster.tile(&e.id, &e.name);
                row.variant_base.clone_from(&e.base);
                row
            })
            .collect()
    }
}

pub(crate) struct Reload {
    pub packages: Plan,
    pub prepared: Option<Box<crate::prepare::Prepared>>,
}

/// F9 is an explicit offline restart. Keep the old match, including review history, until the
/// complete candidate has been built. The carry pins these bytes through installation.
pub(crate) fn prepare_reload(sh: &Shell, start: &crate::app::MatchStart) -> Result<Reload, String> {
    let candidate = Plan::installed(&sh.data, true)?.select(&start.setup)?;
    let prepared = if start.layout.is_some() {
        // The developer's layout is outside the installed library.
        crate::prepare::check_lab_pick(sh, start, &candidate)?;
        None
    } else {
        let job = crate::prepare::PrepareJob::with_packages(sh, start, true, Some(&candidate))
            .ok_or("cannot prepare this Lab stage")?;
        Some(Box::new(mvs_load::spawn(move || job.run()).wait().map_err(|panic| panic.to_string())??))
    };
    Ok(Reload { packages: candidate, prepared })
}

/// Player slot for the costume and palette, pawn for animation and position.
/// Read the displayed world's live list each time. Rewind can retire a body
/// or give its id to a different summoner without a presentation event.
fn bodies(w: &mvs_sim::World) -> impl Iterator<Item = (usize, mvs_sim::fighter::FighterId)> + '_ {
    let summons = w.pawns.as_deref().unwrap_or_default().iter().filter_map(|&id| {
        let pawn = w.fighter(id);
        if !pawn.life.is_minion {
            return None;
        }
        let owner = pawn.life.minion_creator?;
        let slot = w.players.iter().position(|&f| f == owner)?;
        (pawn.ch == w.fighter(owner).ch).then_some((slot, id))
    });
    w.players.iter().copied().enumerate().chain(summons)
}

/// The GLB and canvas passes must agree even when a hold or a rescue hides the body.
fn body_visibility(w: &mvs_sim::World, id: mvs_sim::fighter::FighterId, poser: &mvs_view::ViewPoser) -> Ghost {
    if w.fighter(id).vis.invisible || mvs_sim::package::hidden(w, id) { Ghost::Hidden } else { poser.ghost(w, id) }
}

pub fn draw(
    plan: &Plan,
    w: &mvs_sim::World,
    poser: &mvs_view::ViewPoser,
    c: &mut mvs_ui::canvas::Canvas<'_>,
    alpha: f32,
    show_hud: bool,
) {
    use mvs_sim::fighter;
    for (slot, id) in bodies(w) {
        let f = w.fighter(id);
        let key = w.names.str(f.ch);
        if f.life.dead != 0.0 || !mvs_data::is_package_key(key) || plan.modeled(key) {
            continue;
        }
        if !f.life.is_minion {
            draw_portal(c, slot, mvs_sim::package::script::portal(w, id));
        }
        let visibility = body_visibility(w, id, poser);
        if visibility == Ghost::Hidden {
            continue;
        }
        let b = &f.body;
        let Some(point) = poser.hud_point(w, id, alpha) else { continue };
        let (x, y) = (point.x, point.y);
        let Some(center) = c.to(x, y, 0.0) else { continue };
        let scale =
            [c.px(x, y, 0.0, f64::from(fighter::cap_radius(w, id))) / 40., c.px(x, y, 0.0, point.mesh_scale) / 90.];
        let stride = (f64::from(f.clock.tick) * 0.32).sin() * f64::from(b.vx.abs()).min(600.) / 90.;
        let rig = plan.rig_for(key, slot);
        let hud = show_hud && !f.life.is_minion;
        if let Some(rig) = rig {
            rig.draw(c, w, id, [x, y], point.mesh_scale, hud);
        } else if visibility == Ghost::Outline {
            mvs_ui::lab_body::outline(c, key, center, scale, f64::from(b.facing_dir), stride);
        } else {
            mvs_ui::lab_body::draw(c, key, center, scale, f64::from(b.facing_dir), stride, fighter::in_hitstun(w, id));
        }
        if !hud {
            continue;
        }
        let k = (f64::from(c.size[1]) / 1080.).clamp(0.75, 2.);
        let mut y = center[1] - 90. * scale[1] - 54. * k;
        for g in mvs_sim::package::gauges(w, id) {
            if (g.kind == "cooldown" && g.current == 0) || rig.is_some_and(|r| r.replaces_gauge(g.name)) {
                continue;
            }
            let label = if g.kind == "cooldown" {
                format!("{} {:.1}s", g.name, f64::from(g.current) / 60.)
            } else {
                format!("{} {}/{}", g.name, g.current, g.max)
            };
            c.rect_fill([center[0] - 64. * k, y], [128. * k, 18. * k], [0.012, 0.02, 0.052, 0.9]);
            c.text_scaled([center[0] - 61. * k, y], &label, [1., 0.88, 0.4, 1.], k);
            y -= 19. * k;
        }
        if let Some(display) = mvs_sim::package::script::display(w, id) {
            meter(c, [center[0], center[1] - 90. * scale[1]], display);
        }
    }
    for solid in w.runtime_solids.iter().flatten().filter(|s| s.spec < 0 && !s.destroyed) {
        let g = solid.ground();
        if let (Some(a), Some(b)) = (c.to(g.left, g.top, 0.), c.to(g.right, g.bottom, 0.)) {
            let width = b[0] - a[0];
            c.rect_fill(a, [width, (b[1] - a[1]).max(4.)], [0.06, 0.12, 0.22, 0.9]);
            if solid.solid == mvs_sim::world::stage::RuntimeBox::Floor {
                let edge = [1., 0.64, 0.12, 1.];
                c.line(vec![a, [b[0], a[1]], b, [a[0], b[1]], a], edge);
                c.rect_fill(a, [width, 3.], edge);
            } else {
                c.rect_fill(a, [width, 3.], [0.2, 0.95, 0.85, 1.]);
            }
        }
    }
    draw_shots(plan, w, poser, c, f64::from(alpha));
}

/// Draw from the displayed world even in review. The thin lower bar
/// counts down the current form independently of the next charge.
fn meter(c: &mut mvs_ui::canvas::Canvas<'_>, head: [f64; 2], m: mvs_sim::package::script::Display) {
    let k = (f64::from(c.size[1]) / 1080.).clamp(0.75, 2.);
    let x = (head[0] - 54. * k).round();
    let y = (head[1] - 33. * k).round();
    let ink = [0.012, 0.02, 0.052, 0.96];
    let gold = [1., 0.72, 0.14, 1.];
    let fill = if m.value == m.max { gold } else { [0.13, 0.91, 0.81, 1.] };
    c.rect_fill([x, y], [108. * k, 17. * k], ink);
    c.rect_fill([x + 3. * k, y + 3. * k], [102. * k, 7. * k], [0.1, 0.16, 0.23, 1.]);
    if m.value > 0 {
        let amount = f64::from(m.value) / f64::from(m.max);
        c.rect_fill([x + 3. * k, y + 3. * k], [102. * k * amount, 7. * k], fill);
    }
    if m.duration > 0 {
        let left = f64::from(m.remaining) / f64::from(m.duration);
        c.rect_fill([x + 3. * k, y + 12. * k], [102. * k * left, 2. * k], gold);
        c.rect_fill([x - 30. * k, y - 3. * k], [29. * k, 23. * k], ink);
        let label = m.form.to_string();
        c.text_scaled([x - (15. + 4. * label.len() as f64) * k, y], &label, gold, 1.25 * k);
    }
}

/// The packages' own shots and waves. A `pulses` wave has no ball: its contacts are elsewhere than the actor.
// Match endpoints by player colour. Keep the centre clear so the pawn
// and its animation remain readable on arrival.
fn draw_portal(c: &mut mvs_ui::canvas::Canvas<'_>, slot: usize, pair: [f32; 8]) {
    let [_, left, ax, ay, bx, by, r, _] = pair;
    if left == 0. {
        return;
    }
    let hue = slot as f64 * 2.4;
    let channel = |angle: f64| 0.55 + 0.45 * (angle + hue).cos();
    let tint = [channel(2.1), channel(0.), channel(-1.6), 1.];
    for (x, y, dir) in [(ax, ay, 1.), (bx, by, -1.)] {
        let (x, y) = (f64::from(x), f64::from(y));
        let Some([u, v]) = c.to(x, y, 0.) else { continue };
        let radius = c.px(x, y, 0., f64::from(r));
        let point = |i: i32, scale: f64| {
            let angle = f64::from(i) * std::f64::consts::TAU / 48. + dir * f64::from(left) * 0.024;
            [u + scale * radius * angle.cos(), v + scale * radius * angle.sin()]
        };
        for scale in [0.94, 1.06] {
            c.line((0..=48).map(|i| point(i, scale)).collect(), [0.01, 0.02, 0.07, 0.95]);
        }
        c.line((0..=48).map(|i| point(i, 1.)).collect(), tint);
        for i in [0, 16, 32] {
            c.line((i..=i + 9).map(|j| point(j, 0.80)).collect(), tint);
            c.line(vec![point(i, 0.89), point(i, 1.12)], [1.; 4]);
        }
    }
}

fn draw_shots(
    plan: &Plan,
    w: &mvs_sim::World,
    poser: &mvs_view::ViewPoser,
    c: &mut mvs_ui::canvas::Canvas<'_>,
    alpha: f64,
) {
    use mvs_sim::actors::{ProjectileClass, projectile as pj};
    let back = |prev: f32, now: f32| f64::from(prev - now) * (1. - alpha);
    for (id, it) in w.actors.items.iter() {
        if it.dead
            || it.class != mvs_sim::actors::ItemClass::Authored
            || plan.modeled_actor(w.names.str(it.drop_source.0))
        {
            continue;
        }
        // A hand prop follows its holder under Ghosts. Use the holder, not the owner or the
        // delayed held flag, so the object reappears on the very frame it is thrown or dropped.
        if it.holder >= 0
            && let Some(holder) = w.by_id(it.holder)
            && !w.fighter(holder).items.item_holstered
            && body_visibility(w, holder, poser) == Ghost::Hidden
        {
            continue;
        }
        if let Some(props) = mvs_sim::world::items::item_def(w, id) {
            let center = [f64::from(it.x) + back(it.prev_x, it.x), f64::from(it.y) + back(it.prev_y, it.y)];
            if !plan.draw_prop(c, props, center, [it.vx, it.vy], f64::from(it.age) + alpha)
                && let Some(point) = c.to(center[0], center[1], 0.)
            {
                mvs_ui::lab_body::shot(c, "", point, c.px(center[0], center[1], 0., f64::from(it.hit_sphere)));
            }
        }
    }
    let mut shapes = Vec::new();
    for (_, p) in w.actors.projectiles.iter() {
        let Some(owner) = p.owner.filter(|_| p.class == ProjectileClass::Authored && !p.dead) else { continue };
        if plan.modeled_actor(w.names.str(p.cls)) || pj::class_p(w, p).contains_key("pulses") {
            continue;
        }

        let (dx, dy) = (back(p.prev_x, p.x), back(p.prev_y, p.y));
        shapes.clear();
        pj::hit_shapes(w, p, &mut shapes);
        if plan.draw_prop(
            c,
            pj::class_p(w, p),
            [f64::from(p.x) + dx, f64::from(p.y) + dy],
            [p.vx, p.vy],
            f64::from(p.age) + alpha,
        ) {
            continue;
        }
        for s in &shapes {
            let (x, y) = (f64::from(s.x) + dx, f64::from(s.y) + dy);
            let Some(center) = c.to(x, y, 0.) else { continue };
            let radius = c.px(x, y, 0., f64::from(s.r));
            mvs_ui::lab_body::shot(c, w.names.str(w.fighter(owner).ch), center, radius);
        }
    }
}

#[cfg(test)]
mod tests;
