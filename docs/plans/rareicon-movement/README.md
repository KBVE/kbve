---
audited: 2026-11-26
status: partial
issues: [130]
---

# Rareicon — Movement and Travel

Tracked in #130.

How every body in the simulation gets from where it is to where it is going:
across a room, across a town, and between cities by airship. Written so that a
crowd of villagers, a party of allies and a goblin army moving between cities
cost what they must and no more, and so that a body nobody is near costs
nothing.

Supersedes the order in [`../rareicon-pathing`](../rareicon-pathing/README.md);
its open items are folded in below where they belong.

## Where it stands

| Layer | Have | Missing |
| --- | --- | --- |
| Collision, clearance | `height::slide`, `FEET`, `crosses_built`, `clear_of_props`, corner cuts refused | — |
| Local route | `route::Field`: 8-way Dijkstra from the goal, budget-capped | Capped at 40 tiles; a route never smoothed; two caches (`Routes`, `Trails`) |
| Long route | `journey::waypoint` along roads, `streets` inside a town | No region graph, no A*, nothing for open country past 40 tiles |
| Transit | Ships closed form on the clock; `Trip` rides one ship; `Passage` books a left-behind party | No change of ship; nearest 3 towers each end weighed by brute force |
| Steering | `steer::around` for stones and trunks | Bodies walk through each other; no arrival spacing at a door or a stall |
| Movers | ~15 systems write `Position`, each routing its own way | Beasts wander and minions heel in a straight line with no router |
| Sleeping | `Dormant` far from players; positions read off the clock on waking | Only travellers, scouts and dwellers are clock-derived |

## Principles

- **One rule, once.** Every rule here lives in `rareicon_world` and is run by
  the server; offline is the server in-process. No second copy on the client.
- **The clock first.** Long journeys are schedules, not walks: where a body is
  at any hour is worked out, so a body nobody watches costs nothing and wakes
  where it should be. Only the last stretch in sight of a player is walked.
- **Made once, shared.** Graphs, fields and timetables are built once per
  process and handed out; no per-thread rebuild.
- **Off the frame thread.** Searches go to the worker pool through a budgeted
  queue; the tick only starts jobs and lands answers.
- **Data on the body, one driver.** A body that is going somewhere carries
  that as a component; one system steers every such body. A mover decides
  *where*, never *how*.

## The layers

```
Itinerary   walk → wait at tower → ride → change ship → ride → walk     (clock)
Region      A* over region portals, then the local field per stretch       (search)
Local       flow field shared by everyone headed for one goal; smoothed    (search)
Steering    toward the next corner, apart from neighbours, slow to arrive  (per tick)
Collision   slide on cliffs, out of props and walls                        (per tick)
```

## Work, in order

Each item is one reviewable commit unless it says otherwise.

1. **Done (`d5bd7f15`). Transit network with changes of ship.** Earliest-arrival search over the
   docks, each route a run of timed hops off `airship::call`, walking to the
   first tower and from the last. `Trip::plan` becomes a list of rides (up to
   four), `Stage` walks the list. Server `trips` reads the ride it is on.
   Every dock reaches every other the moment a route joins them.
2. **Done (`fa8c8975`, `rareicon_world::nav`). Regions and portals.** The world cut into chunk-sized regions, each with
   its walkable components and the portals between neighbours, worked out
   per chunk on demand and kept. Invalidated per chunk when something is built
   or mined, by a navigation version.
3. **Done for the server (`62bda2bd`): `Routes::waypoint`; roads not yet folded in. Hierarchical A\*.** A* over portals for any goal past the local field's
   reach, then the local field stretch by stretch. Removes the 40-tile cap.
   Roads (`journey`) become cheaper edges in the same graph rather than a
   separate layer.
4. **One route cache in `rareicon_world`.** `Routes` and `Trails` merged, keyed
   by goal, walker and navigation version, with a request queue that caps
   searches started per tick and drops answers for an older version.
   (pathing items 5 and 6: cached ground patches on the server.)
5. **Done (`934f4c51`, `Field::ahead`): furthest visible corner. Smoothing.** Head for the furthest point along the route that can be
   walked straight at the body's width, not the next tile's middle. A route
   is kept until it is blocked, the goal moves far, or the body stalls.
6. **Done for crowding (`d2b7905c`); `near` not yet moved onto it. Neighbours.** A grid of bodies per tick, built on a worker, answering
   "who is within r of here" for steering and for `near`'s questions.
7. **Done: separation (`crowd`), arrival spots (`38b7c6c7`, `rareicon_world::arrival`) -- a ring round a shared spot, closers spread round a shared quarry on their own sides; queues at a house's door and a stair; a gangway not yet. Separation and arrival.** Steering pushes apart from neighbours in the
   open, slows into the goal, and hands out approach spots at a door, a stall,
   a bed or a foe, so twenty bodies do not aim at one point. Queues at a
   doorway, a stair and a gangway.
8. **Done (`server/src/navigate.rs`): every mover asks, one walker walks -- villagers, caravans, travellers, scouts, troopers, fights and visits, minions, creatures (roam, fly, chase), labour, heel, bear; ships carry by `ride`. Left by hand: crew pinned to posts, gates' teleports, respawn. `Navigating`, one driver.** A component holding the goal and the route
   state, and one system that steers, strides and keeps every navigating body
   out of walls. Movers migrate one at a time: beasts' wander and chase,
   minions, companions' heel and work, villagers, scouts, travellers, troopers.
   (pathing items 1 and 8: one `Stall`, give up after a time.)
9. **Caravans done (`610364c2`): merchants by ship between cities. Creatures travel.** Any body, beasts included, can be given a
   destination in another town and take ships there by the itinerary, asleep
   on the clock until somebody is near. First user: a caravan or a migrating
   pack between cities.
10. **Holds as built: scouts, troopers, villagers and travellers sleep on the clock; beasts are culled past `KEEPS` and restocked from generation; caravans are raised only near players; minions and a party walk with their player. Wider dormancy.** Everything with an itinerary is clock-derived while
    nobody is near; only the in-sight stretch is stepped.

## Checks

- Each layer has tests in `rareicon_world` that run the real walk rule.
- The flight walk (`route::tests::every_flight_near_the_middle_is_walked_up_and_down`)
  stays green once routes cross regions.
- `moon run rareicon:game-soak` before and after items 4, 6, 7 and 8: no
  frame over 8.3 ms that was not there before.
