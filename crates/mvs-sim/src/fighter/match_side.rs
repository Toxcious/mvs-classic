//! The match's side of a fighter: its score and stats, its life (defeat, respawn, the minion and pawn marks), its
//! team, its VO, its items and spawner requests, its clock and its tutorial marks.
//!
//! The fields that point at the World's shared objects (`peers`, `stagePlatforms`, `comboReset`, `voShared`) are
//! the World's own fields here, read through it.

use crate::Real;
use crate::State;
use crate::actors::{ActorRef, ItemId};
use crate::combat::ChargeVals;
use crate::combat::boxes::BoxSampler;
use crate::combat::buffs::BuffRef;
use crate::combat::{buffs, defense, disguise, elem, hit, hits, holds, perks};
use crate::consts as C;
use crate::events::NotifyRef;
use crate::events::{Event, Fid, MoveFxKind, SoundKey};
use crate::fighter::FighterId;
use crate::fighter::anim::{self, GroundState};
use crate::fighter::moves::V2;
use crate::fighter::traces;
use crate::fighter::{self, body, common, control, moves};
use crate::input::Btn;
use crate::input::Dir;
use crate::math;
use crate::math::ue;
use crate::names::Name;
use crate::world::World;
use crate::world::{flow, items};
use mvs_data::fighter::VoRow;
use mvs_data::tables::SkinAudio;
use mvs_data::value::{Props, Value};
use mvs_data::{CharData, GameData};
use std::cmp::Ordering;
use std::sync::{Arc, LazyLock};

mod ally;
mod audio;
mod item_use;
mod life;
mod safe_move;
mod tutorial;
pub use ally::*;
pub use audio::*;
pub use item_use::*;
pub use life::*;
pub use safe_move::*;
pub use tutorial::*;

/// The damage, the starting damage and the PFGPlayerState stats.
#[derive(State, Debug, Default)]
pub struct Stats {
    /// Comp_Actor_Damage's CurrentDamage (percent, float32). Every write is combat's (`combat::hit`, `combat::buffs`):
    /// the world's spawn and reset call `combat::hit::reset_damage`, a character's heal (Shaggy's) `applyHealing`.
    pub damage: Real,
    /// Comp_Actor_Damage.StartingDamage: the damage of a new pawn and of a respawn.
    pub starting_damage: Real,
    pub kos: i32,
    /// RingOuts (scored as the attacker).
    pub ring_outs: i32,
    /// DamageDealt (`recordDamage`).
    pub damage_dealt: Real,
    /// Assists (ring-outs scored as the assist attacker).
    pub assists: i32,
    /// OffPlatformRingouts.
    pub off_platform_ring_outs: i32,
    /// LastRingOutTime.
    pub last_ring_out_time: Real,
    /// TotalAssists.
    pub ring_outs_assisted: i32,
    /// TotalDoubleRingouts.
    pub double_ring_outs: i32,
    /// TotalAttacksDodged.
    pub attacks_dodged: i32,
    /// Comp_Armor.TempHealthPack, live entries in Map_Keys order.
    pub temp_health: Vec<TempHealth>,
    /// Freed TMap slots by their index in the live list at removal, starting at the first gap.
    /// The last freed is reused first, so later removals are undone before each index is needed.
    pub temp_health_free: Vec<i32>,
}

impl Stats {
    /// Comp_Armor.ClearTempHealth (Map_Clear).
    pub fn clear_temp_health(&mut self) {
        self.temp_health.clear();
        self.temp_health_free.clear();
    }
}

/// A `tempHealth` entry.
#[derive(State, Debug, Default)]
pub struct TempHealth {
    pub kind: Name,
    pub amount: Real,
    pub time: Real,
    pub added: Real,
    pub fire: Real,
}

/// What `Fighter.onFfaDamage` holds (set once per fighter): the call a damage taken makes.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum FfaDamage {
    #[default]
    None,
    /// `(d) => MatchFlow.updateFFATeamDamage(w, f, d)` (`World.step`).
    UpdateTeamDamage,
}

/// Defeat, respawn and the pawn marks.
#[derive(State, Debug, Default)]
pub struct Life {
    /// `dead`: frames until respawn; `f64::INFINITY` once the fighter is out for good (no stock left, the match
    /// over). 0 while alive.
    pub dead: Real,
    pub abducted: bool,
    pub cam_focus: bool,
    /// `koHitstun`: HitstunTimer frames left at a ring-out.
    pub ko_hitstun: Real,
    pub cant_die: bool,
    pub blast_in: i32,
    pub blast_listed: bool,
    pub pre_spawn_delay: i32,
    pub outline_count: i32,
    pub on_ffa_damage: FfaDamage,
    pub is_minion: bool,
    pub not_player_character: bool,
    pub minion_creator: Option<FighterId>,
    /// `slot`: a mode pawn's bound player slot.
    pub slot: Option<i32>,
    /// `uncontrolled`.
    pub uncontrolled: bool,
}

/// `ally`: the team-up state.
#[derive(State, Debug, Default)]
pub struct Ally {
    pub no_ally: bool,
    pub reached: bool,
    pub cast: Real,
    pub shield: Real,
    pub launch: Real,
    pub reach: Real,
    pub vfx: Real,
    pub buff: Real,
    pub move_id: i32,
    /// `vfxBorn`: the tick DashedVFX was spawned in, -1 for none.
    pub vfx_born: Real,
    /// `safe`: Buff_SafeMoveToPosition's Destination and MovementSpeed while that child holds the move.
    pub safe: Option<AllySafe>,
}

/// `ally.safe`.
#[derive(State, Debug, Default)]
pub struct AllySafe {
    pub x: Real,
    pub y: Real,
    pub speed: Real,
}

/// The team.
#[derive(State, Debug, Default)]
pub struct Team {
    pub team: i32,
    pub bot_controlled: bool,
    pub ally: Ally,
    /// The world tick this fighter last joined its teammates' Comp_Actor_Destructible.Allies (`common::allies`): 0
    /// at the match's spawn, its respawn's tick after a knock-out.
    pub joined: i32,
}

/// A `voLines` entry.
#[derive(State, Debug, Default)]
pub struct VoLine {
    /// The line's key, `{id}:vo{n}`: its number `n` (`voSeq` at the post).
    pub key: i32,
    /// The world time (seconds) the line ends at.
    pub until: Real,
}

/// The fighter's Comp_Actor_VO.
#[derive(State, Debug, Default)]
pub struct Vo {
    pub vo_recent: Real,
    pub vo_speaking: bool,
    pub vo_lines: Vec<VoLine>,
    /// `voCurrent`: the key number of the last line posted.
    pub vo_current: Option<i32>,
    pub vo_seq: i32,
    /// VO_TagContainer: the tags SetAttackVOTags / SetHelpVOTags add (AddVOTag: Array_AddUnique, which compares
    /// without the case of ASCII letters), in their order.
    pub vo_tags: Vec<String>,
    /// SetAttackVOTags' RetriggerableDelay(1.0) @2739 -> @15: its TimeRemaining (float seconds), 0 or less none.
    pub vo_enemy_delay: Real,
    /// SetHelpVOTags' RetriggerableDelay(1.0) @2347 -> @186: its TimeRemaining (float seconds), 0 or less none.
    pub vo_friend_delay: Real,
}

/// `projAim`.
#[derive(State, Debug, Default)]
pub struct ProjAim {
    pub y: Real,
    pub z: Real,
    pub reset: Real,
    pub t: crate::Clock,
    pub at: crate::Clock,
}

/// `Aimer`: a Spawner notify's aim the throw reads.
#[derive(State, Debug)]
pub struct Aimer {
    /// `p`: the notify whose properties it aims with.
    pub n: crate::events::NotifyRef,
    pub attack_id: i32,
    pub sy: Real,
    pub sz: Real,
    pub ay: Real,
    pub az: Real,
    pub throw_offset: Option<crate::combat::DataVec>,
    pub fl: Option<bool>,
    pub pm: Option<Real>,
    /// AnimNotify_AimItemThrow's aimer: the AimInfo its begin builds (`{ AimInfo }` as the aimer's `p`) in place of
    /// the notify's own `AimInfo` member; `None` for a Spawner notify's aimer.
    pub info: Option<ThrowAimInfo>,
}

/// The AimInfo AnimNotify_AimItemThrow's begin gives its aimer: 'Aim Angle Max'
/// (45), 'Aim Angle Min' (-45), 'Aim Speed' (1000), 'Input Rotation Offset' (0); the rest of AimInfo absent.
#[derive(State, Copy, PartialEq, Debug)]
pub struct ThrowAimInfo {
    pub max: Real,
    pub min: Real,
    pub speed: Real,
    pub input_rotation: Real,
}

/// An `itemReleases` entry.
#[derive(State, Debug)]
pub struct ItemRelease {
    pub it: ItemId,
    pub dx: Real,
    pub dy: Real,
    pub x: Real,
    pub y: Real,
    pub vx: Real,
    pub vy: Real,
    pub attack_id: i32,
}

/// `itemReach`: a mode pawn's own Comp_ItemManager reach (a player's is the World's `reach`).
#[derive(State, Debug, Default)]
pub struct ItemReach {
    pub items: Vec<ActorRef>,
    pub closest: Option<ActorRef>,
}

/// The fighter's Comp_ItemManager and Comp_Spawner.
#[derive(State, Debug, Default)]
pub struct Items {
    pub aimer: Option<Aimer>,
    pub aimer_under: Option<Aimer>,
    pub proj_aim: ProjAim,
    pub item_reachable: bool,
    pub block_pick_up: bool,
    pub reach_recheck: bool,
    pub held_item: Option<ItemId>,
    pub item_holstered: bool,
    pub item_releases: Vec<ItemRelease>,
    pub pickup_request: bool,
    pub item_reach: Option<ItemReach>,
    /// `spawnedActors`: what the fighter's Comp_Spawner spawned and still lists.
    pub spawned_actors: Vec<ActorRef>,
}

/// A `spawnRequests` entry (`SpawnRequest`).
#[derive(State, Debug)]
pub struct SpawnRequest {
    pub cls: Name,
    /// The notify whose properties it spawns with.
    pub n: crate::events::NotifyRef,
    pub attack_id: i32,
    pub foreign: Foreign,
    /// `copy`: the spawn point read on a disguise's second mesh (`Some(None)`: no socket).
    pub copy: Option<Option<V2>>,
    pub charge: Option<ChargeVals>,
    /// What a ProjectileAimer's ActivateObject writes over the notify's properties (`activateAimer`'s `p`): `None`
    /// for a request that spawns with the notify's own.
    pub aim: Option<AimedSpawn>,
    /// `p` where the request carries literal properties (a buff's spawn, not a notify's): in place of the notify's.
    pub props: Option<Arc<Props>>,
    /// `instigator`: CompSpawnActor's AssignInstigator where it is not the owner.
    pub instigator: Option<FighterId>,
    /// `origin`: the place a request made outside a notify spawns at (a class's make hands it on as the constructor's
    /// origin); `None` for a notify's request.
    pub origin: Option<V2>,
}

/// ProjectileAimer ActivateObject's values over the stored notify's: AimOn false,
/// InitialMovementDirection (0, `y`, `z`), InitialSpeed and MaxSpeed.
#[derive(State, Copy, PartialEq, Debug)]
pub struct AimedSpawn {
    pub y: Real,
    pub z: Real,
    pub initial_speed: Real,
    pub max_speed: Real,
}

/// `SpawnRequest.foreign`.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum Foreign {
    #[default]
    None,
    Disguise,
    Burp,
}

/// `ActivateMode`.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum ActivateMode {
    #[default]
    All,
    FirstLast,
    Last,
    First,
}

/// An `activateRequests` entry.
#[derive(State, Debug)]
pub struct ActivateRequest {
    pub cls: Name,
    pub mode: ActivateMode,
    /// `conds`: ConditionNumber, ConditionValue.
    pub conds: Vec<(i32, bool)>,
    pub charge: Option<ChargeVals>,
    /// `only`: the one actor it activates.
    pub only: Option<ActorRef>,
}

/// A `despawnRequests` entry: a class's every actor, or its last and / or first.
#[derive(State, Debug)]
pub enum DespawnRequest {
    All(Name),
    Ends { cls: Name, last: bool, first: bool },
}

/// The spawner and buff requests the World serves after the fighters' ticks.
#[derive(State, Debug, Default)]
pub struct Requests {
    pub spawn_requests: Vec<SpawnRequest>,
    pub activate_requests: Vec<ActivateRequest>,
    pub despawn_requests: Vec<DespawnRequest>,
    /// `nearbyBuffRequests`: the ApplyBuffNearbyPlayer notifies.
    pub nearby_buff_requests: Vec<crate::events::NotifyRef>,
    /// `allyBuffRequests`.
    pub ally_buff_requests: Vec<crate::events::NotifyRef>,
}

/// The fighter's clock.
#[derive(State, Debug, Default)]
pub struct Clock {
    /// The frames this fighter has stepped.
    pub tick: i32,
    /// UWorld TimeSeconds (GetTimeSeconds): a float32 sum of DeltaSeconds from the level start; a Lab reset keeps
    /// it.
    pub time: Real,
    /// `prevTime`: the previous frame's world clock.
    pub prev_time: Real,
    pub creation_time: Real,
}

/// `TutorialEvent`: TutorialEventTypes by byte, the values of the enum asset's Names
/// map (not the NewEnumerator order). NeutralsAerialSpecialHit is the asset's own spelling.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum TutorialEvent {
    #[default]
    None = 0,
    NeutralNormalHit = 1,
    DownNormalHit = 2,
    UpNormalHit = 3,
    ForwardNormalHit = 4,
    NeutralSpecialHit = 5,
    DownSpecialHit = 6,
    UpSpecialHit = 7,
    ForwardSpecialHit = 8,
    NeutralAerialNormalHit = 9,
    DownAerialNormalHit = 10,
    UpAerialNormalHit = 11,
    ForwardAerialNormalHit = 12,
    NeutralsAerialSpecialHit = 13,
    DownAerialSpecialHit = 14,
    UpAerialSpecialHit = 15,
    ForwardAerialSpecialHit = 16,
    Jump = 17,
    HoldJump = 18,
    DoubleJump = 19,
    WallJump = 20,
    LedgeSlide = 21,
    RingOut = 22,
    FastFall = 23,
    ChargeUp = 24,
    ComboChain = 25,
    Equip = 26,
    Unequip = 27,
    CustomActorEvent = 28,
    NeutralNormalUse = 29,
    DownNormalUse = 30,
    UpNormalUse = 31,
    ForwardNormalUse = 32,
    NeutralSpecialUse = 33,
    DownSpecialUse = 34,
    UpSpecialUse = 35,
    ForwardSpecialUse = 36,
    NeutralAerialNormalUse = 37,
    DownAerialNormalUse = 38,
    UpAerialNormalUse = 39,
    ForwardAerialNormalUse = 40,
    NeutralAerialSpecialUse = 41,
    DownAerialSpecialUse = 42,
    UpAerialSpecialUse = 43,
    ForwardAerialSpecialUse = 44,
    MoveRight = 45,
    MoveLeft = 46,
    Crouch = 47,
    Up = 48,
    DropThroughPlatform = 49,
    EvadeThroughPlatform = 50,
    Evade = 51,
    EvadeGroundNeutral = 52,
    EvadeGroundRight = 53,
    EvadeGroundLeft = 54,
    EvadeAirNeutral = 55,
    EvadeAirUp = 56,
    EvadeAirUpRight = 57,
    EvadeAirRight = 58,
    EvadeAirDownRight = 59,
    EvadeAirDown = 60,
    EvadeAirDownLeft = 61,
    EvadeAirLeft = 62,
    EvadeAirUpLeft = 63,
    EvadeGroundToAirUp = 64,
    EvadeGroundToAirUpRight = 65,
    EvadeGroundToAirUpLeft = 66,
    EvadeAir = 67,
    ArmorBreak = 68,
    FastFallJump = 69,
    EvadeJump = 70,
    UsedUpAllAirMoves = 71,
    UniqueCharacterMechanic0 = 72,
    UniqueCharacterMechanic1 = 73,
    UniqueCharacterMechanic2 = 74,
    UniqueCharacterMechanic3 = 75,
    UniqueCharacterMechanic4 = 76,
    UniqueCharacterMechanic5 = 77,
    DodgeJumpCancel = 78,
    FastfallDuringAttack = 79,
    MaximumAttackDecay = 80,
    NoAttackDecay = 81,
    AnyAttackDecay = 82,
    DodgeSuccess = 83,
    DodgeMeterEmpty = 84,
    DodgeMeterFull = 85,
    KBILeft = 86,
    KBIRight = 87,
    KBIUp = 88,
    ElementalFireBuff = 89,
}

/// The tutorial's marks on a fighter.
#[derive(State, Debug, Default)]
pub struct TutorialFlags {
    pub last_attack_tutorial_event: Option<TutorialEvent>,
    pub active_in_tutorial_intro: bool,
    pub drop_tutorial_at: Option<i32>,
    /// DisabledInputTypes (BaseFighter): by an Enum_InputButton byte, the mask of its disabled
    /// Enum_InputDirection8Way bits; 0 is no entry (BPI_EnableInputTypeDirection removes an entry its last bit
    /// leaves). Only the Batman tutorial's minigames write it.
    pub disabled_input_types: [i32; 6],
    /// MoveDisabledCounter (BPI_DisableMovement).
    pub move_disabled: i32,
}

// ---- what the module's code shares

/// SpawnInvulnerabilityVisuals' sound.
const SFX_INVULNERABILITY: Name = crate::name!("sfx_shared_combat_invulnerability_alt");

/// A fighter's own sound keys, after its id (`{id}:wallslide`, `{id}:wind`, `{id}:vo{n}`): the trace writes a key
/// whose tag starts with `:` as the number and the tag.
const TAG_WALL_SLIDE: Name = crate::name!(":wallslide");
const TAG_WIND: Name = crate::name!(":wind");
/// A VO line's key: `{id}:vo{n}`, here the tag and the line's number `n` (the fighter is the event's).
const TAG_VO: Name = crate::name!(":vo");

static NO_PROPS: LazyLock<Props> = LazyLock::new(Props::default);

fn fid(w: &World, f: FighterId) -> Fid {
    w.fighter(f).id
}

fn push(w: &mut World, f: FighterId, e: Event) {
    w.fighter_mut(f).events.push(e);
}

/// A `{ type: 'sound', fighter, ev }` event (with `x`, `y` where it has them).
fn sound(w: &mut World, f: FighterId, ev: Name, at: Option<(Real, Real)>) {
    let fighter = fid(w, f);
    push(
        w,
        f,
        Event::Sound { fighter, ev, x: at.map(|a| a.0), y: at.map(|a| a.1), hit: None, pooled: false, key: None },
    );
}

fn sound_stop(w: &mut World, f: FighterId, key: SoundKey, fade: Real) {
    let fighter = fid(w, f);
    push(w, f, Event::SoundStop { fighter, key, fade: Some(fade), ev: None, curve: None, cut: false });
}

fn rtpc(w: &mut World, f: FighterId, name: Name, value: Real) {
    let fighter = fid(w, f);
    push(w, f, Event::Rtpc { fighter, name, value, interp_ms: 0.0 });
}

/// The fighter's own key `{id}{tag}`.
fn own_key(w: &World, f: FighterId, tag: Name) -> SoundKey {
    SoundKey { tag, n: fid(w, f) }
}

/// `p[k]` as a number.
fn num(p: &Props, k: &str) -> Option<Real> {
    p.get(k).and_then(Value::as_f64).map(crate::math::narrow)
}

/// JavaScript truthiness of `p[k]`.
fn flag(p: &Props, k: &str) -> bool {
    match p.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A component's properties (`components.pawn[name]?.p ?? {}`).
fn pawn_comp<'a>(cd: &'a CharData, name: &str) -> Option<&'a Props> {
    cd.fighter.components.pawn.get(name).and_then(|c| c.p.as_obj())
}

/// The properties of notify `n` of the fighter's montages (an actor montage's when the fighter's own list has none
/// of that name); empty for a notify the data does not hold.
pub fn notify_props(w: &World, f: FighterId, n: NotifyRef) -> &Props {
    let d = &common::data_of(w, f).fighter;
    let m = w.names.str(n.montage);
    let notify = d
        .montages
        .get(m)
        .or_else(|| d.actor_montages.as_ref().and_then(|a| a.get(m)))
        .and_then(|m| m.notifies.get(n.index as usize))
        .or_else(|| crate::fighter::anim::montages::any_notify_in(&w.data, w, f, n));
    notify.map_or(&NO_PROPS, |x| &x.p)
}

/// JavaScript `a.toLowerCase() === b.toLowerCase()` without the copies.
fn lower_eq(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

/// A JavaScript array index: `r` when it is a whole number from 0 (a lookup by any other number gives `undefined`).
fn index(r: Real) -> Option<usize> {
    if r.fract() != 0.0 || !(0.0..4294967295.0).contains(&r) {
        return None;
    }
    usize::try_from(math::to_int32(r).cast_unsigned()).ok()
}

/// The fighter of the peers whose id is `id`.
fn peer_by_id(w: &World, id: i32) -> Option<FighterId> {
    common::peers(w).iter().copied().find(|&o| w.fighter(o).id == id)
}

// ---- the call surface's argument and return types

/// `evadeTutorialByte`'s 'air' | 'gta' | 'ground'.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EvadeTutorialByteKind {
    Air,
    Gta,
    Ground,
}

// ---- stubs a hook of the characters' and notifies' code calls

/// `SpawnRequest.origin`, the place a request made outside a notify spawns at
/// (scoobySnack's box); `None` for a notify's request.
pub fn spawn_origin(r: &SpawnRequest) -> Option<crate::fighter::moves::V2> {
    r.origin
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(alias: &str, tags: &str, pr: f64) -> VoRow {
        (alias.to_owned(), tags.to_owned(), pr, Some(format!("vo_{alias}")), Some(1.0))
    }

    #[test]
    fn select_vo_keeps_the_best_priority_and_rerolls_the_recent_line() {
        let rows = [
            row("respawn", "", 1.0),
            row("Respawn", "LebronFriend", 2.0),
            row("respawn", "LeBronFriend|AnyFriend", 2.0),
            row("respawn", "Missing", 3.0),
            row("other", "", 9.0),
        ];
        // The tag compare ignores ASCII case; the untagged row loses to the priority 2 rows.
        let mut draws = vec![0.0, 0.0, 1.0].into_iter();
        let pick = select_vo(&rows, "RESPAWN", &["lebronfriend", "AnyFriend"], 1.0, |n| {
            assert_eq!(n, 2.0);
            draws.next().expect("a draw")
        });
        // Rows 1 and 2 qualify; the first two draws give row 1 (the recent one), the third row 2.
        assert_eq!(pick, 2);
        assert_eq!(select_vo(&rows, "none", &[], -1.0, |_| 0.0), -1);
        // At most two re-rolls.
        assert_eq!(select_vo(&rows, "respawn", &["LebronFriend", "AnyFriend"], 1.0, |_| 0.0), 1);
    }

    #[test]
    fn replace_and_swap_follow_fstring_replace() {
        assert_eq!(replace_ignore_case("sfx_C017_S01_jump_c017", "c017", "C017_S02"), "sfx_C017_S02_S01_jump_C017_S02");
        assert_eq!(replace_ignore_case("abc", "", "x"), "abc");
        assert_eq!(replace_ignore_case("abc", "d", "x"), "abc");
        assert_eq!(replace_ignore_case("aaa", "aa", "b"), "ba");
        // A swap that only changes case is the original; an unloaded event is the original.
        assert_eq!(swap_skin_event("TomandJerry_hit", "TomandJerry", "TomAndJerry", |_| true), "TomandJerry_hit");
        assert_eq!(swap_skin_event("vo_S00_hit", "S00", "S01", |_| false), "vo_S00_hit");
        assert_eq!(swap_skin_event("vo_S00_hit", "s00", "S01", |n| n == "vo_s01_hit"), "vo_S01_hit");
    }

    #[test]
    fn tutorial_bytes() {
        for b in 0..90 {
            assert_eq!(TutorialEvent::from_byte(b).byte(), b);
        }
        assert_eq!(TutorialEvent::from_byte(90), TutorialEvent::None);
        assert_eq!(TutorialEvent::from_byte(-1), TutorialEvent::None);
        assert_eq!(USE_OFFSET, 28);
        assert_eq!(evade_tutorial_byte(EvadeTutorialByteKind::Air, 0.0), TutorialEvent::EvadeAirUp);
        assert_eq!(evade_tutorial_byte(EvadeTutorialByteKind::Gta, 8.0), TutorialEvent::EvadeGroundToAirUpLeft);
        assert_eq!(evade_tutorial_byte(EvadeTutorialByteKind::Ground, 10.0), TutorialEvent::None);
        assert_eq!(evade_tutorial_byte(EvadeTutorialByteKind::Ground, 1.5), TutorialEvent::None);
        assert_eq!(free_hit(3, 4.0), 13);
        assert_eq!(free_hit(0, -1.0), 0);
        assert_eq!(branch_row_bytes("EActionButton::AB_SpecialAttack", "EActionDirection::AD_Back"), (1.0, 3.0));
        assert_eq!(branch_row_bytes("AB_Taunt", "nothing"), (-1.0, 5.0));
    }

    #[test]
    fn surface_traces_hit_the_line_or_the_sphere() {
        // A box from x -100..100, y -50..0.
        let b = |x, oy, sphere| surface_blocked(x, oy, sphere, -100.0, 100.0, 0.0, -50.0, C::SURFACE_LINE_LENGTH);
        assert!(b(0.0, 100.0, false));
        assert!(!b(0.0, C::SURFACE_LINE_LENGTH + 0.5, false));
        assert!(!b(101.0, 10.0, false));
        assert!(!b(0.0, -60.0, false));
        assert!(b(100.0 + C::SURFACE_SPHERE_RADIUS, 0.0, true));
        assert!(!b(100.0 + C::SURFACE_SPHERE_RADIUS + 1.0, 0.0, true));
        // The sphere runs from the origin to 5 above it.
        assert!(b(0.0, -50.0 - 5.0 - C::SURFACE_SPHERE_RADIUS, true));
    }

    #[test]
    fn aim_helpers() {
        assert_eq!(stick_sign_down(0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(stick_sign_down(0.5), -1.0);
        assert_eq!(stick_sign(-0.2), -1.0);
        let n = near(170.0, -170.0);
        assert_eq!((n.mult, n.pos, n.diff), (1.0, true, -20.0));
        assert_eq!(index(2.0), Some(2));
        assert_eq!(index(-0.0), Some(0));
        assert_eq!(index(0.5), None);
        assert_eq!(index(-1.0), None);
    }
}
