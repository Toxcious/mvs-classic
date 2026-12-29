# Room Settings

Open **Room Settings** in an online or offline custom game to see the match overview and
changes from standard rules. Select a change to open its category. Online, **Room access** on Overview controls
visibility and invitations. The **Mods** tab appears when the room reports gameplay mods.
It groups fighters, stages and rules by availability. Switching one off affects only this lobby.
Only the leader can change settings. Changes apply immediately and the room keeps its choices
between games. After a gameplay change, other players must ready up again.

**Match** covers teams, Winner Stays On, Stock Mode, KO Cam, KO Zoom, Play of the Match,
Friendly Fire and installed rule packages. **Fighters** groups movement, combat,
abilities and defense, including Parry and the dodge meter.
Turn on **Chaos Wheel** to see its timing and event settings. Scroll to **Mutators** to
choose the wheel pool. Use the mouse wheel or right stick to scroll within a tab.

### Match

The lobby sets the game type. With Stock Mode off, ordinary two-team matches count ringouts
toward the winning score. With three or four teams, each team has a shared pool of lives.
With Stock Mode on, each player gets their own lives.

Respawns can change the wait and protection time. Random Fighter draws from all 23 base
fighters, excluding the one just knocked out. The match loads the roster up front only
when this option is enabled. Custom fighters stay as selected. Sudden Death gives tied leaders up to 30 extra seconds to break the tie.
Fighters start overtime and respawn in it with at least 200 damage. Scripted modes retain their scoring.

Blast Zone Size adjusts the boundaries while keeping spawn points playable. Shrinking Arena
reduces the starting size by up to 40% over two minutes. Random Gravity changes every ten
seconds. Explosive Ringouts damage and launch other fighters close to the exit.

### Fighters

Select Everyone, a team, or a player from the dropdown. A player inherits each setting from
their team, and teams inherit from Everyone. Returning a value to its parent's setting restores
inheritance. A player's overrides follow them between teams and clear when they leave the match
seats. Free For All ignores team overrides. Reset affects the selected group on the current tab.

Movement includes gravity, size, jump height, movement speed, air jumps, air specials,
fast fall and wall fatigue. Default air jumps keeps the fighter's usual limit.
Combat includes knockback, damage, projectile speed, starting damage, attack speed, weight,
hitstun, hitstop, attack decay, cooldowns and unlimited ammo. Healing per KO removes damage
on a credited ringout. Regeneration heals 1 or 3 damage per second. Grow on KO adds 10% size
per ringout up to 50%. Defense includes unlimited dodges and dodge recharge. Parry and
the base dodge meter apply to everyone. Standard values preserve the usual match rules.

In the offline 2D Lab, open [Lab Tools](lab-sandbox.md) and choose **Match**. The settings
take effect in the current experiment. Leaving Lab Tools restores the ordinary Lab.

- Under **Physics**, use **Defense** to enable Parry or customize the dodge meter.
- Under **Tools**, use **Camera** for KO Zoom. **Mutators** lets you keep individual
  rules active, apply a rule immediately or try Silly (Random).
- Under **Tools**, use **Automatic spins** in **Chaos Wheel** for timed changes. **Spin wheel** applies
  a result immediately. **Stop wheel** ends the current result and the countdown.
  Expand **Edit pool** to select individual results. Keep at least one selected.


## Custom rules

In offline, public and private custom games, the host can choose **Custom rules**
after enabling rule packages in the launcher. Each
[mutator or mode](making-rules.md) has its own ID, revision and settings. Select up to four,
including at most one scoring mode. The lobby checks compatibility with teams and stages.
In an online game, everyone playing must confirm the same selection and rotation before
the draw. Spectators need the drawn stage and selected rules.

Clearing the selection leaves the packages available for another custom game. Local Play,
the Lab and Quick play keep their existing rules. The built-in mutator checklist below is separate.

## Stock Mode (`stocks`)

Each player has the lobby's ring-out count as lives, in every team style (Free For All's drop is unlocked and the
drop reads Stocks). The match set-up carries `rules.stocks` (`mvs-protocol` `setup.rs`); the sim's part is
`mvs-sim` `world/flow.rs` (`start_stocks`, `stock_ring_out`, `stock_kill`).

- A ring-out takes a life. A player out of lives stays out and leaves the camera; team-mates play on.
- The last team with lives wins (in Free For All, the last player).
- A team's TeamKnockouts holds its lives left, so time up goes to the most lives, then the fewest falls or the
  lowest damage (`winners`); Free For All's catch-up buffs go to players with fewer lives than two others.
- Off under the rule: the attacker's point, Free For All's point steal, assist points, bonus objectives and double
  points. The match point warning plays when a team (1v1, 2v2) is down to its last life.
- HUD: each player's lives on the Free For All score badge of its portrait, in every mode; no score pips; a player
  out of lives is faded. The countdown card names the rule. The end-of-game sheets show KOs in Free For All.
- A lost teammate cannot take a life from a partner.
- The match record's plausibility check (`mvs-protocol` `record.rs`) runs without a count to win for the rule.

## Mutators (`mutators`)

Any number of mutators for the whole match, ticked in the row's list (`mvs-protocol` `lobby_rules::MutatorSet`, a
bit per entry of `LOBBY_MUTATORS`). The match set-up carries them as `mutators: [key, ...]` in the list's order
(`mvs-protocol` `setup.rs`), the path the build's Silly queue used, so the sim runs the build's own mutator code
(`mvs-sim` `world/mutators.rs`), which applies each in turn as the build's InitializeMutators does. Works in every
team style and with Stock Mode.

- The list: Silly (Random) is the build's `Mutator_RandomMutatorSelector` as its Silly queue played it (Big Head or
  Grow for every fighter, random items, the final point shrink); then the fighter mutators one by one (Big Head,
  Grow, Giant, Miniature, Low Gravity, Instant Kill, Shields Up, Unlimited Jumps, Ability Frenzy, Heavy Hitters,
  Air Show, Double Damage, Ice Charge, Freeze Touch) and two world ones (Random Items, Final Point Shrink). Seven of
  them are the port's reworks of the build's (below), here as on the wheel. Then the port's own rules (Moon Jump,
  Featherweight, Heavyweight, Vampire, Dodge Frenzy, Rising Lava, Ghosts: see the Chaos Wheel's pool). Mutators
  the port does not run yet (Chicken, Heart, Snowball Fight, Exploding Egg, Reindog Buddy, Fast Charge: no asset
  in the build) are not offered.
- Switch individual mutators on or off. Reset Section clears the list.
- Mutators that act on the same thing (Grow and Miniature, Big Head and Silly) are not kept apart: each applies as
  the build's code would with both in the list.
- Final Point Shrink (and Silly's) under Stock Mode: the build's test reads the score, so under stocks the shrink
  comes when the match is one ring-out from its end (two teams left with lives, one on its last), checked at each
  life lost, a respawn or not.
- Random Items or Silly in FreeForAll: the mode's own item spawner runs alone (one centre safe, the mode's item
  list); the build would start both.
- The names are the port's own words (`mvs-ui` `menu/custom_text.rs`): the beta's Game.locres has no line for
  them.
- The reworks: seven of the build's mutators did too little to be seen in a window of the wheel, so the port
  changes them wherever they are picked (`mvs-sim` `combat/mutator_buffs.rs`, each with its `// Deviation:`):
  Shields Up (Grey Health: 50 grey health, given again whole after 4 seconds without a hit; the build's 25 once),
  Ability Frenzy (Faster Cooldowns: cooldowns x0.1; the build's x0.6), Heavy Hitters (Attacks Break Armor: it
  also launches x1.4), Double Damage (Weaken on Hit: hits deal x2; the build's gave the hit one a Weakened stack),
  Ice Charge (Charge Freeze: charges fill twice as fast and a hit charged past half freezes; the build's freezes on
  a full charge), Freeze Touch (Ice Gauntlets: every third hit a fighter lands freezes; the build's gave Superman's
  ally gauntlet, whose first hit of a life froze) and Air Show (Extra Air Special: air specials never run out in
  the air; the build's gave one more).

## Parry (`parry`)

The 2024 relaunch's parry on the beta's neutral dodge (a dodge with no direction, on the ground or in the air),
on all match. The match set-up carries it as `parry: true` (left out when off; PROTOCOL 37); the sim's part is
`mvs-sim` `combat/parry.rs`.

- A hit dodged in ticks 3 to 8 of that dodge (the relaunch's ParryFrameWindow) is parried: the parrier freezes
  0.2 s, gets two dodges of meter back, stays invulnerable 10 ticks past the freeze and is free to act 6 ticks
  past it.
- A fighter's own melee hit parried freezes the attacker too, then stuns it 0.55 to 1.7 s (longer for a harder
  hit and for a more damaged attacker, the relaunch's numbers) and, once its freeze is over, pops it up the way
  the parrier faces by a hit of no damage. An enemy's hit on the attacker during the freeze calls the stun and the
  pop off. A fighter's hit of another kind (a damage over time, Gizmo's car, a burst or a bomb it sets off) and any
  hit on or of a minion are plain dodges. A KO or a Lab reset ends a parry. Where the port and the relaunch
  differ is in the fidelity ledger's "Parry" rows.
- A projectile or an item parried is sent back toward its thrower's side by the beta's own reflect (the one a
  reflect attack uses: the parrier's now, with its speed, aim and the class's own reflect), when the beta lets a
  fighter reflect it; it stuns no one. One the beta does not let a fighter reflect (Garnet's gauntlets, a lasso, a
  beam, an explosion, a buff's box) is a plain dodge, DODGED and no parry.
- The beta has no parry animation, spark or sound: the parrier keeps its dodge pose and shows PARRIED! where DODGED!
  would be, with the beta's reflect spark (PS_Reflect) and reflect sound; the attacker takes the beta's hit effects
  and the beta's stun bar (UI_IGv3_Struggle, no input prompt) over its stun. Bots do not parry on purpose.

## Dodges (`dodge`)

Dodge Meter: Beta (the beta's meter) or Custom, which shows four rows of its own; one lobby option
(`lobby_rules::DodgeOptions`). Set back to Beta, the lobby keeps the rows' choices for the next time. The match
set-up carries the rules in play as `dodge: { on, count, recharge, onHits, steady }`, left out at the beta's
(PROTOCOL 38); the sim's part is
`mvs-sim` `world/own_rules.rs` (`dodge_cost` and its neighbours) and the evade meter in `fighter/control.rs`.

- **Dodges**: the dodges a full meter holds: 4, 6, 8, 12 (the beta's, 8.3 of the meter's 100 a dodge), 16, 24 or
  Unlimited. Another count changes the share a dodge spends and a refill gives back; as in the beta, the dodge
  that empties the meter is followed by one more with almost no invulnerability. Unlimited spends none, every
  dodge with its whole invulnerability; the air dodges between landings stay the beta's two.
- **Recharge Speed**: the wait between refills over time, a dodge each: None, Slow (1.5 times the fighter's own
  wait), Normal (the beta's: 9 s for most fighters, quicker while crouching), Fast (half) or Very Fast (a quarter).
- **Recharge on Hits**: each hit gives the fighter hit and the one that dealt it half a dodge back (the 2024
  relaunch's rule), on top of the beta's own refund to a fighter hit while it dodges.
- **Invulnerability**: Fades (the beta's: a dodge's invulnerability shrinks as the meter empties) or Steady
  (whole for every dodge the meter has room for, at least half a dodge; none past it, so a full meter holds
  exactly its count).

Parry's refund of two dodges is two of the set count's. Dodge Frenzy, a Chaos Wheel rule, still spends no meter
while it is on.

## Chaos Wheel (`wheel`)

The wheel starts with one plain window (20 seconds by default), then picks a mutator for every fighter.
If there is nothing else to draw, the current window still ends on time and the next one plays without a
wheel effect. A pool with one usable entry alternates between that entry and a plain window.
The match set-up carries the rule as `wheel: { pool, seconds, warn, chaos, two }`
(`mvs-protocol` `setup.rs`, filled by `lobby_rules::wheel_rule`): the mutator keys that may be rolled, the
window's length, how far ahead the next one is drawn, the Chaos rate (left out at Normal) and two at once (left
out when off). The sim's part is `mvs-sim` `world/wheel.rs`. Works in every team style, with Stock Mode and
beside the Mutators row.

The online Chaos queue (the port's, in the build's Casual card's place, where its Silly queue was: two teams of
two) plays every match with the wheel at its default settings: 20 second windows, a 3 second warning, Normal
Chaos rate, every mutator in the pool, no two at once (`mvs-app` `online/tables.rs` `with_mode_rules`; each game
builds the rule itself, as it builds a queue match's tables).

- The wheel has 47 picks (`mvs-mutators`). The reel and the card show each pick in its tier's colour.
  Silly remains a whole-match rule.
  - **Mild** (sky blue) includes Giant, Miniature, Low Gravity, Air Show, Shields Up, Moon Jump, Heavyweight,
    Vampire, Black Hole and Revenge.
  - **Wild** (violet) includes Big Head, Unlimited Jumps, Ability Frenzy, Heavy Hitters, Double Damage,
    Ice Charge, Freeze Touch, Random Items, Grow, Featherweight, Dodge Frenzy, Projectile Party, Rising Lava,
    Ghosts, Ice Rink, Wind, Flood, Storm Flood, Blackout, Overload, Combo Breaker, Pickpocket, Showoff and
    Trick Shot.
  - **Chaos** (hot orange) includes Sudden Death (Instant Kill), Shrinking Arena (Final Point Shrink),
    Bomb Rain, Damage Swap, Shuffle, Fresh Start, Underdog, Hot Potato, Body Swap, Seventh Heaven,
    Pressure Cooker, High Roller and *Buy Now, Pay Later*.
- On the wheel, two of the build's mutators end with their window: Sudden Death's 200 damage is taken back off a
  fighter alive at the end (a hit taken in the window stays), and Shrinking Arena plays Final Point Shrink's
  shrink over half the window whenever it comes, then puts the blast box back whole at the end. Shrinking Arena
  is never drawn in Free For All (its own shrink) or on a stage with no shrunk box.
- The port's own rules (`mvs-sim` `world/own_rules.rs`, keys `Chaos_*`; no buff of the build's, the sim checks
  whether one is on where it counts, on the wheel or ticked in the Mutators row): Moon Jump (jumps twice as high),
  Featherweight and Heavyweight (every fighter takes x1.5 or x0.6 knockback), Vampire (damage a fighter deals heals
  half of it off its own), Dodge Frenzy (a dodge spends no dodge meter, air dodges never run out), Rising Lava (lava
  rises from the blast box's bottom over 10 seconds to 60 units over the main floor, stays, and sinks in the
  window's last 3 seconds; a fighter whose feet touch it, not already rising, takes 10 damage and a launch straight
  up; ticked in the Mutators row it rises and sinks every 30 seconds from the match's start; the lava is drawn by
  the look approved in `tools/looks/rising-lava`), Ghosts (a fighter is not drawn but while it attacks, is in hitstun, or
  for a flash of 8 ticks each second), Ice Rink (the ground keeps a tenth of its friction and braking: walks slide and turns are
  slow), Wind (a gust every 5.5 seconds from 1 second in: a
  1.5 second warning, chevrons pulsing at the upwind edge, then 2 seconds that push every live player 420 units a
  second the gust's way on the ground and 650 off it, so a launch carries further downwind; each gust's way is
  drawn, the same on every machine; a gust that would outlast the window does not come; streaks and dust drawn by
  the look approved in `tools/looks/wind`, a haunting howl heard with each) and Black Hole (key `Chaos_Magnet`: a
  hole opens over 1 second 520 units over the whole main floor's middle (all its pieces where it is split) and pulls every live player not in a hit toward
  it, 150 units a second at 3200 units and up to 800 near it, along the ground while on it; a fighter whose middle
  reaches its 150 unit core takes 12 damage and is thrown out the way it came, lifted; ticked in the Mutators row it
  is open 20 seconds of every 30; drawn by the look approved in `tools/looks/black-hole`, with a burst, a hum and a
  fall as it opens and closes), Flood and Storm Flood (water rises over 3.5 seconds to 230 units over the main
  floor and drains in the window's last 3 seconds; a fighter in it moves at up to two thirds of its speed, sinks
  slowly, floats up to the surface unless it holds down, and swims a stroke at each jump press, as many as it likes;
  a launch in it carries about two thirds as far, projectiles slow and fizzle, and crossing the surface splashes;
  animations and frame data keep their speed; Flood is clear tropical water with a stream's sound, Storm Flood a
  storm sea with rain, lightning and a waterfall's roar, drawn by the looks approved in `tools/looks/flood-tropical`
  and `tools/looks/flood-storm`; ticked in the Mutators row it is up 20 seconds of every 30). Bomb Rain (dynamite and mines) and Projectile Party (thrown items) run the
  item spawner as Random Items' window does, with that share of its list and one item every 2 seconds; they are
  the wheel's only, and never on at once with Random Items or each other. Blackout (the wheel's only, a picture
  alone: no fighter plays differently) darkens the whole picture to black over 0.4 seconds at its window's start,
  but for a soft-edged pool of light about 190 units round each fighter in play (larger on a taller one, a Giant
  or the Iron Giant), and lifts over the window's last 0.4 seconds; the decorations, their bulbs, the weather,
  effects, items and projectiles are seen only inside a pool, and the HUD, the name tags and the wheel's card stay.
  A rung-out fighter, one Ghosts hides from the screen, and the minions and spawned actors (Jerry, Bugs' safe, the
  Meeseeks) have no pool of their own; a fighter off the screen keeps its pool where it stands. Drawn by the look
  in `tools/looks/blackout`, off the match's ticks, so the KO cam, the play of the match, replays and
  spectators show it as the players saw it.
- On stages without a main floor, Rising Lava, Black Hole, Flood and Storm Flood use the
  lowest playable islands as their starting point.
- The wheel's combat rules (`mvs-sim` `world/wheel_combat.rs`) use fighters and combat events on any stage.
  They ignore allies and stage damage. Only damage that gets through grey health counts. The bonus damage
  and blasts never trigger other wheel rules. Each new window clears the counters, and respawning clears
  that player's meters, marks and cooldowns.
  - Revenge marks the last opponent who hit you. Hit them back within three seconds for 25 extra damage and
    15 healing. You can earn this once every three seconds. Hits on the same tick do not count as a reply.
  - Overload blasts nearby opponents for 30 damage after you deal 40. The meter starts again at zero.
  - Combo Breaker blasts nearby opponents for 25 if you take 18 damage in two seconds. You gain 0.75 seconds
    of invulnerability and the meter rests for five seconds. Both blasts reach 350 units from the fighter's
    centre. Simultaneous breakers all gain protection before the blasts land.
  - Pickpocket deals 20 damage to the attacker and heals you for 20 when you dodge an attack. Each dodger
    waits two seconds between steals. Other sources of invulnerability do not count.
  - Seventh Heaven shares seven pips under the wheel. Every seventh direct hit adds 40 damage and triples
    the launch. Projectiles and damage over time leave the count alone.
- Five more rules run only on the wheel (`mvs-sim` `world/wheel_risk.rs`). They work on any stage. Progress
  stays with the fighter during Body Swap and resets on respawn. Damage must get past grey health to count.
  - **Showoff** starts a five-second cooldown when you taunt. Avoid enemy damage for a second to heal 35
    and double the knockback of your next attack. Starting that attack spends the boost even if you miss.
    Getting hurt during the pose costs 25 extra damage and cancels the reward.
  - **Pressure Cooker** gives each fighter a five-second fuse. Deal damage to an opponent to reset it.
    If it runs out, take 40 damage and fly straight up. The fuse starts again. A hit at the deadline counts.
  - **High Roller** rolls a separate die for each live fighter every five seconds. A 1, 2 or 3 deals 40, 20
    or 10 damage respectively. A 4 heals 20, a 5 heals 40 and a 6 heals 50 and grants 30 grey health.
  - **Buy Now, Pay Later** heals up to 60 when the window opens. You owe only what you healed. Each point
    of damage dealt to an opponent pays off one point. At the next change, take twice the unpaid balance.
    A ring-out, a Lab reset or the end of the match clears the debt without collecting it.
  - **Trick Shot** rewards landing a grounded normal, an aerial normal and a special in any order. The
    move's type at the start counts even if you land before it hits. Complete the set to heal 30 and blast
    opponents within 350 units for 35 damage. The set then clears so you can earn the reward again.
- The wheel's events (`mvs-sim` `world/wheel_events.rs`, the wheel's only) act at a window's start, some also at
  its end: Damage Swap (the live player with the most damage and the one with the least trade it), Shuffle (every
  live player moved to another's place, its motion stopped), Fresh Start (every damage halved), Underdog (the
  player with the fewest ring-outs, then the most damage, is Giant with Double Damage for the window), Hot Potato
  (a random player holds a bomb, a "HOT POTATO!" pop text over it each second; damage the holder deals hands the
  bomb on; the holder at the window's end takes 15 damage and a launch straight up, credited to the one who passed
  it), Body Swap (each player drives an opponent's fighter for the window, its damage and place with it, while
  the score and the stock lives stay with the player; the name tags and outlines follow the player; one who runs
  out of lives while swapped keeps the swap to the match's end). If Giant or Double Damage is already on for
  the whole match, Underdog leaves it in place and adds only the missing effect for its window.
- The next mutator is drawn 3 seconds before the change from a random stream of the rule's own (made from the
  match seed, so it moves no other draw of the match). The draw never gives the one that is on, one ticked in the
  Mutators row (it is on all match), or one the match cannot run: Random Items on a stage with no item area, or
  in Free For All, whose own spawner runs all match.
- On, every fighter alive gets the mutator's buff as the build's Apply Mutators To Fighter gives it; a fighter
  that respawns inside a window gets it at the respawn. Off, the buff is removed, and the rule takes back what
  two of them leave behind in the build (a match's mutator never ends there): Low Gravity's override and Air
  Show's count. Shields Up's grey health stays until it is hit off; an Ice stack a window gave runs out by itself;
  a projectile thrown as a Giant stays big.
- Random Items' window runs the stage's item spawner at a rate of the rule's own (the first item 2 seconds in,
  one every 3 seconds after, no centre safe): the build's rate would give one item in 20 seconds. Items out when
  the window ends stay.
- A cooldown multiplier's end (Ability Frenzy, Big Head) multiplies each cooldown's length by new / old, as the
  build's buffs end: some lengths come back one float step off (14 seconds as 14.000001).
- The rule's saved state is by player slot: a mode with more pawns than players (Waves) does not take it.
- Both the lobby and Lab Tools offer changes every 10, 15, 20, 30, 45 or 60 seconds with a
  warning 3 or 5 seconds ahead. Chaos Events can be Off, Rare, Normal or Often. Each pool
  entry shows its tier. Quick picks include All, Mild Only and No Chaos.
- The lobby uses `lobby_rules::WheelOptions` for the switch, timing, event rate, double draws
  and pool exclusions. These correspond to `on`, `seconds`, `warn`, `chaos` (0–3), `two` and
  `off` (one bit per excluded entry). The menus prepare offline matches and `mvs-host`
  prepares online matches. Protocol 30 omits the default value. The host rejects
  unsupported choices and an empty pool. Lab Tools checks the same choices locally in
  `mvs-sim/src/sandbox/mutators.rs`.
- With Two at Once, a timed match draws pairs in its last minute. A stock match draws pairs
  at match point. A knockout match draws pairs when one more knockout would win.
  The Lab has no match point, so Two at Once takes effect on the next random spin.
  The two names spin side by side and each has a hint. Where the double draw would cross a portrait,
  it moves past the row of player names.
- The card (`mvs-ui` `hud/wheel.rs`, `hud/wheel/badge.rs`) sits below the clock or above it with the HUD at
  the bottom. The wheel turns one notch per name. The hub counts down to the change. Halfway through the
  warning the pointer stops on the first pick's colour and a line under each name explains the effect.
  The ink flares behind the wheel for 26 ticks on landing. The hint stays until the next spin.
  Add a short hint without numbers in `hud/custom_text.rs` (`wheel_hint`) for every new key.
  The bar shows the time to the next change, including after an instant event like Shuffle.
- Personal progress sits below a top portrait or above a bottom portrait. The strips follow the scoreboard
  position in the interface settings. Seventh Heaven keeps its shared count by the wheel.
  - Overload shows charge. Combo Breaker tracks recent damage, protection and cooldown. Revenge names the
    target while you can hit back. Pickpocket shows the cooldown after a steal.
  - Hot Potato's fuse follows the holder. Freeze Touch counts hits and Shields Up shows refill progress.
    Underdog briefly highlights the chosen portrait.
  - Showoff signals when the boost is ready. Pressure Cooker shows the fuse. High Roller briefly shows
    the roll. *Buy Now, Pay Later* shows the amount due. Trick Shot marks the moves you have landed.
- The motion follows the match ticks. Only the sound cues keep a history, so a rollback across the landing
  doesn't ring the bell again. The wheel loads its own UI effects for the spin, the clicks, the bell with
  the first pick's tier sound, and activation. A single-entry pool skips the spin and goes straight to the bell.
- A window of Random Items needs the items' sounds, so a match with the rule loads them with the match's own.

## KO Zoom (`koZoom`)

Custom games start with KO Zoom off. Choose Final KO to zoom in at the hit that looks likely to win the
match. The music drops, the hit fills the screen for 50 frames including its normal hit pause, then the first
two launch ticks play at quarter speed. The camera punches in, recoils and creeps closer during the hold.
The burst follows the hit effect and the struck player shakes along the launch direction. The HUD returns
on launch and the camera pulls back over eight frames. KO Cam can still replay the finish after the match.

The prediction checks the neutral launch and both turns from directional influence. A solid obstacle or
a surviving direction cancels the forecast. Later hits and moving platforms can still change the outcome.
The accent uses a single sweetspot hit from the imported soundbank, prepared at match load.
The other players are hidden during the burst. The zoom holds the game clock for everyone. Button taps
carry to the next advancing tick and the directional influence window keeps its original real-time length.
A bot does not think on a held step and gives no input there (`BtBot::think`), so a bot struck by the
final hit reads as a neutral stick for the held part of its influence window.
Replays and spectators follow the same schedule. KO Cam and Play of the Match skip the holds.

Lab Tools has KO Zoom off by default. A Lab match has no end, so On zooms on every hit predicted to
ring a fighter out (`KoZoomRule::EveryKo`), with the same prediction, look and sound. A fighter the Lab Tools hold in
place drops its zoom, as it never flies. The forecast ends with the hitstun, so a launch that only crosses the blast
line after it (most ring-outs at normal damage) does not zoom; in a bot-against-bot Lab test it caught 7 of 12
ring-outs at natural damage and 86 of 99 at 300%.

## KO Cam (`koCam`)

The ring-out that wins the match is shown again in slow motion from a closer camera before the results.
`MatchStart.highlights.ko_cam` carries it (offline the menus fill it from the lobby's options; online the host core's
`match.start` carries the lobby's `highlights` to every player and spectator, and a queue match's KO cam, on
every game of its set); the code is
`mvs-app` `highlight/` (`keep.rs`, `show.rs`, `net.rs`), the camera `mvs-view` `director.rs`.

- The match keeps a copy of its World and bots once a second (the last six), and its inputs in the replay
  recorder. At the end the last kept state before the ring-out is run again headless on those inputs; the World
  it reaches at the winning tick has to hash the same as the match's, or there is no KO cam (logged only).
- The re-run plays 3.5 s at full speed, then a quarter speed from 0.4 s before the ring-out to 1.2 s after it,
  then fades to the results. Any key, mouse button or newly pressed pad button skips it.
- The camera starts on the hitter and the victim, closes on the victim, holds at the blast point, then pulls back
  to the hitter. It stays inside the game camera's own frame, with a small turn toward the flight; up to the burst
  it goes past that frame where the game camera lags a fighter launched hard, so the victim stays in view.
- The re-run has no HUD (a KO CAM tag and a skip hint instead) and no sound; the music goes on.
- KO Cam can show a winning ring-out in Local Play too. Timeouts, leaving, forfeits and replay playback
  do not trigger it. [Matches with mods](mods.md#career-replays-and-highlights) follow the same rules.
- Online each game keeps its own copy of the confirmed line (the same on every game, a spectator's too), handed by
  its session (`Session::on_kept`, `on_confirmed_events`), never the predicted line it shows. At Travel the game
  sends its result and leaves the match before its highlights (the KO cam, the play of the match), so nobody waits
  for it; the game camera's views they frame within are the ones the player saw; the lobby's next match waits, as
  after any match, until every member is back in the lobby and ready.
- Dev flags: `--ko-cam` turns it on for a command-line match and for this game in any match of the menus (an
  online one's too, a queue's included: a dev run's), `--ko-cam-shot <n>` writes the frame n ticks after the
  ring-out and quits.

## Play of the Match (`playOfMatch`)

The match's best combo shown again after the KO cam, with a PLAY OF THE MATCH card naming the player. Carried and
kept as the KO cam is (`highlights.play`); the pick is `mvs-app` `highlight/pick.rs`, the camera
`Director::moment`.

- The best combo: the most damage one fighter dealt another within one combo of the victim (each hitter's own share
  when two hit it), half again when the victim was rung out within a second of the last hit; at least 20 damage.
  Ties go to the earlier. It is read from each tick's events, so online it is the confirmed line's.
- The keep copies the state from before a new best's first hit into a slot of its own, so a combo older than the
  last six seconds can still be shown; the re-run from it checks a later state's hash, as the KO cam's does.
- It plays at full speed, slowed to a third for its last hit, framed on the pair and then the hitter; the same
  rules as the KO cam for the HUD, the sound and skipping.
- Shown after the KO cam, or alone when the KO cam is off or the match ended on time; not when it is the KO cam's
  own ring-out (the same victim and end).
- Dev flags: `--play-of-match`, `--play-shot <n>` (the frame n ticks after the last hit, then quit).

A kept match's Expert bots keep each decision as sent to a worker (`BtBot::set_keepable`), so a copy never waits
for one.

## Teams (`teams`)

A Versus lobby of 2, 3 or 4 teams (`LobbyOptions::teams`, `TEAM_COUNTS`; the lobby's lists, `LobbyRules::teams`,
number that many). The code is `mvs-protocol` `lobby_rules.rs` (`set_team_count`, `match_setup`) and `mvs-ui`
`menu/widgets/custom_game.rs` (`add_team_columns`: the third and fourth columns, made like the second's).

- Two teams allow four players each. Three or four teams allow two each. Every team needs one player
  to start. A joiner goes to the smallest team. A row's switch moves it to the next team with room,
  wrapping from the last to the first. At four teams the
  rows' portraits are narrower, so the names stay readable.
- Fewer teams: each member of a removed team goes to the smallest team with room, else a human to the spectators,
  else a bot is dropped. More teams: the new ones start empty.
- A match of 3 or 4 teams goes out as a 2v2 (team style 2) with `teams: 3` or `4` in the set-up and every
  player's team named, its order round the columns (the first of each team, then the second). A 2-team lobby's
  set-up is as before.
- Maps: a 3 or 4 team lobby picks from the maps of the Teams rotation (the 2v2 shape's), and with more than four
  players only from stages that hold a big match, as a big 2v2 does.
- Free For All keeps its own column; the count only shapes a Versus lobby.
- Off while Winner Stays On is on (the rule needs 2 teams).

## Winner Stays On (`rotation`)

A 1v1 of humans with a line behind it: the winner stays, the loser goes to the back of the line, the first in line
takes the seat. The host core runs it (`mvs-host` `lobby.rs` `rotation_over`, `rotation_try`); the lobby's
part is `mvs-protocol` `lobby_rules.rs` (`rotate`, `sit_out`). Online only: a local lobby has one human.

- On only with 2 teams of one human each, no bot, and at least one more member in the line (3 in all). The line
  is the spectators, in order (up to 4). While on, a joiner goes to the line and the leader cannot add bots or
  change the team style or count.
- After each match: the loser to the back, the first in line to the seat, then a stop of 10 s (`HostTimes::rotation_ms`)
  naming the next pair over the Start button with its count. Then the next pre-match opens by itself on the last
  start's maps, with no vote and no ready-up, once both seated players are back on the lobby screen.
- The results screen of a rotation's match names the next game for every player and watcher once the stat sheets
  show: the pair on their teams' bars with the beta's VS between them, under "Next Game", and the line behind them
  (`mvs-ui` `menu/screens/results_next.rs`, from the lobby's stop). It follows a change in the stop and goes away
  when the rotation ends.
- A draw, or a match with no agreed result (a desync included), keeps both seats. A player who leaves while the
  match is played (a leave, a lost link) loses it (both, when both leave); a game back on the lobby screen after
  its match is not a leaver.
- A seat that changes in the stop (a kick, a leave, a step out) takes the next in line and the stop names the new
  pair; one that changes past the stop starts the next game at once.
- The row is offered online only. Turned on where it does not hold, it stays off and a notice says what it needs.
- A public lobby under the rule lists the rotation's places (two seats and the line of 4): a joiner takes a place
  in the line.
- Any member in the line can step out (SIT OUT) and back in (JOIN THE LINE); one sitting out is skipped. A seated
  player may step out between games only, going to the line's end.
- The rule ends when fewer than 3 are in it, when the leader turns it off (also during the stop), or when the
  next start fails (no map, a blocker, no room for a match on the core). The rematch vote is off while it is on.

## Friendly Fire (`friendlyFire`)

The switch sets `friendly_fire` in the match set-up (`mvs-protocol` `setup.rs`), and the sim runs the build's own
unused switch, `PandaGameMode.FriendlyFire`, as it would behave on every fighter (`mvs-sim` `combat/phases.rs`
`can_be_hit_by`): a team-mate's melee, projectile or spawned hit deals damage and knockback as an opponent's
would. Ally buffs still apply; the hitter is no recorded attacker, so it gets no ring-out or assist credit, and
there is no clank. What answers a hit on an enemy answers a team-mate's too, as the build's order has it: fire and
ice attacks burn and freeze him, perks that act on a hit act, and Superman's and Black Adam's grabs take him. A fighter's own projectiles and spawned boxes never hit him. Off, team-mates cannot hit each
other, as in the beta.
