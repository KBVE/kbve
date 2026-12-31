---
audited: 2026-11-26
status: partial
issues: [122]
---

# Rareicon — Combat

Tracked in #122.

What a fight is, end to end: a blow asked for, judged, landed and seen, by a
player, a companion, a squad or a creature. Written after movement was made
one walker (`../rareicon-movement`), which combat now stands on.

## Principles

- **One rule, once.** Reach, arc, cadence, cost, guard, damage and who may hit
  whom live in `rareicon_world` / `mmorpg_net` and are run by the server;
  offline is the server in-process. The client predicts with the same rule
  or draws what the server says -- never a second copy.
- **Seen, or it did not happen.** Every blow that lands is visible on every
  screen that can see the body: the swing, the flinch, the number.
- **Fair to the player.** A blow the player saw connect lands; a blow the
  player saw coming can be stepped out of.
- **Paid for by the fight, not the world.** No per-tick scan of every body for
  every bolt, blow or creature; a grid or an index answers "who is here".

## Work, in order

### 1. Blows that are thrown and lost

1. **Done (`6dd43f35`). A guard shorter than any cadence.** `fight::RECOVERY` (0.6 s) outlasts a
   player's `BETWEEN_SWINGS` (0.45 s), so every second swing on one target is
   turned away after it was paid for.
2. **Done (`cf91ad56`). A player's swing is counted.** `throw` never bumps `Gnashed`, so other
   screens never draw a player's sword swing.
3. **Done (`2882a789`). Your own are not swung at.** The client aims at the nearest body in the
   arc including its own companions; the server refuses nothing but self.
4. **Done (`2882a789`). Down is down.** A downed body can still swing (`dim2::swing` checks only
   dead).
5. **Done (`dae7833f`). Venom keeps the rules.** A bolt that does not hurt skips the shelter,
   friendly and wall checks: it poisons a party member in town through a wall.

### 2. Seen on every screen

1. **Done (`a5db35b4`, `net/felt.rs`). A struck body shows it online.** `Struck` is written only offline, so
   online there are no numbers, no flinch, no hurt. Raise it on the client
   from replicated `Health` drops.
2. **Done: a struck figure's rig is jolted back off the blow (`memao/recoil.rs`; no hurt row in the art, and a figure baked to one sprite may not show it); a struck creature flinches online through `Afoot::hurt`. A hurt pose for the humanoid rig**, and creatures' flinch run off it.
3. **Done online (`net/beasts.rs::raise_bars`, one bar shared with players'); offline creatures have none. Creatures get an overhead bar** while in a fight.

### 3. Fair to the player

1. **Done (`server/src/trail.rs`, `a2d94553`): a strike is judged where its target stood half the striker's round trip, its jitter and `dim2::DRAWN_LATE` back, two ticks either way; a striker with no measured link gets the whole half second. Lag-compensated reach.** The server judges a strike against where the
   target was drawn on the striker's screen (positions kept for the
   interpolation delay plus round trip), not where it is now.
2. **Done: the server lets a swing go a tick early; a strike rides three ticks of input so one lost on the way is not the swing lost (`net/strike.rs`); a swing cuts in over the end of the last one's clip (`memao::answer_a_swing`). One clock for the cooldown.** Client `SWING_TIME` and server
   `BETWEEN_SWINGS` become one constant, counted in ticks on both ends; the
   strike rides every tick until acknowledged rather than exactly one.
3. **Done: creatures' blows at players wait `fight::SEEN_LATE` more; the realm's blows land `fight::SWING_LANDS` after they begin and miss a foe stepped off (`conduct::act::Swung`). A creature's wind-up is ringed on the ground as far as it lands, filling until it does (`net::windup`). Wind-ups that can be read.** Realm-side blows get the wind-up creatures
   have; a creature's wind-up long enough to step out of after the
   interpolation delay, with a ground mark.
4. **Done (protocol 0040): a strike carries the way it was swung (`Strike::toward`), and the server holds it to `fight::in_arc`, the one rule the client aims by. Arc checked on the server** from the shared arc rule.

### 4. Allies and creatures that fight well

1. **Done (`176c35a8`). A spurned foe at arm's reach is answered.** Spurning skips a foe within
   reach or pressing the band.
2. **Done (`176c35a8`, `Conduct::breather`). No idle gap after a kill.** Keep the goal and post through a short grace
   and re-pick at once.
3. **Done (`9ed859be`): answers whoever hurts it unless biting; downed left be. Creature threat.** Whoever hurts a creature most recently and most is its
   target; downed bodies are left for upright ones.
4. **Done (`9ed859be`, `conduct::STRAYS`); out of a fight `fight::MENDS_AFTER` it mends to whole over `fight::MENDS_IN` (`beasts::mend`). Leashed to home.** A creature's leash is measured from where it was
   stocked; past it it walks home and mends.
5. **Done (`4fa0b167`): the count of who is at each creature is kept up as each body chooses. Spread, not mobbed.** A squad deciding in one tick shares its foes out.
6. **Done for walking (`minions::fight`, `fell`); counted in `Menaces::pressed` by their `Shoving` quarry. Minions walk by the walker** and are counted in `Menaces`.

### 5. Paid for by the fight

1. Done (`7cc1488d`). Bolts find what they hit through a grid, not a scan of every `Health`.
2. Done (`9ef8143a`). `near`'s grid forgets cells nobody stands in; dormant prey is not copied;
   the realm's-enemy check is a marker.
3. Done (`9ef8143a`). `crowd` keeps its grid between ticks and skips sleepers and corpses.
4. Done for `level` (`9ef8143a`). `brawl` and a wild creature's choice of
   quarry now measure by each body's kept `Storey` (`structures::apart_kept`,
   `Levels::apart`), so a bite no longer reaches through a floor. `combat::level` only for bodies that fight; `brawl` reads it rather than
   working `apart` out again.
5. `throw` and `hear_casts` keep their indexes rather than build them each
   tick.

## Checks

- Every fix has a test that fails without it.
- `moon run rareicon:game-soak` before and after section 5.
