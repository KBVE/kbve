---
audited: 2026-11-26
status: partial
issues: [126]
---

# Rareicon — The Lift, Isolated

Step 9 is tracked with the elevators work in #126.

The dock tower's lift works, but it is spread over nine files on both ends
and their pieces disagree on what is open, so it draws gates where there is
none, leaves rails out, and allies walk into the wrong car. This plan gathers
it into one rule module and one drawing module, then fixes each cut against
that single source. `docs/plans/rareicon-elevators` covers ride feel (wait
shake, prediction, prompts); this one covers shape, sides and drawing.

Researched 2026-11-02 at `68a327e7`, from code and four frame shots of Long
Field's ground mouth (tiles ~37..40, 40..48, zoom 4).

## How it works today

| Layer | Where | What |
| --- | --- | --- |
| Geometry | `crates/rareicon_world/src/structures.rs:90-149` | Two 3×3 shafts on the core's east face; car 0 south of the middle line boards from the south, car 1 north from the north (`boarding_of`, `:114`). |
| Timetable | `structures.rs:264-447` | `car_into`, `car_of`, `car_floor_of`, `mouth`, `gate_open`, `soonest`: pure functions of `WorldTime`. Car 1 runs half a round behind. |
| Frame | `tower()` `:455-506` | Posts and beams baked as static kit pieces. |
| Car and gate art | `car_pieces` `:510`, `gate_pieces` `:537` | Car floor plus rails on its north and east sides, for both cars. Ground gates on the mouth side and the east side; top gate on the west, inside the core. |
| Lookup | `tower_at` `:689`, `built_index.rs:497` | Shaft before core. `shaft_floor`, `stands_on`, `elevation` (`:707-778`) all key off it. |
| Walk rule | `step_on` `:883-966` | In a shaft: `Riding` keeps the body in, `Down` pushes it out of the core and the other shaft only (east and the mouth are open), `Up` lets it off west onto `Storey::DECK`. A shut ground mouth refuses on every side (`:957`). |
| Followers | `way_to_on` `:1000-1079` | Clamps the goal into the leader's core or shaft, then picks `soonest(Car::Down)`, whichever car, not the leader's. |
| Router | `structures/house.rs:3366-3380` | Shafts marked `KEPT` only: open to folk on every side, no clock. |
| Server | `companions.rs:540`, `walk.rs:134` (way), `route.rs:618`, `mmorpg_net/src/dim2.rs:1541,1618` (step) | The same functions. The server is the authority. |
| Wire | `dim2.rs:1898` `Storey`, position, the clock | Nothing lift-specific is sent. Both ends compute the car from their own `WorldTime`. |
| Client draw | `game/src/scenery/built.rs` `raise_tower` `:668-718`, car and gate sprites `:772-840`, `swing_gates` `:3101-3118`, car fade `:2768`, `riding` `:2896-2908`, cutaway `show` `:2650-2780` | |
| Sort | `game/src/iso/cards.rs` `ride_shafts` `:1198`, `in_the_shaft`/`SHAFT_SUNK` `:1230-1239` | |
| UI | `game/src/ui/lift.rs:99-200` mouth plates; `scenery/canopy.rs:545-580` trees seen through round the nearest mouth | |
| Offline follower | `game/src/actor/duty.rs:183` | Same `way_to_on`. |
| Art | `tools/kit/kit/pieces/tower.py:13-43` | `rail_x`/`rail_y` are one-tile sections with a post at each end. `car` is a 3×3 floor. |

**Online/offline drift.** None in the rule: the timetable, `step_on` and
`way_to_on` exist once and both ends call them. What drifts is *agreement
inside `rareicon_world`* and *copies on the client*:

- The router (`KEPT`, open on every side), the walk rule (shut except the
  mouth and east, refuse at a shut gate) and the art (car rails north and
  east, gates on the mouth and east) are three answers to "which sides of a
  shaft are open".
- `riding` (`built.rs:2900`) finds the car again by its own distance test
  rather than `tower_at`. "The nearest mouth" is worked out twice, with
  different rules: `canopy::mouth_near` takes the nearest `boarding_of`
  within 12 tiles, and `ui/lift.rs:143` takes the nearest `car()` within
  `NEAR*3`.
- The clock: each end reads its own `WorldTime`. Skew flips a boarding near
  the gate's shut. The elevators plan covers this.

## Defects

1. **Car 1's own rail stands across its mouth.** `car_pieces()` takes no
   car, so both cars carry a north rail. Car 1 boards from the north, so its
   rail crosses the way in, and its south side, which it shares with car 0,
   has none. Cause: `structures.rs:510`. Confidence high (code).
2. **The car rails its east side, but the rule lets bodies off that way.** At
   the bottom, `step_on` `Car::Down` only pushes out of the core and the other
   shaft, and `gate_pieces` gates the east side as a landing. In liftz12 the
   car-0 east rail is drawn while bodies may cross it. Confidence high.
3. **Ground gate rails go missing while the car is away.** In liftz26 car 1
   is down, so car 0 is up and its six ground sections should all show.
   Only the two west sections of the south rail are drawn. The east section
   and the whole east rail are absent, and nothing in `swing_gates` hides a
   rail at `slid = 0`. Cause not established. The plan says "the west side";
   the image shows the south side from the core wall eastward. Confidence
   high for the symptom, none for the cause. A probe comes first (step 1).
4. **A swinging rail slides half a tile past the corner post and then pops
   out.** `swing_gates` hides a section only once its *middle* passes
   `CAR_HALF` (`built.rs:3109`). Confidence high (code).
5. **Pebbles lie on the car floor.** In liftz12 and liftz19 the worn-ground
   scatter draws over car 0's planks. The floor is a flat `Lies` sprite at
   ground height (`built.rs:798`), and the shaft is worn ground
   (`structures::worn`). Confidence medium.
6. **The tower cut to its ground course (liftz19).** The east wall drops to a
   low course and the stair hall's floor shows. That is the cut a house takes
   for a body on storey 0 hidden by it or inside it (`ease`, `built.rs:2924`).
   It is not the car being "inside the tower": `inside()` is the room only
   (`house.rs:2417`), `tower_at` puts a shaft first, and the camera (south-east,
   `iso/mod.rs:47-48`) cannot see a shaft body through the core, which stands
   north-west of it. The likeliest trigger is a party member inside the core
   or behind it, for instance an ally gone in by the stairs (see Allies). If
   so, the shot shows an ally where it should not be, and the cut itself is
   correct. Confidence low until probed.
7. **The tree seen through over the mouth is meant**, not a defect
   (`18382226`). The defect is that it and the plate pick different mouths.
8. **The car is sorted against two answers.** `SHAFT_SUNK` (`cards.rs:1239`)
   trades sorting behind the shaft's sunk near posts for staying in front of
   the tower's real faces (`420a4afd`, which undid part of `2766dd21`). High
   up, the car can show over its near posts. Confidence medium. Check at
   mid-ride.

## Allies boarding

Findings from the ally diagnosis, checked against the code here.

- **The station falls inside a shaft** (high). `line::station`
  (`line.rs:34`) pulls a slot in only when `route::blocked`, and
  `crosses_tower` (`route.rs:140`) is false for a goal in a tower. With the
  leader within about a tile and a half of the shafts, slots 1-2 land in one.
  Then `way_to_on` sees `rides_to` with the leader on the ground. The ally
  boards whichever car is down, rides off, and steps out and back in as the
  station shifts. That is the enter-and-leave loop. When `soonest(Down)` is
  car 0 and the goal is in shaft 1, the ally presses the shared wall, gives
  up after a second, and is carried off.
- **The router walks through walls the rule shuts** (high). Shafts are only
  `KEPT` (`house.rs:3366`). When the target flips from car 0's mouth to
  `boarding_of(1)`, the field goes straight through shaft 0. The refuse at
  `structures.rs:957` stops it, and `given_up` lasts until the target moves a
  tile or `great_doors::swung()` changes. A lift mouth never bumps it, so the
  ally stands still for up to 6 s. The agreement tests skip shaft tiles
  (`house.rs:4437, 4442, 4503, 4508`).
- Minor: the leader stays in car 1, the ally takes car 0 and arrives at the
  other end.
- Ruled out: timetables agree (both read `mouth()` since `549d7b6d`); the
  station hysteresis is not at fault.

## Target shape

**Rule: `crates/rareicon_world/src/structures/lift.rs`.** One module owns:

- the timetable (`Car`, `Mouth`, `car_of`, `car_floor_of`, `mouth`,
  `gate_open`, `soonest`);
- the shaft geometry (`car_at`, `shaft`, `boarding_of`, `shafts`), moved out
  of `Structure`'s impl;
- **one side table**: `fn sides(which) -> Sides { mouth, top, walled }`.
  Everything that asks which sides are open reads it: `step_on`'s shaft
  branch, the router's `Built` survey, `car_pieces(which)`, `gate_pieces(which)`
  and the plate's `spot`.

`structures.rs` keeps the tower and re-exports. Portcullises and
`great_doors` are town gates, not the lift, and stay where they are.

**Client: `apps/rareicon/game/src/scenery/lift.rs`.** One plugin owns:

- the car and gate sprites (`Lift`, `Gate`, spawned from `raise`'s tower loop);
- `swing_gates` and the car fade;
- `riding`, rewritten on `tower_at`;
- `nearest_mouth`, which both `canopy` and `ui/lift.rs` call;
- the shaft sort constants that `cards.rs` reads.

`built.rs` keeps baking the frame. The router, walk rule and art then give
one answer per side, and the client never re-derives a car.

## Steps

Each step lands alone. "Paired" means a server, web and Steam cut together.
No step changes `PROTOCOL_ID`: nothing lift-specific is on the wire. No step
changes world data: mapdb rows and the art pack stay as they are.

1. **Probe the shots (client, dev only).** At `RAREICON_SHOT`, log world
   `elapsed`, each car's `car_of`/`gate_open`, each `Gate`'s
   `(which, top, at, slid, Visibility)`, and the `wanted`/`cut` entries
   `show` built. Verify: re-take liftz19 and liftz26
   (`RAREICON_SPAWN=608,672 RAREICON_ZOOM=4 RAREICON_SHOT_AT=19|26`,
   `cargo run -p rareicon --features dev`). Settle defects 3 and 6 from the
   log before step 7.
2. **Move the lift rule into `structures/lift.rs`.** A pure move with
   re-exports. Verify: the `structures.rs` tests (`~1669-2300`) pass
   unchanged.
3. **One side table, and one mouth per car (paired).** `sides(which)`:
   mouth south for car 0 and north for car 1, top west, all else walled.
   `step_on` `Car::Down` pushes out of every walled side, including east.
   `car_pieces(which)` rails the walled sides, so car 1 loses its north rail
   and gains a south one. `gate_pieces` gates only the mouth. This fixes
   defects 1 and 2. Verify: a test that a body in each car at `Down` leaves
   only by its mouth; a test that each car's rails are exactly its walled
   sides; a frame shot of each mouth.
4. **The router walls the shafts from the same table (paired).** In the
   `Built` survey, each shaft gets a wall on every side but its mouth.
   `given_up` also clears when a lift mouth opens or shuts. Drop the
   `in_a_shaft` skips in `house.rs:4437-4508`. Verify: a new test in
   `route.rs` beside `a_route_enters_a_tower_only_by_its_doors` (`:873`): a
   field from `boarding_of(0)` to `boarding_of(1)` enters no shaft but by its
   mouth. Run `cargo test -p rareicon_world` for the agreement tests.
5. **The station never lands in a tower the leader is not in, and the ally
   boards the leader's car (paired).** In `line::station`, a candidate inside
   `built_index::tower_at` counts as blocked unless the leader is in that
   same core or shaft. `way_to_on` judges "the leader is up or in a car" from
   the leader's position and storey, not from `shaft.holds(goal)`, and boards
   the leader's own car when the leader is in one. Verify: extend
   `a_follower_goes_up_by_the_car_and_comes_down_by_it` (`structures.rs:2187`),
   `a_place_just_off_the_leaders_car_is_on_it` (`:2229`),
   `a_walker_setting_off_on_the_last_call_boards` (`:1972`) and
   `a_step_too_late_stops_at_the_gate` (`:1994`). Add a `line.rs` test that
   no station falls in a core or shaft the leader is not in. In
   `server/src/companions.rs`, after
   `a_companion_rides_the_lift_up_to_its_owner` (`:915`), add a test with the
   owner standing at car 1's north mouth for 60 s: the companion never enters
   a shaft and records no give-up.
6. **Move the client lift into `scenery/lift.rs`.** `riding` goes onto
   `tower_at`. `nearest_mouth` is shared by `canopy` and `ui/lift.rs`, with
   the plate's rule. Verify: `cargo test -p rareicon`; the liftz12 shot is
   unchanged.
7. **Gates draw whole (client).** Hide a section once its far end reaches
   the corner post, not its middle. Then fix whatever step 1 shows for
   defect 3. Verify: shots at the gate's shut (`LAST_CALL` window) and with
   the car away show every section of the mouth, and none past the post.
8. **The car floor over the ground scatter (client).** Lay the car floor
   over the worn scatter, or keep scatter out of shaft tiles. Verify: the
   liftz12 shot shows bare planks.
9. **The cutaway for the lift (client), only if step 1 shows a shaft body
   triggering it.** Bodies in a shaft at floor 0 never cut their own tower,
   as riders already don't. Verify: re-take liftz19.
10. **The car's sort at height (client).** Draw the shaft's near posts and
    beams in front of the car at every height, for instance as a front card
    set per storey, so `SHAFT_SUNK` is no longer a compromise. Verify:
    `RAREICON_SHOT_AT` at mid-ride and at the top, against `420a4afd`'s
    captures.

Steps 3-5 change the rule both ends walk by. Cut them as one paired release,
and run `cargo test -p rareicon_world --features bevy` before pushing.
