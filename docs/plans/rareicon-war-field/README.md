---
audited: 2026-11-26
status: partial
issues: [117]
---

# Rareicon — War Field

Tracked in #117.

The sequence that gives a War Sim battle real ground to fight on: stances, then
higher ground, then terrain. It turns #11, #12 and #13 into one build, and
leaves room for #14 (weather) and #15 (morale and flanks) without building them.
Parent plan: [`../rareicon-war-sim`](../rareicon-war-sim/README.md). Sibling:
[`../rareicon-war-orders`](../rareicon-war-orders/README.md) (#5, #6, #7), which
this plan builds beside; see [War orders](#war-orders).

Read from `origin/main` at `c6694055`. War Sim phase 2 was not on `main` or on
any branch I could see, so nothing here is checked against it; see
[Phase 2](#phase-2-and-pull-out). **Nothing was compiled or run.** A fact below
is what the source says. What the source could not settle is under
[Not verified](#not-verified).

**Built since (2026-11-17):** item 1 in part, as `docs/battledb`'s stance rows
for `SquadStance` (companion `party:` numbers stay constants), and item 3:
`docs/ruledb`'s `higher-ground`, read by `fight::height_share` in `land`.
Item 7 too: a woods flag per tile on `height::Patch` (three trees in a grove
cell and its eight neighbours), `docs/ruledb`'s `wood-cover`, applied in `near`'s
foe and prey asks and in a war's `spot`. Night (#14) shares `ruledb`'s `night`.

**Built since (2026-11-22, #60):** items 4 and 8 in their flat form. The
field is `docs/mapdb/war-field.mdx`, `type: 'field'` with a `field_layout`
(`FieldLayout` in `layout.proto`: a rectangle, a line per side, `fords` and
`woods`), read strictly by `kbve-registry` and by `rareicon_world::field`.
`war::field()` and `front_of` read it, and `CLEAR` and the ring search are
gone. The row sits where the search used to land, so the ground is the same.
Its rectangle is the row's for trees (`props::tree_at` grows one in every
cell of a wood and none elsewhere on it) and a ford is waded at
`field::FORD_DEPTH` through `wade::sounded`, with an earth bank in
`terrain::dirt_shape`. A ford is not `terrain::is_water`: water is below
every level, and counting it there pulled the field's level-3 ground down
round the ford. No terraces yet, so no relief; that half of item 4 (the
`Held::rows` and `by_a_way` seams) is still to build. PROTOCOL_ID moved to
`…0051`.

Short paths are under `apps/rareicon/server/src/`, except `dim2.rs`
(`crates/mmorpg_net/src/`), `shard.rs`, `wade.rs` and `host.rs`
(`apps/rareicon/game/src/`), and these, under `crates/rareicon_world/src/`:
`drainage`, `height`, `laid`, `plateau`, `settle/network`, `settlement`, `squad`,
`stance`, `structures`, `terrain`. A `route.rs` is always the `rareicon_world` one,
and a `spells.rs` the server's unless it says otherwise.

## Where things stand

### The tickets, checked

| Claim | Verdict |
| --- | --- |
| `Level.height` counts only built things (#12) | **Holds.** `elevation` (`crates/rareicon_world/src/structures.rs:446-470`) asks the car, deck, `house::height`, `curtain::height` and `bridge::height`. None reads terrain. A dug pit (`settlement.rs:1680`) is a third height, and reaches neither `Level` nor `height()`. |
| Bolts die at a change of level (#12) | **Holds, and goes further.** `breaks` is `route::blocked` (`rareicon_world/src/spells.rs:174`, `route.rs:125-134`), which also stops on any unwalkable tile. Rim and face are unwalkable, so **dropping the level test alone frees no bolt**: it dies on the rim instead. The hit test runs first (`spells.rs:750-789`), so a body within the shard's 16 px girth is still struck on the step that crosses. |
| Soldiers lack ASSIST, so `Stance` never applies (#11) | **Holds.** `fighter` grants FIGHT and TEND (`conduct/mod.rs:216`), `war.rs:152-160` keeps that, and only `STANDS_BY` (`labour.rs:296`) adds ASSIST. More: `decide` never reads the `Stance` component. It infers one from `style` (`conduct/mod.rs:598-601`). The component is read at `labour.rs:339`. |
| `clear` leaves the field flat (#12) | **Holds.** Any two neighbouring tiles of different level make the lower one rim unless it is a stair or road cutting (`height.rs:394-401`). `clear` wants every tile walkable (`war.rs:76-82`), so every level boundary inside the field would have to be stairs or road. |
| #11's table: Defensive is Close with a short leash, Hold is new | **Wrong against the code.** A Defensive companion *is* `Style::Hold` (`labour.rs:339-342`, `stance.rs:88-91`, `conduct/mod.rs:599`). #11's Hold already exists under that name, and #11's Defensive is the new one. Built as tabled, companions change or two stances share one name. |
| A stance is a row of `Conduct` values (#11) | **Has a gap.** `casts` needs `Style::Cast` (`conduct/act.rs:207-211`), and a mustered squad takes each body's style from its row (`squads.rs:92`, `war.rs:154`). Rewriting `style` to Hold takes a mage's wand away. |
| A Hold soldier stays marchable in a fight (#11) | **Reads true,** by `squads.rs:288` and `conduct/mod.rs:241`. Still needs its test: `act` zeroes velocity on the same body (`conduct/act.rs:536-539`), and I did not trace which wins. |
| The rim is inside `GUARD_REACH`, so a blow crosses a lip (#12) | **Wrong for bodies under `Conduct`, and worse for players.** Each body stands `FEET` (3.5 px) off the rim, so centres are 16 + 7 = 23 px apart, past 22. A player's reach is `SWING_REACH`, 56 px (`dim2.rs:1009`, `dim2.rs:548`), which clears a rim and a one-level face (32 + 7 = 39). So a player on a lip can strike what cannot strike back. Diagonal edges are not measured. |
| A two-level gap is possible at a lip (#12 Q3) | **Wrong, from reading.** `one_step` holds every cell within one level of its neighbours, diagonals included, and runs last (`plateau.rs:316-327`, `plateau.rs:8-10`). |
| Does `actor/vitals.rs:555` still run alone? (#12) | **Settled.** `default = ["host"]`, so playing alone is the server in-process, and the build without it is "kept for nothing but bisecting" (`apps/rareicon/game/Cargo.toml:249`, `:287`). No plan item touches `strike`. |
| Pace may ease with `water_depth` (#13 Q3) | **Wrong input.** `wade.rs:84-87` and `terrain.rs:630-631` both say that field jumps several tiles where it flattens. `from_the_bank` is the stable measure, and the client's depth already uses it (`wade.rs:98-99`). |
| Pace and cover are footing rows, so bake `docs/tiledb` (#13) | **Half right.** `tiledb` is unbaked (no data file). But cover comes from trees, which are not a footing, and pace needs one number, not a table of art rows. See [Row homes](#row-homes). |

### Two more things the tickets miss

- **A caster does not know about the lip.** `act.rs:552` looses with no test of
  the line, and `Level::fights` ignores terrain, so a mage below a lip stands at
  `CASTS_FROM` and spends mana on shards that die at the foot.
- **A march can name rock.** `in_line` spreads squads 64 px apart across the
  order (`war.rs:106-109`) and nothing checks the spots. On a flat field that is
  harmless. With relief, one line can straddle a lip, or a spot can be a face.

## The field: how a battle gets relief

`clear` needs replacing, and #12 Q7 asks how. The answer also has to be the plan's
"one format from the first hand-made map" (phase 6).

| Option | For | Against |
| --- | --- | --- |
| A. Loosen `clear` | No schema | Unauthored ground, so nobody chose what the fight is about. Moves with every terrain change. Spawn tiles and the way between the lines stop being guaranteed, so each needs a new test. A costlier ring search, and no map format at the end of it. |
| **B. A new `field` row in `docs/mapdb`** | Authored and stable. Reuses the terrace machinery already in `drainage::held_level` (`drainage.rs:1519`). Is the first map in the one format. `field()` becomes a lookup with no search. | Ground changes in the realm, so both ends need it in one cut. Needs a survey for a site. |
| C. A `type: 'settlement'` row with terraces | Least schema | `settlements()` is named 151 times across the crates, among them the road net (`settle/network.rs:480`) and squads (`squad.rs:214`). A field would pull roads to itself and join the realm's tables. |
| D. A per-match ground layer | Own terrain per match | Levels are process statics (`plateau.rs:69`, `drainage.rs:1596`) and a host's two ends share them. It also breaks one rule across both worlds, which #13 already rejects. |

**Recommendation: B.** A field row is `SettlementLayout` without the town: the
same placement, terraces, grounds and props, plus where each side stands.

```yaml
type: 'field'
field_layout:
    placement: { mode: 'fixed', x: 0, y: 0 }   # site from the survey in item 4
    width: 64
    depth: 48
    terraces:
        - { x: 0, y: 0, w: 64, d: 48, level: 1 }
        - { x: 24, y: 8, w: 24, d: 32, level: 2 }
    grounds:
        - { kind: 'lane', x: 34, y: 4, w: 4, d: 8, name: 'the way up' }
    lines:
        - { side: 0, x: 8, y: 24 }
        - { side: 1, x: 56, y: 24 }
```

Only four places see it: the bake, a new `settlement::fields()`, `Held::rows`
(`drainage.rs:261`, which needs just bounds, openings and terraces), and
`by_a_way` (`plateau.rs:628`). The last one makes a lane over an edge an authored
stair. Without it a flight falls where the roll puts it (`plateau.rs:619-622`).

What a row must obey, all from `plateau.rs`:

- Edges on `CELL` lines, 8 tiles (`:29`), so the row's origin too.
- A raised place at least `WIDEST` cells across, 24 tiles (`:32`).
- A hollow at least two cells.
- One level per step.
- Seven straight tiles of edge for a flight (`:527-530`).

A held row also grows no ponds (`terrain.rs:439-440`), and it cannot place trees,
so a field has no ford or wood of its own until item 8.

Workshop maps stay open: the format is proto bytes, but `held_rows` is baked at
start-up. See [Open questions](#open-questions).

## Row homes

`docs/battledb` stops being a working name: war-orders item 5 builds it, with
`array` and `drill` rows. Stances join it as a third kind of row. The shares do
not, because they reach every body, not only a battle: a pond slows a player on a
walk.

| Table | Row | Holds |
| --- | --- | --- |
| **`docs/battledb`** (war-orders item 5) | One `stance` row per `Stance` | A `squad:` block (style, notice, leash, answers, lets_go, cast_leash, tends) and, where a companion may take it, a `party:` block (joins_in, answers_to, lets_go, assists_within) |
| **`docs/ruledb`** (new) | One per rule | Named shares, `more` and `less`: `higher-ground`, `wading`, `wood-cover` |
| `docs/mapdb` (existing) | One per field | `field_layout` |

`docs/tiledb` stays an art catalogue, and #13's water `collides` question stays
open. #14 and #15 add `ruledb` rows (`night`, `fog`, `rear-blow`) rather than
tables. Row shape and field names are this plan's; change them if a row reads
badly.

`docs/ruledb` is new, and touches what `4bb13154` touched: `schemas/proto/kbve/<table>/v1`,
`crates/kbve-proto/buf.gen.yaml` and `src/gen`, `crates/kbve-registry`
(`src/<table>.rs`, `lib.rs`, `main.rs`, `moon.yml`, `data/`),
`packages/proto-zod` (`codegen/generate.ts`, `config/`, `src/`), and
`apps/kbve/web/src/lib/external-docs.mjs`.

## Work, in order

Each item is one MR. Share values are starting points, not findings. Every item
adds `moon run rareicon:server-test`. An item that edits rows adds
`cargo test -p kbve-registry`.

| # | Item | Wire | Cut |
| --- | --- | --- | --- |
| 1 | Stances are rows | None | Any |
| 2 | A squad takes a stance | `TakeStance`, new `Stance` value, `Soldier` field | **One** |
| 3 | Striking down lands harder | None, server only | Any |
| 4 | The field is a row | Ground, both ends | **Two** |
| 5 | What crosses a lip | `breaks`, `swing_lands`, both ends | **Two** |
| 6 | Water slows every body | The walk, both ends | **Two** |
| 7 | Woods hide a body | None, server only | Any |
| 8 | A field paints ford and wood | Ground, both ends | Phase 6 |

PROTOCOL_ID moves once per cut, not once per item. Keep `main`'s number if it is
already past the last shipped one. Cut one shares a number with phase 2, or with
war-orders' stage three, whichever is unshipped when item 2 lands. Items 4 to 6 share cut two only if they land before the release; one
released between them takes a new number, and nothing else breaks.

### 1. Stances are rows

Add `aggressive` and `defensive` rows to `docs/battledb`, and make `stance.rs` read
them. If war-orders item 5 has not landed, this item builds the table, by its recipe. `JOINS_IN`, `ANSWERS_TO`, `LETS_GO` and
`ASSISTS_WITHIN` become row reads (`stance.rs:12-31`, used at
`conduct/mod.rs:630`, `labour.rs:310-311`). `CHASE` (`war.rs:42`) retires into
`aggressive`'s `squad:` block with today's numbers: notice 128, leash and answers
480, lets_go 48. War-orders puts `chase` on its `drill` row; one number needs one
home, so `drill` keeps the gap and drops `chase`. No behaviour moves.

**Check:** every test in `stance.rs` passes unchanged, plus a registry test
pinning the rows to today's constants.

### 2. A squad takes a stance

Keep one `Stance`. Add **one** value, not two: a new `Guarding` (Close, short
leash, comes back to its post) appended after `Aggressive`, so existing values
keep their place. `defensive`'s `squad:` block is #11's Hold; a row's `name` is
what a commander reads. Soldiers stay without ASSIST: `calls` scans every brawl
for every body (`conduct/mod.rs:626-632`), which does not hold at hundreds.

- **Wire:** `TakeStance { squads, stance }` beside `March` (`dim2.rs:842`), and
  `stance` on `Soldier` (`dim2.rs:835`), which already replicates, so a client
  can draw it. Not `Stand`, which is war-orders' `Orders` kind.
- **Per squad, not per banner.** War-orders puts a stance beside `Orders`, which
  sit on the `Banner`. #11's point is one squad playing differently from the squad
  beside it, and a squad changes banners on any partial march. So it stays on the
  bodies, and banners never touch it.
- **Server:** a pass beside `march` in `war.rs`, through the same per-squad gate,
  rewrites each body's `Conduct` from the row. It is a one-off pass
  over one squad, so `decide` reads what it reads today. That settles #11 Q2. `rise`
  skips soldiers (`session.rs:363`), so there is no replacement body to catch up.
- **Casters:** a `Style::Cast` body keeps its style on every stance and takes
  `cast_leash` instead of `leash`, which answers #11 Q3. On `defensive` that is at
  most `CASTS_FROM`, so it fires from its spot.
- **Tending:** `tends: false` on `defensive` clears `Can::TEND`, or Tend pulls a
  held body up to 160 px off its spot (`conduct/mod.rs:733-735`).
- **Companions:** `hear_stances` (`companions.rs:318-328`) takes any value off the
  wire, so it refuses a row with no `party:` block. `Stance::next` stays two-valued.
- **Client:** one key per stance in `net/war.rs`, and a mark in `draw`.

**Check:**

- A `defensive` soldier ignores a slime three tiles off and strikes one at arm's reach.
- An `aggressive` one goes for it.
- A `guarding` one takes it and comes back.
- A caster on `defensive` still casts.
- A companion refuses `Guarding`.
- A held soldier in a fight obeys a march, or the test records that it does not.
- `BENCH_SCENARIO=battle BENCH_N=400 moon run rareicon:server-bench` before and after, at a doubled `notice` too (#11 Q5).

### 3. Striking down lands harder

Add `docs/ruledb` with `higher-ground` (`more: 1.25`, `less: 0.8`), and
`fight::height_share`. In `land` (`combat.rs:466`), scale `blow.hurt` before
`taken_through` (`combat.rs:513`).

- **Read at the blow, not on `Level`.** This departs from #12: read both bodies'
  `Position` and ask `laid::height`, falling to `height::height` only where
  `plateau::levels_worked` says the chunk is done, else no share. That costs two
  lookups per landed blow and nothing per tick. `Level` is copied into every
  `near` snapshot (`near.rs:106`, `:117`), and its upkeep was once the dearest
  thing on the server (`combat.rs:70-75`). It also covers minions, which have no
  `Health` and so no `Level` (`combat.rs:134`).
- **Higher or lower, not a count.** Cliffs are one level, and a bolt across two
  terraces should read the same.
- **No share** on a body's own venom (`blow.from == blow.on`), when `from` is gone,
  or when either body is off `Storey::GROUND`. `Level.height` and
  `FIGHTS_WITHIN_RISE` stay as they are.

**Outside War Sim:** `land` sees every blow, so this reaches everyone from day one.
A player on a stair's top step hits a slime harder and takes less from it. A town
watch on a terrace strikes down on what climbs to it. The guardian's breath
(`watch.rs:144`) and a creature's bite follow the same rule. Numbers on screen come
from `Health` drops (`net/felt.rs`), so no client change.

**Check:** a test in the style of `combat.rs`'s `arena`: harder from above, softer
from below, equal on one level, unchanged for venom. Bench `combat::land`.

### 4. The field is a row

Add `type: 'field'`, `field_layout`, `fields()`, and the `Held::rows` and
`by_a_way` seams. Write the first row, and make `war::field()` read it.

- **Site:** a throwaway test prints where `field()` lands today, its level, and
  whether any `beside_road` tile is inside. Put the row there, since that ground is
  known clear, with the base terrace at its level.
- **`war.rs`:** `CLEAR` and the ring search go. `clear` survives as a test that
  each line's ground is walkable and off settlements and sanctuary. Sides spawn
  from `lines`. `host.rs:205`, `:434` and `:442` keep calling `field()`.
- **Marching:** `send` snaps to walkable ground, and a line keeps to the level
  clicked. That goes in `in_line`, or in `rareicon_world::array` once war-orders
  items 6 and 7 replace it. It also answers that plan's open question 4.
- **Routes.** Relief is what turns an army into routed walkers. Only a blocked
  walker spends `Routes`, and `blocked` is true across any level, so a flat field
  costs nothing and this one does. War-orders' sum puts the cliff at 32 live goals.
  Item 4 works at the first battle's six squads, but the field does not hold at
  hundreds until that plan's items 8 and 9 land.

**Check:**

- The field holds two levels and at least one flight.
- A route runs between the lines.
- War-orders' `BENCH_SCENARIO=march` run (S2) on this field, spreads and give-ups counted.
- The registry refuses an off-grid terrace.
- A march clicked on a face lands on walkable ground.
- `height()` and the road net are unchanged past `HOLD` tiles out (`drainage.rs:180`).
- A full astro build passes, since a new `type` and key reach the site's schema.
- `an_army_marched_into_the_horde_fights_it` passes (`host.rs:426`).
- Play: squads fight at a stair on a host.

### 5. What crosses a lip

Bolts go down, not up, and steel does not cross at all.

- **`spells::breaks(began, was, now)`** stops calling `route::blocked`. With
  `flown` the level at `began`, a tile stops a bolt when
  `height(tile) > flown`, or `height(tile) == flown` and it is unwalkable, or
  something built or a gate mound is there. On one level that is what `blocked`
  says today, so flat behaviour holds. Walkers keep `blocked` unchanged.
  `bolt.began` exists (`spells.rs:165`). The client's `Shard` gains its origin
  (`shard.rs:58`, `:237`). Update the test callers at `spells.rs:918`,
  `shard.rs:441` and `:452`.
- **`spells::reaches(from, to)`** walks `breaks` by the tile, up to 14 samples, and
  `casts` asks it only when a cast is due (`act.rs:552`). A mage with no line closes
  as anybody does, by the stair.
- **`swing_lands`** (`dim2.rs:1151`) refuses a blow whose line crosses rim or face
  off a flight, for every body. Without it, item 3 pays a player for a blow nothing
  can answer. Both ends run it, and it is asked only of a thrown strike.

**Outside War Sim:** a player on a plateau can shoot what is below and be shot only
from level ground, and a creature's bolt obeys the same rule. Check that a creature
shot from a height routes up or lets go and mends (`conduct/mod.rs:291`), rather
than standing to be shot.

**Check:**

- A bolt flies off a plateau on all four sides and past a face.
- A bolt from below dies at the foot.
- A flat line breaks exactly where it did.
- A caster with no line spends no mana.
- A player's blow over a rim is refused, and on a flight it lands.
- Measure a mage line on a height against a melee line below (#12 Q5).

### 6. Water slows every body

Add a `wading` row (`less: 0.6` at full depth). Move the client's depth rule
(`wade.rs:87-99`: `wet_at`, `from_the_bank`, `SHELVES_OVER`, the deck and footway
exemptions) into `rareicon_world`, so what is drawn and what slows are one rule.

Add a depth byte to `Patch` (`height.rs:1005`), filled on the worker. A chunk not
laid is answered by the same function, as `laid.rs:9-10` promises, so both ends
agree and #13 Q1 needs no special case. This reads no `Footing`, which keeps trails
and road-laying out of the step and answers #13 Q2 by not asking. Easing with depth
avoids a sharp step (#13 Q3).

Apply it at `dim2.rs:1616-1620`, `walk.rs:198`, and the two beast steps
(`navigate.rs:516`, `:563`). A body on a deck is exempt, as in `crossing`.

**Outside War Sim:** every pond and river slows every walker. That is the point, and
it is the first time a player feels this plan.

**Check:**

- A pond takes longer by the share, and a deck does not.
- Player and server walkers arrive alike.
- A laid chunk answers as the slow path does (extend `a_laid_chunk_answers_as_the_noise_does`).
- `moon run rareicon:web-e2e-netplay`, counting rollbacks.
- `moon run rareicon:game-soak`, since the predicted walk gains a lookup.

### 7. Woods hide a body

Add a `wood-cover` row (`less: 0.5`) and a grove byte on `Patch`, counted from
`tree_at` on the worker. Apply it in `Batch::nearest` (`near.rs:197-200`): a target
in a wood is noticed only inside `within` times the share. The lookup happens on the `near`
worker, so nothing new is copied on the frame thread or kept on a body.

Foe and prey asks only, never `downed_mate`. Cover works on what `Conduct` notices;
a human still sees every body in its cells (`sight.rs:1-4`), which belongs to phase
3 and #8. A player in the trees is harder for a slime to find, and a felled tree
stays cover until its chunk is worked again (#13 Q8, accepted for now).

**Check:** the same foe at the same distance is taken up in the open and not in a
wood, for a soldier and a creature. Bench `near`. Time to first blow with and
without it (#13 Q7).

### 8. A field paints ford and wood

Add new `GroundKind` values, read by the item 6 and 7 bytes and by `tree_at`. This
is #13's option B done as paint on the same rule. `Lay::Water` is no ford: nothing
stands on it but a bridge (`layout.proto`, `GROUND_KIND_WATER`). Build it with phase
6, or sooner if a field wants one. It is listed so items 6 and 7 do not hard-code
natural ground.

## War orders

That plan moves `march`, `in_line` and `send` under a `Banner` from its item 7. Where
the two meet:

- `docs/battledb` is one table. Whichever plan needs it first builds it.
- Its anchor writes squads' points through `send`, so a stance's `Conduct` is
  untouched by marching.
- Item 2 needs nothing of the anchor, only the per-squad gate its item 7 assumes
  from phase 2.
- Its item 8 leaves fighting bodies out of an anchor's wait and assumes they rejoin
  on their own. That rests on the pull-out below and, for a held squad, on what item
  2's test finds.
- `WarRoll` (its item 12) could carry a squad's stance. `Soldier.stance` stays,
  because a commander reads it from what is on screen, and cut one comes first.

## Phase 2 and pull-out

Re-read these before each item, since phase 2 is landing in the same files:

- `Side` (`conduct/mod.rs:85`), and `is_realms_enemy` in `open` (`:542`).
- `foe` and `Prey` in `near.rs` (`:240`, `:335-339`). Item 7 touches `nearest`.
- `bolt.realms` and the hit filter in `spells.rs` (`:759`). Item 5 touches only
  the `breaks` line.
- `march` and `tally` in `war.rs`. Item 2's order takes phase 2's ownership filter.
  Item 4's `lines` carry a side for its enemy army.

**Pull-out-of-a-fight on order** landed in `e2db8a75` as `Goal::March(spot)`, set
by `Conduct::march` from `take_order` in `war.rs`, and is not an item here. Where
it meets stances:

- **It is an order, not a stance.** It sits above `at_grips` in `decide`, or a
  soldier with a foe at arm's reach never leaves.
- **It holds off `fights` until arrival**, and ends if the walker gives up. A
  stance must not retake the foe while a march runs.
- **The general only orders out soldiers beyond `CHASE`** of their spot. It orders
  again every six seconds, and pulling everyone would stop its army ever striking.
- **`send` moves `Posted`, not `conduct.post`** (`war.rs:111-117`). Only patrol
  moves the post (`squads.rs:310`), and it skips a body that walks itself. Set
  `post` at the order, or a stance's leash measures from the ground just left.
- **The Hold gap closes with it.** Item 2's test records today's behaviour. Once
  pull-out lands, a held soldier should leave by that arm, not by being walked off
  by its beat. Whichever lands second updates the test.
- **A march beats muster until arrival.** A held squad under half falls back once
  it arrives, or a weakened squad would never reach the order. #15 owns changing
  that.

## Room left for #14 and #15

- **#14:** `Batch` can carry one share for the hour, multiplied with cover where
  item 7 applies it. `field_layout` can gain an hour and a forecast. `wading`'s rule
  can take wetness, which is how mud arrives.
- **#15:** `fight::height_share` is where a rear term joins, one read per blow. A
  stance row can gain steadiness. `Muster`, and `Home` staying where a squad
  mustered, are left alone.

**Left out:** Skirmish (#11 Q4 needs measuring first, and is one more `Stance`
value and row), a stance that changes damage (#11 option C), and notice lengthened
by height. That last one is #12 option B's other half: there is no line of sight to
build on, and it is what would justify terrain level on `Level`.

## Open questions

1. A field in the realm is ground a player can walk onto. Is that wanted, or should
   a field row sit far from any road? Item 4 assumes a player may find it.
2. How does a commander see level and stance at a glance at hundreds of bodies (#11
   Q6, #12 Q4)? There is no screen offset. Decide before cut two ships.
3. Workshop maps need `held_rows` to take a row that was not baked, chosen before
   the first chunk is worked. Phase 6 decides that; this plan only keeps the format
   proto bytes.
4. Is refusing a blow over a lip right for play, given a town's terraces? If not,
   item 3's share needs another answer to the unanswered blow.
5. Agree with #8 and #10 what an outrider does under a stance before more rows are
   written, as #11 asks.
6. War-orders and this plan disagree on two small things: where a stance sits
   (banner or body) and which row holds `chase`. Items 1 and 2 take the body and the
   stance row. Whoever owns that plan should confirm.

## Not verified

- **Nothing was run.** No test, bench or build. Every share is a guess, and #11 Q5,
  #12 Q2 and #13 Q4 stay unanswered until items 2, 3 and 6 measure them.
- **Phase 2** was unseen. Item 2's order and item 4's `lines` assume it keeps
  `Soldier` and `march` recognisable.
- **Where `field()` lands, and what level it is on.** Item 4's survey finds out.
- **A terrace row outside a town.** Rows with `terraces` today are towns and a dock.
  That a lot-less `Held` lays out cleanly, and that `beside_a_row`
  (`drainage.rs:1590`) and the river's giving way behave, is untested.
- **Which wins on a held soldier in reach:** patrol's ask or `act` zeroing velocity.
- **The 23 px across a rim** assumes every walker keeps `FEET` of it, as `slide` does
  (`height.rs:411-420`). Server walkers go through `route::stride_seen`, which I did
  not read. Diagonal edges were not measured.
- **Whether a squad's rows include a caster** in every war. `style_of` allows it, and
  `conduct/mod.rs:148` speaks of the watch's magi. I did not read `docs/npcdb`.
- **`pond_level_with` reaches `river::edge`.** I did not trace whether that can lay
  roads, which item 6's slow path depends on staying clear of.
- **`tree_at` as a worker pass.** Its cost per chunk (item 7) is unmeasured, and #13
  calls it the dearest question in `props.rs`.
- **Whether `Biome::Forest` has more trees.** `props.rs` has no biome reference, which
  agrees with #13, but nothing was counted, so item 7 may find few woods to hide in.
