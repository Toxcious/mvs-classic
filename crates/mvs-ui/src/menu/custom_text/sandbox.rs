//! Offline Lab Tools labels, values and prompts.
use mvs_sim::sandbox::{Spawn, SpawnKind, Target};
pub mod build;
pub const BUILD: &str = "Build";
pub const CLEAR_BUILD: &str = "Clear build";
pub const SNAP: &str = "Snap to grid and edges";
pub const REDO_BUILD: &str = "Redo";
pub fn object_count(n: usize) -> String {
    format!("Objects on stage   {n}")
}
pub mod display;
pub mod drill;
pub mod feedback;
pub mod files;
pub mod paint;
pub mod powers;
pub mod sections;

pub use super::LAB_TOOLS_LABEL as LAB_TOOLS;
pub const NO_POINT: &str = "Choose a point on the stage.";
pub const NO_FIGHTER: &str = "Choose a fighter on the stage.";
pub const RESET_DONE: &str = "Reset Lab Tools to the default settings.";
pub const RECOVERED: &str = "Lab Tools reset after an error.";
pub const TARGET_GONE: &str = "The selected bot left. You are now the target.";
pub const ROSTER_FULL: &str = "The Lab is full. Extra bots made room for new players.";
pub const ROSTER_PARTIAL: &str = "Some settings could not carry over.";
pub const ROOM_SKIPPED: &str = "The build no longer fits. Objects were skipped.";
pub const ROSTER_FAILED: &str = "Could not restore the extra bots.";
pub const SETUP_FAILED: &str = "Reopen Lab Tools to retry loading.";
pub const DISCARD: &str = "Leave without saving";
pub const UNSAVED: &str = "Save a preset with recordings to keep these tracks.";
pub const RECORDINGS: &str = "Recordings";
pub const SAVE_PRESET: &str = "Save preset";
pub const BACK: &str = "Back";
pub const RESET: &str = "Reset Lab Tools";
pub const PICK: &str = "Pick on stage";
pub const TARGET: &str = "Target";
pub const SECONDS: &str = " sec";
pub const FRAMES: &str = "frames";
pub fn delay(ticks: u32) -> String {
    match ticks {
        0 => "None".into(),
        1 => "1 frame".into(),
        n => format!("{n} frames"),
    }
}
pub const NONE: &str = "None";
pub const ALL: &str = "All";
pub const REMOVE: &str = "Remove";
pub const APPLY: &str = "Apply";
pub const CLEAR_ALL: &str = "Clear all";
pub const TYPE_NAME: &str = "Type a name and press Enter to keep it.";
pub fn type_number(lo: f32, hi: f32) -> String {
    format!("Choose a value from {lo} to {hi}. Press Enter to apply or Esc to cancel.")
}
pub fn range(lo: f32, hi: f32) -> String {
    format!("Enter a value between {lo} and {hi}.")
}
pub fn individual(name: &str, index: usize) -> String {
    format!("P{} ({name})", index + 1)
}
pub fn guest_tag(index: usize) -> String {
    format!("P{}  /  Guest", index + 1)
}
pub fn fighter_tag(index: usize, me: bool, extra: bool) -> String {
    let role = match (me, extra) {
        (true, false) => "You",
        (true, true) => "You (extra bot)",
        (false, true) => "Extra bot",
        (false, false) if index == 0 => "Host",
        (false, false) => "Lab bot",
    };
    format!("P{}  /  {role}", index + 1)
}

pub fn group_count(n: usize) -> String {
    format!("{n} fighter{} selected", if n == 1 { "" } else { "s" })
}
pub fn group(t: Target) -> String {
    match t {
        Target::Me => "Yourself".into(),
        Target::One(i) => format!("P{}", i + 1),
        Target::Bots => "All bots".into(),
        Target::Allies => "Allies".into(),
        Target::Enemies => "Enemies".into(),
        Target::Team(i) => format!("Team {}", i.saturating_add(1)),
        Target::All => "Everyone".into(),
    }
}

pub const SPAWN_TABS: [&str; 3] = ["Bots", "Items", "Projectiles"];
pub const SPAWN: &str = "Spawn";
pub const BOTS: &str = "Bots";
pub const COPY: &str = "Copy target";
pub const RANDOM: &str = "Random";
pub const ITEM: &str = "Item";
pub const PROJECTILE: &str = "Projectile";
pub const ITEMS: [&str; 18] = [
    "Random",
    "Dynamite",
    "Bounce pad",
    "Proximity mine",
    "Snowball",
    "Super snowball",
    "Rock",
    "Pie",
    "Drumstick",
    "Small heal",
    "Medium heal",
    "Large heal",
    "Armor token",
    "Mystery",
    "Safe",
    "Meeseeks",
    "Helper",
    "Car wheel",
];
pub const PROJECTILES: [&str; 12] = [
    "Random",
    "Rocket",
    "Up rocket",
    "Safe",
    "Fireball",
    "Pie",
    "Sandwich",
    "Rage sandwich",
    "Grenade",
    "Splitter",
    "Arrow",
    "Blaster",
];
pub const PLACEMENT: &str = "Placement";
pub const COUNT: &str = "Count";
pub const TEAM: &str = "Team";
pub const OWNER: &str = "Owner";
pub const SIDES: [&str; 7] = ["Enemies", "Allies", "Free for all", "Team 1", "Team 2", "Team 3", "Team 4"];
pub const SIDE_TAG: [&str; 7] = ["Enemy", "Ally", "Free for all", "Team 1", "Team 2", "Team 3", "Team 4"];
pub const BEHAVIOR: &str = "Behavior";
pub const BEHAVIORS: [&str; 9] =
    ["Fight", "Recover", "Idle", "Attack you", "Copy you", "Expert", "Recorded", "Jump", "Dodge"];
pub const ENDLESS: &str = "Endless respawns";
pub const CLEAR_KIND: [&str; 3] = ["Clear extra bots", "Clear items", "Clear projectiles"];
pub const CLEAR_EXTRAS: &str = "Clear all extras";
pub const SETUP: &str = "Setup";
pub const HAZARDS: &str = "Stage hazards";
pub const FACING: &str = "Facing";
pub const DIRECTIONS: [&str; 4] = ["Toward you", "Away from you", "Left", "Right"];
pub const REPLACEMENTS: &str = "Respawns per bot";
pub const MODE: &str = "Spawn mode";
pub const SPAWN_MODES: [&str; 2] = ["Manual", "Auto-spawn"];
pub const AUTO_HELP: &str = "Pick a spot to spawn one at a time while the fight runs.";
pub const PERIOD: &str = "Interval";
pub const QUOTA: &str = "Stop after (0 for unlimited)";
pub const START_AUTO: &str = "Start";
pub const AUTO_POINT: &str = "Set spawn point";
pub const CHANGE_POINT: &str = "Replace auto-spawn";
pub const STOP_AUTO: &str = "Stop auto-spawn";
pub const ADD: &str = "Add";
pub const NO_SLOTS: &str = "You reached the spawn limit.";
pub const RESET_BOTS: &str = "Reset Lab Tools to add more bots.";
pub const EXPERT_FULL: &str = "You can add only one Expert bot at a time.";
pub fn stream(spawn: &Spawn, fighter: Option<&str>, period: u32, quota: usize) -> [String; 4] {
    let count = if quota == 0 { spawn.count } else { spawn.count.min(quota) };
    let subject = match &spawn.kind {
        kind if count > 1 => feedback::batch(kind, count),
        SpawnKind::Bot(key) if key == "copy" => "A copy of the target".into(),
        SpawnKind::Bot(key) if key == "random" => "A random bot".into(),
        SpawnKind::Bot(_) => fighter.unwrap_or("A bot").into(),
        SpawnKind::Item(name) if name == RANDOM => "A random item".into(),
        SpawnKind::Projectile(name) if name == RANDOM => "A random projectile".into(),
        SpawnKind::Item(name) if name == "Dynamite" => "A stick of dynamite".into(),
        SpawnKind::Item(name) if name == "Mystery" => "A mystery item".into(),
        SpawnKind::Item(name) if name == "Meeseeks" => "A Meeseeks".into(),
        SpawnKind::Item(name) | SpawnKind::Projectile(name) => {
            let article = if name.starts_with(['A', 'U']) { "An" } else { "A" };
            format!("{article} {}", name.to_lowercase())
        }
    };
    let verb = if count > 1 { "spawn" } else { "spawns" };
    let interval = if period == 60 { "second".into() } else { feedback::duration(period) };
    let end = match quota {
        0 => " until you stop it.".into(),
        1 => ". One more to go.".into(),
        _ => format!(". {quota} more to go."),
    };
    [subject, format!(" {verb} every "), interval, end]
}
pub fn placement_partial(kind: &SpawnKind, done: usize, total: usize, why: &str) -> String {
    format!("Placed {done} of {}. {why}", feedback::batch(kind, total))
}
pub fn placed(kind: &SpawnKind, done: usize, large_crowd: bool) -> String {
    let warning = if large_crowd { " Large crowds can slow the game." } else { "" };
    format!("Placed {}.{warning}", feedback::batch(kind, done))
}
pub const REACTIONS: &str = "Bot reactions";
pub const RANDOM_DI: &str = "Random directional influence";
pub const DODGE_AFTER: &str = "Dodge delay (0 for off)";
pub const COUNTER: &str = "Attack after hitstun";
pub const RESPONSES: [&str; 7] = ["Off", "Neutral", "Side", "Up", "Down", "Neutral special", "Random"];
pub fn reaction_target(name: &str) -> String {
    format!("These reactions apply to {name}.")
}

pub const START_DAMAGE: &str = "Starting damage";

pub const PLACE: [&str; 3] = ["Place bots", "Place items", "Place projectiles"];

pub const FIGHTER_TABS: [&str; 3] = ["Stats", "Moves", "Powers"];
pub const SIZE: &str = "Size";
pub const SPEED: &str = "Speed";
pub const JUMP: &str = "Jump height";
pub const GRAVITY: &str = "Gravity";
pub const DEALT: &str = "Damage dealt";
pub const KNOCKBACK: &str = "Knockback";
pub const RESTORE: &str = "Restore fighter";
pub const POSSESS: &str = "Take control";
pub const WEIGHT: &str = "Weight";
pub const TAKEN: &str = "Damage taken";
pub const LAUNCHED: &str = "Knockback taken";
pub const HITSTUN: &str = "Hitstun";
pub const DAMAGE: &str = "Current damage";
pub const INVULNERABLE: &str = "Invulnerable";
pub const ARMOR: &str = "Armor";
pub const HOLD: &str = "Hold in place";
pub const FROZEN: &str = "Freeze fighter";
pub const ATTACKS: &str = "Attacks";
pub const CANCEL: &str = "Cancel into any attack";
pub const RECOVERY: &str = "Skip recovery";
pub const GROUND_IN_AIR: &str = "Ground attacks in air";
pub const AIR_ON_GROUND: &str = "Air attacks on ground";
pub const ATTACK_SPEED: &str = "Attack speed";
pub const SHOTS: &str = "Projectiles per attack";
pub const SPREAD: &str = "Spread";
pub const OBJECTS: &str = "Allow extra copies";
pub const CHARGE: &str = "Always fully charged";
pub const DECAY: &str = "No same-attack penalty";
pub const AIR: &str = "Unlimited air moves";
pub const DODGE: &str = "Unlimited dodges";
pub const EMPTY_DODGE: &str = "Empty dodge meter";
pub const ABILITIES: &str = "Abilities";
pub const ABILITY: &str = "Ability";
pub const COOLDOWN: &str = "Cooldown";
pub const AMMO: &str = "Infinite ammo";
pub const REFILL: &str = "Refill now";
pub const EMPTY: &str = "Empty";
pub const LOCK: &str = "Lock timer and ammo";
pub const REMAINING: &str = "Time left";
pub const SET_TIMER: &str = "Set timer";
pub const NO_POWERS: &str = "This fighter has no extra powers.";
pub const PICK_FOR_POWERS: &str = "Pick one fighter to change their powers.";

pub const EFFECT_TABS: [&str; 2] = ["Status", "Perks"];
pub const STACKS: &str = "Stacks per effect";
pub const DURATION: &str = "Duration";
pub const DURATIONS: [&str; 7] = ["Permanent", "Fixed timer", "1 sec", "5 sec", "10 sec", "30 sec", "Custom"];
pub const COPIES: &str = "Copies";
pub const EVERY_PERK: &str = "All compatible";
pub const NO_PERKS: &str = "No perks are available for this target.";
pub const CLEAR_STATUSES: &str = "Clear statuses";
pub const CLEAR_PERKS: &str = "Clear perks";
pub const SECONDS_LABEL: &str = "Time";
pub fn status(key: &str) -> (String, String) {
    let (label, icon) = match key {
        "weakened" => ("Weakened", "UI_Debuff_Weak"),
        "ice" => ("Ice", "UI_Debuff_Chill"),
        "ignite" => ("Ignite", "UI_Debuff_Ignite"),
        "shocked" => ("Shocked", "UI_Buff_DodgeBurst"),
        "armor" => ("Armor", "UI_Buff_Armor"),
        "grey" => ("Grey health", "UI_Buff_Block"),
        "shield" => ("Projectile shield", "UI_Buff_ProjectileArmor"),
        "stun" => ("Stun", "UI_Debuff_Stun"),
        "silence" => ("Silence", "UI_Debuff_Silenced"),
        "invisible" => ("Invisibility", "ui_icons_fighters"),
        "tasty" => ("Tasty", "UI_Debuff_Smell"),
        "speed" => ("Speed boost", "UI_Buff_DodgeBurst"),
        "thorns" => ("Thorns", "UI_Buff_Thorn"),
        "sharpened" => ("Sharpened", "ui_icons_perks"),
        "fireproof" => ("Fireproof", "UI_Debuff_Ignite"),
        "iceproof" => ("Iceproof", "UI_Debuff_Chill"),
        "heal" => ("Healing", "ui_icons_perks"),
        "confetti" => ("Confetti", "UI_Debuff_Confetti"),
        "invulnerable" => ("Invulnerable", "UI_Buff_Armor"),
        _ => (key, "ui_icons_perks"),
    };
    (label.into(), icon.into())
}
pub fn perk(key: &str) -> (String, String) {
    // Some experimental perks have no display name in the menu bundle.
    let id = key.trim_start_matches("PerkData_").trim_start_matches("Perk_");
    let mut name = String::new();
    let mut lower = false;
    for c in id.chars() {
        if lower && c.is_uppercase() {
            name.push(' ');
        }
        name.push(if matches!(c, '_' | '-') { ' ' } else { c });
        lower = c.is_lowercase();
    }
    // Put the strength first so adjacent variants stay distinct even on a narrow tile.
    let name = name.trim().trim_start_matches("General ");
    for strength in ["Small", "Medium", "Large"] {
        if let Some(base) = name.strip_suffix(strength) {
            return (format!("{strength} {}", base.trim()), key.into());
        }
    }
    (name.into(), key.into())
}

pub const WORLD_TABS: [&str; 4] = ["Physics", "Time", "Tools", "Display"];
pub const STAGE: &str = "Stage";
pub const BLAST: &str = "Blast zones";
pub const BOUNDARIES: [&str; 4] = ["Normal", "Wrap around", "Bounce", "Disabled"];
pub const FRIENDLY: &str = "Friendly fire";
pub const PROJECTILES_SECTION: &str = "Projectiles";
pub const PROJECTILE_SPEED: &str = "Projectile speed";
pub const FREEZE_SHOTS: &str = "Freeze projectiles";
pub const BOUNCE_SHOTS: &str = "Endless bounces";
pub const CLOCK: &str = "Clock";
pub const GAME_SPEED: &str = "Game speed";
pub const FREEZE: &str = "Freeze match";
pub const FREEZE_TARGET: &str = "Freeze target";
pub const STEP: &str = "Step";
pub const FREE_CAMERA: &str = "Free camera";
pub const FOLLOW: &str = "Follow target";
pub const AUTO_CAMERA: &str = "Auto camera";
pub const MUTATOR: &str = "Mutator";
pub const PIN: &str = "Keep active";
pub const STOP_WHEEL: &str = "Stop wheel";
pub const SPIN: &str = "Spin wheel";

pub const TRAINING_TABS: [&str; 3] = ["Checkpoints", "Record", "Bots"];
pub const CHECKPOINTS: &str = "Checkpoints";
pub const SLOT: &str = "Slot";
pub const ON_KO: &str = "Load after ring-out";
pub const SAVE: &str = "Save";
pub const LOAD: &str = "Load";
pub const RECORDING: &str = "Input recording";
pub const TRACK: &str = "Track";
pub const LOOP: &str = "Loop playback";
pub const MIRROR: &str = "Mirror inputs";
pub const STOP: &str = "Stop";
pub const RECORD: &str = "Record";
pub const PLAY: &str = "Play";
pub const PARTNER: &str = "Play as teammate";
pub const RANDOM_TRACK: &str = "Random track";
pub const ROTATE_TRACK: &str = "Rotate tracks";
pub const ON_INPUT: &str = "Wait for my input to play";
pub const DELAY: &str = "Playback delay (60 frames = 1 sec)";
pub const CLEAR_TRACK: &str = "Clear track";
pub const SYNC: &str = "Play selected track";
pub fn emergency(key: &str, pad: bool, sony: bool) -> String {
    if pad {
        let view = paint::button_name("XB-Icon-VIEW", sony);
        let menu = paint::button_name("XB-Icon-MENU", sony);
        format!("Hold {view} + {menu} to reset Lab Tools.")
    } else if key.is_empty() {
        "Use Reset Lab Tools to start over.".into()
    } else {
        format!("Hold {key} to reset Lab Tools.")
    }
}
pub fn slot(i: usize, filled: bool) -> String {
    format!("{} ({})", i + 1, if filled { "saved" } else { "empty" })
}
