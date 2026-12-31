---
audited: 2026-12-22
status: in-progress
issues: [279]
---

# RentEarth — Play Tests on Real Machines

Tracked in #279,
which carries the same steps as a checklist and links back here.

After a build, the real game is started on a named machine and played
through scenarios by a local HTTP endpoint that presses keys and reads its
state. A run fails on a panic, an error in the log, a failed check or a
blown frame budget, and leaves its screenshots and logs behind.

## Why

Unit tests (`cargo test -p rentearth`, 460+) prove pieces; nothing proves
the game plays. Bugs found by hand that a played run would have caught:

- An "Entity despawned" panic during fast flight, never reproduced.
- A start-in-space switch that never put the ship in space.
- A ship sticking in buildings, a camera clipping, rings spawned after the
  pose ran: seen only in screenshots taken by hand.

Play was steered by ~17 `RENTEARTH_DEMO_*` switches that acted through
code paths of their own (`demo_flight()` in place of the keys), so they
tested the switch, not the player's way in. They are gone (step 8).

## What exists

- `tools/costs.rs`: `RENTEARTH_COSTS=<port>`, a std `TcpListener` serving
  frame and main-world ms, `/sweep`, `/log`, `/profile`, `/hitches`.
- `tools/door.rs`: whom that port answers (below).
- `tools/shot.rs`: `RENTEARTH_SHOT*` screenshots at set times.
- `rentearth:game-hitches`: the `hitch_*` scenarios in a profile build.
  `flows.sh` / `rentearth:game-flows`: the museum checking its own
  animation flows. Local only (`runInCI: false`).
- CI (`apps/rentearth/ci.yml`): test and clippy on the cluster; nothing
  runs the game.
- Runners: the MacBook Air (`macos, arm64`, shell executor,
  `resource_group: macbook-air`); the Windows KubeVirt VM (`windows, ue5`,
  ref-protected, no GPU known).

## Principles

- **Played as a player plays.** Input goes into `ButtonInput` and the
  mouse's motion, read by the same systems the keyboard feeds. No branch
  in game code for a test.
- **Never in a shipped build.** The endpoint is behind a cargo feature
  (`drive`), binds `127.0.0.1` only, and is served on the costs port
  (`RENTEARTH_COSTS=<port>`). A build with `drive` and no debug assertions
  does not compile (`tools/mod.rs`), and `costs.rs` tests that a build
  without it answers no drive route.
- **Never for a web page.** A page open in a browser on the same machine can
  reach a loopback port, so every request, in every build, needs a `Host` of
  `127.0.0.1:<port>` or `localhost:<port>`, no `Origin`, and the run's token
  in `X-Rentearth-Token`; what changes anything is a POST. No
  `Access-Control-*` header is ever sent. The game makes the token at random
  and leaves it beside the costs log (`costs.jsonl` -> `costs.token`), readable
  by its user alone; the runner reads it and deletes the file. By hand:
  `curl -H @costs.token -X POST '127.0.0.1:7890/hold?key=KeyW'`, which keeps
  the token off the command line.
- **Shots stay in the run's folder.** `/shot?name=` takes a plain name, not a
  path, and writes `<name>.png` beside the costs log as a new file, never over
  one or through a link.
- **One server.** `costs.rs`'s listener grows routes; no second HTTP stack.
- **Scenarios are data.** A scenario is a file of steps; adding one is not
  new code.
- **Judged by exit code.** The runner exits non-zero on any failure, so
  moon and CI read it as they read tests.
- **Never the real save.** A run plays a new game kept nowhere
  (`RENTEARTH_SAVE=0`), or a copy of the save it names from
  `play/saves/<name>/` (`RENTEARTH_SAVE=<the copy>`). Its settings and
  window places are its own too, so it starts from the game's defaults.
- **Saves, not switches.** Where a run starts (the hour, the weather, aboard
  over which planet) is the save's `world.json` (`kbve.map.v1.WorldKept`),
  edited by hand, not a `RENTEARTH_*` switch.

## Steps

Sizes S/M/L.

| # | Step | First change | Size | Needs |
| - | ---- | ------------ | ---- | ----- |
| 1 | **Done** (`/press`, `/hold`, `/release`, `/click?text=`, `/shot`, `/weather?name=`, `/look?yaw=&pitch=&far=` in degrees, `/move?x=&y=` in pixels, and what later scenarios needed: `/sit`, `/use`, `/put`, `/face`, `/point`, `/hurt`, `/stun`, `/down`, `/eye`; served on the costs port under feature `drive`). **Drive endpoint.** `tools/drive.rs` behind feature `drive`: `/press`, `/hold`, `/release` (keys and mouse buttons), `/move` (mouse motion), `/look` (camera yaw/pitch), `/shot?name=`. Input queued by the listener thread and applied in `PreUpdate` before the game's input systems. | The queue and `/hold?key=KeyW&ms=800` moving the player, with a test that a queued key reaches `ButtonInput`. | M | — |
| 2 | **Done** (first pass: readiness, seat, body, out of the air, clearance, course, mark ahead, speed, ship, stowed, hull lost, assist, drive, pitch, climb, parked, mouse flight, aim, upright, free, borne; errors and panics are read from the log by the runner). **State endpoint.** `/state` as JSON: player position and seat, ship root position, velocity, `ShipState` bits, `Launch { t, way }`, `Space.at`, frame and main-world ms, counts of ERROR log lines and panics since start. A tracing layer counts errors; a panic hook writes the last state to the log before exit. | The JSON shape and the error counter. | S–M | 1 |
| 3 | **Done** (`play/run.py`, scenarios in `play/scenarios/`). **Scenario runner.** `apps/rentearth/game/play/run.py` (python, `-I`, no deps): starts the built binary with the machine's profile, waits for `/state`, plays a scenario's steps (`press`, `hold`, `wait_until` with a timeout, `expect`, `shot`), fails on a step, a panic, an ERROR line, or frames past the budget. Writes `target/rentearth-play/<scenario>/` with log, costs log, state trace and shots. | `run.py` and a one-step scenario that waits for the world to load. | M | 2 |
| 4 | **Partly done**: `loop` (~5 min on the MBP), `ship`, `moves`, `space_flight`, `space_loop`, the station, cantina, descent and `hitch_*` scenarios are in; the city's are `hitch_city_*`, which time frames and check little. `walk` and `crowd` as below wait. **First scenarios.** `walk` (spawn, walk the deck, open a door); `ship` (board, launch, climb to space, come back, land on a slope, lock, lights off); `space` (fly out, past `SPACE_AT`, turn, back in); `crowd` (stand in the city with the full crowd for a minute). Each names what it checks. | `ship`, since it covers the panic and the space switch. | M | 3 |
| 5 | **Done** (`--machine=<name>` or `RENTEARTH_MACHINE`; budget is the run's median frame). **Machine profiles.** `play/machines/<name>.toml`: resolution, VSync, frame budget, which scenarios, time scale for slow machines. `mbp-m4` (1280x720, 25 ms) and `air` (1024x576, 40 ms) are budgets for the dev build the runner makes; 4K at 8.3 ms waits for an optimised build that has the drive. A profile names a kind of machine, never a host or a person. | The two files and the runner reading them. | S | 3 |
| 6 | **Done** (`moon run rentearth:game-play -- loop`). **Moon task.** `rentearth:game-play` (`runInCI: false` locally): builds with `--features drive`, runs a machine's scenarios. `-- ship` runs one. | The task. | S | 3 |
| 7 | **On the Air after main.** A `rentearth-game-play` job on the Air (`macos, arm64`, `resource_group: macbook-air`) after `rentearth-game-test` on main, artifacts kept a week. First confirm the runner's shell has a logged-in GUI session that Metal can open a window in; if not, a LaunchAgent runner in the user's session. | A one-off job that opens the game and takes one shot. | M | 6 |
| 8 | **Done** (`hitch_*` for `hitches.sh`'s scenes, `moves` and `ship` for the rest; a blow and a fall by `/hurt` and `/down`, the chair by `/sit` as a story sits the player; `flows.sh` stays, the museum's own check, not play). **Retire the demo switches.** Each `RENTEARTH_DEMO_*` and `hitches.sh`/`flows.sh` scene rewritten as a scenario; then the switches are removed. | The `hitches.sh` scenes first. | M | 4 |
| 9 | **Windows.** The same job on the Windows VM if it can render (a GPU or a software adapter); otherwise a GPU machine joins as a runner. | Check the VM's adapter. | S, then ? | 7 |

## Scenario shape

```toml
save = "over-ochre"

[[step]]
say = "turn until Ochre is the mark ahead"
hold = "KeyD"
until = "state.ahead == \"ochre\""
within = 40

[[step]]
press = "KeyC"
expect = "state.course == \"ochre\""
shot = "set"
```

A scenario's `save` names its folder in `play/saves/` (a `world.json` place is over `home`, `ochre` or `station`, `up` metres off it); `[env]` sets
switches still read. A step's parts run in order: `release` (a key, or
`"all"`), `weather` (a name, or `round`), `click` (the words on a button),
`hold`,
`press`, `move` (the mouse, `[x, y]` pixels), `for` seconds, `until` (one condition or a list, failing past
`within` seconds; held keys let go after unless `let_go = false`),
`expect`, `shot`; `ask` sends any other route, before `hold`. A route the
game refuses fails the step. A condition is a path into `/state`'s JSON, alone
(truthy) or with `==`, `!=`, `<`, `>` and a JSON value.

## Checking it

- `moon run rentearth:game-play-test`: the runner against a stand-in for the
  game, no window.
- `cargo test -p rentearth --features drive tools::`: the endpoint. CI builds
  without the feature, so its own tests run only here.

## Known limits

- Timing-sensitive input on slow frames: a key held 800 ms may be one
  frame on a stalled machine. Steps hold by frames where it matters.
- A covered window on macOS is throttled to 4 fps; the Air's run needs the
  game's window frontmost or the display awake.
- Screenshots are kept, not compared; image diffs wait until scenes are
  stable enough not to flap.
