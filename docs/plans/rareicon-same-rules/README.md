---
audited: 2026-11-26
status: partial
issues: [111]
---

# rareicon: every body is held to the same rules

Tracked in #111.

An audit of the ECS against one rule from the user: villagers are held to
exactly a player's rules, the simulation is one set of rules over bodies, and a
rule missing for one kind of body is added for both. A second rule rides with
it: nothing is defined twice, online and offline, or client and server.

Read from `origin/main` at `7fa59f4a`. **Nothing was compiled or run.** A fact
below is what the source says. What the source could not settle is under
[Not verified](#not-verified).

Short paths are under `apps/rareicon/server/src/`, except `dim2.rs`
(`crates/mmorpg_net/src/`), `game/` (`apps/rareicon/game/src/`) and `world/`
(`crates/rareicon_world/src/`).

## The bodies

| Body | What it is in the code |
| --- | --- |
| Player | `PlayerId`, `Driven`, keys and a `Ledger` tally |
| Villager | `Dweller` + `Lives`: a maker, a household, a mark. `villagers.rs:452` |
| Hired hand | A villager at a `Job`: gatherer or farmer, levelled by its trade's row. `payout.rs:388`, `gather.rs:105` |
| Companion | `Companion`, `Conduct`, its owner's ledger. `labour.rs:300` |
| Minion | `Minion` + `Summoner`, with `Shoving` and `Felling` of its own. `minions.rs:236` |
| Watch | `Posted`, `Trooper`: `Conduct`, a row and a kit. `squads.rs:198`, `airdrop.rs:173` |
| Soldier | `Posted` + `Soldier`, the watch's body on a field. `war.rs:183-192` |
| Creature | `Beast`, `Conduct::wild`, `Brawl`. `conduct/mod.rs:250` |

`Crewing` bodies (`crew.rs`) have health and a kit and are carried with a deck.
No rule below reaches them, and they have no `Mending` either.

## Body against rule

**H** holds. **G*n*** is a gap, ranked [below](#gaps-by-how-much-a-player-would-notice).
**D** is a deliberate exception that the code or a plan states. **–** does not
apply.

| Rule | Player | Villager | Hired hand | Companion | Minion | Watch | Soldier | Creature |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Level gates, `Practice` | H `deeds.rs:152`, `ground.rs:277`, `craft.rs:119` | **G10** no level on `make::Recipe` (`world/make.rs:19`) | H `payout.rs:398`, `gather.rs:188` | H owner's, `labour.rs:447-450` | **G6** `minions.rs:581` | – | – | – |
| Tools in hand | H `deeds.rs:112`, `ground.rs:218` | **G10** `tools.rs:79` asks only of gatherers and farms | H `gather.rs:151`, `job.rs:213` | H `labour.rs:526`, `:695` | **G6** `minions.rs:491` | – | – | – |
| Recipes, stations | H `craft.rs:117-119` | D inputs by the player's recipe, no station reach: by the clock, `world/make.rs:1-11`, `world/villagers.rs:733` | – | H driven, `craft.rs:70`. Never undriven | – | – | – | – |
| Tool wear | H `deeds.rs:197`, `combat.rs:401`, `spells.rs:39` | – | H `job.rs:217`, `gather.rs:365-368` | H `labour.rs:702`, `conduct/act.rs:398` | – no tool | **G7** wears, never replaced | **G7** | – |
| XP, skill use | H `payout.rs:278-280`, `craft.rs:176`. **G9** thievery | D nobody's ledger, `payout.rs:79` | D spare at `trade_level`, `payout.rs:87` | H pays owner, `labour.rs:733` | **G6** items paid, 0 XP below level | – | – | – |
| Enchanting, binding | H `craft.rs:119`, `:163` | **G13** | **G13** | **G1** binds driven, Edge lost undriven; Ward and Well hold (`combat.rs:592`, `vitals.rs:264`) | – | – no path to a mark | – | – |
| Eating, drinking | H `pack.rs:228` | D household by the clock, `world/make.rs:386`, economy plan item 7 | D same | **G12** drinks `tend.rs:63`, never eats | – | **G12** drinks; `Keeps` on `Posted` only, `squads.rs:234` | **G12** | – |
| Food regen | H `vitals.rs:98` | **G11** no `Mending`, `villagers.rs:462` | **G11** | H `vitals.rs:237` | **G11** `minions.rs:236` | H `squads.rs:222`, `airdrop.rs:183` | H | D `beasts::mend`, `vitals.rs:65` |
| Theft, being caught | H `thievery.rs:258`, `:438`, `:568` | **G8** mark and witness only | **G8** | H driven, `thievery.rs:199` | – | **G8** never a witness | – | – |
| Reach, `land` | **G2** `combat.rs:363`. All blows through `combat.rs:548` | **G4** hit by a shard only | **G4** | H `conduct/mod.rs:552`; **G1** blow | **G2** `minions.rs:378` | H `conduct/mod.rs:552`; **G1** | H; **G1** | H `conduct/mod.rs:511`, `beasts.rs:834` |
| Stances, `Conduct`, wind | H pays wind, `dim2.rs:1134` | – | **G5** `job.rs:207` pays none | H `labour.rs:339`, `:688` | **G5** | **G5** `pay(None)` | D no `Stance`, planned; **G5** | – |
| Save, restore | H keyed, `saving.rs:86`. D no save hosted | H `saving.rs:158`, `tools.rs:177` | H | H `saving.rs:235` | D lost on restart, persistence plan "Open" | – by the clock | – host only | – stocked |
| Dormancy, waking | – keeps others awake | H `dormant.rs:49` | H `gather.rs:283`, `job.rs:109` | – follows owner | – | H `dormant.rs:150` | D `dormant.rs:45-47`, test `:190` | – stocked, `beasts.rs:14` |

## The known gaps, checked

| Claim | Verdict |
| --- | --- |
| Minions ignore level gates | **Holds.** `fell` and `a_tree` ask no `may_work` (`minions.rs:519`, `:581`). Below level the owner gets the logs and no XP, since `Practice::xp` pays nothing `Beyond` (`crates/bevy_skills/src/practice.rs:53-63`, `payout.rs:302`). See G6. |
| Villagers do not enchant | **Holds.** No `makes-` tag in `docs/npcdb` names a scribe or bind output, and `make::Recipe` cannot say a binding: `craft::bind` wants a `Wardrobe`. See G13. |
| Villager fishers only land salmon | **Wrong as stated.** A fisher and a player share the path: `Earned::Node("water")` through `settle` (`payout.rs:82-87`, `:270-280`), which rolls `catch-salmon`'s trout and shrimp. The real fault is one both have. See G3. |
| Soldier code never reads `Stance` | **Holds, and is planned.** `decide` infers one from `style` (`conduct/mod.rs:606`), soldiers lack `Can::ASSIST` and no `Stance` is put on one. `docs/plans/rareicon-war-field` item 2 builds it. Not a bug. |
| A player on a ledge can strike what cannot strike back | **Holds for built height, not for terrain.** `elevation` reads car, deck, house, curtain and bridge only (`world/structures.rs:446-470`), so on a natural ledge both ends read one level. See G2. |
| `Soldier` is exempt from dormancy | **Holds, deliberate.** Woken, a soldier would be put at the end of its march (`dormant.rs:45-47`, test `:190`). `rareicon-war-orders`, "How a far soldier goes `Dormant`", predates the exemption. |
| Thievery does not use the `Practice` fade | **Holds, and goes further.** `Terms` has no `Practice` (`world/thievery.rs:118`), XP is flat (`thievery.rs:356`, `:540`), and no `docs/professiondb/thievery` row has an `outgrown_level` to read. See G9. |
| `craft::may` against `craft::may_wearing` | **Holds.** Every caller outside tests goes through `may_wearing` (`craft.rs:119`, `:160`, `game/ui/craft.rs:259`, `:401`). `may` missed the sigil check, and is private now. |
| `Recipe.required_level` beside `Practice.required` | **Holds, doubled.** One value twice (`world/craft.rs:116`, `:128`). `may` and `bind` read one, `secs_at` and `xp_at` the other. See G17. |
| `Garb.mark` in saved rows | **Holds.** `serde(default)` (`world/items.rs:426-428`), pinned by `craft.rs:372`. `Character`, `SavedCompanion` and stores keep whole `Garb`s. A stall sale moves the stack with its mark and pays the plain price (`stow.rs:1547-1551`). |

## Gaps by how much a player would notice

Status on 2026-12-16. What is left is G13, which waits on being wanted.

| Gap | State | Where |
| --- | ----- | ----- |
| G1 | Done | `mmorpg_net::dim2::blow_worth` |
| G2 | Done | `combat.rs` asks `Level::fights` |
| G3 | Done | `payout.rs` rolls a catch off the tile and the cast |
| G4 | Done | a player's bolt asks `open_to_players`, as a swing does |
| G5 | Done | `lungs.rs`; `job::work` pays `blow_cost` |
| G6 | Done | `Felling` is a claim in `labour` and `gather` |
| G7 | Done | `upkeep.rs` re-arms an empty sword hand |
| G8 | Done | `thievery::Seers`: a villager or the watch on its beat sees. Question 3 answered: a witness keeps a face, the nearest scout weighs the chase (`thievery::Chase`), and a name is taken by catching the thief or by a witness knowing the face again |
| G9 | Done | `Terms.practice` |
| G10 | Done | `trade_level` on every profession; `every_trade_names_the_level_its_hands_work_at` holds it. Thievery is 0: no hand steals |
| G11 | Done | `#[require(Mending)]` |
| G12 | Done | `pack::spend` and `pack::dose` |
| G13 | Open | wanted first, then the rows it needs decided (below) |
| G14 | Done | `war.rs` holds `order.to` |
| G15 | Done | a lift spills |
| G16 | Done | `minions::fight` runs before `conduct::menaces`; `gather::hand_out` before `labour::look_for_work` |
| G17 | Done | `kit_out` gives a villager drinks; the stale comments are true again; the level gate is `ProfessionDb::short_of` at both ends; a gathering row names no haste (`no_gathering_names_a_haste`), since blows pace it; `grow-wheat` is gone to `sow-crop`/`reap-crop`, and `grow-herb` and `catch-trout` stay drafts no unlock advertises (`every_unlock_is_an_action_of_its_trade`) |

### G1. Only a driven body gets anything from its blade

`blow_of` is `PLAYER.swing(armed)` and nothing else (`conduct/act.rs:135-138`).
A player's swing adds `sword.attack()` and `Sharpened` (`combat.rs:392-397`).
So a forged sword or a bound Edge does nothing on a companion until its owner
takes the keys, and a draught's edge does nothing on a body that drank it
undriven. Every scout and soldier hits as a level-nought adventurer with the
wooden sword, whatever its kit, and takes blows through `*sheet::PLAYER`'s guard
(`combat.rs:732-737`), not its row's.

- **Fix:** one `blow_worth(held, sharpened)` in `dim2.rs`, read by `throw` and
  `blow_of`. `Fighter` gains `Option<&Sharpened>`. No wire change.
- **Check:** a test beside `conduct`'s fights: one companion bare, wooden, iron
  and iron with Edge. Each `Landed.hurt` equals a player's swing in that kit.

### G2. A blow is measured three ways

A player's swing is `apart <= SWING_REACH`, 56 world pixels through the air, so
3.5 tiles straight up (`dim2.rs:1014`, `:1156`, `combat.rs:363`). Everything that
chooses a fight asks `Level::fights`, one tile of rise (`world/structures.rs:503`,
`:534`). A player on a stair top, a curtain wall or a bridge deck 1 to 3.5 tiles
up strikes a creature that will not take them up. A minion's first sight goes
through `near`, which asks (`near.rs:206`), but a quarry it holds is not asked
again out to `MINION_FORGET` (`minions.rs:378-391`), and `land` checks only the
ship's rail (`combat.rs:564`). So a held shove passes a floor.

- **Fix:** `swing_lands` also asks `Level::fights`, so client and server stay on
  one rule, and `minions::fight` takes the `Levels` param `decide` has.
- **Check:** a player and a slime two tiles apart in height: the swing is
  refused. A minion a storey under a creature lands nothing. On the flat, every
  test in `combat.rs` passes unchanged.

### G3. A cast into one tile always lands the same catch

`pay_out` and `Earned::goods` both roll off `stone_roll(tile)`, which is a hash
of the tile alone (`world/props.rs:251`, `payout.rs:273`, `:83`). That is right
for a stone that goes. Water does not go (`gather.rs:272`), and a fisher's
`nearest_kept` finds the same tile while nobody else has it. So one tile is salmon only, or
salmon and trout, for ever, for a player and a fisher alike. `at_node("water")`
is also only ever `catch-salmon`: `catch-trout` (level 20) and `catch-shrimp`
name no `resource_node_ref`, so no body reaches them and a level buys no fish.

- **Fix:** roll a catch off the tile and a per-process catch count, in the one
  place `FISHING` is settled. The rows are a second MR (G3b): choosing a row by
  level needs `at_node` to hold more than one action.
- **Check:** `payout.rs:778` still passes. A new test: forty catches off one tile
  land trout near the row's 0.2, by player and by `goods`.

### G4. A swing and a shard disagree on who can be hit

`throw` names only players, companions and creatures, so a villager, scout,
soldier or minion cannot be struck (`combat.rs:271-282`). `fly` lands on anything
alive with health (`spells.rs:687`, `:761-772`), though its doc says it lands on
nobody a swing could not (`spells.rs:717`). Only one sanctuary exists, the origin
(`dim2.rs:1084`), so a player's shard hurts a villager in any town. Nothing
answers: no cry, no warrant, no watch, and the villager never mends (G11).

- **Fix:** one `open_to(from, target)` read by both. Whether it opens or closes
  those bodies is open question 1.
- **Check:** a test per body kind: a swing and a bolt agree.

### G5. Only players and companions have wind

`vitals::Bare` gives `Energy` to `PlayerId` and `Companion` only
(`vitals.rs:223`). `pay(None, _)` is true and `breathing(None)` is true
(`dim2.rs:1134`, `:1684`), so a scout, trooper or soldier runs and swings for
ever, under a comment that says "Paid for like a player's"
(`conduct/act.rs:579`). `job::work` never calls `blow_cost` at all, where
`labour::work` does (`job.rs:207`, `labour.rs:688`). A minion pays for nothing.
War Sim is where it shows: a fight has no tiring in it.

- **Fix:** pools for `Conduct` bodies of the realm, kept off the wire as `Fury`
  is for the reason at `vitals.rs:151-153`. `job::work` pays as `labour::work`.
- **Check:** a scout swings five times and is refused the sixth, then walks.
  Bench `moon run rareicon:game-soak` for the extra writes.

### G6. A minion answers to no rule of work

Past the level gate: no `Held::suits`, no `blow_cost`, no `care`, and no claim.
`labour` and `gather` build their claims from `Labouring` and `Job`
(`labour.rs:417-421`, `gather.rs:131-135`), and `Felling` is in neither, so a
minion and a woodcutter swing at one tree, which `labour.rs:415` says the claim
exists to stop.

- **Fix:** `a_tree` takes the `fit` closure `look_for_work` builds, and `Felling`
  joins both claim lists. Tools are open question 2.
- **Check:** a minion of a level-nought owner leaves an elm and fells an oak. A
  felled tile is off a companion's list.

### G7. The watch never gets another sword

`act` wears a scout's sword (`conduct/act.rs:398`), and a blade worn through is
gone (`tools.rs:152`). `Wearing` is written only at the spawn (`squads.rs:226`).
`rise` restores health and place (`session.rs:376-381`), and `upkeep` offers
healing and storage only. On a long-running server a town's watch goes to bare
hands one by one, until a restart or a place streaming back re-arms it. A villager re-arms from its
workplace (`tools.rs:120`).

- **Fix:** a `Keeps` body with an empty sword hand is bound for its hall and
  takes one from stores by `take_up`, the villager's own rule.
- **Check:** a scout whose sword broke walks to its hall and comes back armed.

### G8. The watch is a zone, not a body

`Marks` is `With<Dweller>` (`thievery.rs:172`), so a scout at a thief's elbow
sees nothing. Naming asks `watching(at)`, a post's sight (`world/watch.rs:72`),
whether any scout stands there or not. A warrant shuts shops and doors
(`estate.rs:198`, `stow.rs:1147`), and no `Conduct` reads one. Only players
steal, and only villagers are marks.

- **Fix:** `Marks` takes `Posted` too. Whether the watch comes for a named thief
  is open question 3.
- **Check:** a lock picked beside a scout with no villager near is `Noticed`.

### G9. Thievery keeps its own idea of a level

`Terms` copies `required_level` and XP. `surplus` and `SURPLUS_MOST` are a
private "what standing past it earns". A level-99 thief earns a simple lock's
full XP, held back only by `Cracked` (`thievery.rs:90`). The purse has no such
check beyond the pace.

- **Fix:** `Terms` holds a `Practice`, `pay` goes through `practice.xp`, and
  outgrown levels go on the six rows. Run `cargo test -p kbve-registry`.
- **Check:** `practice.rs`'s shape: a commoner's purse teaches nothing past its
  row. The rule in `no_gatherer_is_left_with_nothing_to_learn_from` extended to
  thievery.

### G10. A trade makes what no level of its reaches

`trade_level` exists on fishing, mining and woodcutting only. A smith makes
`iron-sword` (`forge-iron-sword` asks 14), a forager `cornflower` (5), a
physician `antidote` (5), none with a level or a tool in hand. `Made::settle`
asks nothing (`world/make.rs:226`). Players see only the shelves.

- **Fix:** `trade_level` on every profession a row makes by, and a table test
  that each `makes-` item's recipe is within it. Tools for makers wait on open
  question 4.
- **Check:** the new test, beside `a_trade_reaches_every_stone_and_tree_it_worked`.

### G11. A villager's wounds stay

`put_up_at` gives no `Mending` (`villagers.rs:462-481`), and `mend` requires it
(`vitals.rs:90`). The spawn's own comment says "a real body like anybody's". Same
for crew and minions. `mend` also runs everyone at the adventurer's rates
(`vitals.rs:99`), a stated rule and not a gap, but a row's `hp_regen` goes unread
there.

- **Fix:** `#[require(Mending)]` on `Dweller`, `Crewing` and `Minion`'s spawn.
- **Check:** a hurt `Dweller` heals over a test's minute.

### G12. A body nobody steers drinks and never eats, and a pour feeds the giver

`first_drink` is `mends`, which is `DRINKS` only (`world/items.rs:253`). Cooked
food in a companion's bag waits for its owner's sip. And `tend_the_downed` and
`tend_the_hurt` call `sip` on the tender (`tend.rs:145`, `:224`), so `Sipped`,
`Fed` and everything in `take_effect` (`pack.rs:124-163`) land on the one
pouring. Only the health is carried across.

- **Fix:** split `sip` into spending and dosing, and dose the patient. `first_drink`
  falls through to `swallowed` food.
- **Check:** a companion at 30% with only roast meat eats. A poured draught's
  `Fed` is on the patient.

### G13. Nobody but a player enchants

Rule-level, not visible. Sigils reach the world only from a player's lectern.
**Fix** when wanted: `makes-sigil-of-the-edge` and `makes-1` on the priest's row,
which already `works-at-lectern`, so `inputs_of` finds `scribe-sigil-of-the-edge`
with no Rust. Other rows must move with it, or tests fail and the scribe idles:

- Enchanting's `trade_level` is 5 and the scribing asks 20
  (`a_trade_reaches_everything_it_makes`). Raise the trade, which only villagers
  read, or lower the scribing for players too.
- The sigil's `buy_price` 300 is its ruby (240) and two rune-ash (30)
  exactly (`every_trade_sells_what_it_makes_for_more_than_goes_into_it`).
- No row makes or sells rune-ash (`break-down-gear` is a player's), and
  whether a miner's mine-head ever holds ruby for a porter to bring is unread.
  A supplier, or `uses-nothing`, which makes a sigil from no gem.

The sigil also needs a row that sells or uses it
(`everything_a_trade_makes_goes_somewhere`). Binding stays a player's:
`craft::bind` wants a `Wardrobe`.
**Check:** `made_by_a_trade(SIGIL_OF_THE_EDGE)`, and a release that carries the
roster change for server and web together.

### G14. A `March` is believed

`view::held` refuses a non-finite view and clamps it to the field
(`view.rs:29-33`). `march` takes `order.to` as sent (`war.rs:218`, `:115-121`), so
a NaN goes into `Posted` for `patrol` to walk by. War is hosted only, so the sender
is the host or a lobby friend.
**Fix:** the same `held` on `order.to`. **Check:** a test beside
`a_march_for_a_squad_you_do_not_own_moves_nothing`.

### G15. A full bag loses a thief's take

`hear_lifts` uses `take_in`, under "a full bag loses what does not fit, as a
gathering does" (`thievery.rs:529-532`). A gathering stopped doing that: `pay_out`
spills (`payout.rs:346`).
**Fix:** the same `into_or_over`. **Check:** a lift with a full bag leaves a
`Spill`.

### G16. Two pairs of systems meet by luck

- `minions::fight` writes `Shoving`, and `conduct::menaces` reads it. Both are
  `.after(NearSet)` in `NavSet::Decide` with no order between them
  (`minions.rs:139`, `conduct/mod.rs:305`). A tick's lag in `pressed`.
- `gather::hand_out` and `labour::look_for_work` each claim through `Commands`,
  with no order between them (`gather.rs:67`, `labour.rs:220`). Both can claim one
  tile on a tick both look.

**Fix:** one `.before`, and a shared claims resource written at the claim.
**Check:** bevy's ambiguity report for the schedule shows neither pair.

### G17. Doubled and stale, for one tidy MR

- One gate three ways: `may_work` (`payout.rs:464`), `Levels::may` (`:493`, pinned
  by `:723`) and the client's `lacks_level_for` (`game/scenery/spoils.rs:194`).
  `Recipe.required_level` duplicates `practice.required`.
- `Practice::from(NodeAction)` sets `haste: 0.0`
  (`crates/bevy_skills/src/practice.rs:92`), so
  `skin-hide`'s `haste_per_level` is unread.
- `grow-herb` asks 18 and `grow-wheat` 1, and no Rust reads either: the field's
  rows are `sow-crop` and `reap-crop`, and `deeds.rs:149` skips the node anyway.
- `conduct/mod.rs:4` says one system sets every goal. `beasts.rs:822` and `:881`
  write it too, safely (`brawl.after(decide)`), as `brawl`, `airdrop` and `labour`
  write `Conduct.can`.
- `kit_out` hands a villager or crewman the player's starting bag, wand and runes
  (`pack.rs:187-194`). Nothing reads them.
- Comments the day's landings left behind: `payout.rs:8` (nothing saved),
  `combat.rs:26` (minions have no `Health`), `combat.rs:18` (the arc is unchecked),
  `minions.rs:17-24` (mana unchecked; `OwedSummon` checks it), `spells.rs:717` (G4).

## Deliberate, not bugs

- A soldier never sleeps and never rises (`dormant.rs:45-47`, `session.rs:363`).
- A commander's body has `u16::MAX` health, "not yet out of the fight"
  (`war.rs:59-61`). War is hosted only, so it never reaches a save.
- `Warrants` are in memory (`thievery.rs:115`).
- A hosted world, War included, links no SQLite (`rareicon-persistence` line 33,
  `game` `Cargo.toml:139`, `:288`).
- A risen minion is lost on a restart (`rareicon-persistence`, "Open").
- A household eats by the clock (`rareicon-economy` item 7).
- `--features dev` is the client's old offline copy and drifts
  (`apps/rareicon/game/AGENTS.md`). `actor::duty` and the second `Garb`
  (`game/actor/attire.rs:590`) live there. Offline is the host, so a rule fixed
  above is fixed where it is played.

## Open questions

1. Should a player be able to hurt a villager, a scout or a soldier at all? If
   yes, assault wants a cry like theft. If no, `fly` closes up to `throw` (G4).
2. Is a minion its own tool? If so, say so in its row, and G6 ends at levels.
3. ~~Does the watch come for a named thief, or do warrants stay shops and doors?~~
   It comes, when the run is worth it; the name is what a catch earns.
4. Must a maker hold a tool? The smith has a forge; "tools in hand" so far means
   gatherers and farms (`docs/plans/rareicon-trades` item 6).
5. Do villagers ever learn? `Earned::goods` fixes them at `trade_level`. The user's
   rule reads as yes, the code as a stand-in. Nothing says when it ends.
6. Should a body's row set its blow and guard, as it sets its health? G1 fixes the
   kit; rows' `hit` and `armor` stay unread for anything but a creature.
7. Do only players steal? `rareicon-city-simulation` may want thieves in town.

## Not verified

- Nothing was run: reach in G2, the catch odds in G3 and every test named are by
  reading. G16's ambiguity is read off the schedule, not bevy's report.
- `Scout::kit()` was not read, so "no path to a mark" on the watch rests on no
  caller of `craft::bind` outside `finish_crafts`.
- Whether a `Took` for `Deed::Till` can pay twice before the worm's body clears
  (`ground.rs:245-265`, which pays before the level check). `reap` and `clear` in
  `beasts.rs` were not traced.
- `airdrop.rs`'s writes to `Conduct.can` and `.post` (`:475-482`) were not checked
  against `decide`'s order.
- `trips.rs`, `haul.rs`, `supply.rs` and `caravans.rs` were read only for the lines
  named; a body on a journey may meet these rules differently.
- `game/` was read for gates and `Stance` only. How far the offline copy has
  drifted was not measured.
- Whether G7's bare-handed watch is seen in practice depends on a sword's `life`
  against a server's uptime, which was not worked out.
