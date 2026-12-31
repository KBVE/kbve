---
audited: 2026-11-29
status: proposed
issues: [34, 88]
---

# arcade-migration — kbve.com/arcade out of axum-kbve

Part of [#34](https://gitlab.com/kbve/workspace/-/work_items/34), retiring the
axum-kbve monolith. Touches [#88](https://gitlab.com/kbve/workspace/-/work_items/88).
Paths are repo-relative, at `7363eb92e`. "Old tree" means the local clone of
the deleted GitHub repo, `KBVE/kbve`, last commit `7d7fd4b074` (2026-09-16).

## Where things stand

### Routing

- `kube/kbve/manifests/kbve-gateway.yaml:526-595`: the axum-kbve rule in
  `kbve-routes` takes `/arcade` (`:550`), `/isometric` (`:556`) and `/_astro`
  (`:547`, the old build's bundles the arcade pages load) on port 4321.
- `kbve-gateway.yaml:336-344`: `/ws` goes to axum-kbve port 5000. Nothing in
  this repo dials `wss://kbve.com/ws`. Chat uses `chat.kbve.com/ws` and arpg
  uses `arpg.kbve.com/ws`. The only client is the isometric game.
- `kube/kbve/manifests/kbve-deployment.yaml:46-50`: image `kbve:1.0.296`, held
  only in the node's cache. `:55-60` are the ws/wt ports, and `:160-171` are
  `GAME_*`, the game server's WebSocket and WebTransport settings.
  `kbve-wt-selfsigned-cronjob.yaml` rotates the `wt.kbve.com` cert that only
  this game server reads.
- Live on 2026-11-29: every `/arcade/*` page answers 200. A WebSocket upgrade on
  `kbve.com/ws` answers `101`, so the embedded game server still accepts
  connections. `/isometric/*` is served with COOP `same-origin`, COEP
  `require-corp` and CORP `same-origin`.

### The pages

`docs/arcade/*.mdx` are the sources, but kbve-web does not build them: `arcade`
is missing from `SECTION_PREFIXES` in `apps/kbve/web/src/lib/external-docs.mjs:1-43`,
and the loader takes a whole section or none of it. The pages import
`@/arcade/*` and `@/components/arcade/*`, which kbve-web does not have. Every
other `@/` import they use already exists in kbve-web: `hero/BentoShell.astro`,
`ads/Adsense.astro`, `components/auth` (`authBridge`) and `lib/supa.ts`.
`/api/npcdb.json` (solitaire's monsters) is a kbve-web page and returns 200.
`/api/v1/me` (blackjack) goes to the profile service
(`kbve-gateway.yaml:409-412`).

kbve-web links to `/arcade/` from the footer, gaming nav, dashboard menu, bento
hero and about page. `apps/kbve/web/src/content/docs/steam.mdx:40` links to
`/arcade/rareicon/`.

### The games

| Game | Old source (`apps/kbve/astro-kbve/src/arcade/`) | Built with | Backend | Assets |
| --- | --- | --- | --- | --- |
| hub `index.mdx` | `src/components/arcade/` (7 files: hero, card, grid, feature board, JSON-LD, tooltip, `arcadeGames.ts` catalog) | Astro + one React island | none | none |
| blackjack | `blackjack/`, 30 files, 4.4k lines, 12 test files | Phaser 4 via `@kbve/laser/phaser`, React shell, nanostores | optional: `@kbve/droid` `$auth` + `getSupa()` + `/api/v1/me` for the player's name | textures drawn in code |
| solitaire | `solitaire/`, 10 files, 4.9k lines, fast-check tests | Phaser 4 + laser | `/api/npcdb.json` (static, with a fallback) | drawn in code |
| tactics | `tactics/`, 2 files, 1.1k lines | React only | none | none |
| towerdefense | `towerdefense/`, 94 files, 13.2k lines | Phaser 4 + bitecs ECS + laser, nanostores HUD | none (save in localStorage) | sprites minted in code (`art/sprite-mint.ts`) |
| runner | `runner/`, 13 files, 5.7k lines | Phaser 4 + Rapier (`@kbve/laser/phaser`). The catalog's "R3F" tag is wrong | none | `public/assets/arcade/runner/knight/*.png`, 40 PNGs, 4.4 MB |
| arpg | `AstroIsoArpg.astro`, 1 file | loads `https://arpg.kbve.com/arpg-embed.js`, `window.ArpgEmbed.mountApp` | arpg.kbve.com game server (Agones) | served by arpg.kbve.com |
| rareicon | none. `rareicon.mdx` is frontmatter only | none | none | none |
| isometric | `isometric/AstroIsometric.astro` is the loader. The bundle is the prebuilt `public/isometric/`, 25 MB (the wasm is 9.4 MB brotli) | Bevy 0.19 + lightyear + avian3d, threaded wasm, WebGPU only | axum-kbve `/ws` + `wt.kbve.com:5001` | inside the bundle |

All the npm deps are already in the catalog (`pnpm-workspace.yaml:44-80`:
phaser 4.2.1, bitecs, nanostores, rapier-connector) or in the workspace
(`packages/laser`, `packages/droid`, `packages/astro`). kbve-web does not
depend on phaser or bitecs today. It has `fast-check` and `vitest` as devDeps
but no `test` task (`apps/kbve/web/moon.yml`).

### arpg (#88)

#88's text is out of date. The client is in this repo at `apps/arpg/web`
(Phaser, three bundles: standalone, kbve.com embed, Discord). Its art comes as
a registry pack (`art.toml`, `publish-art.sh`), and it ships as
`registry.gitlab.com/kbve/workspace/arpg-web:0.1.31`
(`kube/agones/arpg/manifests/web-deployment.yaml:28`). `arpg-server:0.1.30`
runs in the fleet. `arpg.kbve.com/arpg-embed.js` answers 200 with
`access-control-allow-origin: *`. The kbve.com page is a 98-line loader with
no game code in it.

One piece still leans on axum-kbve. The Discord Activity's
`/.proxy/arpg-session/api/v1/discord/session`
(`apps/arpg/web/src/embed/discord.tsx:48`) uses axum-kbve's
`DISCORD_*` env (`kbve-deployment.yaml`, the `arpg-discord` secret). It is
outside `/arcade`, but it is the same retirement.

### isometric

- The client is in the old tree only, at `apps/arcade/isometric`: 78 Rust
  files, 24.5k lines in `src-tauri/`, plus a React overlay and a Tauri desktop
  target. Its moon `deploy` task copied `dist/` into astro-kbve's `public/`.
  Itch was the planned release lane.
- The server is in the old tree only, at `apps/kbve/axum-kbve/src/gameserver/`
  (`mod.rs` is 128 KB). It is started in-process by `main.rs:316`.
- The client defaults to `wss://kbve.com/ws` (`game/net.rs:41`). The title
  screen has **Play Online** and **Play Offline** (`title_screen.rs`,
  `phase.rs:41`), so the bundle still runs with no server behind it.
- Here, `crates/bevy_kbve_net` (the shared protocol) has no dependents in this
  workspace. `kube/isometric/` is an Application with an empty `resources: []`,
  left out of `kube/kustomization.yaml` on purpose.
- It needs cross-origin isolation (shared-memory wasm). kbve-web's server sends
  no COOP/COEP. `apps/rareicon/web/server/src/http.rs` does, for `/play`.
- Rareicon has taken over the Bevy-multiplayer work. `rareicon.com/play/`
  answers 200.

### Large assets

GitLab LFS is off. Blobs live on Forgejo with `fetchexclude = *` (`.lfsconfig`),
and CI has no LFS credentials. `.gitattributes:252-266` already marks
`apps/arcade/**/assets/**/*.{png,jpg,jpeg,webp,gif,bin}` as LFS. A runner
sprite committed under any `assets/` directory in `apps/arcade` would reach the
kbve-web build as a pointer, unless it is shipped as a registry pack the way
arpg-web does it. PNGs anywhere else are plain git. kbve-web's `public/` is
51 MB of plain git already. Hashed build output goes to `/_kbve` and is kept by
kbve-cdn for good (`kube/kbve/manifests/kbve-cdn-deployment.yaml`).

### How the other game sites ship

Each one is its own image: an axum serving a static `dist/`, on its own host
and its own route. The examples are rareicon-web (`apps/rareicon/web`),
arpg-web, rentearth, cityvote, discordsh and herbmail. That fits a game with a
domain or a backend. The arcade games have neither. They are pages of
kbve.com, and they use its chrome, ads, sitemap, search and auth bridge.

## Options

**A. Port everything into kbve-web.** Copy `src/arcade` and
`src/components/arcade` under `apps/kbve/web/src/`. The mdx imports resolve
unchanged. This is the fewest moving parts. The cost is about 29k lines of
game TypeScript and 26 test files inside a site that has no test task
and whose `astro check` already needs an 8 GB heap. Every game fix would also
become a kbve-web release.

**B. `apps/arcade` as its own deployed site.** It would get its own Vite or
Astro build, an axum image, a deployment, and a gateway rule for `/arcade`.
That means a sixth static-site image for games with no backend. The hub would
either have to rebuild kbve-web's Starlight chrome, Bento components and ads,
or lose them. It is the most infrastructure for the least gain.

**C. `apps/arcade` holds the game code, kbve-web renders the pages.** A moon
project `apps/arcade` (package `@kbve/arcade`) owns each game's
`Astro*`/`React*` components, its scenes and tests, and its phaser, bitecs and
laser deps. Like `@kbve/astro`, it ships `.astro` and `.tsx` as source. kbve-web
adds `"@kbve/arcade": "workspace:*"`, adds `arcade` to `SECTION_PREFIXES`, and
the `docs/arcade` imports change from `@/arcade/...` to `@kbve/arcade/...`. No
image, no deployment, no route of its own.

**Recommendation: C.** It keeps the direction `apps/kbve/README.md:18` already
states. Game tests and deps stay out of kbve-web's check. The pages keep the
site's chrome. Phaser lands in content-hashed `/_kbve` chunks that only the
game pages fetch. The one rewiring C needs is in blackjack. Its `@/lib/supa`
import cannot resolve from a package, so the island takes the session getter
as a prop from the kbve-web page.

### Per game

| Game | Recommendation | Evidence |
| --- | --- | --- |
| hub | **move to apps/arcade** (C) | needs only components kbve-web already has |
| blackjack, solitaire, tactics, towerdefense | **move to apps/arcade** (C) | client-only, static or optional backends that are already off axum-kbve |
| runner | **move to apps/arcade** (C) | same. The 4.4 MB of sprites go in plain git outside any `assets/` dir (see below) |
| arpg | **keep in `apps/arpg/web`**. Its page component (the loader) goes into apps/arcade | the game is already built and deployed from this repo. The page only needs `arpg.kbve.com` in the CSP `script-src` (`apps/kbve/web/server/src/http.rs:25-30`, report-only today) |
| rareicon | **retire the page**: `/arcade/rareicon/` redirects to `https://rareicon.com/play/`, and the hub card links there | the page has no game. Rareicon is its own site with its own `/play` |
| isometric | **retire**: `/arcade/isometric/` and `/isometric/` redirect to `/arcade/`, and the card leaves `arcadeGames.ts` | its source and its server exist only in the old tree. It is superseded by rareicon. Carrying a 25 MB prebuilt wasm that nothing here can rebuild repeats the #34 problem. It would also need COOP/COEP on kbve-web |

Fallback for isometric, if the owner wants it kept playable: **freeze it as
offline-only.** Serve the existing bundle as a registry pack, unpacked into
kbve-web's `public/isometric/`, with COOP/COEP added for that prefix. Accept
that **Play Online** breaks when axum-kbve goes. That still ships a binary
with no source here. Porting the client and server is a separate project
(about 28k lines, Bevy 0.19 and lightyear) and is not part of this plan.

## Work items

Each item is one MR with its own check. Items 2 to 4 can land in any order.
Item 5 waits for 2 to 4. Item 6 waits for a kbve-web release that contains 5.

1. **This plan.** Check: the owner has read it.

2. **`apps/arcade` scaffold + hub + tactics.** `moon.yml`, `version.toml`,
   `package.json` (`@kbve/arcade`, `catalog:` deps), `tsconfig.json`,
   `vitest.config.ts`. Port `components/arcade/*` and `tactics/`. Fix the
   catalog: runner's tag becomes Phaser, isometric leaves, rareicon links to
   `rareicon.com/play/`, and the hub's `github.com/KBVE/kbve` links point at
   the GitLab repo. Check: `moon run arcade:typecheck` and `moon run arcade:test`
   both exit 0.

3. **Card games: blackjack + solitaire.** Port both and their tests. Blackjack
   takes the session getter as a prop instead of importing `@/lib/supa`.
   Check: `arcade:test` passes the ported suites, typecheck exits 0.

4. **towerdefense + runner.** Port both with their tests. Runner's 40 PNGs go
   in as plain git under `apps/arcade/runner/sprites/`, imported with `?url` so
   they become hashed `/_kbve` assets. That path is outside the LFS
   `apps/arcade/**/assets/**` rule. Check: `arcade:test` passes, typecheck
   exits 0, and `git lfs ls-files -I 'apps/arcade/**'` lists nothing.

5. **kbve-web renders the arcade.** Add `arcade` to `SECTION_PREFIXES`, add
   `"@kbve/arcade": "workspace:*"`, repoint `docs/arcade/*.mdx` imports, and
   add the arpg loader. Turn `isometric.mdx` and `rareicon.mdx` into
   `redirects` entries (`apps/kbve/web/astro.config.mjs:102`), and repoint
   `steam.mdx:40`. Add `https://arpg.kbve.com` to the CSP `script-src`.
   Add `e2e/arcade.spec.ts`: each game page mounts a canvas with no console
   errors, and a ClientRouter swap away and back does not leave two Phaser
   instances. Check: `moon run kbve-web:build`, `kbve-web:check` and the new
   e2e spec against `server-dev` all pass. Then cut a kbve-web release
   (`docs/project/kbve-web.mdx` `version:`).

6. **Gateway: `/arcade` and `/isometric` leave axum-kbve.** Drop
   `kbve-gateway.yaml:548-550` and `:554-556`, so `/` sends them to
   kbve-web-service. This goes only after item 5's release is live, never in
   the same change. Check: `curl` on each `/arcade/*` page shows kbve-web's
   footer version, the game chunks come from `/_kbve/`, `/arcade/isometric/`
   and `/isometric/` give 301 to `/arcade/`, and arpg mounts on
   `/arcade/arpg/`.

7. **Isometric cleanup.** Delete `kube/isometric/` (empty scaffold) and the
   "arcade" and "isometric" lines in `apps/kbve/README.md`. Check:
   `kubectl kustomize kube` is unchanged (it was never listed), and
   `moon run graph:ask -- dependents crates/bevy_kbve_net` is still empty.
   Whether to delete the crate is an owner question (below).

8. **#88 refresh.** Rewrite the issue to match what is true now: arpg-web is
   built here, and only the Discord session endpoint still depends on
   axum-kbve. Close it, or narrow it to that endpoint. Check: the issue text
   matches `web-deployment.yaml:28`.

`/ws`, the `GAME_*` env, the 5000/5001 ports and the wt cert rotator are not
in this plan. They leave with axum-kbve itself under #34, once item 6 has
taken away their last client. That change has its own check: no `/ws`
traffic in the gateway's access logs for a week.

## Open questions for the owner

1. **Isometric: retire, or freeze offline-only?** Is anyone still playing it?
   Telemetry (`kbve.clickhouse.v1` error/page rows for `/arcade/isometric/`)
   would answer that before item 6.
2. **`crates/bevy_kbve_net`**: it has no dependents here. Delete it, or keep it
   for a future port of the isometric game?
3. **Tier for C.** The game code is user-facing, but kbve-web is the
   deployable. Does `apps/arcade` holding a source package suit the tier
   rules, or should it be `packages/arcade`? (The plan uses `apps/arcade`, as
   `apps/kbve/README.md` names it.)
4. **Runner sprites**: keep the 4.4 MB of PNGs as they are, or convert them to
   WebP during the move?
5. **The "coming soon" Ruffle card**: keep the promise on the hub, or drop it
   until a Ruffle integration exists?
6. **Discord Activity session** (`/api/v1/discord/session` on axum-kbve):
   which service should take it? It belongs to #34 and #88, not to this plan,
   but it is the last thing keeping arpg tied to axum-kbve.
