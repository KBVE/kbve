---
audited: 2026-12-08
status: planned
issues: [317]
---

# ops-schedules — run allowlisted pipeline schedules from the dashboard and MCP

Tracked in [#317](https://gitlab.com/kbve/workspace/-/work_items/317). Delete
this plan when the issue closes.

## Why

The security page (`kbve.com/dashboard/security/`) renders
`apps/kbve/web/public/data/dashboard/security.json`, written only by the weekly
`dashboard-feeds` job (`tools/dashboard-feeds/ci.yml`, schedule 4563682, Mon
06:00 UTC). After a fix lands mid-week (RUSTSEC-2026-0600, `a62e04b358`), the
page keeps listing it until someone opens GitLab and plays the schedule. Agents
cannot do it either: auto mode refuses a bare `glab schedule run`.

Goal: one server endpoint that plays a **named, allowlisted** schedule, called by
a dashboard button and by a KBVE MCP tool. The allowlist and the token live in
that one place.

## Where things stand

- `services/dashboard-proxy` already serves staff-only and `ops:read`-keyed
  reads as protos (`src/app.rs` `clickhouse_reads()`, `src/auth.rs` `Need::View`
  / `Need::Manage` → `staff_perm::DASHBOARD_VIEW` / `DASHBOARD_MANAGE`).
- `services/mcp` forwards the caller's KBVE key and holds no rules
  (`src/server.rs`, tools `error_groups` … `telemetry_recent`).
- `apikeys.keys.scopes` allows `mail:read`, `mail:send`, `ops:read`
  (`schemas/sql/dbmate/migrations/20261126194127_apikeys_ops_read_scope.sql`).
- `schemas/proto/kbve/ci/v1` exists for CI contracts.
- `dashboard-feeds` gates on `CI_PIPELINE_SOURCE == 'schedule'`, so a trigger
  token (`source: trigger`) would not run it. GitLab's
  `POST /projects/:id/pipeline_schedules/:id/play` keeps `source: schedule`.

## Design

- **Endpoint:** `dashboard-proxy`, `POST /dashboard/ci/schedules/list` and
  `POST /dashboard/ci/schedules/run` with `{ name }`. Answers are
  `kbve.ci.v1` messages (proto → service → MCP, no hand structs).
- **Allowlist by name**, in the service's config, mapping name → schedule id:
  `dashboard-feeds` → 4563682 and `windmill-watch` → 4580467. A raw id is
  never accepted.
- **Callers:** the dashboard (staff session), the KBVE MCP, and the discord.sh
  bot, the last two with a KBVE key holding `ops:run`. Every caller goes
  through this endpoint; none holds a GitLab token.
- **Release:** a run only lands the feeds MR. Cutting kbve-web stays a
  separate step, for whichever agent cuts releases.
- **Auth:** run needs a staff session with `DASHBOARD_MANAGE`, or a KBVE key
  with a new `ops:run` scope whose owner holds `DASHBOARD_MANAGE`. List needs
  `DASHBOARD_VIEW` / `ops:read`.
- **GitLab token:** one more token in the existing pattern: minted by
  `kube/gitlab/system/seal.sh` (new `schedules` subcommand, beside
  `api-read`), sealed in `gitlab-system`, handed to dashboard-proxy's
  namespace by an ExternalSecret through a SecretStore whose Role reads only
  that secret (as `kube/gitlab/runners/manifests/job-externalsecrets.yaml`
  does for `gitlab-ci`). Not `ci-push`, not the agent role tokens. The
  pipeline runs as the schedule owner (`kbve`) whatever token plays it, so
  the service logs caller, name and resulting pipeline id itself.
- **No per-run tokens.** A pipeline minting a one-off token per run needs a
  standing token that can create tokens, which is broader than the one it
  replaces, and GitLab project tokens live at least a day anyway. One
  narrow standing token, rotated by `seal.sh`, is the smaller surface.
- **Busy guard:** refuse with 409 when the schedule's `last_pipeline` is
  `created|pending|running`; GitLab also rate-limits play.
- **Status:** list returns each allowed schedule's cron, next run, and
  `last_pipeline` {id, status, web_url}.

## Work items (one MR each)

1. **Proto.** `schemas/proto/kbve/ci/v1/schedules.proto`: `Schedule`,
   `ListSchedulesRequest/Response`, `RunScheduleRequest/Response`. Regenerate
   Rust (kbve-proto) and `packages/proto-zod`, rebuild descriptor + mirror.
   *Check:* `moon run kbve-proto:build`, proto-zod tests.
2. **Scope.** `dbmate new apikeys_ops_run_scope`: add `ops:run` to the
   `keys_scopes_check` array. Shown before it runs; applied via the
   `dbmate-up` job. *Check:* prod-parity.sh shows only the intended fact.
3. **Token.** `seal.sh schedules`: project access token, role Maintainer
   (play on protected `main` needs it), scope `api`, with an expiry date
   and rotated by rerunning `seal.sh`; sealed as `gitlab-schedules-token` in `gitlab-system`;
   SecretStore + Role + ExternalSecret into dashboard-proxy's namespace as
   env `GITLAB_SCHEDULES_TOKEN`. The owner runs `seal.sh` (it reads the
   PAT from the terminal). *Check:* `kubectl get externalsecret` Ready.
4. **Service.** `services/dashboard-proxy/src/schedules.rs`: list + run,
   allowlist, busy guard, audit log line. Tests with a fake GitLab in
   `tests.rs` covering: unknown name 404, view-only staff 403, busy 409, run
   200 returns pipeline id. *Check:* `moon run dashboard-proxy:test`, clippy.
5. **Dashboard.** "Refresh now" + last run status on
   `/dashboard/security/`, shown only with `DASHBOARD_MANAGE`; links the
   pipeline. Note on the button that the page updates after the next
   kbve-web release. *Check:* `apps/kbve/web/e2e/dashboard.spec.ts` case
   with the route mocked.
6. **MCP.** `services/mcp`: `schedules_list`, `schedules_run(name)` forwarding
   the key. *Check:* MCP test with fake dashboard; live call with a real
   `ops:run` key, then revoke it.
7. **Agent permission.** Allow rule for the MCP `schedules_run` tool in
   `.claude/settings.json`, so agents can refresh without `glab`.
8. **discord.sh.** A staff command that calls `/dashboard/ci/schedules/run`
   with the bot's `ops:run` key, e.g. to start `windmill-watch`.
   *Check:* bot test with a fake dashboard-proxy.

## Decided (2026-12-08)

- A run does not cut kbve-web; another agent cuts the release.
- `windmill-watch` is in the allowlist, so the discord.sh bot can start it.
- Token: one standing narrow token through the existing seal.sh + ESO
  pattern, not per-run tokens minted by a pipeline.

- Token role is Maintainer. Who may run is decided by `DASHBOARD_MANAGE` /
  `ops:run` at the endpoint; the role only bounds what a leaked token could
  do, so the token has an expiry, is readable only by dashboard-proxy's
  service account, and is never logged.
