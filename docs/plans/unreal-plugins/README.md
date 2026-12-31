---
audited: 2026-11-26
status: partial
issues: [64, 71, 72, 76]
---

# Unreal plugins into the monorepo

Tracked in [#64](https://gitlab.com/kbve/workspace/-/work_items/64), [#71](https://gitlab.com/kbve/workspace/-/work_items/71), [#72](https://gitlab.com/kbve/workspace/-/work_items/72) and [#76](https://gitlab.com/kbve/workspace/-/work_items/76).

The 30 plugins at `packages/unreal/` in github.com/KBVE/kbve (last touched
2026-09-12) come here, each published read-only at `kbve.com/git/kbve/unreal-<name>`
the way `proto` is. kbve.com/git shipped on 2026-11-19, so the move can start.

Not everything comes. A plugin earns the move by having a consumer, or by being
useful to someone outside KBVE on its own.

**Decided 2026-11-19:** the tier is top-level `unreal/`, and every plugin but
the three under Drop has moved, as a snapshot of KBVE/kbve 7d7fd4b07, then
consolidated to 21: the six db loaders are one KBVERegistry, KBVECombat is a
module of KBVEGameplay, and the server-only KBVEAgones bridge is a module of
KBVEROWS. Module names did not change, so no `Build.cs` that depends on them
changes; a `.uproject` enables the new plugin instead. Only KBVEULID is
published so far, and the 5.9 upgrade is GitLab #64.

## Engine target

- **Baseline is 5.8.2**, what the Chuck builds ship on and what the rentearth
  pass verified 20 of these plugins against (`upgrade_needed.md` in the old
  repo).
- **5.9 is a preview** (MegaJam Preview, 2026-11-09; full release in 2027,
  unstable by Epic's own word). It gets a non-blocking CI lane, never the gate.
  The gate moves to 5.9 when it is released.
- 5.9 brings an Unreal MCP server that starts with the editor, which confirms
  KBVEUnrealMCP stays retired, and Web (WebAssembly/WebGPU) back as an
  experimental target.

## Sorting

### Move first: standalone, no KBVE backend

Useful outside KBVE, few or no dependencies, mostly verified on 5.8.

| Plugin         | What                          | Vendored             | 5.8      |
| -------------- | ----------------------------- | -------------------- | -------- |
| KBVEULID       | ULID generator                | none                 | verified |
| KBVEEvents     | typed pub/sub bus             | none                 | verified |
| KBVEPerf       | scoped timers and counters    | none                 | verified |
| KBVEXXHash     | xxHash 0.8.3                  | BSD-2, 262 KB header | verified |
| KBVEYYJson     | yyjson 0.12.0                 | MIT, 401 KB `.c`     | verified |
| KBVEZstd       | zstd 1.5.7                    | BSD-3, 337 KB `.c`   | pending  |
| KBVESQLite     | SQLite 3.51.3, prefixed names | public domain, 9 MB  | verified |
| KBVETinyBVH    | TinyBVH 1.8.0                 | MIT, 409 KB header   | pending  |
| KBVEPostShader | Kuwahara, cel and ink post    | none                 | verified |
| Agones         | Agones SDK over REST          | none                 | verified |

### Move second: clients of what this repo runs

Their server side is already here, so they belong beside it.

| Plugin       | Pairs with                                 |
| ------------ | ------------------------------------------ |
| KBVEUnr      | `crates/unr` (links `libunr.a`)            |
| KBVEROWS     | `services/rows`                            |
| KBVEAgones   | Agones + KBVEROWS                          |
| KBVESupabase | the Supabase stack (GoTrue, PostgREST)     |
| KBVEUI       | KBVESupabase (auth and chat panels)        |
| UEDevOps     | telemetry into `services/metrics`          |

KBVEUnr is the strongest case in the whole set: in one tree, a change to the C
ABI and the plugin that binds it land in one commit.

### Fold into one generated plugin: the db loaders

KBVEItemDB, KBVENPCDB, KBVEMapDB, KBVEQuestDB, KBVESpellDB and
KBVEProfessionDB are one `KBVERegistry` plugin, a module each, whose types and
decoders `tools/protoc-gen-kbve-ue` writes from `schemas/proto`
(`docs/plans/proto-source-of-truth`). They read `/api/registry/<db>.binpb`.
Generated output lands in the tier that imports it, as it does for `crates/kbve-proto` and `packages/proto-zod`. The Mass fragments
(item, npc, map) stay hand-written beside the generated types.

### Only if Chuck stays on Unreal: the game framework

KBVEGameplay, KBVECombat, KBVEMover, KBVENet, KBVEWorld, KBVEWebSurface. Their
only consumers are the Chuck and rentearth projects. They move with Chuck, or
stay behind with the old repo.

### Drop

- **KBVEUnrealMCP**: deleted already; 5.9 ships a native MCP server.
- **KBVELibGit**: an editor installer that clones GitHub repos as plugins. It
  carries 10 MB of prebuilt libgit2 binaries. A plain `git clone` from
  kbve.com/git replaces it.
- **KBVEWASM**: WAMR 2.2.0, 3 MB vendored, never built on 5.8, and has no known
  consumer.

## Layout

`unreal/<Plugin>`, globbed `unreal/*` in `.moon/workspace.yml`, each with
`moon.yml` and `version.toml`. Its own tier because UnrealBuildTool builds a
plugin inside a host project, never cargo or pnpm, and engine tooling (a host
`.uproject`, build scripts) has a home beside the plugins.

A plugin keeps its upstream layout (`.uplugin`, `Source/`, `ThirdParty/`,
`Config/`, `Content/`), so its public mirror is a drop-in for a project's
`Plugins/` folder.

`tools/unreal-check` holds each `.uplugin` to its neighbours in CI: `VersionName`
is `version.toml`'s version, `Version` is the same as one number (1.2.3 is
1002003), and `SupportURL` is the plugin's `kbve.com/project` page until
`tools/git-mirror/public.toml` publishes it, then its `kbve.com/git` repo.

## Host project and CI

A plugin without a host never compiles. `unreal/Cleanroom` is that host: a bare
project that enables every plugin here. Its `build.py` copies the host and the
chosen plugins to `dist/<engine>/`, so two engines never share build output.

- `moon run <plugin>:build`: UBT builds the Cleanroom editor target with that
  plugin and the ones it declares, which also catches an undeclared dependency.
  `moon run Cleanroom:build` takes all 21, `Cleanroom:build-preview` on 5.9.
- CI: play `cleanroom-vm` in a `main` pipeline. It boots the windows,ue5 VM,
  then `cleanroom-build` (5.8.2) and `cleanroom-build-preview` (5.9, may fail)
  follow. The VM only takes jobs from `main`, so no merge request can run them.
- `unr-staticlibs` cross-builds `crates/unr` for Win64 and Linux and hands it to
  both lanes.
- **No lane has run yet.** Once `cleanroom-build` is green, drop `when: manual`
  from `cleanroom-vm` and 5.8.2 is the gate.
- Not covered: Server targets (Agones and KBVEROWS's KBVEAgones module compile
  only there, and an engine from the Epic launcher builds none), and a Mac lane
  on the Air.
- `.uasset` content goes through LFS on Forgejo (GitLab LFS is off). Most of
  these plugins have no content.

## Mirror

Each plugin is one `[[mirror]]` entry named `unreal-<name>` (repo names are
lowercase), with `license = "MIT"`. The vendored code needs two changes to the
guard:

- **Size.** `max_bytes = 262144` holds back nine vendored files, and sqlite3.c
  is 9 MB. Add a per-entry `allow_large`, a list of exact paths each pinned to
  an upstream sha256. That way a large file comes through only as the
  known-good upstream copy, and the global limit stays in place.
- **Licenses.** Each third-party `LICENSE` ships in the plugin's `ThirdParty/`
  dir. Review notes the license id in `reviewed/<repo>.txt`.

Thirty small repos is the trigger the git-mirror plan named for smart HTTP.
The order above keeps it at around ten repos first, which the dumb transport
handles.

## Steps

1. Done: the `unreal/` tier, the kept plugins moved and consolidated to 21,
   KBVEULID published as `unreal-ulid`. KBVEUnr's `sync-unr` builds `libunr.a`
   from `crates/unr`, and `sync-unr-cross` the Win64 and Linux ones.
2. `unreal/Cleanroom`, the build tasks and the CI lanes are in. Left: a first
   green `cleanroom-build`, and the fixes it asks for.
3. Add `allow_large` to the mirror guard, then publish the vendored wrappers
   (XXHash, YYJson, Zstd, SQLite, TinyBVH), then Events, Perf, PostShader and
   Agones.
4. Publish KBVEUnr, ROWS (with the Agones bridge), Supabase, UI and UEDevOps.
5. Done in #71, short of an engine build: KBVERegistry's modules are generated
   from `schemas/proto`.
6. Decide on Chuck, which settles whether the game framework is published.
7. Install the 5.9 preview on the runner for its lane, and make it the gate
   when 5.9 is released.
