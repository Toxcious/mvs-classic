//! Words for the host and guest views of custom room settings.
pub const TABS: [&str; 6] = ["Overview", "Match", "Fighters", "Mutators", "Chaos Wheel", "Mods"];
pub const ACCESS: &str = "Room access";
pub const MOVEMENT: &str = "Movement";
pub const COMBAT: &str = "Combat";
pub const GAME: &str = "Game rules";
pub const WHEEL: &str = "Wheel rules";
pub fn all_players(count: usize) -> String {
    if count == 1 { "1 player".into() } else { format!("All {count} players") }
}
pub const SKIPPED: &str = "Skipped";
pub const CHECKING: &str = "Checking";
pub const VIEW: &str = "VIEW ONLY";
pub const BACK: &str = "BACK TO LOBBY";
pub const RESET: &str = "RESET TAB";
pub const DONE: &str = "DONE";
pub const UPDATED: &str = "The host updated the settings.";
pub const LABELS: [&str; 5] = ["MODE", "RINGOUTS", "TIME", "HAZARDS", "STAGES"];
pub const EVERYONE: &str = "Everyone";
pub fn team(n: u8) -> String {
    format!("Team {n}")
}
pub fn player(n: u8) -> String {
    format!("Player {n}")
}
pub fn reset_scope(name: &str) -> String {
    format!("RESET {}", name.to_uppercase())
}
pub fn scoped(scope: &str, label: &str) -> String {
    format!("{scope} / {label}")
}

pub const RESPAWNS: &str = "Respawns";
pub const DELAY: &str = "Delay";
pub const PROTECTION: &str = "Protection";
pub const RANDOM_FIGHTER: &str = "Random fighter";
pub const SUDDEN_DEATH: &str = "Sudden death";
pub const ARENA: &str = "Arena";
pub const BLAST_ZONE: &str = "Blast zone size";
pub const SHRINKING_ARENA: &str = "Shrinking arena";
pub const RANDOM_GRAVITY: &str = "Random gravity";
pub const EXPLOSIVE_RINGOUTS: &str = "Explosive ringouts";
pub const HIGHLIGHTS: &str = "Highlights";
pub const GRAVITY: &str = "Gravity";
pub const SIZE: &str = "Fighter size";
pub const JUMP: &str = "Jump height";
pub const SPEED: &str = "Movement speed";
pub const AIR_JUMPS: &str = "Air jumps";
pub const AIR_SPECIALS: &str = "Air specials";
pub const FAST_FALL: &str = "Fast fall speed";
pub const WALL_FATIGUE: &str = "Wall fatigue";
pub const KNOCKBACK: &str = "Knockback";
pub const DAMAGE: &str = "Damage dealt";
pub const PROJECTILE_SPEED: &str = "Projectile speed";
pub const STARTING_DAMAGE: &str = "Starting damage";
pub const ATTACK_SPEED: &str = "Attack speed";
pub const WEIGHT: &str = "Fighter weight";
pub const HITSTUN: &str = "Hitstun";
pub const HITSTOP: &str = "Hitstop";
pub const ATTACK_DECAY: &str = "Attack decay";
pub const COOLDOWN_SPEED: &str = "Cooldown speed";
pub const UNLIMITED_AMMO: &str = "Unlimited ammo";
pub const HEAL_ON_KO: &str = "Healing per KO";
pub const REGENERATION: &str = "Regeneration";
pub const GROW_ON_KO: &str = "Grow on KO";
pub const UNLIMITED_DODGES: &str = "Unlimited dodges";
pub const RECHARGE_SPEED: &str = "Dodge recharge";
pub const BASE_RECHARGE: &str = "Base recharge";
pub const DEFAULT: &str = "Default";
pub const INSTANT: &str = "Instant";
pub const UNLIMITED: &str = "Unlimited";
pub const NORMAL: &str = "Normal";
pub const SLOW: &str = "Slow";
pub const FAST: &str = "Fast";
pub const STRONG: &str = "Strong";
pub fn seconds(n: u8) -> String {
    format!("{n} s")
}
pub const NO_CHANGES: &str = "Standard rules";
pub fn count(n: usize) -> String {
    match n {
        0 => NO_CHANGES.into(),
        1 => "1 changed setting".into(),
        _ => format!("{n} changed settings"),
    }
}
pub fn percent(n: u16) -> String {
    format!("{n}%")
}
pub const RULES: &str = "Custom rules";
