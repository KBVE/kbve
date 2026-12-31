---
audited: 2026-11-26
status: not-started
issues: [140]
---

# kbve agent service — agents run from the cluster, not the laptop

Tracked in [#140](https://gitlab.com/kbve/workspace/-/work_items/140).

Decision document. No code changes yet. Paths are repo-relative; line numbers
are at `2461f6d2`. "Inferred" marks a claim not read from this repo.

The goal: KBVE can take a task (a prompt, a check that proves it) over an
authenticated API and run it on an engine KBVE chooses (Anthropic, OpenRouter,
a local model later). Spend is capped on the server, every run lands in a
ledger, and the work comes back as a draft MR. `tools/agentic` stays the only
copy of the worktree/check/MR logic.

## Where things stand

### The harness today (laptop only)

- `tools/agentic/harness.py` is the vendor-neutral half. `Engine`
  (`harness.py:51-87`) is the plug point: `env`, `command`, `parse`, `settle`.
  The harness owns the rest: worktree per task (`run`, `:375-435`, `git worktree
  add` at `:426`), the check (`run_check`, `:258-278`), the commit (`:313-326`),
  push and draft MR through `glab` (`mr`, `:829-887`), and cleanup (`sweep`,
  `:711-795`).
- Engines: `tools/claude/claude.py` (Anthropic key, `--bare` so it never touches
  the subscription, `:187-215`), `tools/openrouter/openrouter.py` (subclasses
  `Claude`, points the same CLI at `https://openrouter.ai/api` through
  `ANTHROPIC_BASE_URL`, `:22`, `:163`), `tools/codex/codex.py` (ChatGPT login,
  `:76-82`) and `tools/agy/agy.py` (Antigravity CLI login, `:15-19`). Only the
  first two authenticate with a key; codex and agy ride a person's login and
  cannot move to a pod as they are.
- Keys come from the environment or the repo's `.env` (`claude.py:31-41`,
  `openrouter.py:31-41`). `.env` is gitignored (`.gitignore:112`).
- Spend caps are client-side. Per turn: `--max-budget-usd` handed to the CLI
  (`claude.py:207-208`, default `CLAUDE_TURN_USD=2`, `:20`). Total: `spent() +
  budget > TOTAL_USD` before the turn (`claude.py:154-158`, default 180 USD;
  OpenRouter 5 USD and only for `--paid`, `openrouter.py:24`, `:145-151`). The
  ledger is an append-only ndjson in the git common dir
  (`claude.py:44-45`, written in `settle`, `:241-248`). The check and the append
  are not atomic, so two runs started together can both pass the guard.
- Concurrency is `AGENTIC_MAX_RUNNING=3` counted across state files
  (`harness.py:12`, `:185-192`); disk is guarded by `AGENTIC_MIN_FREE_GB=25`
  (`:14`, `:420-424`).
- Isolation is the CLI's own sandbox (`claude.py:182-186`) plus an allow/deny
  list of command prefixes (`tools/agentic/commands.json`). `cat` is allowed.
- The agent's env is the worktree env plus the key (`claude.py:162-170`). The
  check gets `worktree_env`, a copy of `os.environ` (`harness.py:240-255`,
  `:262-270`): on the laptop that lacks the key only because `api_key()` reads
  `.env` rather than exporting it. In a pod with the key in env, the check —
  which runs tests the agent wrote — would see it.
- State (`<slug>.json`, ndjson log) lives in `<git common dir>/agentic`
  (`harness.py:134-152`). A follow-up turn resumes the CLI conversation by id
  (`harness.py:469`, `claude.py:210-211`); the transcript lives in the CLI's
  home dir (inferred), so it does not survive a pod.
- The harness is tested in CI on `python:3.14.7-slim`
  (`tools/agentic/ci.yml`, `python3 -m unittest discover -s tools/agentic -p
  'test_*.py'`).

### ML/LLM in services/ and kube/

- **Nothing serves or proxies a model.** `rg -il` for
  ollama/openai/anthropic/openrouter/vllm/llm/`nvidia.com/gpu` over
  `services kube crates` finds only false positives (sealed-secret base64,
  "fulfillment") plus two old clients: `crates/jedi/src/entity/ai/groq.rs` and
  `featherless.rs`, used only by `crates/kbve/src/entity/client/ai.rs:26,76`,
  which nothing mounts (`git grep groq_handler` finds only its definition).
- **No GPU workloads.** No `nvidia`/`gpu` in `kube/` except Chrome's
  `--disable-gpu` (`kube/kasm/manifests/deployment.yaml:211`). The cluster is one
  64-core node (`kube/gitlab/runners/manifests/values.yaml:189-190`; inferred
  single node from "RWO is enough on a single node", `:96-97`). A local model is
  CPU-only until hardware changes.
- **Firecracker** (`services/firecracker`) runs short jobs in microVMs with
  create/status/result endpoints (`main.rs:3780-3785`) and a wallet hold/settle
  pattern (`billing_wallet.rs:56,92`). Its pod is capped at 2 CPU / 2Gi
  (`kube/firecracker/manifests/firecracker-deployment.yaml:76-77`) on alpine
  rootfs images (`services/firecracker/rootfs/`). Too small for a workspace
  cargo build; the hold/settle shape is worth copying.

### How a pod gets secrets and builds Rust here

- `ClusterSecretStore kubernetes-secret-store` reads through ESO's own service
  account (`kube/external-secrets/manifests/secret-store.yaml:1-19`). It names no
  `remoteNamespace`, so it reads `default` (ESO's default; the
  metrics-triage comment says the same, `kube/metrics/manifests/metrics-triage-gitlab-externalsecret.yaml:2-4`).
- The template to copy is metrics-triage: a GitLab **project access token**,
  Reporter, `api` scope, stored as `metrics-triage-gitlab-token` in `default`
  and minted by hand from a PAT (`metrics-triage-gitlab-externalsecret.yaml:1-26`),
  consumed as `GITLAB_TOKEN` by a hardened CronJob: non-root, no SA token,
  read-only rootfs, drop ALL, `activeDeadlineSeconds`, `backoffLimit: 0`
  (`metrics-triage-cronjob.yaml:23-91`). The triage Rust client is
  `services/metrics/src/triage.rs:399-420`.
- For tokens nobody should ever see, ESO's `Password` generator with
  `refreshPolicy: CreatedOnce` (`kube/metrics/manifests/service-token.yaml:12-52`).
- Staff auth for an HTTP service: `StaffAuth::require_staff`
  (`services/metrics/src/auth.rs:100-111`): Supabase JWT, `service_role`
  passes, otherwise the `is_staff` RPC.
- CI's Rust jobs: `base-builder:0.2.3` (`rust:1.99-slim` + sccache, Node, pnpm;
  `docker/base/README.md:8`), cargo home and sccache on the RWO PVC
  `gitlab-rust-cache` in `gitlab-ci` (`kube/gitlab/runners/manifests/rust-cache-pvc.yaml`,
  `.gitlab/ci/templates.yml:397-405`), checkout and `target/` in a tmpfs
  `emptyDir` so builds stay off etcd's disk (`values.yaml:103-112`), 12 CPU /
  64Gi per job (`templates.yml:409-410`).
- **Every CI job pod carries `GITLAB_PUSH_TOKEN`** (`values.yaml:145-176`); the
  comment says a second runner is the move "if this ever holds a credential
  worth more than a commit". An agent run is that case.
- Workspace already has `kube = 4` and `k8s-openapi 0.28` (`Cargo.toml:185-186`),
  used by rows (`services/rows/Cargo.toml:52-53`). New Rust services are listed
  by hand in `Cargo.toml:15-31`.
- No `CiliumNetworkPolicy` with `toFQDNs` exists (`git grep toFQDNs -- kube`
  is empty); Cilium is installed (`kube/cilium`). Plain `NetworkPolicy`
  default-deny is the house pattern (`kube/firecracker/manifests/firecracker-networkpolicy.yaml`).

## Options

### A. Where the agent runs

| | Cost | Risk | Breaks |
| --- | --- | --- | --- |
| **A1. Job per task** (control Deployment creates a `batch/v1` Job) | Cold clone + cold `target/` per task; needs its own cache PVC (a PVC cannot cross namespaces, so `gitlab-rust-cache` is not reusable) | Low: one task, one pod, one deadline, nothing shared but the sccache/registry PVC | Nothing; `continue` loses the CLI transcript (see below) |
| A2. Long-running worker pod running `harness.py` as on the laptop | Least new code; warm worktrees | Every task's worktree, state and key in one pod; an agent can read another's tree; disk fills like the laptop | — |
| A3. GitLab CI pipeline per task (trigger API) | Reuses runner, PVC, base-builder | Runner injects `GITLAB_PUSH_TOKEN` into every job (`values.yaml:150-176`); job logs and variables live on gitlab.com; needs a second runner to fix | CI concurrency (`concurrent: 6`) shared with real pipelines |
| A4. Firecracker microVM | Strongest isolation | 2Gi pod cap; would need a large rootfs with the toolchain | — |

**Recommend A1.** Isolation is per pod for free, Kubernetes enforces the
deadline and resources, and the pod dies with whatever the agent left in it.
The cold build is paid by the sccache PVC (`harness.py:252-254` already uses it
for the check; the agent itself runs without it, `:281-289`).

`continue` in a pod: the harness already rebuilds the worktree from the pushed
branch (`harness.py:448-454`), but the CLI's `--resume` transcript is gone.
A continue Job starts a fresh conversation whose prompt carries the prior
summary and the failing check tail (`--with-check`, `:462-467`). Persisting the
CLI home on a PVC is possible later; not worth it first.

### B. Where the checkout lives

- **B1 (recommend):** the Job clones `--filter=blob:none` into a tmpfs
  `emptyDir`, as CI does (`values.yaml:103-112`), and the harness makes its
  worktree inside that clone. `CARGO_HOME` and `SCCACHE_DIR` on a new
  `agent-rust-cache` PVC (longhorn-sdb, as `rust-cache-pvc.yaml:2-4` argues).
  Memory limit must cover tmpfs `target/` (CI uses 64Gi).
- B2: a long-lived mirror on a PVC that Jobs `git worktree add` from. Saves the
  clone (seconds with a blobless clone, inferred) at the cost of a shared
  writable repo across tasks. Not worth it.

### C. Keys and spend

- C1: key in the Job's env, server reserves the turn budget, CLI enforces
  `--max-budget-usd`. Simple. But the agent can `cat /proc/self/environ`
  (`cat` is allowed, `commands.json`) and the check runs agent-written code with
  the pod env (`harness.py:258-270`). The key leaves with any exfiltration.
- **C2 (recommend): the service is the engine endpoint.** The Job gets
  `ANTHROPIC_BASE_URL=http://agent.agent.svc/v1/engine` and
  `ANTHROPIC_API_KEY=<per-task token>`; the service forwards to the upstream
  for that task (Anthropic, or OpenRouter exactly as `openrouter.py:163-176`
  does, or a local Anthropic-compatible server later) with the real key, reads
  `usage` from each response, and refuses once the task's hold is spent. The
  real key never enters a pod; a leaked task token is worth one task's budget
  and dies with the task. This *is* the vendor-agnostic layer: an engine
  becomes an upstream URL + key + price table on the server, not a client
  change. Cost: an SSE-streaming proxy and a per-model price table (L).
- Ledger and task queue: one embeddb (Turso, SQLite format) file on a small
  PVC behind a single-replica Deployment (`strategy: Recreate`) for v1: reserve-then-settle in one transaction, so the
  laptop race (`claude.py:154` vs `:244`) cannot happen. Postgres in kilobase
  (dbmate migration, `schemas/sql/README.md`) is the move if a second replica or
  dashboard ever needs it. The wallet service's hold/settle is for user
  credits; owner USD caps do not belong there.
- Caps: per API key (total, per day), per task (hold), per engine (OpenRouter
  paid stays opt-in, as `openrouter.py:145-146`). The CLI's
  `--max-budget-usd` stays as a second fence.

### D. How results become MRs

- **D1 (recommend): the agent never holds the push token.** One pod, two steps:
  the agent runs as an **initContainer** that mounts no token; the main
  container `publish` mounts the GitLab token and runs `harness mr` from the
  **image's** copy of the harness, never the clone's (the agent can edit files
  in the clone). Publish runs only if the state says `ok` and the request asked
  for an MR. Token: a project access token `kbve-agent`, role Developer, scopes
  `write_repository` + `api` (`api` because `glab mr create`, `harness.py:849-873`),
  stored as `kbve-agent-gitlab-token` in `default` and synced by an
  ExternalSecret exactly like metrics-triage. Branches are `<engine>/<slug>`
  (`harness.py:379`); the MR is a draft (`:854`).
- D2: return a `git bundle` to the service, which pushes. Keeps the token in
  one pod only, but the service then needs git and a scratch disk. Later, if
  wanted.

### E. What stays on the laptop

- The harness and all four engines, unchanged in behaviour, for local runs.
  codex and agy stay laptop-only (personal logins).
- `.env` keys for local runs; the cluster's keys are separate keys with their
  own caps (open question).
- Review, merge and land. The service opens draft MRs only.
- A thin client: `harness.py submit|status|log` subcommands that talk to the
  service instead of a second CLI, so `moon run claude:submit -- …` sits next to
  `claude:run`.

### F. Name and shape

`services/agent` (moon id `agent`; no clash with `tools/agentic`), Rust/axum
like `services/metrics`, namespace `agent`, one Deployment (API + engine proxy
+ Job controller) and a Job template. The Job image is built from
`base-builder` plus the `claude` CLI, `uv`, `glab` and the harness copied in.

API (all JSON, staff JWT or a service-issued API key):

| Method | Path | Does |
| --- | --- | --- |
| POST | `/v1/tasks` | `{slug, prompt, check, engine, model, budget_usd, base, allow[], open_mr}` → 202 `{id}`; reserves the hold, creates the Job |
| GET | `/v1/tasks/{id}` | server fields + the harness state JSON (`harness.py:334-366`) |
| GET | `/v1/tasks/{id}/log` | ndjson tail |
| POST | `/v1/tasks/{id}/continue` | new Job on the pushed branch |
| DELETE | `/v1/tasks/{id}` | kill the Job, release the hold |
| GET | `/v1/spend` | ledger report, same shape as `claude.py:85-103` |
| POST | `/v1/engine/messages` | engine proxy; task token only; cluster-internal, never on the HTTPRoute |

`allow[]` is intersected with a server-side list: a client must not be able to
add `curl` (denied in `commands.json`) to a run it pays for.

## Work list

Each item is one MR. Checks are commands the caller can run.

1. **Harness: seams for a remote runner** (S). `tools/agentic/harness.py`,
   `tools/claude/claude.py`, `test_harness.py`. `AGENTIC_STATE_DIR` overrides
   `logs()` (`harness.py:134-137`) so a Job can seed and collect state;
   `AGENTIC_SPEND=server` skips the local total-cap check
   (`claude.py:154-158`) but keeps `--budget`; `run_check` drops
   `ANTHROPIC_*`/`OPENROUTER_*` from its env (`harness.py:262-270`) so a check
   never sees an engine credential, laptop or pod. Check:
   `python3 -m unittest discover -s tools/agentic -p 'test_*.py'`.
2. **Service skeleton** (M). `services/agent/{Cargo.toml,src/,moon.yml,version.toml,ci.yml,Dockerfile}`,
   member line in `Cargo.toml:15-31`. axum, `/health`, `StaffAuth` copied from
   `services/metrics/src/auth.rs` (or lifted into `kbve::gate` if a third user
   appears), SQLite ledger with `reserve`/`settle`/`release` and tests that two
   concurrent reserves past the cap cannot both win. Check:
   `cargo test -p agent`, `cargo clippy -p agent --all-targets -- -D warnings`.
3. **Task API + Job controller** (M). `services/agent/src/{tasks,jobs}.rs`.
   Builds the Job spec (initContainer `agent`, container `publish`, tmpfs
   checkout, cache PVC, `activeDeadlineSeconds` = timeout + margin,
   `backoffLimit: 0`, `ttlSecondsAfterFinished`), watches it with `kube`
   (`Cargo.toml:185-186`), reads the state JSON the harness prints
   (`harness.py:367`) from the pod log, settles the hold. Unit-test the spec
   builder: no token volume on the initContainer, deadline set, non-root.
   Check: `cargo test -p agent`.
4. **Engine proxy** (L). `services/agent/src/engine.rs`. Forward
   `/v1/messages` (streaming), map task token → upstream + key, meter `usage`
   per response against the hold, refuse at zero. Upstreams: Anthropic,
   OpenRouter (pin every model slot, as `openrouter.py:168-175`). Price table
   in config. Test with a mock upstream emitting SSE. Check: `cargo test -p agent`.
   **Human decision:** C1 instead for a first cut?
5. **Job image** (M). `services/agent/runner.Dockerfile` `FROM base-builder`
   + claude CLI (pinned), uv, glab, harness copied to `/opt/agentic`; CI job in
   `services/agent/ci.yml` via buildctl. Check: the image job passes in an MR
   pipeline; locally `cargo build -p agent` for the service image.
6. **Manifests** (M). `kube/agent/{application.yaml,manifests/}`: namespace
   (PSS restricted for the service; baseline may be needed for the Job, see
   open questions), Deployment, Service, SA + Role (`jobs` create/get/list/
   watch/delete, `pods`/`pods/log` get/list in `agent` only), PVCs
   (`agent-rust-cache` 60Gi longhorn-sdb, `agent-ledger` 1Gi), ExternalSecrets
   for `anthropic-api-key`, `openrouter-api-key`, `kbve-agent-gitlab-token`
   from `kubernetes-secret-store`, NetworkPolicy: Job pods egress only to DNS,
   the service, and 443 (FQDN pinning needs item 8). Check:
   `kubectl kustomize kube/agent/manifests`.
   **Human decision:** mint the project access token and the cluster-only API
   keys and place them in `default`.
7. **Client subcommands** (S). `harness.py submit|status|log|spend-remote`
   reading `KBVE_AGENT_URL` and a token; moon tasks in `tools/claude/moon.yml`.
   Check: the unittest command from item 1.
8. **Egress pinning** (M, optional). `CiliumNetworkPolicy` with `toFQDNs` for
   gitlab.com, crates.io/index.crates.io/static.crates.io, registry.npmjs.org.
   First of its kind here; needs Cilium's DNS proxy on. Check:
   `kubectl kustomize kube/agent/manifests`, then a Job that `curl`s a
   non-listed host and fails (needs a human with cluster access).
9. **Exposure** (S, **human decision**). HTTPRoute on `kbve-gateway` for
   `agent.kbve.com` with only `/v1/tasks*` and `/v1/spend` (Exact/Prefix
   allowlist, as rows does), or no route and reach it over headscale. Check:
   `kubectl kustomize kube/agent/manifests`.
10. **Local engine** (L, later). An Anthropic-messages-compatible server
    (inferred: llama.cpp/vLLM behind a shim) as one more upstream in item 4's
    table. CPU-only on this node; useful for review/summaries, not for
    workspace edits. No work until hardware or a use exists.

## Open questions

1. Separate Anthropic/OpenRouter keys for the cluster with their own vendor-side limits, or reuse the laptop's?
2. Total and daily USD caps per API key, and who besides the owner gets a key?
3. Public `agent.kbve.com` behind staff auth, or tailnet-only?
4. Is `main` protected so a Developer-role project token cannot push to it?
5. Does the Claude CLI sandbox (bubblewrap, inferred) work in a non-privileged pod, or is the pod the sandbox and the CLI's sandbox off?
6. Does the Job namespace need baseline PSS (as `gitlab-ci` does for root images), or can the runner image run as non-root?
7. Is Cilium's DNS proxy enabled, so `toFQDNs` egress pinning is possible?
8. Proxy (C2) from day one, or key-in-env (C1) for a first cut with the risk accepted?
9. How many Jobs at once — mirror `AGENTIC_MAX_RUNNING=3`, given each wants up to 12 CPU / 64Gi like CI?
10. Should the ledger live in kilobase Postgres from the start, for a dashboard?
