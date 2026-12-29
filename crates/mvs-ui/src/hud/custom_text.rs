//! The words of the port's own HUD features, which the beta has no line for.

pub const KEY_REVIEW: [&str; 2] = [
    "SPACE   Play / pause        R   Full replay        F   First hit        S   Speed        Up / Down   Attempts        Esc   Back",
    "Left / Right   Step        I   Set start        O   Set end        U   Reset range        Yellow marks show hits",
];
pub const PAD_REVIEW: [&str; 2] = [
    "A   Play / pause        X   Full replay        Y   First hit        L3   Speed        LB / RB   Attempts        B   Back",
    "D-pad   Step        LT   Set start        RT   Set end        R3   Reset range        Yellow marks show hits",
];
/// `PAD_REVIEW` by a PlayStation pad's names.
pub const PS_REVIEW: [&str; 2] = [
    "Cross   Play / pause      Square   Full replay      Triangle   First hit      L3   Speed      L1 / R1   Attempts      Circle   Back",
    "D-pad   Step        L2   Set start        R2   Set end        R3   Reset range        Yellow marks show hits",
];
/// The replay's button on the device last used, else the other device's.
pub fn replay_hint(key: Option<&str>, pad_free: bool, using_pad: bool) -> String {
    match key {
        _ if pad_free && (using_pad || key.is_none()) => "L3     REPLAY".into(),
        Some(k) => format!("{k}     REPLAY"),
        None => "REPLAY KEYS IN USE".into(),
    }
}
pub fn attempt_damage(d: f64) -> String {
    format!("{d:.1} DMG")
}
pub fn attempt_frames(n: u32) -> String {
    if n == 1 { "1 FRAME".into() } else { format!("{n} FRAMES") }
}
pub const ANALYSIS_READY: &str = "ANALYSIS MODE";
pub const START_ATTEMPT: &str = "Land a hit to start recording automatically.";
pub const RECORDING: &str = "RECORDING";
pub const NO_ATTEMPT: &str = "NO ATTEMPTS YET";
pub const LAND_HIT: &str = "Land a hit to record an attempt.";
fn hits(n: usize) -> String {
    format!("{n} {}", if n == 1 { "HIT" } else { "HITS" })
}
pub fn attempt_saved(n: usize) -> String {
    hits(n)
}
pub fn review_damage(damage: f32) -> String {
    format!("BOT   {damage:.1}%")
}
pub fn review_title(n: usize, count: usize) -> String {
    format!("LAB ANALYSIS     /     {n} OF {count}")
}
pub fn review_status(t: &super::lab_review::Timeline) -> String {
    if t.failed {
        return "Replay diverged. Choose another attempt or go back.".into();
    }
    let state = if t.playing { "PLAYING" } else { "PAUSED" };
    let speed = if t.slow { "0.25x" } else { "1x" };
    format!(
        "{state}   {speed}      /      {}      /      FRAME {}      /      RANGE {} - {}",
        hits(t.hits),
        t.cursor - t.first,
        t.lo - t.first,
        t.hi - t.first
    )
}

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

/// The line below a landed name. A one-off event changes the match at the bell, not for the whole window.
pub fn wheel_hint(key: &str) -> &'static str {
    match key {
        "Mutator_Giant" => "Grow 70%, take 15% less knockback",
        "Mutator_Miniature" => "Shrink 40%, take 25% more knockback",
        "Mutator_BigHeadAbilityBoost" => "Abilities recharge 4x as fast",
        "Mutator_LowGravity" => "Jump 20% higher and fall slower",
        "Mutator_Boost_UnlimitedJumps" => "Keep jumping without landing",
        "Mutator_Boost_CooldownReductionLarge" => "Abilities recharge 10x as fast",
        "Mutator_Boost_AttacksBreakArmor" => "Break armor, +40% knockback",
        "Mutator_Boost_WeakenOnHit" => "Every hit deals double damage",
        "Mutator_Boost_ChargeFreeze" => "Charge past half to freeze on hit",
        "Mutator_Boost_IceGauntlets" => "Every third hit you land freezes",
        "Mutator_Boost_AdditionalAirSpecial" => "Chain air specials without landing",
        "Mutator_GreyHealth" => "Regain 50 grey health after 4s safe",
        "Mutator_RandomItemSpawns" => "An item drops every 3 seconds",
        "Mutator_GrowWithDamage" => "Land hits to grow and hit harder",
        "Mutator_InstantKill" => "+200 damage and 100x knockback",
        "Mutator_ShrinkBlastBoxLastPoint" => "The ring-out lines close in",
        "Chaos_MoonJump" => "Jump twice as high",
        "Chaos_Featherweight" => "Take 50% more knockback",
        "Chaos_Heavyweight" => "Take 40% less knockback",
        "Chaos_Vampire" => "Heal half the damage you deal",
        "Chaos_DodgeFrenzy" => "Dodge for free, even in midair",
        "Chaos_BombRain" => "A bomb drops every 2 seconds",
        "Chaos_ProjectileParty" => "Throwables drop every 2 seconds",
        "Chaos_LavaFloor" => "Lava deals 10 and launches you",
        "Chaos_Ghosts" => "Attacks and hits reveal you",
        "Chaos_IceRink" => "Slide with 90% less friction",
        "Chaos_Wind" => "Gusts push harder in midair",
        "Chaos_Magnet" => "The core deals 12 and launches you",
        "Chaos_Flood" | "Chaos_StormFlood" => "Jump to swim, hold down to dive",
        "Chaos_DamageSwap" => "Highest and lowest damage swap",
        "Chaos_Shuffle" => "Everyone swaps positions",
        "Chaos_FreshStart" => "Heal half your current damage",
        "Chaos_Underdog" => "Fewest KOs gets Giant + 2x damage",
        "Chaos_HotPotato" => "Deal damage to pass the bomb",
        "Chaos_BodySwap" => "Trade fighters, keep your score",
        "Chaos_Blackout" => "Spotlights follow each fighter",
        _ => "",
    }
}

/// The first window, or the rest between two spins of a single-entry pool.
pub fn wheel_wait(seconds: u32) -> String {
    format!("Next spin in {seconds}s")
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

/// (replays) The bar's state while the playback holds.
pub const REPLAY_PAUSED: &str = "PAUSED";

/// (replays) The bar's state once the replay has played to its end.
pub const REPLAY_ENDED: &str = "END";

/// (replays) Over the timeline's end once the match is no longer the one recorded (a replay of another version).
pub const REPLAY_DRIFTED: &str = "Plays differently from the recording";

/// (replays) A long seek's line while the match steps to its spot: how far, in percent.
pub fn replay_seeking(percent: u32) -> String {
    format!("Seeking... {percent}%")
}

/// (replays) The controls' keys under the timeline, the keyboard's.
pub const REPLAY_KEYS: &str =
    "Space  Play / Pause     Left / Right  5 s     Up / Down  Speed     H  Hide     Esc  Leave";

/// (replays) The controls' buttons under the timeline, a pad's.
pub const REPLAY_PAD: &str = "A  Play / Pause     LB / RB  5 s     D-pad Up / Down  Speed     Y  Hide     B  Leave";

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
