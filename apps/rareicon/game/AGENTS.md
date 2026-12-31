# AGENTS.md — rareicon/game

The root `AGENTS.md` covers the workspace. This covers the client, and holds
the rules that are expensive to discover by being wrong about them. Every one
below was learned by being wrong about it.

## The one thing to understand first

This crate runs the same game two ways. Alone, it simulates everything itself.
Online, the server owns the answers and this end predicts and draws them. A
decision that exists twice — once for each — is the defect this codebase
produces most, and every one of them reads as a bug somewhere else entirely:
a companion walking through rock, a body sliding in its standing frame, a
party forming up in two different shapes.

So: **a decision lives once, in a crate both ends link.** See "Online and
offline" in `README.md` for where the seam actually is and what is still
doubled.

- World data and rules that both ends need go in `crates/rareicon_world` —
  terrain, gates, the party's line. It has no lightyear in it and the game
  links it unconditionally.
- `crates/mmorpg_net` holds the protocol and the rules that need lightyear
  types. **It is an optional dependency, behind the `net` feature.** The
  offline half of this crate cannot see it. That is why a shared table put
  there ends up copied instead, which is how `FORMATION` came to exist twice.
- Presentation stays here: rigs, art, camera, input bindings. The server has
  no sprite sheet and unifying these buys nothing.

## The `net` feature is off by default

`default = []`, and everything networked is behind `net`.

```sh
moon run rareicon:game-dev                    # dev,host: the server runs in-process
cargo run -p rareicon --features dev,net      # dials RAREICON_SERVER
cargo run -p rareicon --features dev          # the old offline-only client
```

`game-dev` builds with `host`: with nothing named to dial, the server runs in
this process and the client joins it, so playing alone is the server's
simulation -- squads, villager health and every other server-only rule.
`--features dev` alone is the client's own offline copy of the rules, which
has none of that and drifts; reproducing "works offline, broken online" with
it proves nothing. Confirm the client logs `hosting the world in this process`
or `connecting to ...` before trusting a run.

A desktop run with no `RAREICON_*` variable set opens on the start menu
(`front`, `ui::start`) and dials or hosts nothing until a way is picked. Any
other `RAREICON_*` skips it the way the run always went, and
`RAREICON_PLAY=alone|realm|menu` says so outright. A browser never shows it,
because the page's own menu chose already. See `docs/plans/rareicon-start-menu`.

## Input must join lightyear's set

A system that writes `ActionState` belongs in
`InputSystems::WriteClientInputs`, in `FixedPreUpdate`:

```rust
.add_systems(FixedPreUpdate, read_keys.in_set(InputSystems::WriteClientInputs))
```

Unordered, it races lightyear's `BufferClientInputs` in the same schedule.
Losing that race buffers the previous tick's `Idle` and then restores it over
what was just written, so every input message on the wire says the player is
standing still — and the server replays one stale input for the whole session.
The race resolves one way under the multithreaded native executor and the
other under the single-threaded wasm one, so it presents as "movement works
natively but not in the browser".

## Predict only what this client steers

`dim2::walk` runs here over `(With<Predicted>, With<Driven>)`, which is the
server's own filter. Every body of a party is predicted for its owner, but the
server walks a companion from `heel` and `labour` rather than from an
`ActionState`, and nothing on this end fills one — so predicting one walks it
by an idle input and writes the zero velocity that follows. That velocity is
the replicated component the rig reads, so the body slides along in its
standing frame.

So a body of ours nobody is driving is not predicted at all: `net::party`
moves it onto lightyear's interpolation timeline with a `TimelineSwitch`, and
back when it is taken over. Predicted, every turn its leader made was a
rollback replaying the world. Leaving prediction, its histories go with it
(`dim2::forget_prediction`); kept, they would put a body taken over a second
time back to the moment it was let go, `Driven` and all.

Until the switch lands, an ally is carried forward by `net::intent::carry`,
using the velocity the server sent. That is the server's answer continued
between updates, not an input invented here, and a correction still has the
last word.

## Gait is intent; the clip comes off the speed

`Gait` is what a player asked for by holding shift, and it decides how fast the
walk rule moves them. What the legs are *drawn* doing is a different question,
answered in `actor::memao::afoot` from the body's actual speed. Nobody holds
shift for a companion and online nobody on this end holds it at all, so speed
is the only form of the question with one answer for every body.

Do not add a system that fills `Gait` in from the wire. That was tried; it is
the same decision made twice and the two disagreed.

## The browser's workers, and the two ways they are absent

`bevy_tasker::spawn` reaches a web worker when the module is built with atomics
and the page is cross-origin isolated. `wasm.sh` builds for atomics by default
now — `THREADS=0` opts out — so a local build and the image agree, and both
need nightly with `rust-src`.

Either half can be missing at runtime, and the fallback is the same: `spawn`
runs the work on the calling thread's microtask queue instead. That is slower
and it finishes, which is the point — a page served without COOP/COEP starts no
workers, and queuing chunk work to an empty pool there was a game that loaded
forever.

Without workers the task queue drains inside one `queueMicrotask`, and the
microtask queue runs to empty before the browser paints. **A job cannot yield
the frame by yielding to the queue.** Work that must not land in one frame has
to be handed back by the schedule instead — see `world::forge::Sliced`, which
builds a chunk a layer at a time.

A worker joins the queue from `worker.js`, which calls `worker_entry_point`
explicitly. wasm-bindgen does not run the module's start section on a thread
that instantiated against an existing shared memory, so a worker that only
awaits `init` never reaches the queue — it costs a thread, takes no work, and
the only symptom is that everything spawned stays in flight. The `pushed`,
`popped` and `finished` columns in the frame trace are there to say so.

## Shared memory is not an ArrayBuffer the web APIs will take

A threaded module's memory is a `SharedArrayBuffer`, so every `&[u8]`
wasm-bindgen hands web-sys is a view onto one -- and several browser APIs
refuse those outright. `WebSocket.send` is the one that has bitten:
`aeronet_websocket` passes the view straight through, the call throws, its send
loop ends, and the reason it posts is dropped unawaited, so the socket stays
open and netcode times out with nothing on the wire. `net::unshare` copies out
of shared memory before the call.

Suspect this shape for any web API fed bytes from wasm on a threaded build. The
symptom is never an error -- it is a silence that looks like the network.

## A write every frame is a change every frame

Writing through `Mut` or `ResMut` marks the value changed whether or not it
differs, and so does taking a `&mut T` out of a `Mut<T>` to hand to a helper.
Every `Changed<>` filter and `is_changed` gate downstream then runs every
frame, transforms re-propagate down the rig, and UI re-lays and re-shapes. A
value written each frame is compared first, or written with `set_if_neq`; a
resource that is written only sometimes is asked through `Deref` before the
`&mut`. Thirteen of these were found at once (`docs/plans/rareicon-perf/queries.md`),
and every one read as a guard that was already there.

The schedule and `par_iter` run on the frame thread on wasm32, so a parallel
query buys the browser nothing. Do less, cheap tests before costly ones; or
`bevy_tasker::spawn` it.

## Testing

- **`FixedUpdate` does not run in a bare `App`.** Nothing advances virtual
  time, so a test that adds a system there and calls `app.update()` runs
  nothing and asserts on an untouched world. Add the system to `Update` and
  advance `Time<Fixed>` by hand; `server/src/movement.rs` and
  `actor::duty`'s tests both do this.
- `actor::memao::decide` reads `Res<Speeds>`. A test that builds its own `App`
  must `init_resource` it or the system panics.
- The spawn at the world origin is not open ground everywhere. Tests that need
  a body to walk should start it somewhere `height::fall` returns `None` —
  `Vec2::new(8.0, 8.0)` is used for this.

## Measuring the online game rather than describing it

A claim about what the client does online — a body that slides after a key comes
up, a companion that jumps between updates — is a number, and the number is
behind a link. `web/e2e` has the harness: `moon run rareicon:web-e2e-netplay`
runs the browser game against a server built from this tree, behind a relay that
makes the link as long as a transatlantic one, and `net::probe` puts one row per
simulation tick on the page for the suite to read. See
`apps/rareicon/web/e2e/README.md`.

For frames rather than the link, `moon run rareicon:web-e2e-frames` walks the
offline game for thirty seconds and prints what each `GameSet` spent, including
on the worst one percent of frames -- which is the line worth reading, since a
set that is fine on average and enormous when it is slow does not show up in a
mean. `?frames=1` and `?clock=1` turn the same two tools on in any browser, and
`?log=<EnvFilter>` sets the client's own log filter -- a tab has no `RUST_LOG`,
and everything a transport says about why it is quiet is below `info`.

Reach for it before changing anything in `net::connect` or `net::intent`:
latency, input delay and rollback trade against each other, and each of the
three has been "fixed" here by a change that moved the cost somewhere the person
making it was not looking.

## Building the browser client

```sh
sh apps/rareicon/game/wasm.sh              # both modules, into web/astro/public/play
SKIP_GL2=1 sh apps/rareicon/game/wasm.sh   # WebGPU only, about half the time
```

It builds two modules because wgpu picks its backend at compile time. The
release build is `lto` with `codegen-units=1`, so a one-line change costs about
ten minutes per module. `wasm.sh` deletes the output directory before it
writes, so a page loaded mid-build gets nothing — wait for it to finish before
reloading.

`build.json` carries the client's version and `PROTOCOL_ID`, and the start page
refuses to go online when it disagrees with the server's `/version`. netcode
drops a protocol mismatch without a word, which is what that check is for.
