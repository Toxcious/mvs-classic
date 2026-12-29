//! Offline Lab commands. No lobby or match protocol imports these.
use crate::Real;
use serde::{Deserialize, Serialize};

/// Every fighter and team must be addressable by a command, including after saving a setup.
/// The Lab's original players share this range with extra bots. Summons have no target slot.
pub const MAX_TARGETS: usize = 128;
/// Bound the work of one placement or auto-spawn separately from the live roster.
pub const BATCH_LIMIT: usize = 64;

pub(super) fn valid_team(team: i32) -> bool {
    usize::try_from(team).is_ok_and(|i| i < MAX_TARGETS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Target {
    Me,
    One(usize),
    Bots,
    Allies,
    Enemies,
    Team(i32),
    All,
}

// One table for the editable values, their defaults, and the portable save format.
macro_rules! options {
    ($($tag:ident => $field:ident: $ty:ty = $default:expr,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct Settings { $(pub $field: $ty,)+ }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($field: $default,)+ }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub enum Setting { $($tag($ty),)+ }

        impl Setting {
            pub(super) fn write(self, s: &mut Settings) {
                match self {
                    Self::EmptyDodge(true) => s.infinite_dodge = false,
                    Self::InfiniteDodge(true) => s.empty_dodge = false,
                    _ => {}
                }
                match self { $(Self::$tag(v) => s.$field = v,)+ }
            }
        }

        pub(super) fn differences(s: Settings,base:Settings) -> Vec<Setting> {
            let mut out = Vec::new();
            $(if s.$field != base.$field { out.push(Setting::$tag(s.$field)); })+
            out
        }
    };
}

options! {
    Size => size: Real = 1.0,
    Speed => speed: Real = 1.0,
    Jump => jump: Real = 1.0,
    Gravity => gravity: Real = 1.0,
    Weight => weight: Real = 1.0,
    Damage => damage: Real = 1.0,
    DamageTaken => damage_taken: Real = 1.0,
    Knockback => knockback: Real = 1.0,
    KnockbackTaken => knockback_taken: Real = 1.0,
    Hitstun => hitstun: Real = 1.0,
    AttackSpeed => attack_speed: Real = 1.0,
    Cooldown => cooldown: Real = 1.0,
    Shots => shots: usize = 1,
    Spread => spread: Real = 0.0,
    Cancel => cancel: bool = false,
    NoRecovery => no_recovery: bool = false,
    GroundInAir => ground_in_air: bool = false,
    AirOnGround => air_on_ground: bool = false,
    InfiniteAmmo => infinite_ammo: bool = false,
    FullCharge => full_charge: bool = false,
    NoDecay => no_decay: bool = false,
    InfiniteAir => infinite_air: bool = false,
    InfiniteDodge => infinite_dodge: bool = false,
    EmptyDodge => empty_dodge: bool = false,
    Invulnerable => invulnerable: bool = false,
    Armor => armor: bool = false,
    Frozen => frozen: bool = false,
    Hold => hold: bool = false,
    LockDamage => lock_damage: bool = false,
    UnlimitedObjects => unlimited_objects: bool = false,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Boundary {
    Normal,
    Disabled,
    Wrap,
    Bounce,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub gravity: Real,
    pub boundary: Boundary,
    pub shot_speed: Real,
    pub freeze_shots: bool,
    pub bounce_shots: bool,
    pub friendly_fire: bool,
    pub hazards: bool,
}
impl Default for Environment {
    fn default() -> Self {
        Self {
            gravity: 1.0,
            boundary: Boundary::Normal,
            shot_speed: 1.0,
            freeze_shots: false,
            bounce_shots: false,
            friendly_fire: false,
            hazards: true,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Facing {
    Toward,
    Away,
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Formation {
    Line,
    Arc,
    Stack,
    Scatter,
    Above,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Side {
    Ally,
    Enemy,
    FreeForAll,
    Team(i32),
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Behavior {
    Fight,
    Recover,
    Idle,
    AttackPlayer,
    Copy,
    Expert,
    Recorded,
    Jump,
    Dodge,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SpawnKind {
    Bot(String),
    Item(String),
    Projectile(String),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spawn {
    pub kind: SpawnKind,
    pub count: usize,
    pub side: Side,
    pub formation: Formation,
    pub behavior: Behavior,
    pub position: Option<[Real; 2]>,
    pub spacing: Real,
    pub damage: Real,
    pub size: Real,
    pub endless: bool,
    pub replacements: usize,
    pub facing: Facing,
    pub owner: Target,
}
impl Default for Spawn {
    fn default() -> Self {
        Self {
            kind: SpawnKind::Bot(String::new()),
            count: 1,
            side: Side::Enemy,
            formation: Formation::Line,
            behavior: Behavior::Fight,
            position: None,
            spacing: 150.0,
            damage: 0.0,
            size: 1.0,
            endless: false,
            replacements: 0,
            facing: Facing::Toward,
            owner: Target::Me,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub key: String,
    pub stacks: usize,
    pub ticks: u32,
    pub permanent: bool,
    pub remove: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perk {
    pub key: String,
    pub copies: usize,
    pub remove: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Command {
    Set(Target, Setting),
    Restore(Target),
    World(Environment),
    Defense(super::defense::Defense),
    Wheel(super::mutators::WheelOptions),
    Build(#[serde(deserialize_with = "super::build::deserialize")] Vec<super::build::Block>),
    Spawn(Spawn),
    Stream(Spawn, u32, usize),
    Remove(Target),
    Clear { bots: bool, items: bool, shots: bool },
    Launch { target: Target, position: Option<[Real; 2]>, velocity: Option<[Real; 2]> },
    Refill { target: Target, slot: Option<usize>, empty: bool },
    Ability { target: Target, slot: usize, scale: Real, seconds: Option<Real>, lock: bool },
    Power(Target, usize, bool),
    Effect(Target, Effect),
    Perk(Target, Perk),
    Mutator(String, bool),
    Spin(String),
    UnderdogDraw(Target, String),
    WheelDamage { target: Target, sudden_death: bool, loan: Option<[Real; 2]> },
    Behavior(Target, Behavior),
    Damage(Target, Real),
    Turn(Target),
    ToSpawn(Target),
    Reset,
}
