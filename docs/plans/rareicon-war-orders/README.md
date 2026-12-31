---
audited: 2026-11-26
status: partial
issues: [52]
---

# rareicon War Sim: orders and shape

Tracked in #52.

From a drag-select to an army that holds its orders and its shape. This turns
issues #5 (selection, whole-army orders), #6 (standing orders) and #7
(formations, split, rejoin) into one sequence, and leaves the seams #8, #9, #10,
#11 and #15 build on. Phases are `docs/plans/rareicon-war-sim`'s.

Read from `origin/main` at `7a3dc28e`. **Nothing here was run**: no build, no
test, no bench. Sums are worked out from the constants in the code and say so.
Short paths: `server/` is `apps/rareicon/server/src`, `game/` is
`apps/rareicon/game/src`, `world/` is `crates/rareicon_world/src`.

**Phase 2 and sight-following-the-view are not on `main` at that commit**:
`server/war.rs` has one commit, `0520dc59`, and the remote holds only `main` and
`claude/ds-vote`, which by name is neither (not opened). This plan designs on top
of them from the tickets' description. Before starting
item 7, re-read `war.rs` on both ends and settle "What this needs from phase 2".

**Built since:** item 6 (`rareicon_world::array`, its ranks reaching down to each
soldier, used by muster, `obey` and the general), most of item 3 (shift, groups,
the whole-army key; no double tap) and item 4 in a cheaper form than planned: one
mesh of rings in `game/net/war_marks.rs`, a ring a soldier, no node at all.

**Built since (2026-11-06), and where it left this plan:**

- Orders are per squad, on a `Regiment` on the squad's entity, and not on a
  `Banner`. No anchor walks, so nothing yet needs a banner, and items 7 to 10
  still stand: a banner goes over regiments when an anchor comes.
- The gate is `war::deaf`, every order's, a link's or the marshal's.
- Item 11's `Halt` is `WarWord::Hold`, and `TakeStance` is `WarWord::Stance`, in
  one `WarOrder` message beside `March`. `queued`, `array` and `facing` were not
  built.
- Item 12's `WarRoll` carries generals and squads, at `TALLY_EVERY`, to the owner
  only. "What it is doing" is not in it yet. `E` still reads squads seen.
- war-field item 2 is built with a change: a new `SquadStance`, not a value added
  to `Stance`. `Stance` is a companion's, saved with it and tied to a line, and
  a squad has no line to leave. It also spares `hear_stances` a refusal. No
  `Soldier` field either: `WarRoll` says what stance a squad is in.
- `docs/battledb` holds one row per `SquadStance`, read by `SquadStance::drill`.
  Each shape's gap between squads is its own row (`line`, `column`, `wedge`),
  and a squad's file and depth are the `drill` row, each read once by `array`.
- A stance decides what a squad goes for, in `war::aim_of`, once for the squad.
  A soldier is `Style::Hold` for good, or `Style::Cast`: it strikes what its place
  brings it to and never chases, so a squad keeps its shape in a fight. That is
  a different split from war-field item 2, where a stance rewrites each body's
  ranges. `CHASE` is the aggressive row's `leash`.

**Built since (2026-11-17):** items 7 and 8 in a smaller form. A march at least
`battledb`'s `march.shortest` long raises a `Banner` (server-only entity: side,
squads with their dealt places, a walking point, the goal). Squads form up round
the army's middle, and the point walks at `march.pace` while `march.ready` of the
bodies that keep up are within `march.near` of their places, sending each body on
a tile at a time. After `march.waits` seconds held, it sends everyone straight to
the goal. A word other than a stance takes a squad out of its banner. There is no
`Orders` queue yet (item 11), no narrowing at gaps (item 10), and the walking
point goes straight, so a cut-off body is left to `place`'s drawing in and its own
routing (item 9). No `BENCH_SCENARIO=march` run yet.

Item 11 in part, on `PROTOCOL_ID` `...004A`: `March` carries `queued` and a
`Shape` (line, column; `rareicon_world::array`). Shift with a right click queues a
march on the banner whose squads are exactly those named; any other queued order
goes at once. A banner turns at each goal and re-deals its squads. `march.queue`
caps the queue. `F` flips line and column. No `facing`, no `Halt`, and no parting
a banner for a queued order on part of it.

**Built since (2026-11-18), on `PROTOCOL_ID` `...004D`:** item 10 and the rest of
item 11. A line's banner walks as a column while more than a quarter of its
front, here or a squad's gap ahead, is rock (`array::walks_as`), and opens out
again past it; each change of shape re-deals squads by where they stand, and
the banner arrives in the shape ordered. There is no `narrows_to` row: column is
the only narrower shape. `March` carries `facing`: a right drag sets it, and a
banner walks the way it goes and turns to it at the goal. `Halt` is
`WarWord::Hold`. A queued march naming part of a banner parts those squads off
with a copy of its marches to go; a part re-counts its places at its next leg.
Item 13 is built as `WarWord::FallIn(with)` on `...004E`, no separate message:
squads told it join `with`'s banner if it marches (re-dealt in its shape), or
stand in a line with it facing its way. R falls the chosen in with the squad
under the cursor. A commander's panel (`game/net/war/panel.rs`) puts every key's
order on a button and a card a chosen squad.

An attack queues too, on `...0053`: `March` carries `foe`, a banner's leg may be
one, and the banner waits while its squads are at it and goes on once it is gone.
Any queued order only adds, squad by squad: to the banner a squad is under, or to
one raised over squads at a foe under none. A squad with neither goes at once.
Nobody loses a march to go or a round, and outriders their turn home only by an
attack they take. Groups that come to a queued goal apart are sent side by side.

A third shape, on `...004F`: `Shape::Wedge`, centred across where a line is,
its middle squad leading and each further out set back by `docs/battledb`'s
wedge row (`across`, `back`). F goes round line, column and wedge. A wedge
narrows to a column at a gap as a line does. Line and column gaps are still
constants in `array`.

## The shape of it

- **One mechanism.** A moving point, the anchor, is what #5 needs to pay for a
  whole-army order and what #7 needs to hold a shape. Build it once.
- **Above the squad, a `Banner`.** A server-only entity: the squads under one
  order, its anchor, its shape, its `Orders`. Every march makes one. Working
  names throughout; `game/scenery/flag.rs:83` has an unrelated `Banner`.
- **Marching stays moving a squad's beat.** The anchor writes each squad's point
  through the existing `send` (`server/war.rs:111-117`), so `patrol`, `Placed`,
  `Navigating` and the walker need no new mode.
- **Split and rejoin are at squad grain.** A detachment is some squads under a
  new banner. No new squad number and no `MemberOf` write, so `Muster`'s bands
  do not change.

## Where things stand

**Selection.** `Order.chosen: Vec<u8>` is client-only (`game/net/war.rs:43-48`);
a drag replaces it (`:137`); a right click sends one `March` (`:140-150`). Held
keys come off input events because `hush` wipes `ButtonInput` in war
(`game/ui/options.rs:194-210`). Only replicated soldiers can be picked
(`on_screen`, `:95-103`), and that holds when hosted too: the server is its own
`App` on its own thread behind a crossbeam link (`game/net/host.rs:157-161`,
`:222-236`). `mark_new` spawns one UI node a soldier, and the file despawns none
(`game/net/war.rs:206-224`).

**Orders.** `march` walks every soldier for every order, with no owner check and
no check on `to` (`server/war.rs:182-195`). `in_line` is one line along world Y,
64 px a squad (`:106-109`). Nothing records an order on the squad: `send`
collapses each body's beat to one point. A squad entity with `Members` exists
(`server/squads.rs:30-47`), but nothing maps a `Soldier.squad` number to it, and
`Squad` also marks every town's squads (`:176-179`), so a lookup needs a marker.

**Walking.** `patrol` asks `WALK_SPEED` for every body (`server/squads.rs:313`)
toward `station(point, nth)` (`world/squad.rs:140-148`, `world/line.rs:36-49`),
cached until the point moves (`server/squads.rs:294-309`). It lets go of a body
in a fight that walks itself (`:288-290`).

**Wire.** `PROTOCOL_ID` is `dim2.rs:43`, pinned at `:2341`. `Soldier`, `March`
and `WarTally` are at `:835-858`, registered at `:2073-2077` in the one
`ProtocolPlugin` the realm also runs, so a new war message moves the realm's
clients too.

**Rows.** No war db exists. `SQUADS`, `HORDE`, `SQUAD_GAP`, `CHASE`
(`server/war.rs:32-42`) are debt. #11 and #15 both name `docs/battledb`.

### What `Routes` does to a routed army

Checked by reading `server/route.rs`. The ticket is right and understates it.

- `KEPT` is 32 (`:32`). It is first-in, first-out by filing: a hit does not
  refresh a field (`:223-229`, `:259-268`). Courses are 64 kept, 2 a tick
  (`:50-53`), spreads 4 a tick (`:41`). Every walker on the server shares these,
  beasts' chases included (`server/navigate.rs:528`, `:578`), so phase 2's second
  army halves what each gets.
- **The limit is goals, not squads.** Fields are shared within two tiles
  (`:47`, `:219-222`). A squad's fan is 72 px, 4.5 tiles, wide
  (`world/line.rs:16-22`), so a squad's five goals take one to three fields,
  depending on which body asks first. 32 fields can be as few as 11 squads.
- **Only blocked walkers count**, since a clear line costs nothing (`:125-129`).
  But one stride that comes up short sets `routed_to` for that goal
  (`:589-591`), and from then on the walker asks every tick until the goal moves
  a tile (`:595-604`), clear line or not. The live set only grows during a march.
- **Past 32 live goals, fields churn.** Each landed spread evicts the oldest. If
  the pool keeps up, a field lasts 8 ticks. A mean goal has a field `32/L` of the
  time and waits `(L-32)/4` ticks for the next:

  | Live goals `L` | Share with a field | Mean ticks without one |
  | -------------- | ------------------ | ---------------------- |
  | 40             | 80%                | 2                      |
  | 100            | 32%                | 17                     |
  | 152            | 21%                | 30                     |
  | 200            | 16%                | 42                     |

  That is the kind case. The allowance goes to whoever asks first in query order
  (`:234`), so a walker late in the query can wait far longer than the mean.
- **A miss also asks for a course**, at any distance, through the `or_else`
  (`:148-152`). So the 2-a-tick course allowance burns alongside the spreads.
- **A walker with no field walks into the rock and gives up.** It takes the
  straight line (`:153`), `stuck` trips after 30 ticks inside half a tile
  (`:411`, `server/walk.rs:193-196`), `toward` calls `give_up` (`walk.rs:156`)
  and the body stands (`walk.rs:144-147`) until the goal moves a tile, a great
  door swings or a lift turns (`route.rs:556-571`). So an army over the limit
  does not only burn the pool: parts of it stop walking and start again in
  fits. The lift term runs on the clock, so a stop lasts seconds, not for ever.
- **Tick cost, not just pool cost.** A routed walker runs an uncached `blocked`
  every tick through `budget` (`:146`), and `waypoint` runs one per course point
  (`:166-176`), both in the tick. The `Headway` cache (`:476-488`) only covers the
  clear-line test, and it keys on the exact goal.

**Same goal does not mean same field.** `share_out` gives bodies with one
`Way::Stand` goal a ring of places (`server/navigate.rs:272`), and a big ring
spans more than two tiles. #5's "one spread answers every walker" fails if bodies
are simply handed one goal. `close` with `short` 0 skips the sharing out (`:275`).

### How a far soldier goes `Dormant`

Checked by reading `server/dormant.rs`. A soldier has `Posted`, so it is in
`Sleeps` (`:45`). Awake cells are five by five round each `Driven` body's cell
(`:26`, `:85-91`), and a cell is 832 px (`server/sight.rs:25`). So a soldier
sleeps somewhere from 1,664 px off (1,536 with both bodies inside their `SLACK`)
to under 3,328 px, if its conduct is idle (`:99-103`). The check runs only when a
player changes cell or the body does (`:82`, `:95`).

What follows is worse than #6 says:

- **It bites before sight follows the view.** A line's end squad stands `32(n-1)`
  px from the click. Taking the ticket's 1,040 px for the view's reach (not
  re-derived), 17 to 21 squads clicked at the view's edge reach a cell that sleeps.
- **In war a sleeper does not wake.** Waking needs a player to change cell
  (`:82`, `:104-107`) or the sleeper's own `Standing` to change, and neither
  happens: the commander's body stands still and a sleeper does not walk. A new
  march writes `Posted`, which `patrol` skips (`server/squads.rs:246`).
- **A sleeper is out of the war and still counted.** It does not decide
  (`server/conduct/mod.rs:457`) and is not prey (`server/near.rs:252`), but
  `tally` counts it as up (`server/war.rs:206`), so a match can fail to end.
- **Sight following the view will show frozen soldiers on screen**, because
  `Awake` reads the `Driven` body and not the view.

### Whether `Soldier.squad` as a `u8` matters

Not at this scale. 256 squads of five is 1,280 bodies, and `March.squads` is at
most 256 bytes. It binds in two cases, neither in this plan: if phase 2 numbers
both sides in one space (128 squads each, 640 bodies a side), or if splits mint
numbers. Squad-grain splits mint none (see Options). `MAGI = 100`
(`world/squad.rs:37`) is a town row's number and never reaches `Soldier.squad`.

### Other ticket claims

| Claim                                                | Finding                                                                                                                                                |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| #7: "moves at the pace of its slowest body"          | Cannot hold. All bodies walk at `WALK_SPEED`, so one behind its slot never catches an anchor at that pace. The anchor must be slower.                   |
| #7: a split needs a new number, `MemberOf` writes    | Only at body grain. Not needed for a detachment of squads.                                                                                              |
| #6: "a soldier that falls and rises rejoins"         | `rise` skips soldiers (`server/session.rs:363`). What exists is a downed body lifted by its band: the slice's test should be that.                      |
| #5: select by type                                   | Little to sort until phase 4: the war clones the first ten `squads()` rows (`server/war.rs:147`). Which rows those are was not enumerated.              |
| #5: marks leak on re-entry                           | Holds by reading; not observed.                                                                                                                         |

## Options

### How a group walks

**A. Bigger caches.** Raise `KEPT` and the allowances. Moves the cliff, keeps
per-squad cost, and leaves the give-ups. Rejected.

**B. Bodies read one shared field (#5's B).** Fails for wide groups: a field
reaches `ROUTE_CAP`, 640 px of cost (`world/route.rs:34`), and needs the
`share_out` way round.

**C. A virtual anchor walks the route and bodies walk to slots (#7's A).
Recommended.** Live goals fall from one to three a squad to one a banner, and no
body's death breaks it. Past a choke, or when a body is cut off, B's shared field
returns as a fallback only (item 9).

The anchor takes its steps through `Routes::heading_on` and `Headway::stride`
with its own `Headway`. It re-places slots only when it has moved a whole tile,
because a moving point defeats the `Placed` cache and the exact-goal `Headway`
cache. At 42 px/s that is about 2.6 re-placings a body a second, not 30.

### Soldiers and sleep

**A. `Soldier` never sleeps (recommended).** One filter on `doze`'s query. A
match is one field. Cost is scale question S1.

**B. Awake cells from all of a side's bodies.** Nearly the same result, with
more code, and it still leaves a marching edge that sleeps.

**C. Sleepers follow orders by the clock.** Makes a fight skip bodies. No.

### Where orders live

**A. On each body, by growing `Posted`.** Copied per body; hold and queue do not
fit a clock. **B. On the squad (#6).** Right idea, but #7 wants group goal and
shape in the same place. **C. On the `Banner` (recommended).** One read a banner a
tick. A squad is under exactly one banner, and a reconnect restores nothing,
since the order never left the server. Arrival-driven, which answers #6 Q5, #9
Q4 and #10's clock question for war: the town watch keeps its clock.

### Split and rejoin

**A. Body grain (#7).** New numbers, `MemberOf`/`InBand` writes, a `Muster`
change, a question for #15. **B. Squad grain (recommended).** A `March` naming
part of a banner already takes those squads out of it. Rejoin is one small order.
Body grain waits until five bodies proves too coarse.

### Where numbers live

**A. Fields on `docs/npcdb`.** Wrong grain: a shape is no creature's. **B. A new
`docs/battledb` (recommended).** #11 and #15 want it too, so one schema MR serves
all three. First rows carry today's constants as they are. Any new value is set
from play or a scale number, not guessed here.

## Scale numbers

For the scale study to fill. Nothing here is a measurement, and no threshold in
this plan comes from one. An item gated on a `pending` row takes that measurement
as part of its own check rather than waiting for the study.

| #   | Question                                                                 | Gates    | Result  |
| --- | ------------------------------------------------------------------------ | -------- | ------- |
| S1  | Tick cost with every soldier awake, at hundreds of bodies                | item 1   | pending |
| S2  | Spreads, courses, give-ups a tick and tick time, marching past rock, at 40, 100, 200 squads, before and after items 8 and 9 | items 8, 9 | pending |
| S3  | Cost of re-placing slots on a moving anchor at 500 bodies; how coarse a step reads as smooth | item 8   | pending |
| S4  | Replication a client is sent while a shape marches (`Gait` sends grow if bodies stop and go; `server/walk.rs:37-41`) | item 8   | pending |
| S5  | Selection marks in the frame at 500 bodies, against the budget           | item 4   | pending |
| S6  | `WarRoll` bytes a second at the largest army                             | item 12  | pending |

## Work, in order

One MR an item. Items 1 to 6 need nothing from phase 2. Items 1, 5 and 6 stay out
of both `war.rs` files, and item 2 needs at most `send` opened to the crate. Items
3 and 4 touch `game/net/war.rs`, so rebase them over phase 2's client half. All
Rust checks include clippy by exit code.

**Stage one: no wire.**

1. **A soldier stays awake.** `doze`'s query becomes `(Sleeps, Without<Soldier>)`;
   the alias stays, since `Posted` is the town watch's too. Check: a test beside
   `a_scout_far_from_everybody_sleeps...` (`server/dormant.rs:173`) that a far
   `Soldier` stays awake and a far scout still sleeps; S1.

2. **A marching load.** `BENCH_SCENARIO=march`: `BENCH_N` squads of real soldiers
   sent past rock, with `Routes` counting spreads, evictions and give-ups.
   `battle` does not march (`server/bin/bench.rs:11-13`). If the scale study has
   landed such a load, extend it instead. Check: the run gives S2's "before".

3. **Selection a commander can keep.** Modifier-drag adds and takes away, number
   keys store and recall control groups, a double tap jumps the view, a key takes
   every squad seen so far, dead squads drop out of `chosen`. Groups stay
   client-side: they name lists and rule nothing. Modifiers come from
   `Order.held`, group keys from press events in `command`'s loop. Select by type
   waits for phase 4. Check: pure tests beside `chosen`; a first battle played on
   groups alone.

4. **One mark a squad.** Replace `mark_new`'s node a body with a mark a squad,
   keyed on the number and spawned from `chosen`, so nothing grows as bodies come
   and go. Check: a test that a soldier leaving and returning adds no mark; S5.

5. **`docs/battledb`.** Proto at `schemas/proto/kbve/battle/v1/`, bake in
   `crates/kbve-registry` (`src/`, `lib.rs`, `main.rs`, `moon.yml`), reader in
   `rareicon_world`, zod in `packages/proto-zod`, `external-docs.mjs`; use
   `callingdb` as the pattern. Rows: an `array` per shape (line, column) and one
   `drill` row (squad gap). Regenerate kbve-proto and proto-zod, both
   committed. Check: `cargo test -p kbve-registry`; docs build.

6. **`rareicon_world::array`.** Pure: where the `nth` of `count` squads stands for
   a shape, a point and a heading. Slots turn with the heading, draw in toward
   the anchor by `station`'s rule when blocked, and are dealt by each squad's
   place across the heading, so squads do not cross on the way. One rule, so a
   client preview needs no copy. Check: pure tests that slots turn, draw in at a
   wall, and that a line reproduces `in_line`.

**Stage two: no wire, after phase 2's gate.**

7. **Banners and `Orders`.** `Banner` entity, `Under` relation on the squad,
   `Orders { now, then }` with one kind, `Stand`. `march` finds squads through a
   number-to-entity lookup, passes each through the gate, refuses a non-finite
   `to`, and builds a banner. Use `array` in place of `in_line`, and read `CHASE`
   and the gap from rows. No anchor yet: `send` goes straight to the goal.
   Behaviour is unchanged. Check: `a_line_stands_across_its_spot` and
   `a_march_moves_the_beat_a_squad_walks` pass; new tests that a foreign squad is
   refused, a squad taken from a banner leaves it, and an emptied banner goes
   without taking bodies.

8. **The anchor walks.** A system in `NavSet::Decide`, before `patrol`, steps each
   marching banner's anchor at a row pace **below** `WALK_SPEED`, and on each
   whole tile sends each squad its point. It waits while fewer than a row share of
   bodies are near their slots, leaving out bodies downed, fighting, falling back
   or given up, so one stuck soldier does not hold an army. Arrival moves `Orders`
   on. Check: a server test that a group crossing open ground keeps every body
   within a row distance of its slot each tick; a test modelled on
   `a_goal_past_a_fields_reach...` (`server/route.rs:817`) that an anchor arrives
   past rock; `an_army_marched_into_the_horde_fights_it` passes; S2, S3, S4.

9. **A cut-off body walks the banner's way.** A body whose line to its slot is
   blocked asks `close(banner goal, pace, 0.0, tick)` until the line clears, so
   cut-off bodies share the anchor's field and course and do not spread one each
   for a moving slot. Drop this item if S2 shows it unneeded. Check: a test that
   many bodies behind rock file a fixed number of fields; S2 "after".

10. **Narrow at a gap.** On each tile step, two lines across the anchor test its
    width; too narrow swaps to the row's `narrows_to` shape, and it opens again
    past the gap. Check: a pure test on the width rule; a server test through a
    gap; a play check that six squads arrive as a line, in the game and not a
    mock-up.

**Stage three: one wire cut.** Land these together. One `PROTOCOL_ID` for all of
them, and a stance order from #11 rides it if ready. If `main` is already past the
last shipped id (phase 2 may do this), keep main's. Paired server and web release.

11. **The order says more.** `March` gains `queued: bool`, `array: Option<...>`
    and `facing: Option<Vec2>`; a new `Halt { squads }`. A plain right click
    replaces, shift appends, keys pick the shape. A queued order on part of a
    banner parts it first, and the part keeps a copy of its `Orders`. Queue length
    is a row and is refused past it. Check: tests that a queue advances on
    arrival, a replacing order clears it, a foreign order is refused, an over-long
    queue is refused; `an_army_marched...` extended to two stops; a lifted body
    goes to the order's place and not a stale post.

12. **`WarRoll` and the whole army.** Server to owner only, at `TALLY_EVERY`: each
    squad's number, count standing, where it is, what it is doing. One message
    answers #5 Q4 and #6 Q4. (`Roster` is taken, `server/session.rs:90`.) The
    client's "all" key reads it, so selection no longer depends on sight, and one
    `March` orders the army under one banner. Check: a server test that a side's
    roll reaches its own link and not another's; a test that a squad out of sight
    is selectable; one key press orders every squad; S6.

13. **Part and fall in.** Part is a key on existing orders, with no wire of its
    own. `FallIn { squads, with: u8 }` puts squads under `with`'s banner once the
    two anchors are near, and re-deals slots. Check: tests that a part leaves
    `Muster` unchanged, a fall-in re-deals with no gaps, a foreign fall-in is
    refused; play: peel a wing off and fold it back.

## Next steps

Written 2026-11-06, once generals, squad orders and line fighting landed. Not
built. Each is a decision the user has made; the shape is open.

**Morale, next.** A leaderless soldier with enough morale assists, follows or
merges into a group; one without it does not. Nothing of this is built, and what
it reads is there for it:

- `war::Leaderless` sits on a squad's entity while its general is down, set in
  one place (`rally`). A later system queries it. It is a state, not an order, so
  morale changes what such a squad does without touching the gate that refuses
  its orders.
- `Regiment::general` says who leads a squad. Assist, follow and merge are all a
  write to it, or to the `Word` it stands under: `Guard` already walks a squad
  beside a general, and `Attack` already sends it to a fight.
- A morale number goes on `Regiment`, beside `stance`. #15's heart across squads
  (see What later tickets get) is still that ticket's question. For now nothing
  routs: `war::ForTheWatch` takes `Home` and `HealsSelf` off a war's bodies, so
  `Muster`'s falling back under half goes no further than a soldier's place in the
  line. Morale is what gives a squad somewhere to run.

**A lost general could lose the match.** "Lose your generals, lose the match" is
a possible later win rule. `tally`'s `outcome` is where it goes. For now a side
with no general left fights on until its soldiers are gone.

**A field map on M.** `ui/map.rs` already pulls the view back to a north-up shader
map, but knows nothing of war. The later step draws squads and generals on it and
takes orders from it: the map is meant as a quick way to give orders.

- There is one order path, and it starts from a world position:
  `Order::word_at` in `game/net/war.rs` turns a place on the ground into a `March`
  or an `Attack`. A map click turns its pixel into a world position and calls
  that. It must never grow a second path.
- `WarRoll` already says where each of a side's generals and squads stands,
  whatever the view is looking at, so the map needs no new message.
- It must only show what the side may see, if fog ever arrives. A rule narrowing
  sight goes in `sight::sent_round`, and `WarRoll` carries a side's own bodies and
  no enemy's, so enemy marks on the map have to come from what was actually sent.

## What this needs from phase 2

Reconcile before item 7. If it landed otherwise, change this plan, not the gate.

- A gate every order passes, per squad, keyed to the player's claim and not the
  link, or a returning commander comes back a stranger (#6 Q2).
- A way from owner to link, for `WarRoll` and #8's reports.
- Whether squad numbers are per side. Per side keeps 256 each.
- Enemy soldiers carrying `Soldier`, or item 1 misses them. `Soldier` replicates,
  so `on_screen` must also filter to the client's own side.
- "Pull out of a fight on order", which decides whether a march reaches a body in
  a fight (`server/squads.rs:288`). Item 8's wait rule assumes bodies left behind
  rejoin on their own.

From the sight session: confirm the soldier's own side stays sent wherever it
stands, and leave #8's "the view picks where you look, your units decide what is
there" possible. Item 12 does not depend on what it sends.

## What later tickets get

- **#8 scouting.** Go-and-return is two `Orders` stops. Item 1 keeps outriders
  seeing. Looking stays a separate component, and `WarRoll` shows only your own.
- **#9 borders.** A section becomes an `Orders` kind, `Keep`. Answering a crossing
  is a plain order through the gate, at one route ask a banner.
- **#10 routes.** A loop becomes a kind, `Round { stops, next }`, arrival-driven,
  over the loop lifted from `airship.rs`.
- **#11 stances.** A stance is not an `Orders` kind: it is how a body reacts, not
  where it goes. It is held per squad, not on `Banner`, copied to `Conduct` through
  the same gate, so one banner can hold squads of different stances. Its row table
  is `docs/battledb`, and `chase` lives on the `aggressive` row, not in `drill`.
- **#15 morale.** Bands stay squads, so `Muster` does not change here. A banner is
  the natural place for heart across squads if #15 Q1 wants it. A fall-back runs
  for a `Home` a march never moves; that stays #15's question. Item 8 only stops
  counting a fleeing body.

`Orders` kinds say where and nothing else: no supply, garrison or relief field.

## Open questions

1. How does a shape turn: wheel about the anchor, or everyone straight to the new
   place? Item 8 starts with the second. Try the first on a wide line in play.
2. Which shapes read at the isometric angle? Check in the game.
3. Do tight slots fight `share_out` or the crowd pass? `STANDS_APART` is about 12
   px (`server/navigate.rs:222`). Distinct slots skip the ring, but `jostle` still
   applies.
4. What should an anchor do when no way reaches its goal? It presses the rock like
   any walker and gets `stuck`. Item 8 needs a rule: stop and report in `WarRoll`,
   or snap the order to reachable ground when given.
5. Does a whole army need one banner, or should a very wide shape be several
   banners moving in step? Nothing limits a banner's width, but a choke at one end
   holds it all.
6. Should a march move `Home`? #15 owns it.

## Not verified

- Everything above is reading. No churn, give-up, sleep or leak has been observed.
- The table under `Routes` assumes the pool keeps up. Real spread time and pool
  width were not checked; `Unknown` spreads were measured at 13.6 ms in
  `docs/plans/rareicon-pathing`, item 6, which may change this cost, as may item 5
  there.
- The ticket's 1,040 px view reach; the isometric mapping was not traced.
- How often a lift turns, which bounds a give-up. A test shows a turn within
  seven seconds (`server/route.rs:984-996`); the period was not read.
- Whether a sleeper can still be struck by a blow already aimed at it.
- Which key bindings other systems read off `KeyboardInput` during a war.
- What phase 2 and the sight work do, and when. Neither could be read.
- Whether `PROTOCOL_ID` `0x...0047` has shipped.
