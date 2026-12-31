---
audited: 2026-12-24
status: partial
issues: [139]
---

# Hybrid islands — kbve.com audit

Tracked in #139.

Where the hybrid rule (HTML is the page, React is a thin layer, reserve the
space, least eager directive, no behaviour lost) would pay on kbve.com
(`apps/kbve/web`, moon id `kbve-web`) and the shared `packages/astro`.

Survey is `rg 'client:(only|load|idle|visible)'` over `apps/kbve/web/src`,
`packages/astro/src` and the `docs/` sections `src/lib/external-docs.mjs`
loads. Every directive site in `apps/kbve/web/src` is below. Pages listed as
*not built* are in `IGNORE` (`src/lib/external-docs.mjs:46-72`) or have no
importer; their islands ship nowhere today.

Cost key: **high** = above the fold and the whole body is `client:only` (or a
server skeleton is removed and replaced); **medium** = part of the body pops in,
or eager JS on many pages; **low** = sized slot, below the fold, invisible, or
already hybrid.

## 1. Inventory

### Site-wide (every Starlight page, ~7k pages)

Header and footer are kbve's Starlight overrides (`astro.config.mjs` `components:`).
They live in `apps/kbve/web/src`, not `packages/astro`, but they are the
"one fix pays on every page" surface.

| Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|
| `DashboardNav` `navigation/NavCluster.astro:9` | load | Dashboard menu pill + dropdown (`NavMenu.tsx`) | Trigger already SSR'd; menu list is static data (`dashboardMenu`) | open/close, staff filter (`$isStaff`) | medium (eager hydrate on every page, no shift) |
| `AppsNav` `NavCluster.astro:11` | load | Apps menu | same | open/close | medium |
| `GamingNav` `NavCluster.astro:13` | load | Gaming menu | same | open/close | medium |
| `ReactNav` `NavCluster.astro:87` | only | Patches the SSR'd profile trigger (`NavCluster.astro:63-86`), owns account modal; `return null` until mounted (`ReactNav.tsx:211`) | Already hybrid | avatar/name patch, menu, login modal | low |
| `KbveSearchPalette` `search/searchLoad.ts` | lazy | ⌘K palette, hidden until opened | Triggers are HTML | the whole palette | none until the first ⌘K, `/` or click |
| `SiteGraphHost` `sitegraph/siteGraphLoad.ts` | lazy | d3 site graph | No (force layout) | graph | none until the right sidebar opens (`.sg-slot` reserved) |
| `BentoDock` `bento/dockLoad.ts` | lazy | Restore buttons for hidden bento cards | No | restore | none on a page without a bento grid |
| `DroidOverlays` `providers/toastLoad.ts` | lazy | Toast container | No | toasts | none until the first toast |

### Home and marketing

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/` (`src/content/docs/index.mdx`) | `BentoFlowIsland` `hero/BentoFlow.astro:20` | idle | xyflow pipeline diagram | Yes: the diagram is fixed; a build-time SVG would do, React only for pan/zoom | pan/zoom/hover | low (box sized by `clamp()` at `BentoFlow.astro:26`) |
| `/projects/` | `CookbookFilters` `kbve/ProjectBento.astro:123` | visible | filter sidebar | Grid is already HTML | filter toggles | low |
| `/projects/` | `ProjectFilterTabs` `kbve/PackagesBento.astro:85` | visible | registry tabs | Grid already HTML | tab filter | low |
| `/lab/aurora/` (`/lab/showcase/` not built) | `BentoController` `bento/BentoGrid.astro:202` | only | hide/restore/reorder controller over SSR'd cards | Cards already HTML | card controls | low |

### Auth (public, linked from every header)

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/login/`, `/auth/`, `/auth/login/` | `ReactAuthLogin` `auth/AstroLogin.astro:7` | only | Heading, copy, three OAuth buttons | Yes, all of it (static markup, `ReactAuthLogin.tsx:62-115`) | button clicks → `authBridge.signInWithOAuth`; gate-redirect bounce effect | **high** (whole body) |
| `/register/` | `ReactAuthRegister` `auth/AstroRegister.astro:43` | only | register card inside SSR'd bento | Copy and buttons yes | OAuth buttons | medium (card height reserved, `AstroRegister.astro:111`) |
| `/logout/`, `/auth/logout/` | `ReactAuthLogout` `auth/AstroLogout.astro:7` | only | spinner + "Signing out" | Yes: spinner/message are static | sign-out side effect, message update | **high** (whole body) |
| `/auth/callback/` | `ReactAuthCallback` `auth/AstroCallback.astro:7` | only | spinner + status text | Yes (initial state) | session exchange, redirect, error text | **high** (whole body; transient page) |
| `/auth/consent/` | `ReactOAuthConsent` `auth/AstroConsent.astro:5` | only | scope list + approve/deny | Shell/heading yes; scopes come from the query | approve/deny | high |
| `/dashboard/` | `ReactUsernameGate` `user/AstroUsernameGate.astro:6` | only | username-setup prompt when needed, else null (`ReactUsernameGate.tsx:69`) | No (per-user) | form | low–medium (pops in above dashboard for users without a name) |
| *not built* (`dashboard/account.mdx`) | `ReactAuthGateModal` `auth/AstroAuthGate.astro:5` | only | modal | — | — | — |

### Dashboard (signed-in / staff; not crawled)

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/dashboard/` | `ReactHomeAuth` `dashboard/AstroDashboardHome.astro:51` | only | auth gate; **removes** the SSR skeleton (`ReactHomeAuth.tsx:17`) | — | gate | **high** (paint → remove → paint) |
| `/dashboard/` | `ReactAlertsCompact` `:53`, `ReactHomeStatusBanner` `:54`, `ReactHomeServiceCards` `:55` | only ×3 | firing alerts, status banner, service cards | Card frames, titles, links yes; numbers live | polling, staff-only cards | **high** |
| `/dashboard/kanban/` | `ReactKanbanDonut` `dashboard/AstroKanbanDashboard.astro:351`, `Treemap` `:358`, `Timeline` `:365`, `Sankey` `:372`, `Heatmap` `:379`, `Board` `:501`, `Assignees` `:508`, `Browser` `:515` | only ×8 | d3 charts, board, item browser | **Yes**: the frontmatter already imports `kanban.json` (`:2`) and each island refetches the same file (`useKanbanSection.ts:95`); d3-shape/hierarchy/sankey/scale are pure and run at build | tooltips, item modal, board/browser filter | **high** (eight sections paint late) |
| `/dashboard/report/` | `ReactLocChart` `dashboard/AstroWorkspaceReport.astro:87` | only | recharts bar chart of build-time `entries` | Yes: data is a build-time prop | hover tooltip | medium |
| `/dashboard/api/` | `ReactScalar` `dashboard/AstroApiDashboard.astro:28` | only | Scalar API reference | Partly: endpoint index from `/api/openapi.json` at build | the whole explorer | high (whole body, unsized) |
| `/graph/` | `MonorepoGraphExplorer` `dashboard/AstroGraphExplorer.astro:6` | only | xyflow graph | No | everything | medium (shell is flex-sized, `:10-16`) |
| `/dashboard/gameops/` | `ReactHomeAuth` + `ReactGameOpsPanel` `dashboard/AstroGameOpsPanel.astro:11,13` | only ×2 | ops panel | Headings only | everything | medium (`min-height:60vh` reserved, `:43`) **Ported** (uncommitted): every auth/staff state is HTML, `gameOps.ts` unhides one; island is `useBinder` only. |
| `/dashboard/ide/` | `ReactVMAuth` `:13`, `ReactCodeIDE` `:15`, `ReactDeployPanel` `:16` (`dashboard/AstroIDEDashboard.astro`) | only ×3 | CodeMirror IDE, deploy | No | everything | medium |
| `/dashboard/ide/` | `ReactDeploymentControls` `:31`, `Stats` `:34`, `Error` `:36`, `Rows` `:38` (`dashboard/AstroDeploymentHistory.astro`) | only ×4 | deployment table | Header already HTML | table, controls | medium **Ported** (landed): frame, stats and table head are HTML, `deploymentBind.ts` fills them, `deploymentRender.ts` escapes rows. |
| `/dashboard/agents/discordsh/` | `ReactAgentSetupStatus` `:37`, `BotInstall` `:38`, `BotConfig` `:39`, `EventQueue` `:40`, `Discordsh` `:41` (`dashboard/AstroAgentDiscordsh.astro`) | only ×5 | stacked cards from `@kbve/astro` | Card frames/titles yes | forms, queue | high (five unsized cards stack in) |
| `/dashboard/agents/github/` | `WizardGate` `:48`, `Step1Webhook` `:51`, `Step3Pat` `:54`, `ReactAgentRepoAllowlist` `:56`, `Step2WebhookConfig` `:58`, `Step4SmokeBackfill` `:61` (`dashboard/AstroAgentGithubWizard.astro`) | only ×6 | wizard steps in SSR'd `StepCard`s (steps `hidden` until gate) | StepCard frames already HTML | forms | medium |
| `/dashboard/gameops/vibeshine/` | `ReactVibeshinePlayer` `:13`, `ReactVibeshineHostPanel` `:16` (`dashboard/AstroVibeshinePlayer.astro`) | only ×2 | stream player, host panel | No | everything | medium Host panel **ported** (uncommitted): HTML frame, `vibeshineHost.ts` binder with delegated select/stop/refresh. Player stays React (WebRTC). |
| `/dashboard/gameops/mc/lots/` | `MCLotsShell` `mc/lot/AstroMCLotsShell.astro:50` | only | whole lot dashboard; **removes** `[data-mclots-skeleton]` (`MCLotsShell.tsx:174`) | Header HTML; rows live (API) | everything | **high** |
| *not built* (`argo/**`) | `ReactHomeAuth` + `ReactAlerts` `dashboard/AstroAlerts.astro:12,14` | only | — | — | — | — |
| *not built* (`grafana/**`) | `ReactGrafanaAuth` + `ReactAlerts` `dashboard/AstroAlertsGrafana.astro:11,13` | only | — | — | — | — |
| *not built* (`gameops/rows/**`) | `ReactHomeAuth` + `ReactRowsTelemetry` `dashboard/AstroRowsTelemetry.astro:11,13` | only | — | — | — | — |
| *not built* (`vm/**`) | `ReactVMAuth` + `ReactKasmViewer` `dashboard/AstroKasmDashboard.astro:11,13` | only | — | — | — | — |

### Media, tools, accounts

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/media/live/` | `ReactReelLive` `media/AstroReelLive.astro:8` | only | live HLS player | Poster/frame box | player | medium (unsized) |
| `/media/reel/` | `ReactReelPlayer` `:12`, `ReactReelDiagnostics` `:13`, `ReactReelConsole` `:16`, `ReactReelFiles` `:19` (`media/AstroReelPlayer.astro`) | only ×4 | player, diagnostics, console, file list | No (staff tool) | everything | medium |
| `/music/` | `ReactJukebox` `jukebox/AstroJukebox.astro:25` | only | fixed-position player; genres from build-time `getCollection` | Genre/track list could be | playback | low (`position: fixed`, no flow shift) |
| `/webmaster/` | `ReactWebmaster` `webmaster/AstroWebmasterTool.astro:39` | only | domain form + chips (`ReactWebmaster.tsx:66-140`) | Yes: form markup | input, lookups | **high** (first thing on the page, unsized, pushes the SSR'd quick links) |
| `/bbs/` | `ReactBbsClaim` `bbs/AstroBbsShell.astro:74` | only | terminal-claim form; fetches `/api/v1/bbs/status` | Signed-out state yes | claim form | medium (mid-page, unsized) |
| `/mc/` | `ReactMcAuthLink` `mc/mc-auth/AstroMcAuthLink.astro:11` | only | MC account link | Signed-out state | link flow | low (`min-height:200px`, `:16`) |
| `/mc/` | `ReactWalletCard` `wallet/AstroWalletCard.astro:53` | only | patches SSR'd balance slots | Already hybrid (DOM patch via `data-kbve-wallet-*`) | — | low |
| Askama profile template (`docs/askama/profile.mdx`, rendered per user by the Rust server) | `ReactProfileWallet` `providers/AskamaProfileProvider.astro:858` | only | own-profile wallet, else null | No (per-user) | wallet | low–medium (unsized `.profile-wallet-container`) |
| *no importer* | `ReactWowAccount` `wow/wow-account/AstroWowAccount.astro:11` | only | — | — | — | — |
| *no importer* (`realtime/example.astro` only) | `SupaProvider` `realtime/AstroRealtimeContainer.astro:46` (load) + `ReactSupaRealtime` `:48` (only) | — | — | — | — | — |

### Game data (bulk pages)

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/osrs/*` (~4,060) | `OSRSPriceWidget` `osrs/OSRSItemPanel.astro:275` | load | GE prices, seeded SSR with `initialPrice` (`OSRSPriceWidget.tsx:237`) | Already SSR'd | refresh | low |
| `/osrs/*` | `OSRSCharts` `OSRSItemPanel.astro:280` | visible | price history | No | chart | low (320px reserved, `OSRSCharts.tsx:127`) |
| `/osrs/*` | `OSRSLinkTooltip` `OSRSItemPanel.astro:474` | idle | hover tooltip | — | hover | low |
| `/osrs/*` family pages | `OSRSCharts` `osrs/OSRSItemFamily.astro:78` | visible | one chart per member | No | chart | low |
| `/mapdb/*` (~120) | `ReactMapDBPanel` `mapdb/MapDBPanel.astro:306` | only | absolute-positioned tooltips over SSR'd panel | Panel already HTML | hover | low |
| `/mc/items/*` (~1,000) | `MCTextureImage` `mcdb/MCItemPanel.astro:71` (load), `:251`, `:275` (visible, one per recipe cell) | load/visible | an `<img>` with an `onError` fallback (`MCTextureImage.tsx:20-49`) | **Yes, entirely** — width/height already set | image fallback only | medium (React runtime eagerly on ~2.1k pages for an `<img>`) |
| `/mc/blocks/*` (~1,100) | `MCTextureImage` `mcdb/MCBlockPanel.astro:53` | load | same | Yes | fallback | medium |
| `/mc/items/`, `/mc/blocks/`, `/mc/enchants/*`, item/block pages | `MCLinkTooltip` `mcdb/MCTooltipMount.astro:5` | load | hover tooltip (`position: fixed`) | — | hover | low (should be idle) |
| `/mc/enchants/` | `MCEnchantsBrowser` `mcdb/MCEnchantsIndex.astro:22` | visible | searchable enchant list | List yes (build-time collection) | search/filter | medium (list body is the island) |
| `/mc/enchants/{armor,weapon,…}/` | `MCEnchantsBrowser` `mcdb/MCEnchantCategoryShell.astro:31` | visible | same, locked group | Yes | search | medium |

### Mounted directly from `docs/` MDX

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| `/mc/world/` | `MCWorldMapLive` `docs/mc/world/index.mdx:35` | only | overlays lots/players onto SSR'd `MCWorldMap` SVG; **removes** `[data-mcworld-live-skeleton]` (`MCWorldMapLive.tsx:157`) | Map already HTML | live overlay | medium (skeleton line collapses) |
| `/mc/players/` | `McPlayerList` `docs/mc/players.mdx:20` | load | live player list, polls | Frame + empty state | 3D skin viewer, refresh | medium (unsized, above "How to Connect") |
| `/graph/list/` | `GraphHub` `docs/graph/list.mdx:26` | only | searchable entity list from three feeds (`GraphHub.tsx:16-19`) | Site scope yes (`pages/api/sitegraph.json.ts` is build-time) | search, scope filter | high (whole body) |
| `/application/blender/` | `SpriteSheetBaker` `docs/application/blender.mdx:190` | only | three.js baker tool | No | everything | low (bottom of a long page) |

`docs/arcade/index.mdx:86` (`ArcadeTooltipController`) is not built: `arcade` is
not in `SECTION_PREFIXES`.

## 2. Shared components

**In `apps/kbve/web/src` (on every page):** `navigation/Header.astro` →
`NavCluster.astro` (4 islands) + `AstroKbveSearch.astro`;
`pagesidebar/PageSidebar.astro` (2); `footer/AstroFooter.astro:215` →
`AstroDroidFooter.astro` (1). That is seven islands, three of them `client:load`, on
~7k pages. Shift is already handled (SSR'd triggers, `.sg-slot`). What's left is
eager hydration cost and the unsized `BentoDock`. `AstroFooter.astro:230-280`
styles a `.kf-rn-navbar` strip that no markup uses any more.

**In `packages/astro`:**

- `components/chat/AstroChatRoom.astro` (`/chat/`, `pages/chat.astro:25`) and
  `components/profile/hover.ts` (`tooltip/AstroProfileHover.astro:10`) are
  vanilla TS with no React, so they already follow the rule. Leave them alone.
- `social/discord/DiscordEmbed.astro:51`, `social/twitch/TwitchEmbed.astro:196`,
  `social/twitch/TwitchChat.astro:118`: `client:visible` iframes over an SSR'd
  skeleton that CSS hides (`DiscordEmbed.astro:139`). Low; check that the
  skeleton box matches the iframe height.
- React exports used by kbve islands: `useSession`/`getAccessToken`
  (wallet, bbs, mc-auth, lots, username gate, market), `KbveUsernameSetup`,
  `ReactAgent*` and wizard `Step*` (`src/index.ts`). If `useSession` seeded from
  the SSR'd `data-auth-tone` (`NavCluster.astro:70`) instead of starting at
  `loading`, every signed-in island could render its final state on the first
  frame. That fix is shared with discordsh.
- `CanvasOverlay`, `DroidProvider`, `DroidStatus`, `ToastContainer`
  (`client:only`) are used by discordsh/herbmail/memesh, not kbve.

## 3. Ranked work list

Proof for every item: `moon run kbve-web:check` (astro sync + check),
`moon run kbve-web:build`, and the CLS spec from item 0. kbve-web has **no
e2e suite** today. The Playwright suite at `apps/discordsh/web/e2e` is the template.

0. **Harness: kbve-web Playwright + CLS.** Add `apps/kbve/web/e2e`
   (`playwright.config.ts` modelled on `apps/discordsh/web/e2e/playwright.config.ts`,
   served by `moon run kbve-web:server-dev`). Register it by name under
   `sources` in `.moon/workspace.yml`, like the other nested e2e suites. Add one spec
   that sums `layout-shift` entries (`PerformanceObserver`, `buffered: true`,
   excluding `hadRecentInput`) and asserts CLS < 0.01 for `/`, `/login/`,
   `/webmaster/`, `/graph/list/`, one `/osrs/` and one `/mc/items/` page.
   Signed-out is enough for these pages. Later items add their routes.

1. **Auth pages as HTML** (`auth/AstroLogin.astro`, `AstroLogout.astro`,
   `AstroCallback.astro`, `AstroConsent.astro`; `ReactAuth*.tsx`). Move the
   markup React renders on first frame into the `.astro` file: login heading,
   copy and the three `auth-button`s; the logout/callback spinner and message.
   React shrinks to a `client:load` behaviour island with no markup. It binds the
   SSR'd buttons by `data-provider`, runs the gate-bounce effect and updates
   the message text. Consent keeps React for the scope list, in a slot sized to
   the action row. Prove: CLS spec on `/login/`, `/auth/login/`, `/logout/`.
   Click a button and assert the OAuth redirect request starts. Callback error
   text still shows.

2. **Kanban charts at build time** (`dashboard/AstroKanbanDashboard.astro`,
   `ReactKanban{Donut,Treemap,Timeline,Sankey,Heatmap,Assignees}.tsx`,
   `useKanbanSection.ts`). The frontmatter already has `kanbanData`. Compute
   the d3 layouts there and emit the same SVG markup/classes. Turn each chart
   island into a `client:visible` tooltip binder that reads `data-*` off the
   SVG (`kanbanChartTooltip.ts`). `Board` and `Browser` stay React. Render their
   first page of rows as HTML and stop the refetch of `/data/dashboard/kanban.json`.
   Prove: visual diff of each section before/after. CLS spec on `/dashboard/kanban/`.
   Item modal opens from chart and board.

3. **Site-wide header hydration** (`navigation/NavCluster.astro:9-13`). Switch
   `DashboardNav`/`AppsNav`/`GamingNav` to `client:idle`. The SSR'd trigger keeps
   its box. Add a `data-pending` style so a click before idle still opens: a
   `<details>` fallback, or queue the click. Size `BentoDock`
   (`PageSidebar.astro:68`) or move it below `<Default>` so it cannot push the
   TOC. Prove: CLS spec on `/` and an `/osrs/` page. Playwright opens each menu
   right after `load`. Staff-only links still appear for a staff session.

4. **Dashboard home without skeleton swap** (`dashboard/AstroDashboardHome.astro`,
   `ReactHomeAuth.tsx:17`, `ReactHomeServiceCards.tsx`,
   `ReactHomeStatusBanner.tsx`, `ReactAlertsCompact.tsx`). Render the card grid
   as HTML: titles, icons, links and an `—` value slot at final size. Islands fill
   the values in place, the way `AstroWalletCard` does. Delete the skeleton
   and the `.remove()`. The signed-out state is an HTML block that
   `ReactHomeAuth` toggles. Prove: CLS spec signed-in on `/dashboard/`. Staff-only
   cards still gated.

5. **Webmaster form as HTML** (`webmaster/AstroWebmasterTool.astro:39`,
   `ReactWebmaster.tsx`). The domain input and chip row go in the `.astro` file. React
   becomes `client:visible` and enhances the SSR'd form. Results render into a
   min-height slot. Prove: CLS spec on `/webmaster/`. A lookup still renders results.

6. **`/graph/list/` site scope at build** (`docs/graph/list.mdx`,
   `graph/GraphHub.tsx`). Render the site-scope entities from the same source
   as `pages/api/sitegraph.json.ts` as an HTML list. GraphHub mounts
   `client:visible` to add search/scope and merge the nx/graphify feeds into the
   existing list without replacing it. Crawlers get the list. Prove: CLS spec.
   Search narrows rows. A failed feed leaves the HTML rows.

7. **MC texture images and tooltips** (`mcdb/MCTextureImage.tsx`,
   `MCItemPanel.astro:71,251,275`, `MCBlockPanel.astro:53`,
   `MCTooltipMount.astro:5`). Replace the island with an Astro component that
   writes `<img width height>` and a fallback from one shared inline script
   (`error` listener on `[data-mc-texture]`). `MCLinkTooltip` → `client:idle`.
   This removes React from first load on ~2.1k pages. Prove: build, CLS spec on an
   item page, a broken ref still shows the fallback glyph.

8. **Report chart and enchant lists at build** (`AstroWorkspaceReport.astro:87`
   → static SVG/HTML bars from `loc`; `MCEnchantsIndex.astro:22`,
   `MCEnchantCategoryShell.astro:31` → render rows as HTML, `MCEnchantsBrowser`
   filters them by toggling `hidden`). Prove: check/build, search still filters.

9. **Live-data slots sized, not swapped** (`MCLotsShell.tsx:174` +
   `AstroMCLotsShell.astro`, `MCWorldMapLive.tsx:157` + `docs/mc/world/index.mdx:31`,
   `mc/McPlayerList.tsx` + `docs/mc/players.mdx:20`, `bbs/ReactBbsClaim.tsx`,
   `AstroAgentDiscordsh.astro:37-41`, `AstroApiDashboard.astro:28`,
   `media/AstroReelLive.astro:8`, `.profile-wallet-container`). Give each slot its
   final min-height or aspect-ratio in CSS. Keep the skeleton and have the island
   render into it rather than `.remove()` it. `McPlayerList` → `client:visible`.
   Prove: CLS spec per route; loading/empty/error states still reachable.

10. **Housekeeping** (no behaviour change): delete or document the unused
    `wow/wow-account/AstroWowAccount.astro` and `realtime/example.astro` +
    `AstroRealtimeContainer.astro`, and the dead `.kf-rn-navbar` CSS
    (`AstroFooter.astro:230-280`). The not-built dashboard islands
    (Alerts, AlertsGrafana, RowsTelemetry, Kasm, AuthGate) need the hybrid
    treatment before their pages come out of `IGNORE`.

## 4. Plan: static navigation (landed)

No part of the site frame (header, sidebar, footer) loads react-dom; a page
loads it only for an island of its own.

**What each nav part does today**

- The three menus are HTML (`navigation/NavMenu.astro`, `NavRow.astro`) opened
  by `navMenu.ts`. Staff rows ship `hidden` and follow `$isStaff`.
- `navProfile.ts` patches the profile trigger from `$auth` and imports the
  account sheet and sign-in dialog (`ProfileSheet.tsx`) on first click.

**What must stay interactive**

- Open/close, branch expand, Escape, outside click, focus return and the
  mobile sheet: all expressible as a delegated vanilla controller, or as
  `<details>`/popover for the desktop case.
- The staff filter: the one real data dependency. Ship the staff-only items
  in the HTML with `hidden`, and let a small `$isStaff` listener unhide them.
  Staff links are not secret (the pages are gated server-side), but they must
  not flash for anonymous visitors, so `hidden` is the default.
- The account sheet and sign-in modal: genuinely stateful and auth-bound. Keep
  them React, behind a dynamic import triggered by the first click on the
  profile trigger (or `requestIdleCallback`), so a page that never opens them
  does not pay for them.
- Avatar/name patching: a binder over `$auth`, using `peekStoredSession`
  (`lib/auth-peek.ts`) for the first paint as today.

**Order of work**

1. Render the three menu trees to HTML in `NavCluster.astro` from
   `dashboardMenu` (data is already static), staff items `hidden`.
2. A `navMenu.ts` controller on `bindOnLoad` (this plan's mount, in
   `dashboard/binder.ts`; move it to `packages/astro` when the nav uses it).
   Prove with the existing menu specs plus a Playwright pass that opens each menu
   immediately after `load`, on touch and hover viewports.
3. Staff unhide as a binder; prove a staff session still sees the links and
   an anonymous one never does.
4. Profile trigger patching as a binder; `ReactNav` shrinks to the account
   sheet and modal, loaded on demand. Do not touch `lib/supa.ts` or
   `lib/auth-peek.ts` logic.
5. `KbveSearchPalette`, `SiteGraphHost`, `BentoDock` and `DroidOverlays` load
   on first use: a small binder waits for the key, the open sidebar, the bento
   grid or the toast, then imports the component. A page with no island of its
   own loads no react-dom. Prove with `e2e/react-lazy.spec.ts`.

**What it removes (gzip, JS a page loads by itself)**

| Page | Before | After |
|---|---|---|
| `/` | 109.8k | 33.6k |
| `/application/javascript/` | 134.7k | 58.9k |
| `/itemdb/adamantine-ore/` | 285.7k | 89.9k |
| `/forum/` | 136.1k | 58.3k |
| `/project/api/` | 134.7k | 58.9k |
| `/osrs/coal/` | 103.2k | 96.4k |

`/forum/` before is the live page, whose image still held the four React menu
islands; it drops when the forum service is next released. `/` still loads React for the pipeline diagram when it is scrolled to. An OSRS
item page keeps react-dom (61.3k) for `OSRSPriceWidget` and `OSRSLinkTooltip`.
