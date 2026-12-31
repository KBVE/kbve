---
audited: 2026-12-14
status: in-progress
issues: [323, 346, 349]
---

# cluster-portal — `/dashboard/portal/` is the one place to see the cluster

Phase 1 ([#323](https://gitlab.com/kbve/workspace/-/work_items/323)) shipped the
live map. Phase 2 ([#346](https://gitlab.com/kbve/workspace/-/work_items/346))
fixes what it got wrong. Phases 3–5 make it the unified view of Argo, Grafana
and ClickHouse, and then something that feels alive to watch. Delete this plan
when the last phase lands or is dropped.

## Where it stands (2026-12-14)

Shipped in 72d0989a3 (dashboard-proxy, `kbve.platform.v1` cluster reads) and
1cc8459fc (`apps/kbve/web/src/components/dashboard/cluster/`):

- Node at the centre, namespaces on one ring sized by memory, peers outside,
  drill node → namespace → workload, side panel with stats and a usage table,
  15 s polling.
- The panel links to Logs, Metrics and Argo, but only to their front pages, not
  scoped to the selection.

Not done from the phase 1 list: WireGuard exporter DaemonSet (peers draw with no
handshake data), Cube history rollup, command palette. #323's close-out added
the MCP tools `cluster_overview`, `cluster_namespace` and `cluster_workload`,
and a table in place of the map under reduced motion or below 720 px, with a
Map/Table switch either way.

### What the travelling dot is

Each link from the centre to a namespace, workload or peer carries one dot
that slides along it (`Link` in `ClusterScene.tsx`). Its speed is load:
`period()` in `ClusterMap.tsx` maps CPU cores (namespaces, workloads) or
WireGuard rx+tx (peers) to 0.5–6 s per trip; an idle link has none. Nothing on
the page says so, which is why it reads as noise. Phase 4 gives it meaning a
viewer can learn (direction, a legend, colour by what flows).

### What phase 2 found

- **"supabase" was a workload, not a namespace.** No `supabase` namespace has
  existed in Prometheus for 30 days; the stack runs in `kilobase`, whose
  Postgres is a CNPG `Cluster`. The namespace read named that owner kind, the
  workload read refused every kind outside a fixed six with a 400, and the
  client's poll swallowed the error, so the panel read "Reading…" for ever.
  Agones `GameServer`, Longhorn `ShareManager` / `InstanceManager`, bare
  `ReplicaSet`s and `Node`-owned static pods failed the same way.
- **Dead space** came from `Fit` zooming a circle to the stage's shorter side.
  The namespace ring is now an ellipse whose whole extent has the stage's
  aspect, and `Fit` fits width and height separately.

## Phase 2 — correct ([#346](https://gitlab.com/kbve/workspace/-/work_items/346))

1. Done: any owner kind opens (series by the workload's current pods when its
   operator names them); static pods are their own workloads; a failed read
   says so in the panel. `cluster_workload_opens_an_operator_owned_workload`
   covers the supabase failure.
2. Done: the scene fills the stage at 1440 and 1920 px (`clusterLayout.test.ts`).
3. Done in part: empty and error states. Left: label overlap (phase 4), the
   proto comment on `ClusterWorkloadRequest.kind` still lists six kinds.

## Phase 3 — unified: Argo, Grafana and ClickHouse on the map ([#349](https://gitlab.com/kbve/workspace/-/work_items/349))

Built as planned, with one change of source: the firing alerts come from
Prometheus' own `ALERTS{alertstate="firing"}` series, not the Alertmanager API.
They are the same alerts (Alertmanager receives them from that Prometheus),
dashboard-proxy already reaches Prometheus, and Alertmanager stays closed to
every pod but Prometheus and Grafana, since any caller could silence it.
Grafana-managed alerts are not in `ALERTS`.
A namespace that only an app or an alert names (no running pods) is added to
the overview empty, so a Missing app still shows on the ring.

The portal reads the cluster's three other sources and draws them on the same
marks, so a glance answers "is it healthy, is it in sync, is it erroring".

| Overlay              | Source (already in the web app)                               | On the map                                                  |
| -------------------- | ------------------------------------------------------------- | ----------------------------------------------------------- |
| Argo sync + health   | `argoService` applications (`sync.status`, `health.status`, `namespace`) | Namespace rim gains a sync tick; OutOfSync / Degraded marks a badge; stalled (`detectAppStall`) pulses |
| Argo app ↔ namespace | `ArgoApplication.spec.destination.namespace`                  | Panel lists the apps deploying into the namespace, with revision and age |
| Firing alerts        | `alertsService` firing alerts (labels carry `namespace`)      | A flare on the namespace / workload the alert names; count in the panel |
| Errors               | ClickHouse reads (`kbve.clickhouse.v1`)                       | Error rate as a red share of the rim; link to logs filtered to it |
| Metrics              | Grafana proxy `promInstant` / ranges                          | Panel sparklines (memory, CPU, restarts) for the selection  |

- Links become scoped: Argo opens the app, Grafana opens a dashboard with
  `var-namespace` set and the time range, Logs opens ClickHouse filtered.
- A top strip carries the cluster totals the Argo page already computes
  (`fetchClusterHealth`): nodes, CPU, memory, disk, pods running / pending /
  failed, restarts in 1 h. One place, no tab hopping.
- Actions stay where they are gated today: Sync / hard refresh / rollback from
  the panel only under `DASHBOARD_MANAGE`, calling the existing `argoService`
  functions. Read-only staff see the state, never the buttons.
- Prefer one proxy read (`/dashboard/cluster/v1/overview` grows `apps` and
  `alerts` per namespace) over three browser fetches, so the MCP gets the same
  joined answer. The proto changes first (`kbve.platform.v1`), then the proxy.

## Phase 4 — visual

- **Legend and meaning.** A small key: disc area = memory, rim = health, arc =
  share of capacity, dot = CPU flow. Hover on a link names its rate.
- **Flow that means something.** Dots move outward for egress and inward for
  ingress where the data exists (peers, ingress traffic); count of dots tracks
  rate, not one dot at a fixed size.
- **Depth without 3D noise.** Soft glow on busy namespaces, a faint grid,
  labels that never overlap (reuse `labelLayout` from the graph explorer).
- **Transitions.** Drill-in animates the namespace opening into its workloads
  instead of swapping marks; a workload that appears or disappears between
  polls fades in or out where it sits.
- **Time scrubber.** Last hour from the Grafana range reads; drag to replay how
  memory and health moved. Needs Phase 3's range reads.

## Phase 5 — the cluster as a place (exploratory)

The aim is that watching the cluster feels like looking after a living place,
without hiding a single real number. Everything below is a skin on the same
reads; the plain map stays one toggle away.

- **A world, not a diagram.** The node is a station or a town square,
  namespaces are districts sized by memory, workloads are buildings, pods are
  the people in them. Restarting pods stumble; a crashloop is a fire; a
  pending pod waits at the gate.
- **Events as moments.** An Argo sync is a delivery arriving at a district; a
  deploy raises scaffolding until the rollout is healthy; a firing alert is a
  flare over the district it names (the same flare whatever the skin).
- **Incidents become quests.** A firing alert or a degraded app opens a card:
  what is wrong, the logs and the Grafana panel for it, the runbook link, and,
  for `DASHBOARD_MANAGE`, the action that fixes it (sync, rollback, restart).
  Resolving it closes the quest. GitLab issues labelled for a namespace can sit
  on the same board.
- **Streaks, not points.** Days without an unplanned restart per namespace,
  time-to-resolve on alerts, sync drift cleared. Recorded, shown, never gamed
  into a leaderboard of people.
- **Sound, off by default.** A low hum that tracks load; a chime on a healthy
  rollout.

Open question before any of phase 5 is built: does the skin borrow the visual
language of an existing game (rareicon's towns, rentearth's stations) so the
art is already made, or stay abstract and cheap? Decide with a one-screen
mock, not code.

## Work items

Phase 2: tracked in #346.

Phase 3:
1. Proto: per-namespace `apps` (Argo name, sync, health, revision) and
   `alerts` (firing count, top alert) on the overview; per-workload series.
2. dashboard-proxy: join Argo applications and Alertmanager into the overview
   read; tests in `tests.rs` style.
3. Portal: overlays on the marks, cluster totals strip, scoped links, manage
   actions behind `DASHBOARD_MANAGE`.

Phase 4:
4. Legend, flow direction, label layout, drill transitions.
5. Time scrubber on range reads.

Phase 5:
6. One-screen mock of the skin; decide art source.
7. Incident cards (quests) from alerts and degraded apps.
8. Skin over the same marks, toggleable.

Carried from phase 1: WireGuard exporter DaemonSet + ServiceMonitor
(`release: monitoring`), Cube namespace × day rollup, command palette.
