//! Independent data-only Lab pawns. A package can supply movement, never arbitrary
//! CharData, class names or offsets into the frame buffer.
use crate::{World, setup::MatchSetup};
use mvs_data::boxes::{BoxAnim, BoxIndex, BoxKind, BoxShape};
use mvs_data::def::{AnimSet, CharDef, DefExtra, NavSet, SetExtra, Sfx};
use mvs_data::fighter::{
    Components, DefaultSkin, FighterData, Paths, Skeleton, SlotGraph, SlotGraphNode, SlotHolds, VoTags,
};
use mvs_data::{CharData, F32s, GameData, Value};
use std::sync::Arc;

mod guards;
pub use guards::ALIASES;
pub use guards::Guard;
pub(crate) use guards::bind;
mod moves;
mod profile;
pub use profile::Profile;

#[derive(Clone, Debug)]
pub struct Definition(Arc<CharData>);

impl Definition {
    pub fn new(id: &str, profile: Profile) -> Result<Self, String> {
        if !mvs_data::is_package_key(id) {
            return Err(format!("invalid package id {id}"));
        }
        profile.validate().map_err(|why| format!("{id}: {why}"))?;
        Ok(Self(Arc::new(body(id, profile))))
    }

    /// Resolve the allowed class from one fixed store entry, even in a mirror.
    /// No moves, hooks, identity or other classes come from the source pawn.
    pub fn resolve(mut self, load: impl FnOnce(&str) -> Result<Arc<CharData>, String>) -> Result<Self, String> {
        if guards::needs_buff(&self.0) {
            let class = "Buff_SlowDown_C";
            let source = load("shaggy")?;
            let props = source
                .fighter
                .buffs
                .as_ref()
                .and_then(|m| m.get(class))
                .ok_or_else(|| format!("missing defaults for {class}"))?;
            Arc::make_mut(&mut self.0).fighter.buffs = Some([(class.to_string(), props.clone())].into());
        }
        Ok(self)
    }

    pub fn with_guards(mut self, guards: Vec<Guard>) -> Result<Self, String> {
        guards::compile(Arc::make_mut(&mut self.0), guards)?;
        Ok(self)
    }
}

pub fn lab_world(mut data: GameData, seed: i32, setup: &MatchSetup, defs: &[Definition]) -> Result<World, String> {
    let mut ids = Vec::new();
    for Definition(d) in defs {
        if guards::needs_buff(d) && d.fighter.buffs.is_none() {
            return Err(format!("{}: guards.class unresolved", d.key));
        }
        if data.chars.insert(d.key.clone(), d.clone()).is_some() {
            return Err(format!("duplicate character {}", d.key));
        }
        ids.push(d.key.as_str());
    }
    World::bind_match(Arc::new(data), seed, setup, &ids).map_err(|e| e.to_string())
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
                layer: Default::default(),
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
