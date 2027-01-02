# web/e2e

Playwright suites that drive the shipped pair — `rareicon-web` serving
`web/astro/dist` — rather than a dev server. Five configs:

| Config                          | Task                           | What it drives                               |
| ------------------------------- | ------------------------------ | -------------------------------------------- |
| `playwright.config.ts`          | `rareicon-web:e2e`             | The site, built here and served by the axum   |
| `playwright.docker.config.ts`   | —                              | The published container, by the tag in `version.toml` |
| `playwright.netplay.config.ts`  | `rareicon-web:e2e-netplay`     | The browser game against a real game server   |
| `playwright.frames.config.ts`   | `rareicon-web:e2e-frames`      | What a frame costs, per `GameSet` — this Mac only |
| `playwright.hitches.config.ts`  | `rareicon-web:e2e-hitches`     | Which systems every slow frame spent itself on — this Mac only |

The netplay, frame and hitch suites build the game for the browser first
(`rareicon:game-wasm`). Its art is not in this repository, so run them on a
machine that has it.

## The frame suite

```sh
moon run rareicon-web:e2e-frames                           # WebGPU, real Chrome, this Mac
RAREICON_WEBGL2=1 moon run rareicon-web:e2e-frames         # and the fallback module too
RAREICON_FRAME_BUDGET=0 moon run rareicon-web:e2e-frames   # report without failing
```

The offline game, walked in a lap for thirty seconds with `?frames=1` on, which
makes `dev::frames` write one row per frame onto the page: the frame's own cost
and each `GameSet`'s share of it. The suite prints the distribution, the
per-set spans, and which set owned the worst one percent of frames -- that last
line is the one worth reading, because a set that is fine on average and
enormous on the slow frames is invisible in a mean.

**Pinned to this laptop**, and that is the point rather than a limitation. A
frame budget is a claim about a machine -- a GPU, a core count, a thermal
envelope -- so it can only be asserted where it is a claim about the machine
running it. The other suites here take headless chromium, which rasterizes on
the CPU through SwiftShader: fine for simulation numbers, worthless for drawing
ones. This one opens a real Chrome, on a real window of a fixed 1280x720 at
scale 1, on the Mac's own GPU, and refuses to start anywhere else. It is
`runInCI: false` for the same reason.

It fails when p95 is over 16.7ms, which is the goal stated as a test. p95 and
not the mean: a mean of 16.7 with a fat tail is a game that stutters, and the
stutter is what a player notices.

`?clock=1` is the other half, and needs no harness: the per-set table in the
browser console every second, which is `dev::spend` -- native-only until the
page could name it, because a tab has no environment for `RAREICON_CLOCK` to be
in.

## The hitch suite

```sh
moon run rareicon-web:e2e-hitches
RAREICON_HITCH_QUERY='spawn=-540,-520' moon run rareicon-web:e2e-hitches
```

The offline game on the frame suite's Chrome, from a module built with `clock`:
a load, the town the player starts in, the menus, and a run across chunk seams
and back. Frames under the loading cover are kept and counted apart. It writes
`dist/rareicon/hitches/hitches-<version>-<wasm hash>-webgpu.jsonl`, a record per
frame over budget, and a `.txt` summary beside it.

It holds no budget. It fails when it measured nothing: no records at all, a
part of the route in which no frame was drawn, or a record it cannot read.

By hand, over any site serving a `clock` module: play, and press `F9` in the
page. It saves the run since the page loaded as
`hitches-<version>-<wasm hash>-<renderer>.jsonl`, a record per frame over
budget, the last 36,000 of them. A shipped module writes no records, and there
the key does nothing.

## The online suite

```sh
moon run rareicon-web:e2e-netplay
```

Three processes, all built from this tree:

1. `rareicon-web` serving the site on 4323, with the wasm the task's
   `game-wasm` dep built. `web-build` does not build the module — it copies
   whatever is in `public/play`, so without that dep the suite measures
   whichever client was there last.
2. `rareicon-server`, moved to 5031 and 7993 so the relay can stand in front of
   it on the ports `play.astro`'s `?net=local` names.
3. `lag.mjs`, a TCP relay that holds every byte back.

The game server is built here and never pulled: netcode drops a client whose
protocol id disagrees with the server's without a word, and an image tagged from
the last release carries the last release's protocol. A suite that quietly
failed to connect would pass every assertion about a body standing still.

### The relay, and why not netem

`lag.mjs` delays both directions by a configurable amount, preserving order —
TCP would not hand the application a reordered stream either. The profile is
live-settable so one page load can be measured on a short link and a long one:

```sh
curl -X POST 'http://127.0.0.1:7994/lag?ms=55&jitter=8'   # 110ms rtt, US -> Hetzner
curl 'http://127.0.0.1:7994/lag'                          # what it is now
```

`tc netem` in the server's container was the first plan. Two things make it the
worse tool here: it needs `NET_ADMIN` and a Linux host, and the published image
is `linux/amd64`, so on an Apple laptop it is the game server under emulation
with a protocol id from the last release. What netem still does better is loss,
reordering and duplication, which the relay does not model at all. For those:

```sh
docker run --rm --cap-add NET_ADMIN \
  -e RAREICON_DEV=1 -e RAREICON_WS_PORT=5011 -e RAREICON_HTTP_PORT=7992 \
  -e RAREICON_ALLOWED_ORIGINS=http://localhost:4323 \
  -p 5011:5011 -p 7992:7992 \
  ghcr.io/kbve/kbve/rareicon-server:<tag> &
docker exec rareicon-server-e2e \
  tc qdisc add dev eth0 root netem delay 55ms 8ms distribution normal loss 0.5%
```

Check `/version` against the client's `build.json` before trusting a run that
way; a mismatch there is a suite that measured an offline game.

### Reading a measurement

`net::probe` writes one row per simulation tick onto `window.rareiconTrace`,
and the newest to `window.rareiconProbe`, when the page carries
`rareicon:probe` — which `?probe=1` puts there. One row per *tick*, not per
frame, because the harness runs a software renderer and a trace sampled at that
frame rate measures a distance to within however far a body travels between two
frames.

A row carries where the tick was simulated (`simX`, `simY`), where the last
frame drew it (`x`, `y`), the velocity the animation comes off, and the numbers
that say why the two ends disagree: `delay` (ticks this client holds its own
input back before predicting past the link), `rollbacks`, and `correction` (how
far the visual correction still has to travel).

Those last three are the diagnosis. A body that stops late with no rollback is
input delay, configured in `net::connect` — it is meant to. A body dragged
forward by a correction is the server having walked on without an input, which
lightyear does by repeating the last one it has.

### Running it by hand

Useful when a measurement wants a headed browser or a different profile:

```sh
moon run rareicon:game-wasm
moon run rareicon-web:server-dev &                              # site on 4323
RAREICON_DEV=1 RAREICON_WS_PORT=5031 RAREICON_HTTP_PORT=7993 \
  RAREICON_ALLOWED_ORIGINS=http://localhost:4323 \
  cargo run -p rareicon-server --release &
node apps/rareicon/web/e2e/lag.mjs &
open 'http://localhost:4323/play/?play=1&net=local&probe=1&renderer=webgl2'
```

Then `window.rareiconTrace` in the console is the same data the suite asserts
on.
