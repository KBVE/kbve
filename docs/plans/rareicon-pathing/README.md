---
audited: 2026-11-26
status: partial
issues: [108]
---

# Rareicon — Pathing Follow-ups

Tracked in #108.

What is left after companions stopped giving up on the way to a stair
(`e4d0f065`) and the server stopped spreading routes inside its tick
(`74eab1b1`). Each item is one reviewable change, in the order below.

## Where pathing stands

| Piece               | Path                                                                                     | Notes                                                                                     |
| ------------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Router              | [`crates/rareicon_world/src/route.rs`](../../../crates/rareicon_world/src/route.rs)      | Dijkstra flow field from the goal, 8 ways, budget-capped. Shared by both ends.            |
| Client cache        | [`apps/rareicon/game/src/world/route.rs`](../../../apps/rareicon/game/src/world/route.rs) | `Trails`: 8 fields, spread on workers (`bevy_tasker`), read with the client's `Levels`.   |
| Server cache        | [`apps/rareicon/server/src/route.rs`](../../../apps/rareicon/server/src/route.rs)         | `Routes`: 32 fields, spread on the async compute pool, a goal within 2 tiles reuses one.  |
| Stall rule          | [`crates/rareicon_world/src/steer.rs`](../../../crates/rareicon_world/src/steer.rs)       | `Stall`: stuck only when the body stays inside half a tile. Client uses it; server not yet. |
| House stairs        | `crates/rareicon_world/src/structures/house.rs`                                          | No field indoors: `walks_straight` walks straight at the ramp's marks (`way`).            |

`route::tests` walks the field with the real walk rule (`height::slide`,
`FEET`) up and down every flight, set or cut by a road:
`every_flight_near_the_middle_is_walked_up_and_down` within ±64 tiles on every
run, and the ignored `every_flight_is_walked_up_and_down` within ±400 (run it in
release). Last full run: 2891 of 2891 walks arrived.

## Work, in order

1. **Server `Headway` onto `steer::Stall`.** `Headway::stuck`, `rest`,
   `give_up` and `given_up` are a second copy of `Stall`. Hold a `Stall` in
   `Headway`, delegate to it, and delete `ROOM` and the counters from
   `server/src/route.rs`. The existing `Headway` tests stay as they are and
   must pass unchanged. No behaviour change.

   Done, 2026-11-21, with 8.

2. **The broken flight at tile (-217, 326), descent East.** Neither up nor
   down arrives. Check `plateau::stair_at` against `height::is_rim` and
   `is_face` at its ends; one of the tiles before or after the flight is
   probably closed. Then look at the 8 starts off to one side of a flight
   that failed (7 had no route, 1 timed out at the flight from (350, 87)).
   They may be pockets fenced in by rock, or flights only open from straight
   in front.

   Done, 2026-12-16. (-217, 326) walked on main by then. The flight left
   broken was (207, 154), set into Rareford's east moat: a flight is now kept
   `STAIR_DRY` tiles from a town's water as from the ground's
   (`no_flight_comes_down_into_a_towns_water`). The other miss was a start on
   built ground, which the walk now skips.

3. **The flight walk as a real test.** Move `flight_walk.rs` into
   `crates/rareicon_world/src/route.rs` tests once item 2 passes. Keep the
   ring small enough that it runs in a few seconds in debug.

   Done, 2026-12-16, with road-cut flights (`height::flight_at`) walked too.

4. **`veer` judged along the route, both ends.** `steer::around` drops its
   remembered swerve only on a step that got nearer in a straight line
   (`duty.rs` `let closer`, `companions.rs` `round_props`). On a detour the
   straight line grows, so a swerve can be held for the whole detour. When a
   field is driving the walk, count `closer` as a drop in `field.reach(here)`.
   On the server that means `Routes::heading_on` returns the cost it read as
   well as the heading. Watch it in game before and after; this one changes
   feel.

5. **One route cache, in `rareicon_world`.** `Trails` and `Routes` are the
   same thing twice: a cache keyed by goal and walker, a worker spread, and a
   per-tick landing. Lift it into `rareicon_world::route` behind a small
   spawn trait (`bevy_tasker` on the client, which picks a web worker on wasm;
   `AsyncComputeTaskPool` on the server). This also gives the client the
   server's 2-tile reuse: today every tile the leader walks starts a new
   spread on the client.

6. **The server reads the ground from a cache.** The server spreads over
   `Unknown`, which reads the height noise for every tile: measured at
   13.6 ms per spread against 2.4 ms off cached `height::Patch`es. Keep a
   ring of patches round each player, as the client's `Levels` does, and
   pass it as the `Known`. Do this after item 5 so there is one place to wire
   it into.

7. **House stairs from anywhere.** The house tests walk a follower up from
   just inside the door. Add one that starts it from every free floor tile of
   each storey with the leader on the other storey, and walks it by
   `way` + `through` until it gets there or 1200 steps pass.

   Done, 2026-11-21: `a_follower_gets_up_or_down_from_anywhere`. Every start
   reaches the other storey, and going up, the leader's side. Going down in
   the west-facing inns (coaching inn, inn, sailors' tavern) a body comes off
   the stair into the bench tile beside its foot, and the test's stand-in
   router cannot route from a furnished tile. The ground router can:
   `a_companion_comes_down_past_the_bench_at_the_stair_foot` brings a
   companion down from every upstairs room of each of the four plans with a
   bench at the stair's foot to its owner at the door.

8. **Give up after a time, not a count.** The client counts 60 frames and
   the server 30 ticks. A slow client frame rate makes the client give up
   later. Give `Stall::stuck` seconds and the elapsed time instead.

   Done, 2026-11-21: `steer::GIVES_UP_SECS`, one second at either end;
   `a_walker_gives_up_after_a_second_at_any_rate`.

## How to do the work

- Rules both ends use go in `rareicon_world`, defined once. No online and
  offline copies of the same rule.
- Build and test in a worktree at `origin/main` with its own
  `CARGO_TARGET_DIR`. Parallel sessions leave the shared tree broken for
  minutes at a time, and sharing a target dir with a worktree spoils the cache.
- Stage explicit paths and commit with `git commit -- <paths>`. If a file has
  another session's uncommitted hunks, wait for it, or apply your patch on top
  once they have committed.
- Before each commit: `cargo clippy --all-targets` and `rustfmt --check` clean
  on the touched files, and the crate's tests passing. `rareicon_world` failed
  `clippy -D warnings` on an unnecessary cast at `structures.rs:1416` when
  this plan was written. That is not ours to fix in a pathing change.
- A change in the server's routing timing is checked against the tests that
  add `RoutePlugin` (companions, villagers, labour). They tick faster than
  real time, which is why `Routes` built in a test spreads in place.
