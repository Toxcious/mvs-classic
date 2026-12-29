//! Independent data-only Lab pawns. A package can supply movement, never arbitrary
//! CharData, class names or offsets into the frame buffer.
use crate::{World, setup::MatchSetup};
use mvs_data::boxes::{BoxAnim, BoxIndex, BoxKind, BoxShape};
use mvs_data::def::{AnimSet, CharDef, DefExtra, NavSet, SetExtra, Sfx};
use mvs_data::fighter::{
    Components, DefaultSkin, FighterData, MachineFlags, Map, Paths, Skeleton, SlotGraph, SlotGraphNode, SlotHolds,
    VoTags,
};
use mvs_data::{CharData, F32s, GameData, Value};
use std::sync::Arc;

pub(crate) mod actors;
pub(crate) mod full;
pub use full::actions::live_actor_count;
pub use full::active as has_simulation;
pub use full::capture::{hidden, thrown};
pub use full::check_package_json;
pub use full::hooks::rage_fraction;
pub use full::layers::{PoseLayers, charge_clip, pose_layers};
pub use full::predicates::hud_condition;
#[cfg(feature = "package-parity")]
pub use full::{companion_guest, companion_header, companion_source, reference_source};

/// Internal namespace for imported particle overrides on package hits.
/// The hit event has only the victim, and native hits can use the same asset.
pub const IMPORTED_HIT: &str = "@hit.";

/// Combined budget for all selected fighters, including linked tracks.
pub const MAX_TRACK_BYTES: usize = 128 << 20;
fn check_tracks(defs: &[Definition]) -> Result<(), String> {
    defs.iter()
        .try_fold(MAX_TRACK_BYTES, |limit, d| limit.checked_sub(d.track_bytes()))
        .map(|_| ())
        .ok_or_else(|| "combined fighter tracks exceed 128 MiB".to_owned())
}
mod contact;
pub(crate) mod effects;
mod evade;
pub use evade::dodge_clip;
pub(crate) mod slots;
pub(crate) use guards::test;
pub use slots::{Gauge, Literal, Reading, Slot, gauges, inspect};
mod guards;
pub use guards::ALIASES;
pub use guards::Guard;
pub(crate) use guards::bind;
pub mod debug;
pub mod script;
/// Per owner. See the rollback probe in tests/package_state.rs.
pub const LIVE_ACTORS: usize = 32;
pub(crate) mod moves;
mod profile;
pub use profile::Profile;
pub(crate) mod variant;
pub use variant::{Variant, roster_key};

#[derive(Clone, Debug)]
pub struct Definition(
    Arc<CharData>,
    Option<Arc<script::Binding>>,
    Option<Arc<moves::Library>>,
    Option<u8>,
    Option<Arc<Variant>>,
);

impl Definition {
    /// Validated source data, before match-local actor binding.
    pub fn data(&self) -> &Arc<CharData> {
        &self.0
    }

    /// Menu and podium views check the same actor identities as a match.
    /// Consume the unbound definition so this step neither scopes an existing
    /// world twice nor copies a uniquely held sample buffer.
    pub fn into_preview_data(mut self) -> Result<Arc<CharData>, String> {
        if full::active(&self.0) {
            full::objects::scope(Arc::make_mut(&mut self.0))?;
        }
        Ok(self.0)
    }

    pub fn new(id: &str, profile: Profile) -> Result<Self, String> {
        if !mvs_data::is_package_key(id) {
            return Err(format!("invalid package id {id}"));
        }
        profile.validate().map_err(|why| format!("{id}: {why}"))?;
        Ok(Self(Arc::new(body(id, profile)), None, None, profile.spot_dodge_frames, None))
    }

    /// The picker advertises local ids. Matches grant the owner's qualified perk.
    pub fn has_perk(&self, id: &str) -> bool {
        self.0.perks.as_ref().is_some_and(|table| table.perks.contains_key(&format!("{}#{id}", self.0.key)))
    }

    pub fn validate_buffs(&self, data: &GameData) -> Result<(), String> {
        for (name, class) in guards::classes(&self.0) {
            let Some(table) = &data.buff_defaults else {
                return Err(format!("guards.{name}.class needs BuffDefaults (reimport gamedata)"));
            };
            if !table.contains_key(class) {
                return Err(format!("guards.{name}.class unknown buff {class}"));
            }
        }
        Ok(())
    }

    pub fn validate_effects(&self, data: &GameData) -> Result<(), String> {
        contact::validate(data, &self.0)?;
        effects::validate(data, &self.0)
    }

    pub fn with_guards(mut self, guards: Vec<Guard>) -> Result<Self, String> {
        if full::active(&self.0) {
            return Err("guards already installed with simulation".into());
        }
        guards::compile(Arc::make_mut(&mut self.0), guards)?;
        Ok(self)
    }
}

pub fn lab_world(mut data: GameData, seed: i32, setup: &MatchSetup, defs: &[Definition]) -> Result<World, String> {
    check_tracks(defs)?;
    let resolved = variant::resolve(&data, setup, defs)?;
    let picks = resolved.as_ref().unwrap_or(setup);
    let mut linked = moves::link(defs, picks)?;
    linked.retain(|d| d.variant().is_none());
    check_tracks(&linked)?;
    // The desync hash holds name ids, which follow this order. Two peers may list their packages in any.
    linked.sort_by(|a, b| a.0.key.cmp(&b.0.key));
    let packages = linked.as_slice();
    let mut ids = Vec::new();
    for def in packages {
        let d = &def.0;
        def.validate_script_inputs().map_err(|why| format!("{}: {why}", d.key))?;
        def.validate_buffs(&data).map_err(|why| format!("{}: {why}", d.key))?;
        def.validate_effects(&data).map_err(|why| format!("{}: {why}", d.key))?;
        // Bind navigation on a match-local copy after the authored moves
        // and their guest indices have been finalized.
        let mut bound = (**d).clone();
        if full::active(d) {
            full::objects::scope(&mut bound)?;
            full::objects::bind_item(&mut bound, &data)?;
            full::status::resolve(&mut bound, &data)?;
        } else {
            evade::install(&mut bound, data.default_char(), def.3).map_err(|why| format!("{}: {why}", d.key))?;
        }
        if data.chars.insert(d.key.clone(), Arc::new(bound)).is_some() {
            return Err(format!("duplicate character {}", d.key));
        }
        ids.push(d.key.as_str());
    }
    let mut world = World::bind_match(Arc::new(data), seed, picks, &ids).map_err(|e| e.to_string())?;
    if resolved.is_some() {
        variant::bind(&mut world, setup, defs)?;
    }
    script::bind(&mut world, packages, seed);
    Ok(world)
}

/// Base_AnimBP's own machines, the same on all 23 beta fighters. The restart after a hold (`relevancy_restart`) reads
/// them for whoever was held, so a package states them too.
fn layer_machines() -> Map<MachineFlags> {
    [
        ("Movement", true, true, "Ground"),
        ("MovementAndHitReact", true, false, "Movement"),
        ("Ground", true, true, "ProxyEntryState"),
        ("IdleSubState", true, true, "CrouchCheck"),
        ("RunSubState", true, true, "CrouchCheck"),
        ("Wall", true, true, "Wall Enter"),
        ("AirState", false, true, "Fall"),
        ("HitBackIntro", true, true, "HitIntro"),
        ("HitForwardIntro", true, true, "HitIntro"),
    ]
    .into_iter()
    .map(|(name, reinit, skip_first, entry)| (name.into(), MachineFlags { reinit, skip_first, entry: entry.into() }))
    .collect()
}

fn body(id: &str, p: Profile) -> CharData {
    let speed = p.speed;
    let radius = crate::math::narrow(p.radius);
    let extent = crate::math::narrow(p.half_height) - radius;
    const CLIP: &str = "PackageBody";
    // A frame stores a radius multiplier. The shape already supplies the radius.
    // Every locomotion transition that can be sampled needs a clip, even at rest.
    let frame = [0.0, 0.0, 0.0, -extent, 0.0, 0.0, extent, 0.0, 1.0];
    CharData {
        key: id.into(),
        perks: None,
        skin_audio: None,
        box_data: F32s(frame.repeat(2)),
        boxes: BoxIndex {
            mesh_scale: 1.0,
            mesh_z: 0.0,
            stride: 9,
            com: None,
            shapes: vec![BoxShape {
                name: "Body".into(),
                kind: BoxKind::Hurt,
                bone: None,
                tags: vec!["HurtBox".into()],
                order: None,
                is_2d: true,
                capsule: true,
                abs_scale: None,
                radius: p.radius,
                half_height: p.half_height,
                vbone: None,
                on_capsule: Some(true),
                is_box: None,
                extent: None,
                abs_rot: None,
                missing: None,
                overlaps: None,
                unscaled: None,
                rot: None,
                scale: None,
                com: None,
                axes: None,
                axes_const: None,
            }],
            anims: [(
                CLIP.into(),
                BoxAnim { num_frames: 2, length: 1.0, rate_scale: 1.0, root_motion: false, offset: 0, step: None },
            )]
            .into(),
            skel: None,
            socket_axes: None,
            actors: None,
            bone_boxes: None,
        },
        def: CharDef {
            anim: AnimSet {
                idle: Some(CLIP.into()),
                idle_land: Some(CLIP.into()),
                alt_enter: None,
                alt_loop: None,
                crouch: Some(CLIP.into()),
                crouch_land: Some(CLIP.into()),
                run: Some(CLIP.into()),
                run_stop: Some(CLIP.into()),
                run_stop2: Some(CLIP.into()),
                crouch_in: None,
                crouch_out: None,
                crouch_override: false,
                crouch_in_from_run: false,
                run_stop_blend_time: 0.0,
                run_land: Some(CLIP.into()),
                wall_enter: Some(CLIP.into()),
                wall_idle: Some(CLIP.into()),
                fall: Some(CLIP.into()),
                fast_fall: Some(CLIP.into()),
                jump1: Some(CLIP.into()),
                jump2: Some(CLIP.into()),
                hr_front: Some(CLIP.into()),
                hr_back: Some(CLIP.into()),
                hr_n: vec![Some(CLIP.into()); 4],
                recover: Some(CLIP.into()),
                fly_back: Some(CLIP.into()),
                fly_forward: Some(CLIP.into()),
                fly_back_intro: None,
                fly_forward_intro: None,
                rotate_90_on_hit: false,
                fly_back_orient: 0.0,
                fly_forward_orient: 0.0,
                fall_lean_amount: 0.0,
                fall_lean_speed: 0.0,
                wall_bounce_back: Some(CLIP.into()),
                wall_bounce_front: Some(CLIP.into()),
                floor_bounce_back: Some(CLIP.into()),
                floor_bounce_front: Some(CLIP.into()),
                looping: vec![Some(CLIP.into())],
                fall_space: None,
                wall_spaces: None,
                composites: Default::default(),
                hover: None,
                run_base_speed: speed,
            },
            anim_sets: None,
            anim_set_blend: None,
            max_walk: speed,
            max_walk_crouched: speed * p.crouch_ratio,
            crouched_half: p.crouched_half,
            max_custom_speed: speed,
            max_fly_speed: speed,
            jump_velocity: p.jump,
            max_jump_height: p.jump_height,
            max_double_jump_height: p.double_jump_height,
            max_wall_jump_height: p.wall_jump_height,
            fast_fall_speed: p.fast_fall,
            key: id.into(),
            max_jumps: f64::from(p.jumps),
            max_hover_speed: None,
            hover_speed_mult: 1.0,
            cap_half: p.half_height,
            rest_gap: 0.0,
            cap_radius: p.radius,
            inner_cap_radius: p.radius - p.inset,
            inner_cap_half: p.half_height - p.inset,
            mesh_scale: 1.0,
            mesh_x: 0.0,
            sfx: Sfx {
                jump: String::new(),
                jump_double: String::new(),
                land: String::new(),
                wall_attach: String::new(),
                wall_exit: String::new(),
                wall_jump: String::new(),
                crouch_enter: String::new(),
                crouch_exit: String::new(),
                vo_jump: None,
                vo_land: None,
                vo_evade: None,
                vo_death: None,
            },
            vo_tag_enemy: String::new(),
            vo_tag_ally: String::new(),
            pickup_ground: String::new(),
            pickup_air: String::new(),
            nav: NavSet {
                dash: None,
                dash_turn: None,
                evades: None,
                fwd_evade: None,
                spot_dodge: None,
                wall_jump: None,
                hold: Default::default(),
            },
            nav_sets: Default::default(),
            throw_speed: p.throw_speed,
            taunts: Default::default(),
            rock: false,
            use_2d: true,
            crouch_evade_recharge: None,
            sub_meshes: Default::default(),
            sub_hidden: Default::default(),
            seq_notifies: Default::default(),
            abilities: Default::default(),
            ability_cooldown_vo: Default::default(),
            ability_cooldown_sfx: Default::default(),
        },
        def_extra: DefExtra {
            anim: SetExtra { alt_idle_delay: f64::INFINITY, crouch_run: None, edge_idle: None, run_rate_land: false },
            anim_sets: None,
            knock_back_shapes: vec!["Body".into()],
            default_terminal: p.terminal,
        },
        fighter: FighterData {
            pawn: ["AttacksNormalGround", "AttacksNormalAir", "AttacksSpecialGround", "AttacksSpecialAir"]
                .into_iter()
                .map(|k| (k.into(), Value::Arr(vec![])))
                .collect(),
            base: Default::default(),
            components: Components { base: Default::default(), pawn: Default::default() },
            anim_set: [("DashStopBlend".into(), Value::Bool(true))].into(),
            anim_sets: None,
            anim_set_blend: None,
            polymorph_anim_sets: None,
            anim_assets: Default::default(),
            fall_space: None,
            wall_spaces: None,
            seq_notifies: None,
            branch_groups: Default::default(),
            montages: Default::default(),
            buffs: None,
            actors: None,
            actor_montages: None,
            slot_holds: SlotHolds {
                class: String::new(),
                nodes: Default::default(),
                stages: Default::default(),
                machines: Default::default(),
                graph: SlotGraph {
                    root: 0,
                    nodes: vec![SlotGraphNode::Src { node: "Base".into(), kind: "Base".into() }],
                    cached: None,
                },
                layer: layer_machines(),
            },
            anim_nodes: None,
            skeleton: Skeleton {
                sockets: Default::default(),
                virtual_bones: None,
                mirror_axis: None,
                mirror: Default::default(),
                flip: None,
                mirror_node: None,
            },
            vo: None,
            vo_tags: VoTags { enemy: String::new(), ally: String::new() },
            skin: DefaultSkin {
                name: String::new(),
                mesh: String::new(),
                sub_meshes: Default::default(),
                intro_montage: None,
                prop_meshes: None,
            },
            skins: None,
            taunts: Default::default(),
            taunt_table: None,
            dance_montage: None,
            mesh_composites: None,
            paths: Paths { meshes: Default::default(), clips: Default::default() },
        },
    }
}
