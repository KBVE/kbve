---
audited: 2026-11-26
status: partial
issues: [126]
---

# Rareicon — Elevators a Player Can Actually Ride

Tracked in #126.

Players report that the lifts are hard to ride. This plan says where the lift
stands, what goes wrong for a player, ranked by how much it hurts, the cause
of each problem, and a fix plan in small phases. Every rule fix lands once, in
`rareicon_world`, and both ends walk by it. Nothing is doubled.

Researched 2026-11-01 at `27290796`. The rules were read, run with a probe
over the real rule functions, and played natively in host mode by a scripted
player (see "Runtime data").

## Status, 2026-11-21

Phases 1-4 landed (`keep_open_to`, `549d7b6d`, `bd3d06a3`, `420a4afd`).
Phase 5 landed as `world::clock::TickHour`: `keep_now` reads the tick's
unheld hour, so a held clock no longer stalls the lift's timetable. Phase 7
landed with `648083f1`: a follower at the foot of the shafts boards the car
at its mouth, and a body in a shaft walks straight, so it steps off at the
top. Phase 6 landed as `dim2::walk` writing `Velocity` as what the step
came to, with `actor::player::Leaning` turning a stopped body toward the keys.
Every phase is in. `tools/merged-play` step `L` rides it against the real
server: board, lean on the rails at the top, deck, party, and back down. The
table below is as researched.

## Where it stands

There is one elevator system: the **dock tower's lift**. Drawbridge leaves
(`bridge.rs`), portcullises (`great_doors`) and the airship deck move, but
nobody rides them up and down. `cart::Riding` is a cart seat. It is a
different thing, though it shares the name.

| Piece | Where | What it does |
| --- | --- | --- |
| Timetable | `crates/rareicon_world/src/structures.rs:263-357` | Two cars on one rope, `CAR_WAITS` 8 s at each end, `CAR_RIDES` 6 s between (28 s round). Car 1 runs half a round behind car 0. A pure function of `WorldTime`: nobody calls a car and nothing is sent. |
| Geometry | `structures.rs:88-150` | Each car is a 3×3-tile shaft on the core's east face. Car 0 sits south of the middle line and boards from its south side; car 1 sits north and boards from its north side. Either one also boards from the east. You get off at the top only westward, into the core (the deck). |
| Walk rule | `step_on`, `structures.rs:795-868`; shafts closed in `clear_on`, `:1186-1196` | On the ground, a body may enter a shaft only while its car is `Down`. Inside, `Riding` holds the body in the shaft (`shaft.keep`). `Up` lets it step west onto the deck (`Storey::DECK`). On the deck, the body steps into a car only while that car is `Up`. |
| Height | `elevation`, `structures.rs:660-690` | Anything in a shaft stands at `car_floor_of(now)`, whatever its storey. |
| Shared walker | `mmorpg_net::dim2::walk`, `dim2.rs:1458-1630` | Predicted on the client for `Driven` bodies, run on the server for all. Reads `dim2::Now`. |
| Clocks | server `hours::advance` (FixedFirst); client `net::intent::keep_now`, `intent.rs:92-112`, from `world::clock` + `ClockSetAt` | A rollback rewinds `Time<Fixed>` and re-runs `FixedFirst`, so a replayed tick reads its own hour. |
| Storey on the wire | `dim2.rs:1893-1901` | Replicated and predicted. Interpolated by taking the newer value. |
| Drawing | `scenery/built.rs:772-820` (cars, gates), `swing_gates` `:3065`, `iso/cards.rs:1198-1233` (`Rides`, shaft sort), car fade `built.rs:2748` | The cars are sprites at the shaft. The gate rails show while their car is away. |
| Followers | `way_to_on`, `structures.rs:901-979` | Rides a car when already in one. Otherwise the tower's house stairs come first (`house::way`). |
| Tests | `structures.rs` tests ~`1557-1925`; `server/src/movement.rs:301`; `game/src/net/intent.rs:480` | Board, ride, step off at the top, ride down. |

The player gets no prompt, no HUD hint, no sound and no countdown. Nothing in
`ui/` mentions a lift. The only cue is the gate rails, which pop in and out
instantly.

## Runtime data

**Rule probe.** A scratch integration test drove `step_on`, `elevation`,
`car_of` and `way_to_on` at 30 Hz. It was not committed; recreate it from the
experiments below.

- Waiting. A car is down 57% of the round. Waiting for car 0 alone takes
  7.1 s on average, 20 s at worst. Taking whichever car comes first: 1.3 s on
  average, 6 s at worst. Getting that shorter wait means knowing that the
  other car boards from the far side of the shaft pair.
- The departure edge is sharp. A walker setting off from `boarding_of(0)`
  (one tile out) rides only if it sets off at least 0.4 s before the car
  leaves (0.2 s when running). Any later and it is pushed back out onto the
  ground as the car goes. A body whose centre stands 0.5 px inside the mouth
  rides; at 0.5 px outside, it stays behind.
- Getting off. At the top, west takes 18 ticks to reach the deck. East,
  north and south do nothing at all. At the bottom, a body that boarded on
  the deck can leave south or east only. West and north keep it in the shaft,
  still on `Storey::DECK`.
- Clock skew. The same walk was run with the two ends' `now` apart by 33 ms,
  100 ms and 250 ms. In a 2 s window round departure, the outcome flipped
  (one end rides, the other stays) for 12, 20 and 35 of 200 set-off times.
  The worst gap was 125 world px, counting the car's height.
- Followers. A follower 20 tiles south of the lift, whose leader is on the
  deck, heads for the tower door (4.5, -5.0) at every second of the round,
  never the lift. Followers take the stairs.

**Native host-mode play.** This was the `soak` profile, `--features
net,clock`, at tower 2 (car 0 at 616,728), with `RAREICON_SPAWN=616,688`. A
scratch `dev::lift` plugin pressed the keys and logged one row per tick, and
canvas PNGs were captured offscreen. On a native host build the server runs
in its own app and thread, so the client really predicts and rolls back.

| Run | Link | Rollbacks | Where |
| --- | --- | --- | --- |
| run0 | in-process, ~0 ms | 0 | — |
| run1 | 80 ms ±20 each way (RTT 227 ms) | **19 (192 ticks replayed)** | **All 19 came while the player held a key into the car's rail, waiting at the top.** None came at boarding, during the ride, stepping off, or at the missed departure. |

- Boarding and the ride matched the rule exactly. The body stood 0.13 tiles
  inside the car. Its elevation tracked `car_floor_of` on every tick, from 0
  to 12 tiles in 180 ticks. Steady-state clock skew between `iso::now()` and
  `dim2::Now` was −0.01 s (−0.24 s only while booting).
- Waiting at the top while holding S, the position cycled −1.28 → −1.37 →
  −1.46 → −1.28 tiles, a 3-tick sawtooth of 2.8 px, for the whole 8 s wait.
  On screen the body shook between −1.2 and +0.7 px, flipping direction 125
  times in 188 ticks. The walk animation ran on the spot at speed 42 the
  whole time, and the same happened through the 6 s ride down.
- The late attempt (set off 0.25 s before departure) was pushed out to
  exactly the mouth minus the body's feet (y 700.5) as the car left.
- The camera trails the rising player by up to 9.7 px. That is within its
  normal pixel stepping.
- Visibility in the shots: in run0, mid-ride-down, neither the car nor the
  player was visible, hidden behind the uncut tower. In run1 the tower was
  instead cut down to its ground storey, so the car and riders float in a
  bare timber frame with no deck. At tower 2, a tree stands in front of car
  0's mouth and hides the waiting player and the boarding car. Companions
  standing beside the player did ride along.

## Failure modes, ranked

### 1. Nothing tells a player it is a lift, when it comes, or which way in

The car runs to a timetable nobody sees. The player gets no prompt at the
mouth, no "next car in N s", no bell, and no closing gate before departure;
the rails just appear (`swing_gates`, `built.rs:3065-3077`). The open side is
south for car 0 and north for car 1, and the second car is the one that cuts
the worst wait from 20 s to 6 s. Nothing points a player round to it. The
departure edge is sharp: arrive 0.4 s late and you are put back on the ground
as the car leaves without you (`clear_on`, `structures.rs:1188-1194`). From
the ground, a player who walks up to an empty shaft sees a timber frame and a
fence, and most will take it for scenery.

*Root cause:* the rules are right but invisible. Departure is one tick with
no warning window, so the moment that decides boarding is the moment the
player has least chance to see.

### 2. Waiting at the top, the body shakes and keys feel dead

In a car that is `Up`, `step_on` lets a step through while `to` is still in
the shaft (`structures.rs:816`) and clamps it back `feet` inside only once it
leaves (`:817`). Pressed against any rail but the west one, the body walks
to the very edge, out by one step, and is snapped back: the 2.8 px sawtooth
measured above. Online, which tick the snap lands on depends on when the
input reached the server, so it mispredicts and rolls back. That was every
one of run1's 19 rollbacks.

Throughout, `walk` writes `Velocity = wanted` before the rule clamps the
position (`dim2.rs:1538`, `:1598`), so the rig plays a run cycle in place. The
dead keys last for the whole wait (8 s) plus the ride (6 s). East, north and
south do nothing at the top, and west and north do nothing at the bottom for
a body that boarded on the deck. None of this is signposted.

*Root cause:* the `Up` branch is the only one that uses `holds` rather than
`keep` for a step that stays in the shaft. `Riding` uses `keep`, and it is
stable, as the log shows: 180 ticks at −1.28 tiles.

### 3. The rider vanishes or floats

The cutaway decides on the rider's storey. A rider who boarded from the
ground is `Storey::GROUND` all the way up (`stands_on` keeps the storey in a
shaft, `structures.rs:647-650`), so the tower is either left whole and hides
the car (run0) or cut to its ground storey so that the deck the car arrives
at is gone (run1). The car sprites fade only with the tower's own fade
(`built.rs:2748-2754`). Trees in front of a shaft's mouth are not cut for the
player (tower 2).

*Root cause:* height in a shaft comes from the timetable while the storey
stays where the body boarded, and the drawing reads only the storey.

### 4. A mispredicted departure is a whole-car-height jump

Boarding is decided on the one tick the car leaves. If the two ends disagree
about that tick, one has the body rising with the car and the other has it
pushed out. The XY difference is a few pixels and `decay_position_error`
eases it, but height is derived from shaft membership and nothing eases it,
so the body pops by up to 12 tiles. The probe shows that even a 33 ms skew
flips the outcome. Today the clocks agree to the tick and run1 had no
rollback at boarding, so this is a latent risk rather than the cause of the
reports.

It has a way to become live. `world::clock::tick` holds the clock when the
server's hour is up to 1 s behind it (`clock.rs:79-83`) but moves `ClockSetAt`
on regardless. `keep_now` (`intent.rs:92-101`) then works the tick's hour out
from a held clock and a moving origin, so `Now` stands still or runs ahead of
the server's for up to a second after a backward tick resync. Input that
arrives late at the server, which the netplay relay's jitter produces, makes
the server walk a different input on that tick with the same result.

*Root cause:* a one-tick, all-or-nothing decision, plus a client hour that can
drift from tick-exact while the clock is held.

### 5. Other players walk through the gate and pop onto the car

Remote bodies are drawn `DRAWN_LATE` (100 ms) plus half the round trip behind
the server, but the car is drawn on this client's predicted clock, which runs
ahead. A remote player who boards in the last ~0.2–0.3 s is drawn walking
into a shaft whose car has already left. Height comes from the shaft, so they
appear on the car mid-air through the shut gate. The same thing happens in
reverse when they step off just before the car leaves the top.
`Storey`'s take-the-newer interpolation (`dim2.rs:1898-1901`) switches at the
start of the segment, which is harmless here. Low severity.

### 6. The party splits at the lift

`way_to_on` asks the house stairs (`house::way`) before the lift unless the
follower is already in a car (`structures.rs:925-931`). Allies at the
player's side ride along, but any that are further off go round by the door
and four flights of stairs. They arrive long after the leader and come down
by the stairs too. This is a choice that looks like a bug to a player.

## Fix plan

Each phase is one reviewable change. The rule changes (1, 2) alter what
`dim2::walk` predicts, so they ship as a **paired server + web cut**. No
wire type changes, so `PROTOCOL_ID` holds. The rest are web-only.

### Phase 1 — a car holds its rider still (rule; server + web)

In `step_on`, make the `Up` branch keep a step that stays in the shaft:
replace `Car::Up if shaft.holds(to) => to` with `shaft.keep(to, feet)`,
keeping the `core.holds(to)` exit first. Tests in `structures.rs`: a rider
pressing each of the four ways at the top for 300 ticks holds one position,
and west still steps onto the deck. Before landing it, run
`server/src/movement.rs`'s step-off test and `intent.rs`'s predicted step-off.

Expected: the shake and the run1 rollbacks go away. Re-run the run1 probe and
expect 0 rollbacks while waiting.

### Phase 2 — last call, then the gate shuts (rule; server + web)

Add `CAR_CLOSES` (about 1.5 s) at the end of each `Down` and `Up` wait. In
`structures.rs`, add a pub `Car`-side query, `closing(now, which)`. While a
car is closing, its shaft takes no one new (`clear_on`, and the deck boarding
in `step_on`) and lets out anyone who wants to leave. The all-or-nothing tick
moves to a moment that is announced, and nobody stands half in the mouth when
the car goes. Keep `CAR_WAITS` long enough that the open window does not
shrink: 8 s open plus 1.5 s closing. Tests: a body entering during closing is
held at the gate; one inside rides; neither end differs with `now` skewed by
a tick at the departure tick (the E7 experiment as a test).

Add `structures::next(now, which, Car) -> f64`, the seconds until a car is
next `Down` or `Up`, for phase 3 and for crew dialogue later
(`docs/plans/rareicon-transport` §3c). `soonest` should share it rather than
scanning 400 steps.

### Phase 3 — show the lift (web)

- Gates swing shut over `CAR_CLOSES` and open on arrival, as frames read off
  `closing`, instead of popping.
- A bell when a car arrives or starts to close, heard near the tower.
- Standing within a few tiles of a mouth on the ground or the deck, a
  world-space plate over the mouth: "Lift: up in 4 s" or "Lift: boarding",
  with an arrow on the open side and the car that is coming. On touch the
  plate itself is the cue, since there is no key to press.
- Inside a car: a plate showing the destination and "step west to the deck".
  The rails on dead sides are drawn as rails.

All of it reads `car_of`, `closing` and `next`. None of it decides anything.

### Phase 4 — see the rider (web)

For the cutaway and the car fade, a body in a shaft counts as on the storey
its car's floor has reached (a pure helper beside `elevation`, so the kit and
`seen_upstairs` ask one question): the tower is cut above the car rather than
at the boarding storey, and the deck is drawn once the car reaches it. Fade
trees and props that stand in front of a shaft's mouth the way buildings in
the way fade. Check with offscreen shots at a car's down, mid-ride and up
times, pinned with `RAREICON_SHOT_HOUR` and `RAREICON_SPAWN` in the shaft;
the car's state is a function of the pinned clock.

### Phase 5 — `Now` from the tick, never from a held clock (web)

`keep_now` works the tick's hour out from the last `Hour` and the tick number
(`Hour::at`, already exact by tick) rather than from `Clock` + `ClockSetAt`.
The held `Clock` stays as it is for the sky and the trees. Test: during a
hold, `Now` still advances one step per tick and equals the server's hour of
that tick.

### Phase 6 — run-in-place reads as standing (rule in `mmorpg_net`; server + web)

Where `step_on` clamped the whole step away (`to == from` after the rule),
write `Velocity` as what was actually moved. Today it is what was asked for.
This is a change to `dim2::walk` for every wall, not only lifts, so it needs
its own measurement in `web-e2e-netplay` (velocity is the rig's input and has
a rollback condition, `velocity_follows_position`). It can be deferred if it
moves the slide numbers in `net/connect.rs`.

### Phase 7 — the party rides together (rule; server)

In `way_to_on`, a follower within a few tiles of a tower whose leader is on
its deck, or whose leader is in one of its cars, takes the lift before the
stairs. Arrival spots in the car come from `arrival` so three bodies do not
aim at one point. Server only (`companions.rs:540`, `walk.rs:134`). The
offline copy in `actor/duty.rs:183` reads the same function.

### Not doing

- **Sending the car's state or a per-body "in car" component.** The
  timetable is shared and rollback-safe already. A replicated car would be a
  second answer to drift from it.
- **Drawing remote riders on their own clock** (failure 5). The car cannot be
  drawn at two times. Phase 2's closing window shrinks the gap a remote rider
  can fall into, which is enough for now.
- **Call buttons.** A called car is state both ends must agree on, and
  there are only a few seconds of wait left after phase 2.

## Checks

- `cargo test -p rareicon_world`, and `--features bevy`, for phases 1, 2 and 7.
- `cargo test -p rareicon-server` (`movement`, `companions`) and
  `cargo test -p rareicon` (`net::intent`) for the step-off tests.
- Re-run the host-mode probe with 80 ms each way after phases 1 and 2.
  Rollbacks while riding should be 0, and the screen offset while waiting at
  the top should be constant.
- `moon run rareicon:web-e2e-netplay` before and after phase 6.

## How the data was taken

The probe plugin pressed W/A/S/D (each chosen as the closest match to a world
direction through `MoveIntent::to_world_dir`) in `PreUpdate`, and in
`FixedPostUpdate` outside rollbacks logged per tick: the tick, `Now`, both
cars' state, the position relative to car 0, the storey, which shaft,
`elevation`, `car_floor_of`, speed, the drawn-minus-simulated offset,
`VisualCorrection` error, `PredictionMetrics` rollbacks, RTT, and the
player's feet on screen relative to the camera. Lag was set by giving
`lightyear::prelude::Link::recv.conditioner` a `RecvLinkConditioner`, client
side from the plugin and server side from the hosted app. It is not committed;
it is about 250 lines and can be recreated from this description.
