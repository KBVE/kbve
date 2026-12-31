---
audited: 2026-12-15
status: in-progress
issues: []
---

# dashboard-shared — kbve.com and KBVE Desktop show the same dashboard

The kbve.com dashboard and the Dashboard tab in KBVE Desktop
(`apps/kbve/desktop`) must agree one to one: same data, same rules, same
readings on a card. Only the frame differs: Starlight pages on the site, a
Tauri view in the app.

## Decisions

| Decision | Choice | Why |
| -------- | ------ | --- |
| Data shapes | Generated from `schemas/proto` only | A hand-written type drifts silently; a generated one fails to compile |
| Rules | `@kbve/dash` (`packages/dash`): status, health, formatting, summaries | Written once, imported by both apps |
| How the desktop reaches the cluster | kbve.com's dashboard-proxy, with the user's Supabase JWT | Upstream credentials stay in the cluster; the proxy's staff check and policy apply to both apps alike |
| Local data (tmux, worktrees, agent usage) | Straight from the desktop's Rust | It exists only on that machine |
| No new React on kbve.com | Static Astro and HTML cards stay as they are | React on those cards adds hydration and repaints the site does not need |
| React the site already ships | `ReactAlerts`, `ReactRowsTelemetry`, `ClusterMap` move into `@kbve/dash/react` and the desktop imports them | Same island on the site, same cost; one component for both |
| Static cards | Their view-model (readings, labels, thresholds) moves into `@kbve/dash`; each app renders it | The site keeps HTML strings, the desktop draws React, the content is one function |
| Styles of shared components | `@kbve/ui` tokens (`--ui-*`) | They then read right under KBVE, Moon and Sky, and on the site's theme |

## What exists

- `@kbve/dash`: `fetchClusterOverview`, `fetchDeployments`, `monitor`,
  `deploymentsStatus`, `degradedNames`, formatters; a `DashGet` the caller
  supplies. kbve.com's home cards and cluster page use it; so does the desktop.
- `kbve.platform.v1.Deployments` and `ClusterOverview`, summarised server-side
  by dashboard-proxy (0.1.14 adds `/dashboard/cluster/v1/deployments`).
- Desktop: `src-tauri/src/dash.rs` (`dash_request`, `/dashboard/...` on
  kbve.com only, the session's bearer), `useDashCard`, `views/dashboard.tsx`
  (Cluster and Deployments cards, drawn in React by hand).
- `@kbve/ui`: tokens, the three themes, primitives.

- `@kbve/dash` `cards.ts`: `cardView` gives each home card's title, readings,
  labels and tones. `homeCards.ts` writes them as HTML, the desktop's Cluster
  and Deployments cards draw them in React. The Cluster card's status is
  `clusterStatus` in both, and each node's image and CPU, memory and disk bars
  come from `monitor`. WireGuard peers read "—" until the WireGuard exporter
  runs ([cluster-portal](../cluster-portal/README.md)).

## kbve.com's cards, by where their data comes from

| Card | Source | Proto | Desktop |
| ---- | ------ | ----- | ------- |
| Cluster, Deployments | dashboard-proxy summaries | `kbve.platform.v1` | Done |
| Logs, Alerts | `/dashboard/clickhouse/v1/*` | `kbve.clickhouse.v1` | Done |
| Telemetry | metrics `/api/v1/{perf,groups,…}` | `kbve.clickhouse.v1` | Done |
| Security, Releases | Weekly static JSON from `tools/dashboard-feeds`, public | `kbve.feeds.v1` | Done |
| Deps, Kanban, Report, CI health, Activity | Weekly static JSON from `tools/dashboard-feeds`, public | None | Step 4 |
| VMs | KubeVirt API through the proxy, raw | `vm_fleet.proto` has entities, no summary | Step 5 |
| GameOps | The browser probes each game's health | `gameops.proto` covers control, not health | Step 5 |
| Edge | The browser checks ~24 functions one by one | None | Step 6 |
| Forgejo | Closed | — | Never |
| Graph explorer, IDE, Vibeshine, store pages | Pages, not cards | — | Not planned |

## Steps

1. **Card view-models.** Done. Move `settled()` and `cardView()` out of
   `apps/kbve/web/src/components/dashboard/homeCards.ts` into `@kbve/dash`
   (`cards.ts`), returning readings and labels with no HTML. `homeCards.ts`
   keeps the HTML writing and calls them; its tests stay green unchanged. The
   desktop's Cluster and Deployments cards render the same view-models.
   Check: site dashboard vitest, `astro check`, desktop vitest, and the two
   apps show the same figures side by side.
2. **Alerts and Logs.** Done.
   - `<DashProvider get={…}>` in `@kbve/dash/react`; shared components read the
     client from it and never import `@/lib/supa`.
   - `alerts.ts` (`createAlertsStore`, one per provider) and `clickhouse.ts` in
     `@kbve/dash` take the client. The site's `alertsService.ts` and
     `clickhouseService.ts` only bind them to its session.
   - `Alerts` in `@kbve/dash/react`, on `@kbve/ui` tokens; the site's island
     and the desktop's Dashboard tab both draw it. `reactAlerts.css` gives the
     tokens the site's colours.
   - A feed silent for 15 minutes, or an hour without a log line, reads
     Unavailable: Watchdog and the cluster's logs never stop on their own.
   - On 2026-12-31, delete `polledAlerts.ts`, `polledAlerts.test.ts` and the one
     call in `alerts.ts`, and `drop_polled_copies` in the desktop app's
     `alert_watch/rules.rs` (#467).
   - Desktop only: a newly firing alert raises a system notification
     (`src-tauri/core/src/alert_watch/`). A repeat has the fingerprint and `starts_at`
     already seen; an alert that ended and fires again has a later `starts_at`.
3. **Telemetry.** Done.
   - `telemetry.ts` in `@kbve/dash` holds the metrics reads, the vitals rules and
     the Frontend health summary; `rowsTelemetry.ts` and `RowsTelemetry` hold the
     ROWS panels. The site's `telemetryService.ts` and island only bind them.
   - The desktop asks metrics.kbve.com itself, as the site does, through
     `metrics_read` in `src-tauri/src/dash.rs`: GET, and only the card's two
     paths. Another read is one more entry in the list in `core/src/dash.rs`.
   - The session token goes to kbve.com and metrics.kbve.com by exact host, over
     https, and a redirect is handed back, not followed.
4. **Feed protos.** A proto per feed (`kbve.platform.v1` or a `kbve.feeds.v1`
   package), written by `tools/dashboard-feeds` as proto3 JSON, parsed by both
   apps with the generated schema. No token: the feeds are public.
   - Security and Releases: done. `feeds.ts` in `@kbve/dash` reads them and
     `feedAge.ts` holds the one staleness rule: nine days, a week and two days'
     grace. A late feed's age says "overdue" even when a critical finding decides
     the card's status.
   - The desktop reads them through `feed_read` in `src-tauri/src/dash.rs`: GET,
     two paths on kbve.com, no token.
   - A state or severity is a string in the proto: an enum would be written as
     its full name, which the published files are not.
   - The Security feed counts the advisories a person accepted
     (`.cargo/audit.toml`, `pnpm-workspace.yaml`) and does not name them.
   - Dependencies, kanban, CI health and activity are open.
5. **VMs and GameOps.** Summary messages in the proto, computed in
   dashboard-proxy like Deployments, one release each. Wait for
   [proto-routes](../proto-routes/README.md) step 3 so they are declared as
   routes from the start.
6. **Edge.** The proxy checks the functions and serves one summary.
7. **Clean-up.** Once dashboard-proxy 0.1.14 is live, drop `fetchDeployments`'s
   404 fallback (`summarizeArgo`) from `@kbve/dash`.

## Chat and mail

Both already live in `@kbve/astro` and take their sign-in from the host, so
the desktop mounts the same code kbve.com and herbmail.com do. The desktop's
`kbve_request` (`src-tauri/src/dash.rs`) carries the session token to
`/dashboard/` and `/mail/` on kbve.com, and `kbveFetch` (`src/lib/kbveFetch.ts`)
wraps it in `fetch`'s signature for shared clients. The sidebar's Chat view
holds a KBVE Chat tab and the Discord tab.

**Mail.** `InboxIsland` (`packages/astro/src/mail/ui`) takes `initAuth` and
`getToken`; `createMailClient` takes `base` and `fetch`.
1. `InboxIsland` takes an optional `fetch` and passes it to
   `createMailClient`; kbve.com and herbmail pass nothing and are unchanged.
2. It reads `$auth` from `@kbve/droid` only for `auth.tone`. Take the tone as
   an optional prop instead, so the desktop need not boot droid.
3. Desktop: a Mail view mounting `InboxIsland` with `kbveFetch`, `getToken`
   from `freshAccess`, and `mail.css`/`tokens.css` mapped onto `@kbve/ui`.
4. Attachments: `kbve_request` returns text. Downloads need a bytes path
   (a second command, or a save-to-file command) before they work here.

5. New mail, short term: the desktop polls `GET /mail/me` once a minute while
   signed in and raises a notification when the unread count rises.
6. New mail, long term: over the IRC network. A `CHAT_KIND_EVENT_MAIL` kind in
   `kbve.chat.v1`; the chat service, which owns every IRC connection, gets a
   cluster-only `POST /internal/notify {account, envelope}`; mail-service's
   `stalwart_hook` calls it on delivery. The notice goes privately to the
   recipient's always-on account (ergo replays it on reconnect) and carries
   the sender's name and thread id only, never subject or body. Every chat
   client, kbve.com and the desktop alike, sees it on the socket it already
   holds; later alerts and agent reports can use the same route.

**KBVE Chat.** The room (`packages/astro/src/components/chat`) is plain DOM,
`mountChatRoom(root)`, booted through a registered `ChatHost { boot,
authBridge }`. `boot` must make `window.kbve.ws` callable: on the site that is
droid's SharedWorker ws-worker.
1. Desktop host: `window.kbve.ws` as a small adapter over one `WebSocket`
   (`connect`, `send`, `close`, `getStatus`, and the messages the room reads
   from its BroadcastChannel), `authBridge.getSession` from the desktop
   session.
2. The chat service pins `Origin` on upgrades (`is_ws_origin_allowed`,
   `services/chat/src/transport/https.rs`): `tauri://localhost` and
   `http://tauri.localhost` get 403 today. Add both to `CORS_EXTRA_ORIGINS`
   in `kube/irc/manifests/irc-gateway-deployment.yaml`, as discord.sh is.
3. Mount the room in the KBVE Chat tab in place of the open-in-browser card,
   with `chat.css` mapped onto `@kbve/ui`.

## Not in this plan

- Turning any static part of kbve.com into React.
- `ClusterMap` (three.js) on the desktop: it moves only if the desktop wants
  the 3D view, after step 3.
- How routes are declared and generated: [proto-routes](../proto-routes/README.md).
