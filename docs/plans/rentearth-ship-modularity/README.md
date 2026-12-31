---
status: partial
issues: []
---

# RentEarth — The Ship as Its Parts

The starship the crew lives on is one baked scene of 382 pieces
(`ships/spaceship_kit/scene.json`). Nothing in it can be taken out, broken,
mended or swapped. vehicledb already says what a modular ship is
([vehicledb-ships](../vehicledb-ships/README.md): frames, mounts, bays, module
items, `Fit`, `kbve_registry::fit`), but only the fighter and the drone read a
fit, and their fits are written in code (`ship::loadout`). This plan turns
the walkable ship into its parts: each machine aboard is a fitted module
item, so it can be built, repaired and modified by walking up to it, which is
how the galley already works.

## What is there

- **The hull.** `ship_parts__sm_space_ship_body_03` with the reactors, the
  back door and three turrets. It stays one shell; rooms are not cut from it.
- **The interior.**
  - Structure: 71 floor panels, 32 wall modules, 4 doors and one stair.
  - The rest is fittings: 25 kitchen pieces, 40 crates, 5 computers,
    3 beds, 10 cockpit pieces, couches and a table.
  - The floor panels are placed by hand and fall on no grid, so a bay
    grid cannot stand in for the interior.
- **Rows.**
  - `docs/vehicledb/starship` has stats and thrusters, but no mounts or bays.
  - `launch.rs` flies it with `flight_of(Fit { vehicle: "starship", parts: [] })`.
  - The modules 1500–1509 (ion thruster, pulse cannon, fusion cell, cargo
    pod, passenger cabin, shield emitter, each in Mk I and Mk II) fit the
    fighter and the transport, not the starship.
- **Play.**
  - The galley: a pan and hob, a station window, professiondb timing and xp,
    and the arm IK.
  - Things set down where a preview shows, and things lying loose that ride
    the ship (`loose.rs`).
  - The hold's crates as one inventory (`storage.rs`).
  - `kit.rs` places city pieces into `additions.json`, a dev tool.
- **Missing.**
  - No repair or engineering profession (professiondb has cooking,
    smithing, mining and others).
  - No part condition.
  - No fit is saved.

## Decisions

- **The interior is sockets, not a grid.** A machine aboard sits at a
  `Mount` inside the frame: a named spot with a position, a facing and the
  kinds it takes. That is the message the outside mounts use, so the schema
  stays as it is. Each galley counter, berth, crate rack, console and reactor
  seat is one mount, placed where the kit put that piece. Bays stay for what
  really packs, the hold's cargo.
- **Structure is hull, fittings are modules.**
  - Floors, walls, doors, stairs, pipes, cables and vents stay baked scene.
  - Hobs, beds, crates, computers, reactors, engines and turrets become
    fitted items, drawn from the fit and not from the scene.
- **A module may give a facility.** `ModuleInfo` gains an optional facility
  ref: a furniture row, such as `hearth`. A fitted hob then cooks because its
  item says so, and the cooking rule now written in `cooking.rs` moves into
  data. Repair and crafting stations aboard come the same way.
- **The stock fit is data.** The starship row lists the parts it comes with,
  so a new game starts with everything aboard and nothing is set in code.
  `ship::loadout` moves into the fighter's row the same way.
- **The ship's state is a proto: a fit plus each part's condition.** It is
  saved with the game, and server, client and save agree on it. No table
  holds one.
- **Condition is a number per fitted part, from 0 to 1.** A worn part gives
  less of what its stats add, and a broken one gives nothing and shows it
  (sparks, smoke, lights dark). Hull damage lands on parts by where it hits.
  The voyage wears them over time.
- **Work aboard is one loop.** Cooking, repairing, installing and upgrading
  all happen the same way: walk up, open the station window, the job is
  timed and paid from the bag, and xp goes to its profession. The galley
  window and the arm IK become the shared station system, not
  cooking-specific code.
- **Parts are physical.** A module you take out goes into the bag or the
  hold as its item, and one you put in is placed with the same preview as
  the pan, snapping to a free socket that takes it. The preview is green when
  the fit check passes (kind, size and power budget) and red, with the
  reason, when it doesn't.

## Steps

### 1–4. Mounts, parts, the stock fit, kept (landed)

- `kbve.vehicle.v1` additions:
  - `Mount.inside` and `Mount.pieces`.
  - `Vehicle.stock`.
  - `Fitted.wear`.
  - `ModuleInfo.facility`.
  - `Fleet`.
- `ProfessionAction.mends` names the kinds of part an action mends.
- The fit check:
  - takes bay kinds at an aboard mount, at any size;
  - gives a worn part its health's share of each change, while it still
    weighs all it did;
  - checks a frame's stock at the bake.
- The starship row has 16 mounts, read off the kit's layout:
  - two drives and three turrets outside;
  - aboard: the core, helm, galley, bench, three berths and four cargo racks.
- Its parts are items 1519–1528: hauler drive (and Mk II), hull turret,
  ship core (and Mk II), galley hob, berth, cargo rack, helm console and
  workbench. Their `model_ref` is the kit piece that draws them.
- The stock comes second-hand: a few parts are already worn.
- `craft/aboard` keeps the fit in `fleet.binpb` beside the save. Each mount
  claims the nearest of each piece it names. An empty mount's pieces are
  hidden and their colliders disabled, and an empty rack's crates leave
  the hold.

### 5–7. Refit, wear and mending, the workbench (landed)

- **Clicking a fitted piece** within reach opens its Refit window:
  - mend it;
  - take it out to the bag, keeping its wear in the item;
  - or fit an item from the bag to the empty mount.
- **Shift-click** opens Refit for the hob and the crates, whose plain click is
  their own.
- **The core opens the ship's board**, every mount in one list. The drives and
  turrets are reached only from there.
- **Wear:**
  - flying wears the drives, the core and the helm;
  - each dish wears the hob, and each thing made wears the bench;
  - a broken core grounds the ship, and the launch button says so;
  - wear shows: a mount's pieces draw with `world/weathering`, grime and then
    rust spreading as wear climbs, clean again once mended.
- **Engineering** mends at the part. Its xp follows its row's curve, as
  cooking's does.
- **The bench** makes every rentearth module recipe, which now uses
  engineering at a workbench, the Mk II upgrades among them.

- **Hits** wear the part they land by, never to broken, and a turret fires
  what its mount is fitted with, slower as it wears.

### 8. Placed by a preview (landed)

- A part held out of the open bag snaps to the mount aboard it is pointed
  at, within reach, the nearest free one that takes it first.
- The mount's own pieces show there in glass: green where it fits, amber
  where the ship would be short of power, red with the reason where it does
  not go.
- A click puts it in, worn as it was. Refused, it stays in the hand; over no
  mount, it falls to the floor as anything else does.
- The drives and turrets are still reached only from the ship's board.

## After this plan

- **Long voyages.** Travel time between places, wear and power use while
  under way, and jobs aboard during the trip, with cooking and repair the
  first. These get their own plan.
- **Weather on the ship (landed).** The hull's outside (body, gear, cockpit, drives,
  turrets) is weathered as well, its inside-facing materials sheltered. The
  clouds' rain wets it in under a minute and it dries over five. Rain and, in
  the cold, snow are drawn falling, and wet and whiten the city as they do the
  ship (`world/weathering`).
- **Small changes to the ship.** Paint and lights, moving furniture between
  sockets, more kit pieces as modules.
- **Growing the hull.** Adding sections, a bigger hold, a second deck. This
  needs the kit's wall and floor pieces as modules and is not attempted here.
