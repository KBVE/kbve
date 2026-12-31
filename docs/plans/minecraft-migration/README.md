---
audited: 2026-11-26
status: partial
issues: [82, 104]
---

# Minecraft: built from this tree, pulled from the GitLab registry

Tracked in [#82](https://gitlab.com/kbve/workspace/-/work_items/82); backups in [#104](https://gitlab.com/kbve/workspace/-/work_items/104).

The three Minecraft workloads ran images from KBVE's GitHub registry, which no longer
serves them. Their source was not carried over from `KBVE/kbve`.

## Where things stand (2026-11-24)

| Image | Live | Source (`KBVE/kbve` @ 7d7fd4b074) | Built from |
|---|---|---|---|
| `mc` (Fabric, Agones fleet) | 1.0.67 | `apps/mc` 1.0.67 | Rust JNI (`behavior_statetree`, `mc_auth`), 3 Gradle builds, ~60 pinned Modrinth mods, `itzg/minecraft-server:java25` |
| `mc-lobby` (Paper) | 1.0.11 | `apps/mc/lobby` 1.0.11 | 1 Gradle plugin, same base |
| `mc-velocity` (proxy) | 1.1.13 | `apps/mc/velocity` 1.1.13 | 2 Gradle plugins, `itzg/bungeecord` |

- Source versions equal the live ones. 191 files; a clone is at
  `~/Documents/GitHub/kbve`.
- The node caches all three by the running digests and pulls `IfNotPresent`, so
  a restart on that node works. ghcr refuses anonymous pulls (403), so a new node
  or an emptied cache does not. An authenticated pull still works.
- World data is on Longhorn (`mc-world-data` 10Gi, `mc-lobby-world` 2Gi) with no
  snapshot job. Both run `offline` behind Velocity; the NetworkPolicy allows
  25565 only from `mc-velocity`.

## What changed to build here (2026-11-25)

- bevy 0.20 needed no edit. jsonwebtoken 12 needed two (`from_secret` returns a
  `Result`); `mc_auth` takes its UTC date from jiff.
- The Rust stage is `rust:1.100.0-bookworm`: the runtime is Ubuntu 24.04 (glibc
  2.39) and base-builder links against 2.41.
- The mods are `apps/mc/server/mods.txt`, downloaded and checked by sha1 in a stage. All
  55 equal the live server's.
- Gradle 9.4.1 for Fabric (loom 1.16 needs 9), 8.14.3 for the lobby and proxy.
- Started on a copy of the live world: 216 mods, both native libraries, the same
  seed and players, no ERROR line.
- Not carried over: the vitest e2e suites, the Modrinth pack build, the dev
  compose file, the schematics.
- `mc-deploy` is manual. An automatic one would roll the fleet with a server up.

## Layout

`apps/mc/server` (Fabric), `apps/mc/lobby`, `apps/mc/velocity`, under an
`apps/mc` grouping named in `.moon/workspace.yml` `sources` like `apps/kbve`, so
the ids stay `mc`, `mc-lobby`, `mc-velocity`. The Rust members are under
`apps/mc/server/` and named in the root `Cargo.toml`.

## Steps

1. **Back up**: Longhorn snapshots of both world PVCs, and a check they restore.
2. **Lobby and proxy**: import, `ci.yml`, build, publish `mc-lobby` and
   `mc-velocity`. Gradle only, so they prove the pipeline.
3. **Fabric**: import `behavior_statetree`, `mc_auth`, `uplink` and the mods stage;
   bevy 0.20, jiff; `cargo test`, Gradle build, boot smoke test in CI.
4. **Publish `mc`**, then move the manifests in the change after each image
   exists: proxy, lobby, fabric, one at a time, each watched.
5. **Fabric rollout is a planned stop**: the world PVC is RWO and the fleet rolls
   with `maxSurge: 25%`, so the old server saves and stops before the new one
   mounts it. The replacement is the first server on the Agones 1.62 sidecar.
6. **Forwarding secret**: the template default is in the proxy's ConfigMap, the
   lobby's `paper-global.yml` and the mc image's `FabricProxy-Lite.toml`, and in
   the public source. `CFG_VELOCITY_SECRET` on the lobby has no effect (tested);
   Paper's own override is `PAPER_VELOCITY_SECRET`. Move all three to a Secret and
   rotate together. The NetworkPolicy is what protects it today.

The same version of Minecraft (1.21.11) and the same mods ship through step 5;
upgrades come after.

## Rollout of the rescued images

Done 2026-11-25. Kept as the procedure for the next template change.

The images are in the GitLab registry at the running digests. Every sync of
`agones-mc` kicks all players (PreSync `mc-graceful-restart`), so it is two
syncs in one window. The fleet passes through 0 because neither Agones strategy
waits for the old server to exit before starting the next.

1. Pre-pull the three images with a throwaway pod each, using `gitlab-registry`:
   the Deployments are `Recreate`, so a pull that fails is an outage.
2. Push the autoscaler commit. Check that the FleetAutoscaler is gone and
   `mc-fabric` did not restart.
3. `save-all flush` over RCON, then scale the fleet to 0 and wait for the pod to
   be gone. The running pod has 30s to stop, so the flush comes first.
4. Snapshot both volumes, stopped, and copy the fabric world off the node: each
   volume has one replica, on the node's own disk.
5. Push the image commit and wait for Synced. Lobby and proxy restart here.
6. Scale the fleet to 1. Check Ready, `agones.dev/sdk-version: 1.62.0`, and a
   join through the proxy.

Back out of 5 by reverting the image commit: the node still caches the old names.

## Open

- The other workloads that ran from the GitHub registry now pull from the
  GitLab one ([#81](https://gitlab.com/kbve/workspace/-/work_items/81)).
