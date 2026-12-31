---
audited: 2026-11-26
status: partial
updated: 2026-12-18
issues: [143]
---

# ci-mr-gate: every MR gets a pipeline that can pass

Tracked in [#143](https://gitlab.com/kbve/workspace/-/work_items/143).

Items 2 and 4-9 have landed; item 3 was dropped. Item 1 (the cold workspace
measurement) is the one left, and it needs a human. Paths are repo-relative;
line numbers below "Status" are at `2461f6d2`. "Inferred" marks anything not
read from a file.

## Where things stand

**Status (2026-12-18).**

- `mr-gate` (`.gitlab/ci/gate.yml`) gives every MR a pipeline; `crates-check`
  (`.gitlab/ci/crates-check.yml`) lints the crates an MR touched and their
  dependents. The `packages/`, `hardware/` and `unreal/` includes are in
  `.gitlab-ci.yml`.
- Every non-crate project with a task has a `ci.yml` of its own. `proto-zod` is
  typechecked and tested inside `proto-contract` (`schemas/proto/ci.yml`), after
  its drift check.
- Uncovered on purpose: `schemas/clickhouse` (no task) and `services/aria2`
  (image build only; the runner has no Docker daemon); `tools/windows`
  (PowerShell, `runInCI: false`); `tools/agy|claude|codex|openrouter`, which ride
  `agentic-test`; `tools/protoc-gen-prost`, which `proto-contract` runs; the
  `e2e` suites, which need their target running or a Docker daemon; and
  `unreal/*`, which define no tasks.
- The sections below are the survey the plan was written from and are kept as
  its record.

**What makes a pipeline exist.**

- `workflow:rules` creates a pipeline for every `merge_request_event`
  (`.gitlab-ci.yml:47-53`). Whether it has jobs is decided by each job's own
  `rules`. A pipeline with zero jobs is not created at all (inferred: GitLab
  behaviour, "No stages / jobs for this pipeline"). Whether such an MR then counts
  as mergeable depends on the project setting "skipped pipelines are considered
  successful" and on "pipelines must succeed". That setting is not in the repo;
  ask the owner (see Open questions).
- Every check job is gated on `changes:` (`apps/jobboard/ci.yml:8-20`,
  `services/ballot/ci.yml:28-40`, `tools/labels/ci.yml:12-18`). That is deliberate:
  the workflow comment (`.gitlab-ci.yml:35-46`) says pipelines that are mostly
  noise bury real failures. So an MR that matches no job's `changes:` gets nothing.
- `includes` covered `apps services schemas docker tools crates` only
  (`.gitlab-ci.yml:26-33`); `packages/**/ci.yml` and `hardware/**/ci.yml` were
  added by item 4.

**Who has a `ci.yml` today** (`git ls-files '*/**/ci.yml'`): 6 apps, `crates/rareicon_world`,
`docker/base`, `schemas/sql`, 17 under `services/` (including `api/gate`, `api/osrs`,
`api/profile`, `functions/deno`) and 8 under `tools/`.

**Projects with a `moon.yml` and no sibling `ci.yml`** (counted from
`git ls-files` on `*/moon.yml`):

| Tier | Count | Names |
| --- | --- | --- |
| crates | 47 | all but `rareicon_world` (48 have a `moon.yml`) |
| packages | 10 | astro chat core devops droid fx kbve-py observ proto-zod rn |
| schemas | 3 | clickhouse i18n proto |
| services | 2 | aria2 iot |
| tools | 4 | agy claude codex openrouter |

That is 66, the "47 crates + ~10 packages" of the brief plus 9 more. Two
corrections to the brief, both matter for sizing:

1. **A crates-only MR is not empty today.** `rareicon-game-test` matches
   `crates/**/*` (`apps/rareicon/ci.yml:73-79`), and `discordsh-bot` lists it too
   as a manual job (`apps/discordsh/ci.yml:36-42`). So a crate edit already
   compiles and tests bevy through `rareicon`. It passes the gate, but at the cost
   of the whole game build to say nothing about the crate that changed
   (`cargo test -p rareicon` does not run the crate's own tests;
   `crates/rareicon_world/ci.yml:1-3` says exactly this).
2. **`tools/agy|claude|codex|openrouter` are covered** by `agentic-test`'s
   `changes:` list (`tools/agentic/ci.yml:16-21`) despite having no ci.yml of their
   own. The real empty-pipeline set is `packages/*` (10), `schemas/clickhouse|i18n|proto`,
   `services/aria2|iot`, and anything outside the tiers: `docs/`, `kube/`, `.moon/`,
   root files, `hardware/`.

**Deploy MRs were never a live case.** Every deploy MR is opened with
`merge_request.merge_when_pipeline_succeeds` (e.g. `apps/discordsh/ci.yml:249`)
and touches `kube/**` manifests. This plan first claimed that an app with no
`*-deploy-check` job (`apps/discordsh`) got an empty pipeline and never
auto-merged. That was wrong: `version-sync-check-manifests` matches `kube/**/*.yaml`
(`tools/version-sync/ci.yml:50-54`), so those MRs always had a job. !305, !280, !279
and !270 each ran a green pipeline and auto-merged. What an app without a
`deploy-check` lacks is its stale-request refusal
(`services/ballot/ci.yml:12-13`), not a pipeline.

**Runner constraints** (`kube/gitlab/runners/manifests/values.yaml`):

- Pods default to 4 CPU / 16Gi, overridable up to 16 CPU / 96Gi (`:82-87`).
  `.rust-check` asks for 12 CPU / 64Gi (`.gitlab/ci/templates.yml:409-410`).
- `/builds` is a RAM-backed `emptyDir`, 64Gi cap (`values.yaml:108-112`), charged
  to the pod's memory limit. `target/` therefore lives in RAM and is **always cold**.
- `/rust-cache` is a 60Gi longhorn PVC (`rust-cache-pvc.yaml`) holding `CARGO_HOME`
  and sccache (`SCCACHE_CACHE_SIZE: 40G`, `templates.yml:403-405`). The registry
  and compiled deps survive across pods; `target/` does not.
- `concurrent: 6` job pods across the manager (`values.yaml:192`), on one node
  that is CPU-bound on requests. Check jobs are `interruptible: true`.
- No Docker daemon; image builds go to buildkitd and serialise on
  `resource_group: buildkitd` (`templates.yml:57-91`). A gate job must not use
  `.buildkit`, or it queues behind image builds.
- `base-builder` (`docker/base/Dockerfile:74-86`) has cargo, sccache, mold,
  protoc. **It has no moon** (`apps/rareicon/ci.yml:64-68`: "moon is not installed
  in base-builder"). `.moon/workspace.yml:169-171` says "the CI job unshallows
  before running moon", and `services/cdn/moon.yml:29` says "ci.yml runs `moon ci`",
  but no ci.yml does. Both comments are stale. Moon is pinned at 2.6.2 in
  `.prototools:10`.
- `.rust-check` also apt-installs wayland, xkbcommon, udev, alsa, x11 headers on
  every run (`templates.yml:414-418`), because the workspace holds bevy.

**What a cold workspace `cargo check` costs on CI.** There is no timing in the
repo, so this is read from config and not measured; run it once (work item 1)
to replace these figures.

- Workspace size: 1813 packages in `Cargo.lock`; about 71 members (48 crates,
  14 services, 9 app crates, from `Cargo.toml:11-43`). `services/kilobase` is
  excluded (`Cargo.toml:49`).
- Heavy parts: bevy 0.20 and wgpu 30 for the game crates, `lightyear` 0.31,
  `duckdb` `bundled` behind the optional `embeddb/analytics` feature (so not in a
  default check), `rusqlite` `bundled` in `uniti`.
- `profile.dev` is `opt-level = 1` (`Cargo.toml:~205`); a check does not codegen, so
  that setting costs nothing in `cargo check` but does in `cargo test`.
- Existing data point: rareicon's game crate alone peaked at 7.4GB of RSS at `-j4`
  under full debuginfo (`apps/rareicon/ci.yml:83-86`). A workspace check at `-j12`
  with `target/` in the same 64Gi tmpfs budget is inside the limit but not by a
  wide margin (inferred).
- Cost shape: `cargo check` skips codegen and linking, and sccache does not apply to
  `check` metadata in a useful way (inferred: sccache caches rustc outputs that
  `--emit=metadata` produces only for non-incremental, non-proc-macro crates). So
  the PVC warms the registry download but a check recompiles the dep graph's
  frontend every time. Expect minutes per run, not seconds: the order of ten
  minutes on 12 CPUs for the bevy side alone (guess; the only hard fact above is
  the memory peak).
- A `cargo check -p <crate>` for one leaf crate compiles only that crate's
  dependency closure. Most crates avoid bevy (`bevy` is `default-features = false`,
  `Cargo.toml:~58`), so scoped checks are far cheaper than the workspace check.

## Options

**A. One global MR job running `moon ci`.**
Covers every project including the 66 uncovered, and needs no per-project work.
Cost: moon is not in `base-builder`, so the job needs proto + moon + node + pnpm +
uv + deno provisioned (`.moon/toolchains.yml`) or a new image. `moon ci` runs every
affected task of every language, including the astro and vitest ones, so on a
change to a widely-depended crate it fans out into the TS side. Some tasks need
secrets or docker (`services/windmill/moon.yml:73,120`; `services/functions/deno/ci.yml:44`
says `edge:e2e` cannot run here). It would duplicate the 36 existing ci.yml jobs on
the same change. A cold `moon` run also pays the full bevy compile per MR. Risk: one
red unrelated task blocks every MR, and the failure is not near its cause. Breaks:
nothing existing, but it becomes the slowest and flakiest job and the one people
bypass.

**B. A trivial always-pass job.**
Zero runner cost (alpine, seconds) and fixes the empty pipeline everywhere,
including `docs/`, `kube/` and deploy MRs. But it makes "pipelines must succeed"
mean nothing for the 66 projects: a broken crate merges green. It does not worsen
today's state (crates-only MRs are already tested by accident through rareicon;
packages and schemas have no check at all), but it removes the pressure to fix
that. Low risk, low value on its own.

**C. Per-project ci.yml over time.**
Matches `AGENTS.md:106-111` ("a project's jobs live in a ci.yml beside its
moon.yml"). Right ownership, no shared failure. Cost: 66 files; the crates are
mostly a copy of `rareicon_world/ci.yml`, but each hand-lists its dependents'
`changes:` paths (see how `services/ballot/ci.yml:33-36` names `crates/jedi` and
`crates/kbve-proto`). Those lists rot: a change to a crate not listed in a service's
list does not test the service. Does nothing for `docs/`/`kube/` MRs, and each
project still needs a fallback while the migration is incomplete, so alone it never
finishes the job. Needs the missing `packages/**/ci.yml` include.

**D. Hybrid: global affected-only job for crates, per-project jobs where they
exist.**
A job that finds the changed crates and checks only them and what depends on
them, plus B's backstop for everything else. Ownership of the project-specific jobs
is unchanged. The affected set comes from moon's graph (`moon query projects
--affected --downstream deep`, or `moon ci` limited to rust) or from `cargo`
directly (`cargo metadata` reverse-deps), which avoids installing moon at all.
Cost: proportional to the change (a leaf crate is seconds-to-minutes; a change to
`jedi` or `kbve-proto` fans out to services and is the cold-workspace cost above).
That fan-out is the right behaviour, since today's hand lists miss it. Risk: the
affected computation needs a real base SHA and unshallowed history
(`.moon/workspace.yml:169-171`); on a shallow clone moon silently returns everything.
Use `CI_MERGE_REQUEST_DIFF_BASE_SHA` and fetch that commit, the way `.release-only`
already does (`templates.yml:~455-470`).

### Recommendation: D, built in two layers, B first

1. **Layer 1 (backstop, B):** one tiny `mr-gate` job on `merge_request_event`
   only, `alpine/git`, `GIT_DEPTH: 1`, `interruptible: true`. It does something real
   but cheap, such as failing on `git diff --check` conflict markers, so it is
   not a lie, and it guarantees every MR has a pipeline. No `.buildkit`, so it never
   queues on buildkitd.
2. **Layer 2 (crates, D):** one `crates-check` job on `.rust-check`, rule
   `changes: crates/**/*`, running `cargo check -p` over the changed crates and
   their dependents. Use `cargo`, not moon, in the first version, for the reason
   already given in `apps/rareicon/ci.yml:64-68`; move to moon only if the base
   image gains it for another reason. Narrow `rareicon-game-test` afterward so a
   leaf crate edit stops building bevy for nothing.
3. **Layer 3 (leftovers, C):** give each uncovered non-crate project the cheapest
   real check from its own `moon.yml` as a ci.yml, only where it is a one-liner
   (schemas, packages). Not 66 files up front.

Why not A: it pays moon + node + pnpm + uv provisioning and a full cold compile to
cover projects that are mostly leaf crates, and it makes one unrelated red task
block every MR. Why not B alone: it turns the gate into a formality. Why D over C
alone: C cannot cover `docs/` and `kube/`, and its hand-maintained `changes:` lists
are the thing most likely to be stale.

## Work list

Each item is one MR. Sizes: S under an hour, M a few hours, L a day.

1. **Measure the cold cost (S).** No file change. Run `cargo check --workspace
   --locked` once in a `.rust-check` pod and record wall time, sccache stats
   (`after_script` already prints them) and peak memory in this file's Where things
   stand. Check: the job log. Needs a human to trigger a throwaway pipeline (a
   throwaway branch with a temporary job), since this plan's author cannot run it.
2. **Add `mr-gate` (S).** Touch `.gitlab/ci/templates.yml` (hidden `.mr-gate`) or a
   new `.gitlab/ci/gate.yml` plus one `include` line in `.gitlab-ci.yml:27`, placed
   after templates. Rule: `$CI_PIPELINE_SOURCE == 'merge_request_event'` only. Check:
   `moon run version-sync:check-drift` is unaffected; prove it by opening a
   docs-only MR and seeing a green pipeline; GitLab's CI Lint validates the YAML.
3. **Dropped.** Deploy MRs already had a pipeline; see "Deploy MRs were never a live
   case". Adding a `deploy-check` to `apps/discordsh` is now only a question of
   wanting its stale-request refusal (Open questions).
4. **Add `packages/**/ci.yml` and `hardware/**/ci.yml` includes (S).** Edit
   `.gitlab-ci.yml:26-33`. A glob matching nothing is not an error
   (`.gitlab-ci.yml:13-16`). Check: CI Lint on the file.
5. **Write the affected-crates script (M).** New `tools/ci-affected/` (needs
   `moon.yml` and `version.toml` per `AGENTS.md:42-44`, or put it under an existing
   tool), a POSIX shell script: take `CI_MERGE_REQUEST_DIFF_BASE_SHA`, fetch it if
   missing, list changed `crates/*` directories, expand to dependents from
   `cargo metadata --format-version 1 --no-deps`, print `-p` flags. Decide whether to
   use `moon query projects --affected --downstream deep` instead (needs moon in
   the image). Check: run it locally against `git diff main...` for a leaf crate
   (expect one package) and for `crates/jedi` (expect services); `cargo test` on any
   script helper, or a shell test beside `tools/version-sync`.
6. **Add `crates-check` (M).** New `crates/ci.yml` is not allowed to be shared
   (include is `crates/**/ci.yml`, and one ci.yml per project, `AGENTS.md:108-111`),
   so put the job in `.gitlab/ci/crates-check.yml` and include it, or in the
   gate file. `extends: .rust-check`, rule `changes: crates/**/*`, `Cargo.lock`,
   `Cargo.toml`, `.gitlab/ci/templates.yml`; script runs item 5 then
   `cargo check --locked $PKGS` and `cargo clippy --locked --all-targets $PKGS -- -D warnings`
   (the lint the repo promises, `AGENTS.md:124-125`). Check: an MR touching one leaf
   crate runs only that crate; an MR touching `crates/kbve-proto` runs its dependents
   and finishes inside the pod limits. Needs a human decision on whether to run
   clippy and tests here or `check` only.
7. **Narrow `rareicon-game-test` (S).** `apps/rareicon/ci.yml:73-79`: replace
   `crates/**/*` with the crates `rareicon` actually depends on (read them from
   `apps/rareicon/game/Cargo.toml`, or `moon run graph:ask -- deps rareicon`). Do after
   item 6 is green, or crate-only MRs lose their only job. Check: `moon run graph:ask
   -- deps rareicon`, then an MR touching an unrelated crate no longer starts the game
   test.
8. **Cheap checks for the uncovered non-crate projects (M, can split).** For
   `packages/*` take the task each `moon.yml` already defines (`moon.yml` per package)
   and add a `ci.yml` only when it runs without a web build; for `schemas/proto`,
   `schemas/i18n`, `schemas/clickhouse`, `services/aria2`, `services/iot`, same.
   Each job uses a `changes:` list of its own directory, as in `tools/labels/ci.yml`.
   Check: `moon run <project>:<task>` locally, and an MR touching only that project
   gets a job. Image choice for node jobs is an open question (base-builder has Node
   24 and pnpm, `docker/base/Dockerfile:90+`).
9. **Remove the stale claims (S).** `.moon/workspace.yml:169-171` and
   `services/cdn/moon.yml:29` say CI runs `moon ci`; it does not. Fix the comments
   to the actual state after items 5-6. Check: `git grep -n "moon ci"`.

## Open questions

- Now that every MR has a pipeline, should "pipelines must succeed" be turned on?
  It is off (`only_allow_merge_if_pipeline_succeeds: false`), so today a red
  `mr-gate` stops an auto-merge but not a manual one.
- Should the gate also be required on `main` branch pipelines, or MRs only?
- Does `apps/discordsh` want a `deploy-check` for its stale-request refusal? Two
  requests for one image line should conflict anyway, so this may not earn a job.
- Does the owner want clippy and tests in `crates-check`, or `cargo check` only to
  keep runner cost down?
- Is it acceptable to install moon into `/rust-cache` (the PVC) once, or should
  `base-builder` gain it (a version bump every Rust service is pinned to,
  `templates.yml:370-374`)?
- Are `tools/agy|claude|codex|openrouter` meant to ride on `agentic-test`
  permanently, or should each get its own ci.yml?
