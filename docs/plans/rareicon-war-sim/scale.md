# rareicon War Sim — what limits a battle

Phase 3 of [the plan](README.md): find what breaks first as a battle grows
through 100, 250, 500 and 1000 units. Measured 2026-11-05 on `e1180fcb` plus the
harness in this change. File and line references are to that commit.

## The answer

**The client's frame breaks first, between 250 and 500 units.** Per-frame work on
the frame thread has a best run of 5.5 ms at 250 and 9.6 ms at 500, against a
budget of 8.3 ms. At 1000 every frame is over. Nothing on the server is close
at that size.

| Order | What | Where it gives out | Evidence |
|---|---|---|---|
| 1 | Client frame | 250 to 500 units (about 420, estimated) | Measured, noisy |
| 2 | Pathing | About 1000 soldiers marching at once | Measured, noisy |
| 3 | Near lookups | Past 2000 units, and silently: it never shows in a tick | Shares measured; time estimated |
| 4 | Replication bytes | Linear to 2500, then runaway by 3000 | Measured, solid |
| 5 | Conduct and decide | Not reached: 1.45 ms at 2000 | Measured |

Bytes are fourth as a *cliff*, but they are the first thing to matter to a real
link: 1000 units is 3.3 Mbps to one client, and nothing in the tree caps it.

## Where things stand

**A war is fixed-size.** `SQUADS` and `HORDE` are constants
(`apps/rareicon/server/src/war.rs:32-33`), so the first battle is 30 soldiers and
40 slimes. `in_line` (`war.rs:106`) stands squads 64 pixels apart in one line,
which at 100 squads is 6400 pixels of a field `CLEAR` (`war.rs:45`) makes about
960 across. `Soldier::squad` and `March::squads` are `u8`
(`crates/mmorpg_net/src/dim2.rs:837`, `:844`), which caps an army at 256 squads.

**A body costs the client dozens of entities.** Every sprite is drawn again as a
card (`apps/rareicon/game/src/iso/cards.rs:780` `deal`), and a dressed body
(`game/src/net/bodies.rs:137`) is a rig of layers. `memao::bake`
(`game/src/actor/memao/bake.rs:1-10`) composites a figure to one card, but only
into 4 pages of 2048 (`bake.rs:37-40`); past them a figure is drawn from its
layers. `net/war.rs:206` adds a UI node per soldier, and `:246` walks them every
frame.

**Near runs off the tick, so its cost never shows in one.** `gather`
(`server/src/near.rs:295`) hands a batch to a worker and returns at once while
that batch is still flying (`:301`). A slow worker does not slow a tick: it
lowers how often every body gets a fresh answer, with no number moving. Inside,
`nearest` (`near.rs:179`) calls `Level::fights` (`near.rs:202`) on each candidate
in range before asking whether it is any nearer than the best so far, and that
runs `floor_between` (`crates/rareicon_world/src/structures.rs:534`,
`structures/house.rs:2648`), which looks up houses even on open ground.

**Marching does per-body work every tick.** `navigate` (`server/src/navigate.rs:411`)
calls `walk::toward` (`server/src/walk.rs:109`) and `step_to` (`:185`), then
`Routes::heading_on` (`server/src/route.rs:94`), then `Field::ahead`
(`crates/rareicon_world/src/route.rs:517`) for each body, though a squad shares a
goal. On ground not yet laid, every tile query falls through `height::walkable`
(`crates/rareicon_world/src/height.rs:372`) to `chamfer::cut`
(`crates/rareicon_world/src/chamfer.rs:33`), which asks `settle::beside_road`
(`crates/rareicon_world/src/settle.rs:517`) *before* looking at any height, so a
flat tile pays for a road search on its way to a `None` its heights would have
given. `lay_ground` (`server/src/route.rs:344`) looks every 16 ticks and works 32
chunks at once. `Routes` keeps 32 fields, starts 4 spreads a tick
(`route.rs:32`, `:41`) and shares a field between goals 2 tiles apart (`:47`).

**Slimes are sent by position; soldiers are not.** `Paced` (`server/src/walk.rs:21`)
sends a `Gait` instead of a position every tick. Squads have it
(`server/src/squads.rs:229`); `beasts::put_down` (`server/src/beasts.rs:363`) does
not. A client's interest is the nine cells round the driven body, each `CELL`
832 pixels (`server/src/sight.rs:25`), so a whole battle on a field is in sight
of everybody on it. `prioritise` (`sight.rs:187`) only sends a body less often
when it is off screen. There is no bandwidth cap anywhere in `apps/rareicon` or
`crates/mmorpg_net`, and no stated budget to measure bytes against.

## What was measured, and how

- **Machine:** Apple M4 Max, 12 performance and 4 efficiency cores, not the plain
  M4 the 8.3 ms budget is quoted for. Which display the window opened on, the
  built-in panel or an external one at 60 Hz, was not recorded.
- **Load:** other sessions were building throughout, and it dominated the run.
  Load is the one-minute average, at the start and end of each run, and sits
  beside every row. **A row is marked noisy where either end is over 12.** The
  machine reached 132 during this work, and World of Warcraft was open when it
  began.
- **Server:** `BENCH_SCENARIO=war`, new here, with one real client, 1800 ticks at
  30 Hz, the binary run directly. `wall` is the whole of `app.update()`. The old
  `tick_*` figure closes at `FixedLast`, so it leaves out sight and replication's
  send.
- **Bytes:** measured, every payload counted on a relay between the server and a
  real lightyear client (`server/src/bench_client.rs`). Application payload with
  netcode; no UDP or IP headers.
- **Client:** `moon run rareicon:game-soak` with `RAREICON_WAR_SOAK` (new here),
  a hosted war with the server on its own thread in the same process. Work
  figures are `hitch`'s `work main` and `work render` from the last whole
  30-second window, which is all battle. They leave out the wait for a drawable.
  **Use these and not frame length.** A heavy frame snaps to 16.7 ms, so at 500
  and 1000 p50 reads 16.6 whatever the work was, and nearly every frame counts
  as over 8.3 by length alone.
- **Attribution:** `sample` on unstripped builds (`--profile soak`), shares of
  samples not spent idle. `release` has `strip = true`, so a sample of it is
  bare addresses; the first sweep's samples could not be used.

## Measurements

### Client frame

Units means soldiers and slimes as raised, muster's 70 included. Each row is one
soak. "over" counts frames past 8.3 ms of work in that window.

| Units | Load | Entities | Main mean ms | Main worst | Main over | Render mean | Render over | Frames | `deal` ms/frame | Frame worst ms | Quiet? |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 100 | 11.9/9.8 | 12,456 | **3.9** | 17.8 | **1** | 3.4 | 0 | 5044 | 0.40 | 44 | yes |
| 100 | 14.6/18.5 | 12,822 | 9.2 | 137.4 | 459 | 8.0 | 449 | 1768 | 0.82 | 131 | noisy |
| 250 | 25.6/13.7 | 18,473 | **5.5** | 23.3 | **19** | 4.5 | 12 | 3517 | 1.04 | 63 | noisy |
| 250 | 24.8/14.6 | 18,310 | 6.6 | 75.7 | 60 | 5.2 | 35 | 1753 | 1.18 | 97 | noisy |
| 250 | 9.8/13.2 | 18,770 | 10.6 | 97.3 | 1378 | 10.1 | 1140 | 2284 | 1.42 | 103 | noisy |
| 250 | 11.5/21.0 | 18,790 | 12.0 | 144.0 | 1558 | 13.1 | 1292 | 1791 | 1.61 | 159 | noisy |
| 500 | 53.2/32.1 | 27,939 | **9.6** | 176.0 | **787** | 7.2 | 69 | 1557 | 2.57 | 1048 | noisy |
| 500 | 11.0/14.6 | 28,654 | 12.3 | 77.9 | 1304 | 10.0 | 645 | 1703 | 2.63 | 161 | noisy |
| 1000 | 10.5/7.5 | 50,332 | **14.2** | 34.2 | **1651** | 10.3 | 1641 | 1651 | 4.92 | 98 | yes |
| 1000 | 39.2/26.7 | 49,610 | 17.4 | 86.8 | 896 | 10.8 | 895 | 896 | 6.31 | 172 | noisy |

Calm before the battle, with the muster only, ran at p50 4.8 to 5.6 ms on a good
run. Entities start at 11,000 and peaked at 59,121 at 1000 units: **about 44 a
body** (48,111 more entities for 1077 more bodies, soldiers and slimes together).

How to read it:

- 100 is clean. 1000 is over on every frame, quiet machine included.
- **250 is the knee, and it is bimodal.** Four runs split two and two, and the
  split does not follow load: the best run started at 25. `deal` stayed within
  1.04 to 1.61 ms through all four. It fits when nothing interferes, with no
  margin. Why the other two ran at twice the work is not known.
- Best main by size is 3.9, 5.5, 9.6, 14.2. Interpolated, that crosses 8.3 ms at
  about 420 units. **That figure is an estimate** from noisy rows.
- `deal` is the steadiest number here and close to linear, about 5 µs a body a
  frame.

Where the frame goes at 1000, by `sample` (load about 20 to 30, noisy; 21,188
busy samples):

| Share | What |
|---|---|
| 11.6% | `iso::cards::deal` |
| 11.6% | `wgpu` command encoding (`encode_render_pass` 6.4, `encode_compute_pass` 5.0) |
| 8.4% | `near::Batch::answer`: the hosted server's, on the player's own machine |
| 5.1% | `render_system` |
| 3.1% | `memao::bake` |

Logging is at most about 2% of it, though the client logs `a patch took away
nothing` 151,191 times in a 75-second soak at 1000 (5,719 at 100, 42,039 at 250,
92,133 at 500). See the bytes below for why. The count was the same in the good
and bad runs at 250, so it is not what splits them.

### Server tick

Up to three passes a size. Pass A had `sample` attached for 15 seconds of the
run; pass B had nothing attached; pass C ran beside a per-second CPU log.

| Units | Pass | Load | Wall p50 | p99 | Worst | Ticks >33 ms | Quiet? |
|---|---|---|---|---|---|---|---|
| 0 | B | 5.2/5.4 | 1.64 | 6.8 | 17.4 | 0 | yes |
| 100 | B | 5.4/10.6 | 1.42 | 49.9 | 99.1 | 37 | yes |
| 100 | A | 10.1/11.9 | 1.54 | 73.6 | 120.8 | 64 | yes |
| 250 | A | 11.9/6.3 | 3.04 | 6.8 | 18.5 | 0 | yes |
| 250 | B | 10.6/11.0 | 3.50 | 58.4 | 125.5 | 34 | yes |
| 500 | A | 6.3/7.3 | 7.65 | 15.9 | 79.9 | 3 | yes |
| 500 | B | 11.0/7.8 | 2.54 | 28.3 | 91.6 | 14 | yes |
| 1000 | A | 7.3/9.5 | 4.03 | 56.8 | 105.9 | 52 | yes |
| 1000 | B | 7.8/10.4 | 4.78 | 59.1 | 118.4 | 54 | yes |
| 1000 | C | 52.5/59.6 | 9.52 | 58.1 | 135.2 | 52 | noisy |
| 2000 | A | 9.5/5.8 | 6.79 | 10.8 | 23.4 | 0 | yes |
| 2000 | B | 10.4/18.1 | 9.27 | 54.3 | 131.5 | 66 | noisy |
| 3000 | soak build | 6.9/6.3 | 11.38 | 28.6 | 34.7 | 2 | yes |

The tick is 33.3 ms. **p50 is well inside it at every size, even 3000.** p50 does
not rank sizes on this machine: 500 read 7.65 in one pass and 2.54 in another,
and flips between about 3 and 8 inside a single run.

**The stalls are not explained.** Runs show bursts of 8 to 17 seconds with ticks
of 50 to 130 ms. Ruled out: `sample` (they happen with nothing attached, and the
500 run in pass A was sampled without one); any system (at 100 units the ticks
reach 120 ms and no span tops 6 ms in that run); unit count (100 is as bad as
1000, and 2000 and 3000 had clean runs). Client and server stall together, and
neither baseline run has one. Machine contention is the suspicion and **it is not
proven**: of four runs beside a CPU log, one lined up (stalled seconds 26% idle,
clear seconds 50%) and three did not, including 100 units at load 60, which
stalled in 3 seconds of 53 with the machine at 0% idle. Worst and p99 above are
therefore not properties of the game until this is found.

Cost by system, mean ms a tick from bevy's spans (pass A, 2000 units, load
9.5/5.8): `navigate` 1.64, `act` 0.93, `decide` 0.83, `jostle` 0.57,
`collect_changes` 0.50, `level` 0.31, `brawl` 0.28. Near shows 0.08 for `gather`
and almost nothing for `answer`, which is the trap below.

One `brawl` tick took 71.5 ms in one run at 500. It did not recur, and what it
was is not known.

### Pathing

Soldiers marched 2400 pixels at the far horde, `BENCH_APART=2400`.

| Marching | Load | `navigate` mean ms | Worst | Tick p50 overall | Peak second p50 | Ticks >33 ms | Quiet? |
|---|---|---|---|---|---|---|---|
| 250 | 5.8/5.3 | 5.43 | 11.3 | 7.88 | 12.0 | 0 | yes |
| 500 | 5.3/11.6 | 6.85 | 44.2 | 8.74 | 24.9 | 40 | yes |
| 500 | 18.1/15.5 | 6.57 | 26.9 | 8.33 | n/a | 66 | noisy |
| 1000 | 15.5/8.5 | 13.88 | 46.7 | 16.14 | 33.0 | 60 | noisy |
| 1000 | 18.6/23.4 | 17.36 | 55.8 | 21.51 | n/a | 314 | noisy |
| 1000 (soak build) | 72.4/63.4 | 37.32 | 225.0 | 38.81 | n/a | 1149 | noisy |

For comparison, 1000 soldiers and 1000 slimes in melee cost `navigate` 2.30 ms
(load 10.4/18.1). `navigate` is about 14 µs a marcher a tick at 500 and 1000,
and 22 at 250. **With 1000 soldiers
marching, tick p50 reached the 33 ms budget mid-route**, on a noisy run; the last
row shows how much of any figure here is the machine's.

Where a march spends itself, by `sample` of 1000 marchers (load 70 to 130,
noisy):

| Share | Early, ticks about 270 to 700 | Later, ticks 1115 to 1465 |
|---|---|---|
| `navigate` | 67.4% | 49.3% |
| `heading_on` | 62.1% | 41.5% |
| `Field::ahead` | 49.6% | 32.6% |
| `height::walkable` | **48.8%** | **5.5%** |
| `chamfer::cut` | 41.5% | 0.4% |
| `settle::beside_road` | **38.7%**, 25.9% self | **0.6%** |
| `route::passable` | 40.5% | 26.9% |
| `Built::at` | 11.3% | 23.5% |
| `Field::spread_for`, on workers | 23.5% | 28.9% |

So there are two costs. Early in a march the ground is unlaid and the road check
is a quarter of everything the server does; `laid` catches up and it goes.
What stays is the per-body `Field::ahead` and the spreads. A march back over the
same ground (load 70 to 90, comparing two halves of one run) cost 34.7 ms a tick
against 42.9 ms out: **only 19% cheaper, with the same mid-route hump**, so unlaid
ground is not the whole story. The return leg itself was not sampled: the sample
meant for it landed on ticks 1115 to 1465 of the way out, because long ticks
stretched the run.

### Near

| Units | Load | `Batch::answer` share | of which `floor_between` | Busy samples in `answer` |
|---|---|---|---|---|
| 500 | 27.8/31.1 | 38.8% | 33.3% | 2,085 |
| 1000 | 31.1/45.7 | 49.8% | 40.3% | 4,200 |
| 2000 | 69.9/72.4 | 50.2% | 41.1% | 8,350 |

All noisy. **It is the largest single cost on the server in a fight, and the spans
show almost none of it**, because it runs on a `bevy_tasker` worker. It doubles
with each doubling, so it is linear at these sizes; it was expected to grow with
density and did not. `floor_between` is about four fifths of it at every size,
counting its few calls from `structures::apart` outside near.

At 2000 units that is about 0.67 of a core, or **about 22 ms a tick. This is an
estimate**, from 8,350 samples at the 1.2 ms interval seen over 15 seconds, and
from a loaded machine. It leaves little of a 33 ms tick on one worker.

How often answers land was measured from `near::gather`'s time per tick (long
when it copies a batch, short when it passes):

| Units | Load | Batches a second | Worst gap, ticks |
|---|---|---|---|
| 500 | 114/137 | 22.4 | 9 |
| 1000 | 85/142 | 15.5 | 11 |
| 2000 | 122/89 | 20.8 | 24 |
| 4000 | 46/29 | 13.4 | 4 |

**Treat this table as rough.** It is not monotonic, the load is enormous, and the
floor the two kinds of tick are split by moved with load (0.03 ms to 0.0004 ms),
so the classifier is not stable between runs. It supports only this: answers are
already not every tick, and at 2000 a soldier went up to 800 ms without one. A
counter in `near.rs` would replace it (item 8).

### Replication bytes

The firmest numbers here. kB/s is the mean past the first second. Passes agree
to within 2%, and 8% at 100 units, at loads from 5 to 142.

| Units | Load | kB/s | Peak second | Mean kbps | `sent_to` estimate kbps | Packets/s at second 5 |
|---|---|---|---|---|---|---|
| 0 | 5.2/5.4 | 6 | 8 | 63 | 37 | 30 |
| 100 | 5.4/10.6 | 40 | 57 | 332 | 304 | 60 |
| 250 | 10.6/11.0 | 101 | 127 | 815 | 766 | 119 |
| 500 | 11.0/7.8 | 207 | 238 | 1,669 | 1,582 | 213 |
| 1000 | 7.8/10.4 | 416 | 480 | 3,355 | 3,183 | 402 |
| 2000 | 10.4/18.1 | 852 | 972 | 6,945 | 6,532 | 796 |
| 2500 | 6.3/16.4 | 1,512 | 4,602 | 12,310 | 8,088 | n/a |
| 3000 | 6.9/6.3 | 26,654 | 41,555 | 210,270 | 9,815 | n/a |
| 4000 | 45.7/28.8 | 65,141 | 114,556 | 513,325 | 13,304 | n/a |

- **0.42 kB/s a unit, linear to 2000.** `sent_to` runs about 5% low in that range,
  so it is a fair stand-in there; it is 40% low at no units, and useless past the
  cliff.
- The first second carries the join and the spawn: 593 kB at 1000, 1,822 kB at
  2000.
- **Slimes are nearly four times a soldier.** 500 soldiers and 10 slimes ran
  62 kB/s; 10 soldiers and 500 slimes ran 235 kB/s. The first is flattered by
  soldiers standing idle once the slimes were dead, since the ladder needs more
  than the two rates sum to.
- **The cliff.** 2000 is steady. 2500 runs near 1,010 kB/s with a burst to 4 MB/s
  at seconds 15 to 20 that recovers. 3000 climbs to 41 MB/s and holds. 4000 climbs
  to 111 MB/s, falls by half at 40 seconds and climbs again. It happens on a
  lossless in-process link, with `sent_to` still at 10 to 13 Mbps, so this is
  sending the same thing again and not more state. Steady traffic at 2500 is
  35 kB a tick, so a limit near 35 to 40 kB a tick is one lead. **The cause is not
  proven**, and a real client might behave differently: see the limits.
- **`Patch` is the leading suspect, and a real defect either way.** Every kill
  writes to the ground: `reap` calls `ground.remove(beast.born, ...)`
  (`server/src/beasts.rs:437`). `patch` (`server/src/ground.rs:433`) then sends the
  chunk's whole bucket, on `GameChannel`, ordered and reliable
  (`crates/mmorpg_net/src/lib.rs:322`). So a chunk's patch grows with its kills and
  is resent on each one: quadratic in the kills on a chunk, and invisible to
  `sent_to`, which sizes only components. Patches went from 6 in a run with no
  units to 968 at 500, 1,299 at 1000, 1,551 at 2000 and 1,716 at 4000, in 1800
  ticks. `war::muster` raises its horde through the same `put_out`, so a real war
  has this. Why 2000 stays flat if this is the cliff is not explained. A slime
  raised here also has no generated tile, so the client warns on each one
  (`game/src/net/ground.rs:241`), every time a patch repeats it.
- **Four clients at 1000:** `collect_changes` went from 0.35 to 0.79 ms, about
  0.15 ms a client, on a quiet run (6.5/5.2). A host's upload for four would be
  about 1.7 MB/s, or 13 Mbps. **That is an estimate**: only the first client is
  counted.

## Harness limits

Read these before leaning on a number.

- **The muster is shared, its layout is not.** `bench_world::clash` raises each
  squad through `war::raise_squad`, as `war::muster` does, so a soldier cannot
  drift from the real one. The `war` scenario (soldiers against a slime horde) is
  retired: a match is two armies, and `clash` is that load. Slimes are measured
  with `battle`.
- **The layout is a block, not the real line.** Squads stand 32 pixels apart in a
  square and the horde 16 apart, because `in_line` would not fit the field. Real
  armies will be spread differently, which moves near and pathing costs. Two tiles
  is also as near as goals come to sharing a route field, so the block may be
  kinder to `Routes` than a real order. A run at the real 64-pixel pitch was
  *cheaper* (`navigate` 23.7 ms against 37.3 ms) but moved soldiers out of the
  client's sight and ran at load 63 to 107. **Inconclusive.**
- **Bytes for clients after the first exclude netcode.** The first arrives by
  netcode. The rest arrive as a lobby's friends do, since netcode tells peers
  apart by an address channels do not have. Every byte table above is the first
  client's.
- **The bench's client draws nothing.** It takes in replication and ignores
  gameplay messages, which it clears with a warning. It is not the game, and
  `client_*` figures are not frames. The byte cliff was only seen with this
  client, and has not been reproduced with the real one.
- **The link is perfect.** No loss, no latency, no jitter. Bytes on a real link
  could be higher.
- **Slimes are not soldiers.** They split when slain, so unit counts rise mid-fight
  (293 to 323 at 500), and they wander and bite. Phase 2's enemy soldiers would
  fight differently. Soldiers barely fell: at most 5 of 250 at 500 in 60 seconds.
  No battle was fought to its end at any size.
- **`client_told_bodies` was wrong in the release runs** and counted only bodies
  with a `Position`. Those figures are not used here. It read 827 at the end of a
  1000-unit run once fixed.
- The bench's `sample` runs and the client soak are the `soak` profile, thin LTO;
  the size ladders are `release`. Rows are not comparable across the two to the
  millisecond. Hosted, the server shares the machine with the frame, so the
  client table includes that.

## Not measured

- A real client over a real link, and the byte cliff with it.
- WebGL2, WebGPU, or any browser: every frame here is native Metal. A browser's
  frame thread is single-threaded on wasm32, and will be worse.
- The plain M4 and a 120 Hz run. The GPU's own time.
- The stalls' cause, and why 250 is bimodal; see the frame pass for what it is not.
- Whether `bake`'s 4 pages fill in a real army. No soak up to 1000 warned that
  they had; how many looks a soak shows was not counted.
- Near's real cadence on a quiet machine.
- A march with the return leg sampled.
- Sight that follows the view, which this phase also names: not built, so not
  measured. Today the whole field is in everybody's nine cells.

## After the first server pass

Items 1, 2, 3 and 9 and the muster, measured 2026-11-06 on `112934ee` against
that plus this work. Same harness, but both sides on the `soak` profile, binaries
run directly, each pass before then after, a timing pass and a sampled pass kept
apart. Other sessions were building: **every row is noisy** by the rule above, so
compare a row only with its neighbour in the same pass.

Marching, `BENCH_N=1000 BENCH_APART=2400 BENCH_CLIENTS=1 BENCH_TICKS=1800`:

| Pass | | Load | `navigate` mean ms | Worst | Wall p50 | p99 | Ticks >33 ms |
|---|---|---|---|---|---|---|---|
| 1 | before | 29.4/26.2 | 17.71 | 74.9 | 21.8 | 56.7 | 153 |
| 1 | after | 26.2/20.7 | **10.28** | 33.8 | 13.3 | 40.0 | 30 |
| 2 | before | 47.7/41.6 | 24.86 | 142.6 | 32.7 | 101.9 | 840 |
| 2 | after | 41.6/39.2 | **12.53** | 36.0 | 17.5 | 40.3 | 69 |

`navigate` fell 42% and 50%. Item 9's check asks for half: met on one pass of two.

Fighting, `BENCH_N=500 BENCH_CLIENTS=1 BENCH_TICKS=1800`:

| Pass | | Load | Wall p50 | p99 | Worst | Ticks >33 ms | Mean kbps |
|---|---|---|---|---|---|---|---|
| 1 | before | 20.7/30.3 | 8.13 | 21.9 | 37.5 | 3 | 3,357 |
| 1 | after | 30.3/47.7 | 8.96 | 23.1 | 170.2 | 5 | 3,361 |
| 2 | before | 39.2/49.7 | 10.06 | 38.1 | 176.6 | 20 | 3,317 |
| 2 | after | 49.7/34.5 | 9.09 | 45.0 | 125.1 | 33 | 3,349 |

**The tick does not move, as this document said it would not:** near runs off it.
What moved is the workers. `sample` of 15 seconds, busy samples:

| Fight, `BENCH_N=1000`, 2000 units | Load | All busy | `Batch::nearest` | `floor_between` |
|---|---|---|---|---|
| before | 41.8/24.0 | 10,555 | 6,928 (65.6%) | 5,156 (48.8%) |
| after | 24.0/13.5 | 4,896 | 1,677 (34.3%) | 9 (0.2%) |

| March, `BENCH_N=1000 BENCH_APART=2400` | Load | All busy | `navigate` | `Field::ahead` | `passable` | `beside_road` | `chamfer::cut` |
|---|---|---|---|---|---|---|---|
| before | 34.5/30.1 | 15,523 | 5,690 (36.7%) | 3,216 (20.7%) | 2,611 (16.8%) | 231 (1.5%) | 207 (1.3%) |
| after | 30.1/41.8 | 9,557 | 2,122 (22.2%) | 653 (6.8%) | 305 (3.2%) | 41 (0.4%) | 13 (0.1%) |

- **Items 2 and 3** were built and sampled together, so these figures are theirs
  jointly. Their checks hold: `floor_between` under 5%, and `nearest`'s share
  about halved. Inside, `nearest` fell by three quarters.
- **Item 2 was narrower than written.** Its hypothesis is false: `standing` reads
  a body's floor off its tile, so two on one *upper* storey can have a floor
  between them. The skip is for two on the ground, and a test holds both halves.
- **Item 1's starting point did not reproduce.** `beside_road` was 1.5% of the
  sample before this work, not 38.7%. The window was 16 seconds after the process
  began, on another commit, on a machine less loaded than the one the 38.7% came
  from; which of those accounts for it is not known. The check, under 5%, was met
  before it was tried. `flight_at` searches the roads as well, which the item did
  not name, so the heights go ahead of it too.
- **Item 9 is not what was written.** Sharing one heading across a squad would
  give a body beside a wall its neighbour's way. The cost was `Field::downhill`,
  which asked `passable` eight ways for each of up to 16 tiles of each body's
  look. A field now keeps those answers for the tick, so headings are exactly
  what they were, and `route::refill` forgets them before anybody walks.
- `Field::spread_for`, on workers, is now the largest thing in a march: 49.9% of
  the sample.

The real muster, `BENCH_SCENARIO=muster BENCH_WARMUP=0 BENCH_SETTLE_SECS=0`, new
here, which runs `war::muster` itself with a player there from the first tick, one
client, 900 ticks:

| Build | | Load | `muster` worst ms | Worst tick ms | Most expensive system on it |
|---|---|---|---|---|---|
| dev | before | 18.1/17.7 | 1,760 | 1,843 | `muster` |
| dev | after | 14.5/18.1 | **0.1** | 1,070 | `towns::stream` 1,040 |
| soak | before | 17.7/21.8 | 1,322 | 1,397 | `muster` |
| soak | after | 11.6/14.5 | **0.1** | 543 | `towns::stream` 535 |

Without a client, before: 3,940 ms on dev at load 70, and 1,965 and 6,692 ms on
soak at 26 and 103. The playthrough read 3,545. **The stall was never the sixty
`stand_watch`es.** It was `squads()`, called before `warm::WATCH` had finished, and
so laying out every town's watch on the tick; `raise` had always waited for it.
`muster` now waits too, and a war stands up a few seconds after its first player,
on a live tick: soldiers were up by tick 103 on soak and 228 on dev. Its span
leaves out the spawns, which land after it, but the ticks either side of it ran
under 10 ms.

What is left on that first tick is `generated::within` working out the sites round
the first body, by `sample`, which the old muster had been paying for. It is not
a war's: any server's first body pays it. It is under netcode's 3 seconds and is
not fixed here.

## After the frame pass

Items 4 and 5, measured 2026-11-06 with `moon run rareicon:game-soak`'s script,
its build step taken out so two binaries could share it: `41a85bd7` and that plus
this work, alternating, one soak each, 75 seconds. Figures are the last whole
30-second window, as above. **Every row started and ended under load 12**, the
first quiet pair this document has.

| Units | | Load | Entities | Main mean ms | Main worst | Main over | Render mean | Render over | Frames | `deal` ms/frame | Frame worst ms |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 250 | before | 11.4/8.8 | 24,172 | 5.5 | 18.6 | 1 | 4.7 | 0 | 4651 | 1.10 | 35 |
| 250 | after | 8.8/6.7 | 12,783 | **4.1** | 18.1 | 3 | 3.6 | 2 | 5309 | **0.34** | 30 |
| 500 | before | 6.7/7.8 | 34,410 | 8.1 | 20.6 | 949 | 6.8 | 62 | 3318 | 2.34 | 48 |
| 500 | after | 7.8/7.9 | 15,953 | **5.0** | 170.1 | **3** | 4.1 | 1 | 5153 | **0.64** | 173 |
| 500 | before | 6.7/6.3 | 33,076 | 10.4 | 107.3 | 722 | 8.1 | 98 | 1622 | 3.12 | 119 |
| 500 | after | 6.3/7.7 | 15,753 | **5.0** | 18.0 | **1** | 4.0 | 0 | 5464 | **0.61** | 24 |
| 1000 | before | 7.7/7.7 | 57,379 | 14.3 | 21.3 | 1974 | 11.3 | 1975 | 1974 | 5.22 | 35 |
| 1000 | after | 7.7/7.7 | 22,250 | **6.8** | 13.4 | **137** | 4.8 | 2 | 4074 | **1.32** | 47 |

The 173 ms frame is one frame, `write_indirect_parameters_buffers` at 162 ms in
the render world. It is not in the other 500 run and what it was is not known.

The same work rebased onto the combat and war server changes, through the
unmodified `soak.sh`, read main 4.8 at 500 (load 10.5/8.5, worst 17.9, 4 over,
`deal` 0.53) and 4.0 at 250 (8.5/8.2, worst 18.0, 1 over, `deal` 0.31). The worst
frame of work is still near 18 ms at 250 and 500, before and after, so a handful
of frames a window still break the 8.3 ms budget.

**Why `deal` cost 5 µs a body.** `Touched` was doing its job. A moving body moves
everything under it, so all of a baked figure's hidden layers, about 16 of them,
changed `GlobalTransform` every frame, were placed in full, and asked the ground.
A hidden sprite is now left alone until it is shown.

**Where the 44 went.** What the entities were at 500, from the census the soak now
logs (75 seconds in, 286 figures):

| | Before | After |
|---|---|---|
| `Card` | 10,129 | 2,796 |
| `MemaoLayer` | 4,719 | 286 |
| `Footprint` | 2,919 | 516 |
| Health bars | 1,094 | 1,240 |

Layers were 16.5 a figure and each had a card. Prints were the second cost and
this document had not named them: ten a figure, each with a card too. A figure
drawn whole now holds its body layer alone, which its shadow and its card read,
and hangs the rest again only if a strip does not come. A strip's key comes from
the look, and is worked out when the look changes rather than formatted for every
layer every frame.

Entities a body, taken as (entities at the end, less 11,000) over bodies at the
end: 39.4 to **10.4** at 1000, 31.5 and 35.0 to **8.8** at 500, 29.3 to 6.2 at 250.

**Item 4's check passes:** 1.32 ms at 1000, against 2.5. **Item 5's check is half
met:** main at 500 is 5.0, against 8.3, but 10.4 entities a body at 1000 is not
under 10. Bars are next, and were left alone: two sprites a body, four with
cards, for what only shows in a fight.

**The look.** Canvas shots at 250, offscreen, `RAREICON_BAKE=0` against the
default, match by eye at 5x: same figures, shadows, blood, bars. Runs differ, so
that is a comparison of figures and not a pixel diff. Animation is measured: the
frames file counts figures turning to a new cell, and that held at 7.8 to 9.4 a
soldier a second before and 8.9 to 9.3 after. No run warned that bake pages filled.

**What did change.**

- Past 512 prints on the ground, only the driven body leaves one. A busy town can
  reach that too.
- A hollow figure entering a strip nobody has shown stands in its last cell until
  the worker has it, at most 30 frames, then hangs its layers. It used to be drawn
  from layers at once. This is once a look, row and facing.

**The 250 split did not go away, and it is not bodies.** Earlier runs of the after
build, at load 8 to 16, read 7.1 and 9.7 main at 250 and 251 and 741 over, while
a 500 run beside them read 5.2 and 1 over. `run_render_schedule` took 9.9 ms in
the worse 250 run and 3.9 ms at 500, with less to draw at 250, so the cause is
not the work the game gives it. The cause is still not known, so read one run's
mean with care.

## Options

**A. Make the frame cheaper per body.** Fewer entities and less `deal` work per
body. Everything else in this document is out of reach until this moves, and it
is the only limit inside the 1000 asked for.

**B. Draw an army as an army.** Instancing or a squad-level draw for bodies far
from the view. The biggest win available, and the most new code: a second way of
drawing bodies is the drift this codebase warns about.

**C. Cap the battle.** Hold War Sim at about 250 units until A lands. Costs
nothing and matches the first battle's scale; it is a design decision, and a
ceiling on the genre.

**D. Take the server's cheap wins first.** The reorderings in items 1 to 3 are
small and do not depend on anything. They do not raise the ceiling that binds at
500, but they give back the hosted player's cores, 8.4% of the process at 1000.

**Recommendation: D now, then A, with C as the stated limit until A's check
passes.** D is a few small MRs and pays on the player's own machine. A is what
gets to 500. Hold B until A shows what it cannot reach. Set a byte budget before
phase 5, since a Steam lobby's upload is the host's, and find the cliff before
anybody plans past 2000.

## Work items

Each is one MR. Items touching `near.rs`, `war.rs`, `dim2.rs` or `net/war.rs` wait
for the session holding them.

1. **Done.** **`chamfer::cut` asks its heights first.** Move the height test ahead of
   `beside_road` (`chamfer.rs:33-40`), so flat ground leaves before the road
   search. *Check:* `settle::beside_road` under 5% of an early-march sample, from
   38.7%, and `rareicon_world` tests pass, with `--features bevy`.
2. **Done, for the ground only.** **`Level::fights` skips the house lookup on one
   storey.** A floor only lies between two storeys (`structures.rs:534`). Verify against stairs and houses
   first; it is a hypothesis that this never changes an answer. *Check:*
   `floor_between` under 5% of a fight sample, from 41%, and `structures` tests
   pass.
3. **Done.** **`nearest` tests level last.** Only a candidate nearer than the best needs
   `fights` (`near.rs:201-205`). Order changes nothing about who wins. *Check:*
   `near::Batch::answer` share at 2000 halves; the `near` tests still pin the
   lower entity on a tie.
4. **Done.** **`deal` on what changed.** Find why it costs 5 µs a body a frame given its
   `Touched` filter (`cards.rs:768`). *Check:* `deal` under 2.5 ms a frame at 1000,
   from 4.9.
5. **Done, but for 10.4 entities a body at 1000.** **A baked figure holds no layers.** Find the 44 entities a body costs, and drop
   the layers' cards once a figure is baked. *Check:* under 10 entities a body at
   1000, and main under 8.3 ms mean at 500 on a run with load under 12.
6. **Not done: server work, and bytes rather than the frame.** **Slimes walk by gait.** `Paced` on what wanders (`beasts.rs:363`), if
   interpolation holds. *Check:* `BENCH_FOES=500 BENCH_N=10` from 235 kB/s to under
   100, and a slime does not slide in the soak.
7. **A kill does not resend its chunk.** Send what changed rather than the bucket
   (`ground.rs:433`), or keep a raised creature's death out of the ground
   (`beasts.rs:437`); then see whether the cliff goes, against the real client.
   *Check:* `BENCH_N=1500` holds under 1.5 MB/s for 60 seconds, and the client's
   `took away nothing` count is near zero. If the cliff stays, it is not `Patch`.
8. **Near counts its batches.** A counter on `Near` read by the bench, in place of
   the split on `gather`'s time. *Check:* the bench prints batches a second and
   worst gap, and matches at 1000 on a quiet machine.
9. **Done, as a look kept for the tick.** **A squad heads as one.** Work `Field::ahead` once a squad a tick and share it.
   *Check:* `navigate` mean halved at `BENCH_N=1000 BENCH_APART=2400`, and no body
   is left stuck.
10. **Done, but for the size.** **A war is sized by its match.** `bench_world::clash`
    raises its squads through `war::raise_squad`, the muster's own, and the `war`
    scenario is gone. A match's size is still the battledb army row, which the
    client reads too: a size of its own is a wire change. *Check:* the copy is
    gone and `an_army_marched_at_the_enemy_fights_it` passes.
11. **A byte budget.** Write down what one client and one host may send, and fail
    the bench past it. *Check:* the bench exits non-zero at a size over budget.

## Open questions

- What are the stalls? Worst-frame and worst-tick claims wait on this.
- Why does 250 run at twice the work in half its runs?
- What is the target? 250, 500 or 1000 changes which items matter. This document
  takes 500.
- What budget do bytes get, and for which link?
- Should a creature's death be ground at all in a war? A battle's dead are not
  a chunk's history, and neither is a slime that was never generated there.
- What did the 71.5 ms `brawl` tick do?
- Does the browser get a lower ceiling than native, and does War Sim ship there?

## Running it again

```sh
BENCH_SCENARIO=clash BENCH_N=500 BENCH_CLIENTS=1 BENCH_TICKS=1800 moon run rareicon:server-bench
BENCH_SCENARIO=clash BENCH_N=1000 BENCH_APART=2400 BENCH_CLIENTS=1 moon run rareicon:server-bench
BENCH_SCENARIO=muster BENCH_WARMUP=0 BENCH_SETTLE_SECS=0 BENCH_CLIENTS=1 moon run rareicon:server-bench
RAREICON_WAR_SOAK=500 RAREICON_WAR_FRAMES=/tmp/frames.txt moon run rareicon:game-soak -- 75
```

`BENCH_N` is a side, so 500 is a battle of 1000. `RAREICON_WAR_SOAK` is units all
told. For `sample`, build `--profile soak`: `release` is stripped. Read
`work main` and `work render` in the hitch log, not frame length, and keep a
timing run and a sampled run apart.
