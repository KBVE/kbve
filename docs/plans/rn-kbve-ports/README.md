---
audited: 2026-12-09
status: planned
---

# rn-kbve-ports — what `packages/rn` had that kbve-web must rebuild

`packages/rn` is being deleted. Six of its features have no kbve-web
equivalent yet, or only part of one. This plan covers each one: what rn did,
what serves it today, the gap, and the change. Line references are to the tree
on the audit date.

Rules every item follows:

- New API shapes start in `schemas/proto`. Regenerate both `kbve-proto` (buf)
  and `packages/proto-zod`, and rebuild `descriptor.binpb`.
- The dashboard-proxy holds no S3 or RCON credentials
  (`docs/plans/dashboard-proxy/README.md:108-110`). The plans below keep it
  that way. The one new secret is the Velocity control bearer, which is
  scoped to a single service.
- Typed reads take fixed PromQL in the proxy, as `cluster.rs` does. Nothing a
  caller sends reaches a selector unchecked.

| # | Item | Backend work | Size |
| - | ---- | ------------ | ---- |
| 1 | MC RCON console | proxy route to Velocity control, plus a command catalog | M |
| 2 | Firecracker deployments | none for parity; S for a real all-accounts view | XS / S |
| 3 | Kilobase backup view | object-store report pushed to Pushgateway, plus a typed read | M |
| 4 | Game chat | one channel per game in `/gamechat`; a channel prop on the room | S |
| 5 | Workflows canvas | validate and draft-run endpoints; a DAG editor | L |
| 6 | Per-namespace health | phase counts in the overview; a namespace list | S |

---

## 1. MC RCON console

### Current state

- **rn** had 20 commands in three tiers (read, write, destructive) and two
  scopes (Velocity, backend): `packages/rn/src/dash/mc/commands.ts:26-219`.
  They were sent to `POST /api/v1/rcon/mc/{server}/exec`
  (`rconExec.ts:37`). No service in the tree defines that route any more;
  the only references left are in `packages/rn`.
- **kbve-web** offers two actions, `broadcast` and `teleport`
  (`apps/kbve/web/src/components/dashboard/mcView.ts:132-169`), on `lobby`
  and `survival` only (`mcView.ts:130`). They are sent as
  `POST /dashboard/edge/proxy/mc` (`mcBind.ts:207`).
- **The edge function** `services/functions/deno/functions/mc/admin.ts`
  requires ADMIN or SUPERADMIN (`:234-245`). It offers these actions:
  - `execute`: any command whose verb is in `ALLOWED_VERBS` (`:188-213`):
    list, say, tell/msg/w, tellraw, title, kick, ban, pardon, banlist, give,
    clear, tp/teleport, gamemode, effect, xp, time, weather, difficulty,
    spawnpoint, seed.
  - `give`, `teleport` and `broadcast`.

  It reaches only `lobby` and `survival` (`SERVER_ENV_MAP`, `:110-113`).
  Velocity has no RCON there.
- **The Velocity control endpoint** already implements
  `schemas/proto/kbve/platform/v1/gameops.proto`. Its routes are
  `GET /v1/roster`, `POST /v1/exec`, `/v1/tell` and `/v1/say`, defined in
  `apps/mc/velocity/plugin-relay/.../ControlServer.kt:69-105`.
  - `exec` takes these targets: `proxy`, a backend name (`lobby` or `mc`,
    where `mc` is survival), or `@player`. The routing is in
    `ProxyControl.kt:20-34`.
  - Backends are reached over RCON (`BackendExec.kt:35-46`, through
    `MC_RCON_TARGETS` in `kube/agones/mc/manifests/velocity-deployment.yaml:67`).
  - `proxy` runs Velocity console commands directly (`ProxyControl.kt:54-64`).
    That covers glist, find, server, alert and send.
  - **There is no allowlist.** Any console command runs.
  - The bearer is `mc-control-token` (`kube/agones/mc/manifests/velocity-control.yaml`).
    Only the discord.sh bot can reach port 8090 (NetworkPolicy
    `mc-velocity-ingress`, same file).

### Gap

Of rn's 20 commands:

- **Runnable today through `admin.execute`, but the UI does not offer
  them:** list, say, tp, gamemode, time set, weather, kick, ban, pardon.
  `give` also works but was not in rn.
- **Refused by the edge allowlist:** save-all, op, deop, whitelist add and
  whitelist remove.
- **Unreachable from the edge, because they are Velocity commands:** glist,
  find, server, alert and send.
- **Does not exist on the Fabric survival server:** `tps`. It is Paper-only,
  so it works on the lobby only.

### Proposal

Recommended: send the console through the dashboard-proxy to Velocity
control. The edge function stays as it is, for the game's own callers.

1. **Proto** (`gameops.proto`). Add a command catalog so the browser never
   sends a raw console string:
   ```proto
   enum GameCommandTier { GAME_COMMAND_TIER_UNSPECIFIED = 0; GAME_COMMAND_TIER_READ = 1; GAME_COMMAND_TIER_WRITE = 2; GAME_COMMAND_TIER_DESTRUCTIVE = 3; }
   message GameCommandArg { string label = 1; string placeholder = 2; string pattern = 3; }
   message GameCommandDef { string name = 1; string label = 2; string description = 3; GameCommandTier tier = 4; repeated GameCommandArg args = 5; repeated string targets = 6; }
   message GameCommands { string game = 1; repeated GameCommandDef commands = 2; }
   message GameCommandRequest { string game = 1; string target = 2; string name = 3; repeated string args = 4; }
   ```
   `GameExecResult` stays the reply.
2. **dashboard-proxy** (`services/dashboard-proxy/src`):
   - Add a new `games.rs` with these routes:
     - `GET /dashboard/game/v1/{game}/commands` returns `GameCommands`.
     - `GET .../roster` forwards to `/v1/roster`.
     - `POST .../exec` takes a `GameCommandRequest`.
     - `POST .../say` and `.../tell` forward as they are.
   - The catalog is a const table in Rust: rn's 20 commands, plus `give`,
     with templates. The proxy checks every arg against its pattern
     (player names `^[A-Za-z0-9_]{3,16}$`, coordinates, enums such as
     gamemode and weather), fills in the template, and posts
     `GameExecRequest{target, command, actor: <username>}` to
     `mc-velocity-control.arc-runners:8090`.
   - Gate: roster and commands need `Need::View`. Exec, say and tell need
     `Need::Manage`. Destructive commands need DASHBOARD_MANAGE and ADMIN,
     matching the edge function's ADMIN rule.
   - Wire it in `app.rs:98-114`. Add an upstream `MC_CONTROL_URL` and the
     bearer `MC_CONTROL_TOKEN` to `main.rs`.
3. **kube**:
   - In `velocity-control.yaml`, add a RoleBinding that lets the kbve
     namespace's ESO ServiceAccount read `mc-control-token`, the same way
     discordsh does.
   - Add a `kube/kbve/manifests/dashboard-proxy-externalsecret.yaml` entry
     `dashboard-proxy-mc-control`.
   - Add a NetworkPolicy ingress rule so `app: dashboard-proxy` in `kbve`
     can reach port 8090.
   - Add an HTTPRoute match for `/dashboard/game/v1` to
     `dashboard-proxy-service` in `kbve-gateway.yaml`.
4. **kbve-web**:
   - Replace the two-action `ACTIONS` and `buildRequest` in `mcView.ts`
     with a picker rendered from `/commands`. Group commands by tier, and
     ask for confirmation before a destructive one.
   - The server list comes from `/roster`: proxy, lobby and mc. The label
     "Survival" applies to `mc`.
   - Keep the public `/api/v1/mc/players` read in `mcBind.ts:29` for the
     cards.
   - Keep the log as it is (`appendLog`).

Cheaper fallback, with no Velocity commands: add `save-all`, `op`, `deop`
and `whitelist` to `ALLOWED_VERBS`, then build kbve-web's picker over
`admin.execute`. This leaves glist, find, server, alert and send unported.

### Size

M. Proxy about 250 lines with tests, proto, kube wiring, UI about 200 lines.

### Risks

- Velocity's exec is an unrestricted console. The proxy's catalog is the
  only guard, and if the token leaks it bypasses that guard. Hold the token
  only in the proxy's ExternalSecret. Consider adding an allowlist inside
  `ProxyControl.exec` as well, which would also protect discord.sh's
  `/mc exec`.
- RCON output is plain text, and it carries color codes on Paper. Strip `§.`
  before display.
- The `survival` and `mc` names disagree between kbve-mc's player list and
  Velocity. Map them in one place, in the UI's `serverMeta`.

---

## 2. Firecracker deployments

### Current state

- **rn** read `GET /dashboard/firecracker/deployments?limit&offset&live_only`
  (`packages/rn/src/dash/adapters/deployment.tsx:139`).
- **The route still exists.** kbve-wallet serves it
  (`services/wallet/src/http.rs:69-76`), and the gateway sends it there
  (`kube/kbve/manifests/kbve-gateway.yaml:484-492`). Commit d54eb8c49a added
  it explicitly "for packages/rn's deployment stream".
- **It is not an all-accounts view.** `deployments::staff::manager`
  (`services/wallet/src/deployments.rs:157-196`) checks DASHBOARD_MANAGE,
  then resolves the caller's own account through
  `wallet.proxy_ensure_user_account()`. It then calls
  `wallet.firecracker_my_deployments(account_id, …)`
  (`schemas/sql/schema/wallet/wallet_firecracker.sql:534-556`), which filters
  `WHERE account_id = p_account_id`.
- **kbve-web** reads `GET /api/v1/wallet/me/deployments` and `/stats`
  (`apps/kbve/web/src/components/dashboard/deploymentHistoryService.ts:10`).
  That is the same function over the same account, typed as `kbve.vm.v1`
  (`schemas/proto/kbve/vm/v1/vm_deployments.proto`).
- Live VMs across every caller can already be listed from firecracker-ctl
  (`GET /dashboard/firecracker/proxy/vm`, used in `workflowsService.ts:127`),
  but that list has no billing history.

### Gap

None, for parity: kbve-web already shows everything rn showed. The staff
route is redundant, so delete it along with rn: remove the `staff` module,
`http.rs:69-76`, and the gateway matches at `kbve-gateway.yaml:484-489`.

An all-accounts view is new work, if the owner wants one.

### Proposal for an all-accounts view (optional)

1. **SQL** (dbmate): add `wallet.firecracker_all_deployments(p_limit,
   p_offset, p_live_only, p_account_id uuid DEFAULT NULL)`. It is
   SECURITY DEFINER, executable only by kbve-wallet's service role, and
   joins `wallet.account` to return `user_id` and username. Mirror it into
   `schemas/sql/schema/wallet/wallet_firecracker.sql`. Add
   `firecracker_all_deployment_stats()` alongside it.
2. **Proto** (`vm_deployments.proto`): add
   `StaffDeploymentsRequest { limit, offset, live_only, optional account_id }`.
   Add `StaffDeployment { Deployment deployment = 1; string account_id = 2;
   string username = 3; }`, plus `StaffDeploymentsResponse`.
3. **kbve-wallet**: change `GET /dashboard/firecracker/deployments` to
   answer the new shape from the new function. The gate stays
   DASHBOARD_MANAGE. Alternatively give it a new path and drop the old one.
4. **kbve-web**: add an "All accounts" tab to the deployment history panel
   for MANAGE staff.

### Size

XS to delete the route. S for the all-accounts view: one migration, about 80
lines of Rust, about 100 lines of UI.

### Risks

- The SQL change goes through the dbmate runner; see AGENTS.md.
- Usernames across accounts are personal data. Keep the view MANAGE-only,
  never reachable with an `ops:read` key.

---

## 3. Kilobase backup view

### Current state

- **rn** read `/dashboard/kilobase/s3/summary` and `/dashboard/kilobase/s3/objects`
  (`packages/rn/src/dash/adapters/kilobaseBackup.tsx:146,179`). The summary
  gave the latest base backup, the base and WAL counts, total bytes, the
  oldest object's age, and `retention_days` and `retention_ok`. Nothing
  serves these routes now. They needed S3 credentials in axum-kbve.
- **kbve-web already has most of this.** The storage dashboard's backup
  tiles (`apps/kbve/web/src/components/dashboard/backupView.ts:15-74`) read
  the following series through the Grafana datasource proxy
  (`storageBind.ts:72-75`):
  - `barman_cloud_cloudnative_pg_io_last_available_backup_timestamp`
  - `barman_cloud_cloudnative_pg_io_first_recoverability_point`
  - `barman_cloud_cloudnative_pg_io_last_failed_backup_timestamp`
  - `cnpg_pg_stat_archiver_seconds_since_last_archival`
  - `cnpg_collector_pg_wal_archive_status{value="ready"}`
  - `cnpg_pg_database_size_bytes`

  The tiles show last backup, restore window, WAL archived, last failure and
  database size.
- **Host backups** have per-target series pushed to the Pushgateway by
  `tools/backup/src/host/report.rs`: `backup_last_success_timestamp_seconds`,
  `backup_copies` and `backup_bytes` (`backupView.ts:94-102`). That path
  pushes nothing for the CNPG target `kilobase-postgres`
  (`tools/backup/targets.json`, runner `BACKUP_RUNNER_CNPG_BARMAN`).
- **Where the metrics come from:**
  - The CNPG instance and pooler metrics are scraped by
    `kube/kilobase/manifests/cnpg-podmonitor.yaml`.
  - The plugin sidecar exports only the three `barman_cloud_*` timestamps.
  - Nothing exports base-backup count, WAL file count or bucket bytes.
  - Retention is `7d` on the ObjectStore
    (`kube/kilobase/manifests/object-store.yaml:9`). The S3 lifecycle rule
    is a fallback: 14 days for WAL, 30 days for base backups
    (`kube/crossplane/providers/s3-backup-lifecycle.yaml`).

### Gap

kbve-web lacks these, compared with rn:

- base backup count
- WAL object count
- bucket bytes, split into base and WAL
- oldest object age against the retention policy
- an object listing

These series are also read through the raw Grafana proxy rather than a
typed read.

### Proposal

1. **Report the bucket, outside the proxy.** Add a `backup report-store
   <target>` subcommand to `tools/backup`. It lists the target's object-store
   prefix, `barman/backup/<server>/{base,wals}`, and pushes the following to
   the Pushgateway under `job=backup, host=cluster`:
   - `backup_copies` (base backups)
   - `backup_bytes`
   - `backup_last_success_timestamp_seconds` (newest base backup)
   - new: `backup_objects{kind="wal"|"base"}`
   - new: `backup_oldest_timestamp_seconds`
   - new: `backup_retention_seconds`, read from the target's
     `BackupRetention`

   Run it as a CronJob in `kilobase`, hourly, with `kilobase-s3-secret` and
   the same Pushgateway path that `report.rs:14-18` uses. The proxy stays
   credential-free. The storage dashboard's host table then shows
   `kilobase-postgres` as a row with no UI change.
2. **Proto** (`backup.proto`, or a new `backup_status.proto` in
   `kbve.platform.v1`):
   ```proto
   message PostgresBackupStatusRequest { string namespace = 1; }   // default kilobase; [a-z0-9-]
   message PostgresBackupStatus {
     optional int64 last_backup_at = 1;  optional int64 recoverable_from = 2;
     optional int64 last_failed_at = 3;  optional double wal_lag_seconds = 4;
     optional uint32 wal_waiting = 5;    optional uint64 database_bytes = 6;
     optional uint32 base_backups = 7;   optional uint32 wal_objects = 8;
     optional uint64 bucket_bytes = 9;   optional int64 oldest_object_at = 10;
     optional int64 retention_seconds = 11; optional int64 reported_at = 12;
     int64 generated_at = 13;
   }
   ```
3. **dashboard-proxy**: add `POST /dashboard/cluster/v1/backups` in
   `cluster.rs`, registered in `app.rs:140-145`. It runs `Prometheus::many`
   over the six queries from `backupView.ts:17-24`, plus the pushed
   `backup_*{target="kilobase-postgres"}` series. It uses the same
   `check_read` gate, so an `ops:read` key works. Add
   `assemble_backups` unit tests with the same sample fixtures as
   `assemble_overview`.
4. **kbve-web**:
   - Switch `storageBind.ts` from `promInstant(BACKUP_QUERIES)` to the
     typed read.
   - Add tiles for base backups, WAL objects, bucket size, and
     "Retention", which shows oldest object age against the policy and
     warns when the age exceeds retention + 1 day.
   - Optionally repeat the tiles as a compact row on the cluster map's
     `kilobase` namespace panel.

   Leave out the object listing. It needs live S3 access, and the counts
   answer the question it was for.

### Size

M. About 150 lines in `tools/backup` plus a CronJob manifest, about 150 lines
in the proxy, a proto message, and about 100 lines of UI.

### Risks

- A Pushgateway series goes stale silently if the CronJob stops. Show
  `reported_at`, and add a PrometheusRule on
  `time() - backup_report_timestamp_seconds{host="cluster"} > 2h`, labelled
  `release: monitoring` (see memory note).
- Listing a bucket with daily base backups and continuous WAL is a few
  thousand objects. That is fine hourly, so keep the job from running more
  often.
- The S3 key gains a second reader. It is already readable in `kilobase`,
  so no new trust is added.

---

## 4. Game chat

### Current state

- **rn** opened `wss://…/gamechat?game=cryptothrone&token=…`
  (`packages/rn/src/chat/executor.ts:27`, game from `src/config.ts:10`).
  Frames were JSON `ChatMessage`.
- **services/chat** serves `/gamechat` (`src/transport/https.rs:106`,
  `src/gateway/minechat.rs:141-178`). `GAME_PROFILES` maps `cryptothrone`,
  `arpg` and `friendslop` all to `#general` (`minechat.rs:115-120`). Plain
  chat is sent as a bare `PRIVMSG #general` (`minechat.rs:310-318`), so the
  platform tag is lost for ordinary lines.
- **kbve-web** `/chat` mounts `AstroChatRoom` on `wss://chat.kbve.com/ws`
  (`apps/kbve/web/src/pages/chat.astro:8,24`). This is raw IRC against
  ergo, with always-on accounts.
  - The room supports many channels and a join box.
  - It starts on `DEFAULT_CHANNEL = '#general'`
    (`packages/astro/src/components/chat/lib/store.ts:45`), and it has no
    prop for the starting channel (`AstroChatRoom.astro:5-10`).
  - It decodes and renders the `platform` tag for structured events
    (`store.ts:376`, `view/feed.ts:229-230`).

### Gap

kbve-web's `#general` already carries every game's chat, so the gap is not
transport. The gap is that a game has no room of its own, and its plain lines
cannot be told apart from web lines.

### Proposal

Use one channel per game, on the existing stack:

1. **services/chat**: change `GAME_PROFILES` so `cryptothrone` maps to
   `#cryptothrone`, `arpg` to `#arpg`, and `friendslop` to `#friendslop`.
   `session` already accepts `Vec<String>`, so a profile can also join
   `#general` read-only if the owner wants cross-talk. Update the
   `minechat.rs` tests that assert `#general`.
2. **ergo**: register the channels once with ChanServ, through an op
   account or a startup job, so that topic and `+ntC` persist. History
   replay already works per channel (`gateway/history.rs`).
3. **Proto**: move the game-to-channel map into data. Add
   `PLATFORM_CRYPTOTHRONE`, `PLATFORM_ARPG` and `PLATFORM_FRIENDSLOP` to
   `chat.proto` `Platform` (never renumber), plus a
   `message GameChatProfile { string game = 1; string channel = 2; Platform platform = 3; }`.
   Then both `services/chat` and kbve-web read the same list, and kbve-web
   can link each game to its room.
4. **packages/astro chat**: add `channel?: string` to `AstroChatRoom`
   Props. It seeds `$activeChannel` and auto-joins.
5. **kbve-web**:
   - Read `?channel=` or `/chat/#cryptothrone` on `/chat`.
   - Add a "Chat" link on each game's page that opens its room.
   - Optionally embed a compact room in the game pages.

### Size

S. About 20 lines in services/chat plus tests, a proto enum and message,
about 30 lines in the room component, and links.

### Risks

- It splits a small community across rooms. Mitigate by auto-joining
  `#general` alongside the game channel in the web room.
- Clients built against `#general` will drop frames for any other channel,
  because of the channel whitelist (`minechat.rs` c2i). Game clients send
  `channel` in each frame, so cryptothrone, arpg and friendslop builds must
  send the new channel. Ship the server first with both channels allowed
  per profile, then cut the clients.
- It changes services/chat and the game clients together. Bump together.

---

## 5. Workflows canvas

### Current state

- **rn** had a pan-and-zoom canvas of free nodes
  (`packages/rn/src/workflows/WorkflowsCanvas.tsx`, `store.ts:28-81`).
  - Each node is `{backend: edge|firecracker|windmill, ref}`.
  - Tapping a node invokes it once (`workflowsService.ts:19-80`): an edge
    POST, a firecracker POST, or a Windmill run that is then polled.
  - There are no edges, no data flow and no persistence. Its types come
    from a `kbve.workflow` proto that was never moved into `schemas/proto`
    (`vm_workflow.proto:11-17` notes it).
- **The engine**, `services/workflows`:
  - Definitions are MDX frontmatter in `docs/workflowdb/*.mdx`, baked into
    the image (`Dockerfile:24`) and loaded at boot (`main.rs:49-55`,
    `def.rs:398`).
  - A step is `{id, after[], when, timeout_ms, retries, action: windmill|edge|firecracker}`
    (`def.rs:12-73`). Data flows through `${input.*}` and `${steps.<id>.output…}`
    (`expr.rs`).
  - The API is overview, runs list, start, detail and cancel
    (`api.rs:87-92`). Starting a run needs DASHBOARD_MANAGE.
  - A run stores its definition as JSONB (`workflows.run.definition`,
    `schemas/sql/schema/workflows/workflows_core.sql:11`).
- **kbve-web** `AstroWorkflowsDashboard` lists definitions as cards with
  step chips (`workflowEngineView.ts:111`). It starts runs with an input
  form (`readInput`, `:173`) and shows run detail as a step list
  (`:146-170`). Separately it runs Windmill `f/web/*` scripts. There is no
  graph view and no editor.

### Gap

- No visual view of the DAG.
- No way to author or modify a definition outside a git commit.
- No way to try a draft.

rn's one-shot invoke is already covered by kbve-web's edge, Windmill and
firecracker panels.

### Proposal

Build in two phases, and keep git as the source of truth for saved
workflows.

**Phase A, a read-only DAG view (S)**

- **kbve-web**: render `EngineDef.steps` as a layered DAG. The layer is the
  longest path over `after`. Each node shows its kind icon, target
  (`stepTarget`), `when`, and retries.
- During a run, colour nodes from `StepRun.status`, polling the existing
  detail endpoint. Clicking a node shows its output and error.
- Lay it out with a small in-house layered layout, no new dependency.
  `cluster/clusterLayout.ts` is the precedent. Render as SVG.

**Phase B, the editor (L)**

1. **Proto first**: create `schemas/proto/kbve/workflows/v1/workflows.proto`,
   mirroring `def.rs`:
   - `WorkflowDefinition`, `WorkflowStep`, `WindmillAction`, `EdgeAction`,
     `FirecrackerAction`, `WorkflowInputField`, `WorkflowTrigger`
   - `WorkflowRun`, `WorkflowStepRun`
   - `ValidateRequest` / `ValidateResponse { repeated string errors }`
   - `DraftRunRequest { WorkflowDefinition definition; google.protobuf.Struct input }`

   Use a `*_kind` enum plus one field per kind rather than a oneof, as
   `backup.proto` does. Switch `services/workflows` and
   `workflowEngineView.ts` to the generated types. Retire the rn-only
   `kbve.workflow` canvas types.
2. **services/workflows**:
   - `POST /api/workflows/validate` runs the same checks as `def::parse`:
     slugs, step ids, `after` references, cycles, expressions, limits.
     Factor the checks out of the frontmatter path.
   - `POST /api/workflows/drafts/run` needs DASHBOARD_MANAGE. It validates,
     then starts a run whose slug is `draft-<ulid>` and whose `trigger` is
     manual, storing the draft in `run.definition`. No new table is needed.
     Prune drafts with the existing `service_runs_prune`.
   - Keep firecracker and edge steps inside the same runtimes allowlist
     (`Runtimes::from_env`) that saved workflows use.
3. **kbve-web editor**, on the Phase A view:
   - Add a node palette with Windmill, edge and firecracker.
   - Drag from one node's handle to another to set `after`.
   - A side panel edits the action fields, `when`, timeout, retries and the
     input schema.
   - Validate live against `/validate`, and run with "Run draft".
   - "Export" emits the MDX frontmatter for `docs/workflowdb/<slug>.mdx`.
     Saving is a commit or MR, and the engine picks the file up on its next
     release.
   - If the owner later wants saving in the browser, add a
     `workflows.definition` table through dbmate, owned by the engine.
     That is a separate decision, and it changes `load_dir` to merge
     database rows over files.

### Size

Phase A is S, about 300 lines of UI. Phase B is L: proto, about 300 lines in
the engine, and about 800 lines for the editor.

### Risks

- A draft run executes arbitrary firecracker code and Windmill paths as the
  engine. Keep it DASHBOARD_MANAGE only. Keep the Windmill path rule the
  proxy applies (`policy.rs:162-178`, `f/web/` and not `f/web/staff/`), or
  narrow it further for drafts.
- An editor whose saves live outside git would diverge from
  `docs/workflowdb`. Export-to-MDX avoids that.
- The editor is pointer-heavy. Desktop comes first; on mobile, fall back to
  Phase A's view.

---

## 6. Per-namespace cluster health

### Current state

- **rn** (`packages/rn/src/dash/clusterHealth.ts:234-252`,
  `NamespacePanel.tsx`, `ClusterChartsPanel.tsx`):
  - Per namespace: pods (all `kube_pod_info`), running, **pending**,
    **failed**, and restarts in the last hour.
  - The namespace list is sorted unhealthy-first: failed, then pending, then
    5 or more restarts (`NamespacePanel.tsx:7-19,90-98`).
  - Magnitude bars sized by pods (`ClusterChartsPanel.tsx:59-84`).
  - A cluster pod-composition stacked bar of running, pending and failed
    (`:86-150`).
  - Cluster trend series for CPU, memory, network and pods running
    (`clusterHealth.ts:170-174`).
  - Counts of deployments and containers.
- **The kbve-web portal map**, from commits 1cc8459fc7 and 72d0989a37:
  - `ClusterNamespaceUsage` (`schemas/proto/kbve/platform/v1/cluster.proto:56-66`)
    carries memory, CPU, `pods`, `ready_pods`, restarts in 1h, and memory
    request and limit.
  - `pods` counts **Running only** (`services/dashboard-proxy/src/cluster.rs:286`,
    `RUNNING`). `ready_pods` counts every pod with Ready=true (`:287`).
  - Health is ok, warn, bad or idle
    (`apps/kbve/web/src/components/dashboard/cluster/clusterService.ts:64-73`).
    Namespace rims use it. The cluster panel lists the 10 namespaces with
    the most memory (`ClusterMap.tsx:596-643`), with a ready/pods cell and
    restarts.
  - The workload view has per-pod phase and an hour of memory and CPU
    series (`cluster.rs` `namespace_queries`, `ClusterMap.tsx:851-862`).

### Gap

- **Pending and Failed pods are invisible at namespace level.**
  - A namespace whose only pods are Pending has `pods=0`, so the map draws
    it `idle` and gives no alarm.
  - Failed pods are not counted at all.
  - CrashLooping pods are counted, because they are Running and not ready.
- No pod-composition bar for the cluster: running, pending and failed.
- No full namespace list sorted unhealthy-first. The panel shows the top 10
  by memory, so a small namespace that is failing can be left out.
- No cluster-level trend series. Per-workload series exist.
- Deployment and container counts. These were low value; drop them.

### Proposal

1. **Proto** (`cluster.proto`): add to `ClusterNamespaceUsage`:
   `uint32 pending_pods = 9; uint32 failed_pods = 10;`. Add to
   `ClusterOverview`: `repeated ClusterPoint cpu_series = 5;
   repeated ClusterPoint memory_series = 6;` and
   `optional uint32 window_minutes`, or put these behind a request flag so
   the 15 s poll stays cheap.
2. **dashboard-proxy** (`cluster.rs` `overview`): add
   `sum by (namespace) (kube_pod_status_phase{phase="Pending"} == 1)` and
   the same query for `Failed`. Extend `r[15..22]` to `r[15..24]` in
   `assemble_overview`, and update its tests. Fetch the series with
   `Prometheus::range` over 60 minutes at a 60 s step, either on a separate
   `POST /dashboard/cluster/v1/trend` so the 15 s overview poll stays
   instant-only, or every fourth poll.
3. **kbve-web**:
   - In `health()`, count `failed_pods > 0` as `bad`, and
     `pending_pods > 0` as `warn` even when `pods === 0`. Show a namespace
     with only pending pods as warn, not idle.
   - In `ClusterPanel`, add a stacked composition bar from totals: running
     and ready, running and not ready, pending, failed.
   - Add an "All namespaces" table under "Heaviest namespaces": the
     existing `UsageTable`, sorted unhealthy-first as rn did, with pending
     and failed pills and an optional filter.
   - Draw two sparklines of cluster CPU and memory with the existing
     `Spark`.

### Size

S. Two queries and two proto fields, about 30 lines in the proxy plus tests,
and about 120 lines of UI. The trend endpoint adds about 60 lines.

### Risks

- `kube_pod_status_phase` keeps Failed pods until they are garbage
  collected, so old Job pods would keep a namespace `bad`. Count Failed only
  for pods without a `Job` or `CronJob` owner, by joining on
  `kube_pod_owner{owner_kind!="Job"}`. Alternatively, show failed Job pods
  separately.
- Adding proto fields is additive. proto-zod readers refuse unknown fields
  in some packages, so deploy the proxy and kbve-web from the same commit,
  as the cluster reads already do.
