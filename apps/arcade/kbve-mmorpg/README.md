# mmorpg

3D open-world MMORPG client on bevy 0.19 + avian3d 0.7. One source tree
compiles to a native binary and to a browser WebGPU bundle.

## Where this sits

| project               | camera                   | dimension                  |
| --------------------- | ------------------------ | -------------------------- |
| `apps/arcade/isometric` | orthographic             | 2.5D sprites               |
| `apps/arcade/colony`  | orthographic             | 3D geometry, 2D billboards |
| `apps/arcade/kbve-mmorpg`  | perspective third-person | 3D                         |

## Run

```bash
moon run mmorpg:run              # native, platform-default backend
moon run mmorpg:run-webgpu       # native, wgpu WebGPU backend
moon run mmorpg:build-web        # browser bundle into dist/
moon run mmorpg:serve-web        # build + serve on :4321 with COOP/COEP
```

Native picks vulkan/metal/dx12; the browser build is `--no-default-features
--features webgpu`, which drops the threaded task pool, avian's rayon solver
and the linux windowing backends.

## Controls

`WASD` move, `Shift` sprint, `Space` jump, drag mouse to orbit, scroll to zoom.

## Assets

`assets/characters/quaternius_ubc` is the Quaternius Ultimate Base Characters
set (CC0): 8 base bodies, 64 modular outfit pieces, 254 animation clips on one
65-joint Unreal-mannequin skeleton. See its README for the bone map.

Blobs are routed to `git.kbve.com/KBVE/arcade.git` by the `arcade` row in
`tools/lfs/remotes.tsv`, which covers all of `apps/arcade`.

## Release

A `mmorpg@<semver>` tag puts this project in the `web-game` lane:
`ci-web-game.yml` pulls the LFS assets from the `arcade` Forgejo remote, runs
`build-web`, uploads `dist/` as a run artifact, and pushes it to
[kbve.itch.io/mmorpg](https://kbve.itch.io/mmorpg) with butler on the `html5`
channel. The version on the channel is the tag's.

The itch page itself has to be set to an HTML game whose viewport matches the
canvas, with **This file will be played in the browser** on the `html5` upload.
**SharedArrayBuffer support** must be on: it is what makes itch send COOP/COEP,
and the bundle's shared memory does not instantiate without cross-origin
isolation.

## Threads

The browser bundle is built with shared memory: `+atomics,+bulk-memory`,
`--shared-memory` over an imported memory, and std rebuilt with `-Z build-std`
on nightly. The module's memory is a `SharedArrayBuffer` at runtime, so the page
must be cross-origin isolated or it will not instantiate at all -- `serve-web`
sends COOP/COEP locally, and **SharedArrayBuffer support** must be switched on
for the game on itch.

This costs one fork. egui dropped `Send + Sync` from `DroppedFileHandle` on
`wasm32 + atomics` in [#8354](https://github.com/emilk/egui/pull/8354), because
the `web_sys::File` it started storing there is not thread-safe. `egui::Context`
holds one transitively, a non-`Send` `Context` cannot be a bevy `Component`, and
`bevy_egui` stops compiling -- 326 errors. `bevy_egui` never stores a
`web_sys::File` (its `BevyDroppedFile` is a `PathBuf`), so the root `Cargo.toml`
patches `egui` to [KBVE/egui](https://github.com/KBVE/egui) `kbve-base`, one
commit off the `0.36.2` tag restoring the bound. Upstream:
[emilk/egui#8401](https://github.com/emilk/egui/issues/8401),
[vladbat00/bevy_egui#498](https://github.com/vladbat00/bevy_egui/issues/498).
Drop the patch and the fork when #8401 lands.

What this does **not** give you is a threaded bevy schedule. bevy 0.19 gates
`multi_threaded` off on wasm32 regardless -- `cfg(all(not(target_arch =
"wasm32"), feature = "multi_threaded"))` in `bevy_tasks` -- so the ECS still runs
on one thread. What it gives is a module that can share memory with a worker,
which is the half that cannot be added afterwards without rebuilding std.

## Multiplayer

Off by default. `--features net` adds the client half: it asks the dedicated
server for a `ConnectToken`, opens the WebSocket lightyear replicates over, and
sends held keys once per tick.

```bash
moon run mmorpg:run -- --features net              # against mmorpg.kbve.com
MMORPG_SERVER=http://127.0.0.1:7961/token \
  cargo run -p mmorpg --features net               # against a local server
```

Nobody has to sign in. With no account token the server issues a guest name for
the session and nothing is persisted, which is what lets a stranger open the itch
page and walk around. A player who *does* bring an expired token is refused
rather than quietly demoted, so a broken session says so.

Other players arrive as the same character everyone else is: the rig, the gait
ladder, the baked pose playback and the foot solver, driven by the replicated
velocity instead of by a keyboard. Nothing in the animation stack asks who is
steering, so a replicated player only has to be marked a `Puppet` -- which tells
the mover to leave its velocity alone -- and dressed. The outfit comes off the
wire, so every viewer dresses a player the same way and so does that player: you
are dressed before you are connected, because the world is playable without a
server, and your body is built again in the server's answer when it arrives.

What the server owns is the position: remote bodies are kinematic, so they
integrate the replicated velocity between snapshots and are never pushed around
by the local simulation. Players do not block each other -- you can walk through
someone, as you can in most games of this shape -- but the server does ease two
bodies apart when they overlap, so a crowd is a crowd rather than one body with
several names over it. Each is named over its head, in the muted colour for a
guest and the bright one for a player who signed in -- which is where the
capsule's tint went.

The training dummies are the server's too, and so is what happens when you swing
at one. Connected, the three you spawned for yourself are retired and the
server's arrive replicated: everyone sees the same bodies at the same health,
one player can finish what another started, and a dummy that dies is down for
everybody and comes back at its post six seconds later. What your client sends
is the ask -- a slot on the bar and the id of the body you had selected -- and
the range, the cooldown, the cost and the roll are all settled server-side, with
the health that comes back being the only answer. Offline, none of this changes:
with no session the game resolves its own fights against its own dummies exactly
as it did before a server existed, which is what keeps the itch build playable
when the pod is rolling.

The swing starts on the key, not on the packet. An instant ability you press is
checked against your own bar -- cooldown, global cooldown, cost, range, the same
`combat` call the server makes -- and if it passes, the arm moves and the
cooldown starts here, immediately, while the ask goes out on the wire. A press
your own bar refuses is never sent, so the server is not asked for swings it
would only refuse.

What is never predicted is the damage. The server rolls from one seeded
generator that every combatant in the world advances -- every dummy's swing
moves it on -- so a client cannot know the position in that stream its own roll
would be drawn at, and a number shown here would be a guess corrected a moment
later. The health that appears over a body is the server's answer, arriving as
replication. Casts are left alone entirely: their animation is a channel the
resolution replaces, and a wind-up begun locally would have nothing to end it.

Both halves fight by one table. The bar, the stat blocks and the health every
body starts with are `mmorpg_rules`, and the resolution is the `combat` crate,
so a hit is worth the same at both ends rather than the client drawing damage
numbers the server never agreed to.

Both halves route by one grid, too. The walkable cells are derived from the same
height field and the same river, the pillars are stamped out of them from the
same list of landmarks, and the search over the result is `mmorpg_ai::nav` —
so a dummy chasing you past a landmark goes the way round that everyone else
watches it go. Before that the server steered straight and pushed bodies into
stone the client had already drawn them walking around.

Both halves walk by the same rule. Ground speed, acceleration, the turn arc, the
wall slide, the jump and the gravity that ends it are `mmorpg_world::movement`,
and the landmark pillars are `mmorpg_world::landmarks`, so the server stops where
you stop, turns where you turn, and leaves the ground when you do. The body you steer is still local and still ahead of the server's copy
of it -- a client circling continuously measures about 3.8 m of gap, steady, and
mocap root motion during a turn clip is part of it -- and it is put back on top
of the server's copy if the two are ever more than 8 m apart, which is what the
join itself used to be.

The server is `apps/arcade/kbve-mmorpg/server`.

## Browser limits

wasm32 tops out near 2 GB in practice, has no worker threads without
COOP/COEP headers, and cannot stream from a filesystem. The web target is a
reduced asset tier of the same game, not the full world.
