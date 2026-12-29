//! The words of the port's own HUD features, which the beta has no line for.

pub mod playback;

/// The countdown card's win condition line under the experimental stock rule. style: the TeamStyle (0 1v1, 1 2v2,
/// 2 Free For All).
pub fn stock_win_condition(style: usize, stocks: i32) -> String {
    let lives = format!("{stocks} {}", if stocks == 1 { "stock" } else { "stocks" });
    if style == 1 {
        format!("Every player has {lives}, last team standing wins")
    } else {
        format!("Every player has {lives}, last one standing wins")
    }
}

/// (More teams) The countdown card's win condition line under the team pools: each team's shared lives.
pub fn pool_win_condition(lives: i32) -> String {
    format!("Each team has {lives} {}, last team standing wins", if lives == 1 { "life" } else { "lives" })
}

pub fn rule_target(name: &str, target: i32) -> String {
    format!("{name} · First to {target} {}", if target == 1 { "point" } else { "points" })
}

pub fn rule_stopped(name: &str) -> String {
    format!("{name} stopped after a script error")
}

pub fn stage_script_stopped(stage: Option<&str>) -> String {
    let warning = "Stage script stopped. Stage hazards are off.";
    stage.map_or_else(|| warning.to_string(), |name| format!("{name} · {warning}"))
}

/// (More teams) The word between two teams' counts on the countdown card, where its VS_Text has none.
pub const VS: &str = "VS";

/// (More teams) One side of the countdown card in a match of more than two teams: its teams' player counts joined by
/// the card's VS word ("2 VS 2").
pub fn vs_numbers(sizes: &[usize], vs: &str) -> String {
    sizes.iter().map(ToString::to_string).collect::<Vec<_>>().join(&format!(" {vs} "))
}

/// (Big matches) The countdown card's VS number of a side of more than two, which the build's TeamStyle numbers ("1",
/// "2") do not hold: its player count.
pub fn vs_number(players: usize) -> String {
    players.to_string()
}

/// (Waves) The run's counter over the scoreboard: the ring-outs so far, out of the run's target in 100 Ring-Outs.
pub fn waves_counter(ring_outs: u32, target: Option<u32>) -> String {
    match target {
        Some(t) => format!("RING-OUTS {ring_outs} / {t}"),
        None => format!("RING-OUTS {ring_outs}"),
    }
}

/// (Waves) The run's clock in the scoreboard's clock: "m:ss", with hundredths ("m:ss.cc") when the run is against
/// the clock (100 Ring-Outs).
pub fn waves_clock(seconds: f64, hundredths: bool) -> String {
    // (whole hundredths, so the shown parts never round up past each other)
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a clamped, floored count")]
    let cs = (seconds.max(0.0) * 100.0).floor().min(f64::from(u32::MAX)) as u64;
    let (m, s) = (cs / 6000, cs / 100 % 60);
    if hundredths { format!("{m}:{s:02}.{:02}", cs % 100) } else { format!("{m}:{s:02}") }
}

/// (Chaos Wheel) The rule's name in the first window
/// and the countdown card's line under the win condition.
pub const WHEEL_RULE: &str = "CHAOS WHEEL";
/// (Chaos Wheel) The card's label in the plain first window.
pub const WHEEL_FIRST: &str = "GET READY";
/// (Chaos Wheel) The card's label once the next mutator is drawn.
pub const WHEEL_NEXT: &str = "NEXT";
/// (Chaos Wheel) The badge under the wheel when a rule is on, or has already happened.
pub const WHEEL_LIVE: &str = "LIVE";
pub const WHEEL_ONCE: &str = "INSTANT";

/// The line below a landed name. Describe the effect in plain words and leave the numbers to the HUD.
pub fn wheel_hint(key: &str) -> &'static str {
    match key {
        "Mutator_Giant" => "You grow and take less knockback",
        "Mutator_Miniature" => "You shrink and take more knockback",
        "Mutator_BigHeadAbilityBoost" => "Abilities recharge faster",
        "Mutator_LowGravity" => "You jump higher and fall slower",
        "Mutator_Boost_UnlimitedJumps" => "Air jumps never run out",
        "Mutator_Boost_CooldownReductionLarge" => "Abilities recharge almost instantly",
        "Mutator_Boost_AttacksBreakArmor" => "Hits break armor and boost knockback",
        "Mutator_Boost_WeakenOnHit" => "Hits deal double damage",
        "Mutator_Boost_ChargeFreeze" => "Hits charged past halfway freeze foes",
        "Mutator_Boost_IceGauntlets" => "Repeated hits freeze foes",
        "Mutator_Boost_AdditionalAirSpecial" => "Air specials never run out",
        "Mutator_GreyHealth" => "Grey health refills if you avoid hits",
        "Mutator_RandomItemSpawns" => "Items fall from the sky",
        "Mutator_GrowWithDamage" => "Your hits make you bigger and stronger",
        "Mutator_InstantKill" => "Even light hits can ring you out",
        "Mutator_ShrinkBlastBoxLastPoint" => "The ring-out lines close in",
        "Chaos_MoonJump" => "You jump twice as high",
        "Chaos_Featherweight" => "Hits send you flying farther",
        "Chaos_Heavyweight" => "You take less knockback",
        "Chaos_Vampire" => "Dealing damage heals you",
        "Chaos_DodgeFrenzy" => "Dodges are free and unlimited",
        "Chaos_BombRain" => "Dynamite and mines rain down",
        "Chaos_ProjectileParty" => "Throwables fall from the sky",
        "Chaos_LavaFloor" => "Lava burns and launches you",
        "Chaos_Ghosts" => "Attacking or taking a hit reveals you",
        "Chaos_IceRink" => "The ground turns slippery",
        "Chaos_Wind" => "Gusts push harder in midair",
        "Chaos_Magnet" => "Pulls you in and knocks you back",
        "Chaos_Flood" | "Chaos_StormFlood" => "Jump to swim, hold down to dive",
        "Chaos_DamageSwap" => "Highest and lowest damage swap",
        "Chaos_Shuffle" => "Everyone swaps positions",
        "Chaos_FreshStart" => "Everyone heals half their damage",
        "Chaos_Underdog" => "Fewest KOs? You grow and hit harder",
        "Chaos_HotPotato" => "Your hits pass the bomb to foes",
        "Chaos_BodySwap" => "Fighters swap but scores stay put",
        "Chaos_Blackout" => "Spotlights follow each fighter",
        "Chaos_Revenge" => "Quick payback heals and hits harder",
        "Chaos_Overload" => "Your hits charge a shockwave",
        "Chaos_ComboBreaker" => "Taking heavy damage triggers a blast",
        "Chaos_Pickpocket" => "Dodging an attack steals health",
        "Chaos_SeventhHeaven" => "The last dot powers up the hit",
        "Chaos_Showoff" => "Safe taunts heal and boost knockback",
        "Chaos_PressureCooker" => "Your hits reset the launch timer",
        "Chaos_HighRoller" => "High rolls heal, low rolls hurt",
        "Chaos_BuyNowPayLater" => "Hits pay down debt before it doubles",
        "Chaos_TrickShot" => "Ground + air + special = heal and blast",
        _ => "",
    }
}

/// The first window, or the rest between two spins of a single-entry pool.
pub fn wheel_wait(seconds: u32) -> String {
    format!("Next spin in {seconds}s")
}

/// Live feedback on the scoreboard portraits.
pub const PORTRAIT_BLAST: &str = "BLAST";
pub const PORTRAIT_GUARD: &str = "GUARD";
pub const PORTRAIT_STEAL: &str = "STEAL";
pub const PORTRAIT_HOT: &str = "HOT!";
pub const PORTRAIT_FULL: &str = "FULL";
pub const PORTRAIT_BUFFED: &str = "BUFFED";
pub const PORTRAIT_READY: &str = "READY";
pub const PORTRAIT_PAID: &str = "PAID";
pub const PORTRAIT_DUE: &str = "DUE";
pub const PORTRAIT_OWED: &str = "OWED";
pub const PORTRAIT_HEAL: &str = "HEAL";
pub const PORTRAIT_HURT: &str = "HURT";
pub const PORTRAIT_BOOM: &str = "BOOM!";
pub const PORTRAIT_GROUND: &str = "GROUND";
pub const PORTRAIT_AIR: &str = "AIR";
pub const PORTRAIT_SPECIAL: &str = "SPECIAL";

pub fn portrait_target(names: &super::PlayerNumbers, slot: usize) -> String {
    format!("HIT {}", names.local_play_username(slot).short)
}

/// (Chaos Wheel) Hot Potato's pop text over the bomb's holder.
pub const HOT_POTATO: &str = "HOT POTATO!";
/// (Parry) The pop text over a parrier, in DODGED's place.
pub const PARRIED: &str = "PARRIED!";

/// (online) The plate over the scoreboard portrait of a player whose link dropped (the referee's away).
pub const AWAY: &str = "Away";

/// (online) This player's own link dropped: the seconds left before the match ends without them; 0 (the time is up
/// and the match not ended yet) the line with no count.
pub fn reconnecting(seconds: u32) -> String {
    if seconds == 0 { "Reconnecting...".to_owned() } else { format!("Reconnecting... {seconds}") }
}

/// (online) A spectator that joined the match under way, stepping it up to the players: how far, in percent.
pub fn catching_up(percent: u32) -> String {
    format!("Catching up... {percent}%")
}

/// (online) The ping line top right, beside the frame rate's: ms to the match's referee or the session's host core
/// and back.
pub fn ping_line(ms: u32) -> String {
    format!("{ms} ms")
}

/// (replays) A spot of a replay, "m:ss" (its seconds from the start).
pub fn replay_clock(seconds: f64) -> String {
    waves_clock(seconds, false)
}

/// (replays) The playback's speed beside the clock: "0.25x", "1x", "4x".
pub fn replay_speed(speed: f64) -> String {
    format!("{speed}x")
}

/// (KO cam) The corner tag while the match's last KO plays again.
pub const KO_CAM: &str = "KO CAM";

/// (KO cam) The hint to skip the re-run; `button` is the name of the device's button, none for the plain line.
pub fn ko_cam_skip(button: Option<&str>) -> String {
    match button {
        Some(b) => format!("Press {b} to skip"),
        None => "Press any button to skip".to_owned(),
    }
}

/// (KO cam, play of the match) The chip beside the tag while the re-run plays slowed.
pub const SLOW_MOTION: &str = "SLOW MOTION";

/// (Play of the match) The card's label.
pub const PLAY_OF_THE_MATCH: &str = "PLAY OF THE MATCH";

/// (Play of the match) The card's line under the name: the damage of the play's hits.
pub fn play_combo(damage: f64) -> String {
    format!("{damage:.0}% COMBO")
}

/// (Play of the match) The card's line under the name when the play rang its victim out.
pub const PLAY_RING_OUT: &str = "RING OUT";

/// (Gauntlet) The scoreboard's counter: the wave of the run's waves.
pub fn gauntlet_counter(wave: u32, waves: u32) -> String {
    format!("WAVE {wave}/{waves}")
}

/// (Gauntlet) The ring-outs of the wave's quota, beside the quota's pips.
pub fn gauntlet_quota(ring_outs: u32, quota: u32) -> String {
    format!("{ring_outs} / {quota}")
}

/// (Gauntlet) The level beside the XP bar.
pub fn gauntlet_lv(level: u32) -> String {
    format!("LV {level}")
}

/// (Gauntlet) The picks banked for the next intermission, beside the gold.
pub fn gauntlet_banked(picks: u32) -> String {
    if picks == 1 { "1 PICK".to_owned() } else { format!("{picks} PICKS") }
}
