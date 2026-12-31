---
audited: 2026-12-01
status: done
issues: []
---

# RentEarth — One Flight Model, Air and Space

The ship flies by one controller from the pad to another planet. What
changes between the ground and space is the world around it (gravity, air),
never the rules of the ship. Then an autopilot flies it to a set destination
while the player walks about aboard.

## Where things stand

`fly` (`game/src/craft/ship.rs`) is an air model with space bolted on:

- **Drag everywhere.** `drag = acceleration / top`, in space too, so let go
  it always stops; there is no momentum.
- **Geared by clearance.** Top speed and push are `× (1 + clear / GEARED)`,
  clear being height off the nearest body or Meridian; normal flight and long
  travel are one speed knob.
- **Heading only.** Yaw, a glide angle from the aim, and lift along world
  up. In space "up" is still the laid planet's, by Meridian too.
- **Air rules in space.** A floor put under it (`aloft`), climb share and
  grip by height (`CLIMBS_FREE`), pitch and bank eased to level.
- **Two frames.** In the air it moves its `Transform`; out of it, its place
  is `Space.at` from the planet's middle and its velocity is turned by
  `globe.planetward`. At another planet's air (`Landfall`) the fall is cut
  off and the world re-laid, and the velocity is carried by `Rebased::way`.
- **Course.** `C` sets `Course` to the mark ahead; out of the air the ship
  only turns toward it (`toward_course`), throttle stays the player's.

## What other games do

Elite, Star Citizen, No Man's Sky, Outer Wilds and KSP share one shape:

1. The ship is a body with thrusters on six axes and keeps its momentum.
2. The world adds forces: gravity toward the near body, drag and lift by
   air density. Density falls to nought with height, so space is just the
   case with no air.
3. Flight assist turns keys into thrust: the keys ask for a velocity and
   turn rate, assist fires thrusters to reach them within their limits. On,
   let go it brakes to a stop (in air it also holds against gravity and
   levels); off, it drifts.
4. Up is from gravity, and the levelling fades with it.
5. Long trips are a separate drive (supercruise, pulse, quantum) whose speed
   scales with distance to what is near. Normal flight has a fixed top.

## Design

- **State.** One `velocity` and `angular` (body rates), in one frame for the
  whole flight. Its place is `Space.at` (f64, from home's middle) always; the
  `Transform` is drawn from it through the floating origin, so there is no
  air/space hand-over and nothing to reshape at landfall.
- **Thrusters.** The fit gives a push per axis (ahead, astern, lateral,
  vertical) and turn rates (pitch, yaw, roll), from `docs/vehicledb` rows.
- **Environment.** For the nearest body: `g` toward its middle, falling off
  with distance squared, and air density from its height in that body's air
  (home and Ochre have their own scale heights). Drag and lift scale with
  density; at nought density there are none.
- **Assist** (on by default, a key toggles it). Keys ask for velocity in the
  ship's frame up to `top`; assist commands thrust to reach it, gravity
  included, so let go it hovers in air and stops in space. Levelling (pitch
  and roll to the local up) is weighted by `g` and density, so far from a
  body the ship turns freely on all axes. Off: keys are raw thrust.
- **Travel drive.** A key engages it out of the air only: speed up to a
  cap by distance to the nearest body or station (today's gear curve moves
  here), dropping out near a body's air or Meridian's docking zone.
- **Ground and pads.** Sweep, skim and touch-down stay as they are, fed the
  new velocity. Landing on pads (`launch.rs`) is unchanged.

## Autopilot

The player sets a destination (a body, Meridian, a pad, a marked place);
the ship flies there by the same controller, as a pilot pressing keys would:

- It plans a path that curves, never a straight snap: turn toward the
  target at the ship's turn rate, climb out of the air on a slant, engage the
  travel drive, drop out ahead of the target, slow on a braking curve
  (`v² = 2·a·d`), and come into its air or docking zone by an approach line.
- Its output is the assist's inputs (asked velocity and turn), so it obeys
  the ship's limits and looks flown.
- The player can stand up from the helm and walk the ship (cook, tend the
  ship) while it flies; touching the controls at the helm takes over.
- Arrival hands back with the ship held: hovering in air, stopped in space,
  or set on a pad when the destination is one.

## Steps

Sizes S/M/L. Each lands with a scenario in `game/play/scenarios/`.

| # | Step | Scenario | Size | Needs |
| - | ---- | -------- | ---- | ----- |
| 1 | **Done** (the aim a course held was read as the mouse's once the course ended; `chase` hands it back level). **Landfall seam.** Find why a ship re-laid on Ochre speeds back out; fix it in today's model. | `loop` passes; a dive in from home's side settles in Ochre's air. | S–M | — |
| 2 | **Done** (`Bodies::near`). **Environment.** `g` and density from the nearest body, a pure function with tests; not yet read by `fly`. | unit tests | S | — |
| 3 | **Done** (V toggles assist; on, the air feel is today's; off, gravity and air-scaled drag). **Momentum and assist.** `fly` integrates thrust + gravity + density-scaled drag; assist reaches the asked velocity. Air feel tuned to match today's (hover, top speed). | `coast` (let go in space, it stops under assist, drifts with assist off), `ship`, `moves` | L | 2 |
| 4 | **Dropped** (the seam was the camera's, step 1; both place-keepers now fly by one set of rules). **One frame.** Place always `Space.at`; the air/space branches in `fly` go. | `loop`, `station`, `berth` | L | 3 |
| 5 | **Done** (out of the air, by hand, it turns on all its axes: loops and rolls). **Free attitude.** Pitch and roll on all axes; levelling weighted by gravity and air. Mouse aim drives pitch/yaw. | a loop and roll by Meridian; level hover over home | M | 3 |
| 6 | **Done** (J; out of the air without it the gear stops at the air's top). **Travel drive.** The gear curve moves into a drive engaged out of the air. | home → Ochre in a few minutes, dropping out at its air | M | 4 |
| 7 | **Done** (C sets the course and lights the drive; full push, eased nose, climbs out of the air on a slant; A or D take it back). **Autopilot to a mark.** Destination set from the course mark; curves there and stops. | home pad → Meridian's docking zone hands-off | M | 6 |
| 8 | **Done** (F at the helm out of the air; the ship flies level and bears the player; sitting again takes the helm). **Walk while it flies.** The pilot leaves the helm on autopilot; the ship's inside stays the player's frame. | stand, walk to the galley, sit back down on arrival | M | 7 |
| 9 | **Done** (`space::approach`: up over the decks, across, turned, down, landed). **Autopilot to a pad.** Approach line and set-down on a free pad. | home → Meridian pad by the cantina, hands-off | M | 7 |

## Keys

V flight assist, J travel drive (out of the air), C course for the mark
ahead (flies itself there), F leaves the helm to the ship (on a course, or
held still), A or D take a course back. Out of the air, flown by hand, it
turns on all its axes: mouse and arrows pitch, mouse and A or D yaw, Q or E
roll; the eye rides behind it with its up.

## Done since

- Loops and roll out of the air (`Ship::free`, `Orbit::frame`).
- Walking aboard in the air: the ship bears the player through the world
  moving under both.
- The marks in the air while flying, the planet underfoot left out.
