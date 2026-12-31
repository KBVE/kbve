---
audited: 2026-11-26
status: not-started
issues: [141]
---

# agent throughput — many agents, one tree, no collisions

Tracked in [#141](https://gitlab.com/kbve/workspace/-/work_items/141).

Decision document. No code changes yet. Paths are repo-relative and line numbers
are at `9ca6224c`. GitLab figures were read from the API on 2026-11-06 at about
00:50 UTC. Anything not read from a file or an API is marked *(inferred)* or
*(unverified)*.

Builds on `docs/plans/agent-roles` (who may merge),
`docs/plans/agentic-triage-loop` (issue pickup) and `docs/plans/ci-mr-gate`
(layers 1-2 are in the tree as `.gitlab/ci/gate.yml` and `crates-check.yml`).

## The recommendation in brief

1. **Main is the queue.** Agents land and stop there. A script, `cut.sh`, reads
   what landed since the last cut and decides the version and PROTOCOL_ID. CI
   runs it on a schedule, so no session owns a release and none can be taken
   for dead.
2. **Claims live in `.git/agentic/claims/`**, beside the harness state, written
   with exclusive create. Not in git, not in a service. A `who` command replaces
   reading process lists.
3. **Gates go to the cluster, benchmarks to the Air.** The cluster queue is near
   zero and the Air was busy about 9% of the last three days.
4. **A run must prove it finished.** Add a deadline, make a missing answer count
   as not done, and fix the sandbox gaps behind nearly every recorded failure.
5. **Research gets its own slots.** It uses no cargo and no target dir, yet it
   queues behind builds today.

## Where things stand

### Corrections to the brief and to memory

- **Main pipelines are not auto-cancelled, and have not been since 2026-09-25.**
  The default-branch rule sets `on_new_commit: none`
  (`.gitlab-ci.yml:84-86`, commit `265379ca`). Of the last 100 main pipelines
  (2026-11-01 onward) none were cancelled, and of the last 500 jobs none were.
  The newest cancelled main pipeline is from 2026-10-31; earlier ones include
  the hand-cancel of 2026-10-16, and the others' causes were not read. Branch
  pipelines still supersede (`.gitlab-ci.yml:54-55`). The memory
  `release-pipelines-auto-cancelled` is stale on this point. What overtakes a
  release now is `.supersede`, by design (`.gitlab/ci/templates.yml:283-302`).
- **`main` is protected.** Push and merge are Maintainers, force push off (API
  `protected_branches`). `worktree-pr-policy` and issue #4 both describe it as
  unprotected. What is still missing is a second identity: every agent pushes as
  the same account, so protection does not separate them.
  `only_allow_merge_if_pipeline_succeeds` is false.
- **`tools/release-watch` is not a release tool.** It compares pinned upstream
  versions (`tools/release-watch/watch.py:1-220`).
- **The agent-roles line numbers have drifted**: the branch-prefix check it cites
  at `harness.py:540` is now `:714`. Pin a sha in a plan, as ci-mr-gate does.

### What happened today, from the pipelines

| UTC | Event |
| --- | --- |
| 22:58 | `3dc59bc8` cuts server 0.1.86 / web 0.1.130, eight seconds after `0520dc59` moved PROTOCOL_ID to `0047` |
| 00:11:01-02 | 0.1.87 pushed with the `land-skills` merge, tip `43a43c52`, pipeline 3034400159 |
| 00:11:38 | 0.1.88 committed 37 s later on top, tip `e1180fcb`, pipeline 3034401499 |
| 00:12:30 | `e1180fcb`'s `rareicon-game-test` ends green in 23 s through `.release-only`, having tested nothing |
| 00:23:50 | `rareicon-server` 0.1.88 built; deploy MR merged 00:24:54 (`9ca6224c`) |
| 00:33:27 | `43a43c52`'s `rareicon-game-test`, the first real test of that code, finishes green |
| 00:47:16 | `rareicon-steam-upload` 0.1.28 done |
| 00:51 | `43a43c52` still building Steam 0.1.27; its upload is `created` |

Four facts come out of that table:

1. **A release outran its tests.** AGENTS.md says the stage order prevents this.
   It does not when a cut is pushed apart from the code: `.release-only` sees
   only version lines and ends green (`templates.yml:426-453`). 0.1.88's deploy
   merged about nine minutes before the game test of its code passed. It
   passed, by luck.
2. **The desktop half has no supersede.** `rareicon-server` and `rareicon-web`
   stand down (`apps/rareicon/ci.yml:218`, `:494`); `.rareicon-game-dist` and
   `rareicon-steam-upload` do not (`:750-764`, `:877-880`). Both pipelines built
   all three platforms, and the older one's upload is queued behind the newer.
   With `STEAM_WEB_API_KEY` set, `upload.sh:172-184` sets it live on default, so
   0.1.27 would replace 0.1.28. Whether the key is set was not checked, and the
   outcome was still pending when this was written.
3. **The batch reused a shipped number.** `0047` shipped in 0.1.86. Between
   `3dc59bc8` and `c051e655`, `crates/mmorpg_net/src/dim2.rs` gained
   `swing_damage_with` and 9 `rareicon_world` files changed, and the id stayed
   `0047`. `dim2.rs:33-38` says a rule both ends run moves it. The memory rule,
   keep main's number if it is past the last shipped, was followed in spirit
   and failed on the input: nobody could see that `0047` had shipped minutes
   earlier. Main still reads `0047`.
4. **Nothing stopped the second cut.** `sync.sh release` guards unpushed commits
   only (`tools/version-sync/sync.sh:173-185`) and handles one app, with subject
   `chore($APP): <version>` (`:212`). Paired cuts are not in the repo at all:
   `git grep` finds no tool writing `release server ... and web ...`, so each
   session's script is its own. The rule "wait for the previous deploy" lives
   only in memory (`check-queued-release-before-push`).

### Release machinery that already works

- Deploy jobs cut from the newest main, step aside for a newer release, and hold
  a `resource_group` (`apps/rareicon/ci.yml:276`, `:286-293`). The MR gate
  refuses a stale request (`:41`). `deploy-push.sh:41-70` retries a lost push.
- Paired cut commits touch four files, the Steam cut one
  (`git show --stat c051e655 e1180fcb`).
- `PROTOCOL_ID` sits at `dim2.rs:43`, pinned by a test at `:2341`. `wasm.sh:127`
  and `server/src/door.rs` read it, so one edit reaches both ends.
- There are no pipeline schedules (`pipeline_schedules` is empty) and no job
  rule mentions `schedule`.
- `GITLAB_PUSH_TOKEN` is in every job pod on every branch
  (`kube/gitlab/runners/manifests/values.yaml:150-156`). It has
  `write_repository` scope (`apps/rareicon/ci.yml:319-322`), which is not
  API-read, so a CI cut should not depend on the pipelines API.
- **Trap:** a pipeline with no diff matches every `changes:` rule
  (`apps/rareicon/ci.yml:720-722`, memory `web-pipeline-fires-every-release`). A
  schedule on `main` would fire all of them.

### Ownership today

- Harness runs have real state: `.git/agentic/<slug>.json`, created with mode
  `"x"` (`tools/agentic/harness.py:426-430`). Interactive sessions and `Agent`
  subagents have none.
- 48 worktrees exist: 22 `claude-*`, 17 `agent-*`, 1 `land-*` and 8 hand-named
  (the main tree among them). Only 5 are locked, each with a reason naming a pid
  and start time (`claude agent agent-... (pid 42073 start ...)`). So the lock
  already carries liveness for those five. The other 43 say nothing.
- Sweeps do not ask about owners. `land-*` goes once clean, an hour idle and
  pushed (`harness.py:942-955`), which is what a session waiting on a release
  looks like. `remove_worktree` runs `shutil.rmtree` after `git worktree remove`
  (`:838-842`), so a lock would not save it. `reclaim.sh:53-69` waits three days
  and skips dirty trees.
- `ListAgents` and `SendMessage` (the memory `ask-peers-before-taking-over`) do
  show live peers, but only to a model. A script cannot call them.
- `.claude/` in the repo holds two skills and nothing else: no `settings.json`,
  no agents, no hooks (`settings.local.json` is ignored, `.gitignore:208`).
  Issue #4 layer 2's hook is unbuilt.

### Load and capacity

| Resource | Measured | Source |
| --- | --- | --- |
| `rareicon-game-test` | median 20.9 min, queue under 0.1 min, n=17 | last 500 jobs, 2026-11-03 to -06 |
| `rareicon-server-test` / `rareicon-world-test` | 4.5 / 12.2 min | same |
| `rareicon-web` on the Air | median 22.9 min, n=9 | same |
| `rareicon-game-dist-macos` on the Air | median 16.5 min | same |
| `rareicon-game-dist-linux`, `-windows` | about 30 min each | same |
| Air occupancy | 6.0 h of jobs in about 69 h, about 9% | sum of durations, 21 jobs |
| Cluster job time | 21.4 h in the same window | same, 282 jobs |
| One full paired cut, push to Steam | about 55 min with tests, 35 without | `3a02ee6b`, `e1180fcb` |
| Commits on main, last 24 h | 88, merges included | `git log` |
| Laptop load | 10.95 / 11.63 / 19.85 at 19:46 EST | `uptime` |
| Free disk | 579Gi of 1.8Ti | `df` |

`queued_duration` may not count time in `waiting_for_resource` *(unverified)*,
so the Air's real wait can exceed that table; today both `rareicon-web` jobs sat
in that state behind the Air's dist jobs.

- Cluster limits: `concurrent: 6`, a 64-core node shared with game servers and
  databases (`values.yaml:189-192`). `.rust-check` asks for 12 CPU / 64Gi, and
  `/builds` is tmpfs charged to the job (`templates.yml:409-410`, memory
  `ci-builds-on-tmpfs`).
- **The agents' gate is not on CI.** Memory `rareicon-ship-on-green` names fmt,
  clippy, tests and the wasm check. CI runs tests only: no job in
  `apps/rareicon/ci.yml` or `.gitlab/ci/` runs fmt, game clippy or
  `game-check-wasm` (`git grep`; `crates-check` lints crates on MRs only). Those
  tasks exist in `apps/rareicon/moon.yml`. `rareicon-game-test` runs on MR and
  main pipelines only (`apps/rareicon/ci.yml:70-96`), so a pushed branch tests
  nothing.
- Throttles cover harness runs only: `AGENTIC_MAX_RUNNING` 3 (`harness.py:19`,
  `:206-213`), `os.nice(10)` (`:1184`), `CARGO_INCREMENTAL=0` and line tables
  (`:268-269`). Interactive sessions and `Agent` subagents get none of these.
  `AGENTIC_MIN_FREE_GB` is 25, below the roughly 30G one worktree costs.
- Benchmarks: `game-soak` already queues on a lock, waits for load under 6 and
  stamps a noisy run (`apps/rareicon/game/soak.sh:39-63`). It opens a window, so
  it is not in CI (`apps/rareicon/moon.yml:314-327`). `server-bench` is headless
  (`:228-234`).

### Stalls and unfinished work

- 23 harness states survive (the sweep drops finished ones). 18 are `ok`. All 5
  failures trace to the environment, not the model: three `astro check` or `npx`
  with no node tooling or registry (`ds-nav`, `ds-grid`, `ds-vote2`, the last
  also temp-dir writes), one loopback bind refused (`ds-vote`), and `kh-kanban`,
  check exit 1 with 3 denied commands, whose cause was not read further.
  `ds-nav`, `ds-grid`, `ds-vote` had check exit 0 and still said `done=false`:
  honest, and the harness handled them correctly.
- **No deadline on the agent.** `stream` reads stdout until it closes
  (`harness.py:231`). `--timeout` reaches the check (`:285-294`) and agy's
  `--print-timeout` (`agy.py:56-57`), but the Claude engine has only a dollar cap
  (`claude.py:207-208`). A hung `claude -p` holds a slot until someone notices.
  `wait_for_slot` also has no limit (`:212-213`).
- **Silence counts as done.** `answer.get("done", True)` (`harness.py:373`): a
  turn with commits, a good exit and no structured answer is `ok`. `--check` is
  optional (`:1086`), so with no check nothing else stands behind it.
- `Agent` subagents have no equivalent of `ok`: no check, no state, only the
  report they write. How often they hand back partial work was not measured.
- This plan's own run lost about ten tool calls to the environment. Compound
  shell was refused by the worktree guard. The rtk hook's rewrites made auto mode
  return "no verdict". `rtk grep` on one file printed `10 matches in 0 files` and
  no matches; `rtk proxy grep` and Read worked. An agent that took that output
  literally would report nothing found.

### Research

- Ledger: 79 turns, $71.74 of the $180 cap. Research 9 turns, $13.01, $1.45
  each. Runs 46 turns at $1.10. Reviews 24 at $0.35 (`.git/agentic/claude-spend.ndjson`).
- A research run has read-only commands (`harness.py:16`), a shape check with no
  build (`:563-570`, `:612-634`) and a checkout of about 155M
  (`.claude/skills/agy/SKILL.md:94`). It still takes one of the three slots a
  cold cargo build takes (`:212`), and its output needs a person to merge the MR.
- agy's quota is small and weekly (memory `agy-quota-weekly`).

## Options

### 1. Release coordinator

The real choice is who holds the decision, and what stops a second holder.

| Option | Cost | Risk | Verdict |
| --- | --- | --- | --- |
| **A. Session role.** One named session cuts; agents ask it. | None | Tried 2026-10-16 (`c5`). A session loses context, ends, or looks dead, which is today's failure. Convention only. | Interim only |
| **B. Local script.** `cut.sh`, run by whoever. | One tool | Fixes the numbers. Two runners are still possible, though the in-flight check refuses the second. Runs only when someone is there. | Needed, not sufficient |
| **C. CI owner.** The same script, on a schedule, under a `resource_group`. | Schedule, plus keeping it away from the `changes:` trap | Cadence adds up to an hour before a change ships. A failure is a job nobody watches. | **Recommended** |
| **D. Queue file or queue service.** Agents enqueue explicitly. | A new artefact | A second record of what main already says, and it can disagree. | Rejected |
| **E. Merge train.** | Premium *(inferred)* and contrary to working on main | | Rejected |

**Recommendation: B, then C, with no queue artefact.** The queue is
`origin/main` since the last cut, which is already ordered, already shared, and
cannot disagree with itself. Landing on main is enqueueing, so AGENTS.md's "work
on main directly" stands. Three rules make it hold:

- **Agents stop editing PROTOCOL_ID and version files.** This is what ends the
  renumbering: skills fix, War Sim phase 2 and enchanting no longer each hold a
  number. `cut.sh` makes the one edit, to `dim2.rs:43` and `:2341`.
- **The protocol decision is computed, not remembered:**
  - Last cut: newest commit that moved `version:` in
    `docs/project/rareicon-server.mdx`.
  - Shipped id: `dim2.rs` at that commit.
  - Wire moved: any diff since then under `crates/mmorpg_net/src/` or
    `crates/rareicon_world/src/`, plus the data that renumbers villagers (memory
    `villager-numbering-needs-paired-release`).
  - Moved, and main equals shipped: bump, and cut server, web and Steam together.
    Moved, and main is past shipped: keep main's.
  - Not moved: cut only what changed.

  This over-bumps, because most gameplay touches `rareicon_world`. That is the
  cheap direction: the cost is a paired cut, with no players until 1.1 (memory
  `rareicon-release-as-we-build`). The expensive direction is what happened
  today. `dim2.rs:33-38` means a rule change cannot be detected from types, so a
  trailer scheme would still rely on agents remembering.
- **In flight is read from git, not from a pipeline.** The previous release is
  still going if the doc's version differs from the tag in its manifest
  (`sync.sh deploy` leaves a diff). That needs no API token, and it would have
  refused 0.1.88 at 00:11:38, when the fleet was still on 0.1.86. A failed
  release would wedge this forever, so a cut older than 2 h, `rareicon-web`'s
  timeout (`apps/rareicon/ci.yml:396`), counts as dead and is cut past. Moving
  forward is safe: `.supersede` and the deploy jobs already handle it.

The cut must also test what it ships. `cut.sh` pushes with
`-o ci.variable="RAREICON_CUT=1"`, `.release-only` ignores its shortcut when that
is set, and the check stage holds images until the tree is proven. That is 21
minutes on a real cut and restores what AGENTS.md promises. Batched cuts make it
affordable.

Where it runs: **a schedule on a dedicated `release-train` branch whose own
`.gitlab-ci.yml` holds one job**, so main's `changes:` rules never see a
scheduled pipeline. That job clones main and runs `cut.sh` under
`resource_group: rareicon-cut`. The branch's config being what the schedule
reads is standard GitLab behaviour *(inferred, proven by work item 6)*. The
alternative, a guard on every job's rules in every `ci.yml`, is what the trap
says not to try. A kube CronJob would work too, but it needs an image and a
second token path.

Hourly fits the 55-minute cut. Scope is rareicon only: it is the app with the
paired-cut problem, and the rest keep `sync.sh release`.

### 2. Claims

| Option | Atomic | Survives a crash | Conflicts | Verdict |
| --- | --- | --- | --- | --- |
| **A. File in git** | No | Goes stale, and clearing it is another commit | Every claim is a push onto a main taking 88 commits a day, and a worktree sees it only after fetching | Rejected |
| **B. GitLab issues, labels** | No | Yes | No conflicts, but it needs the network, and harness agents are denied `glab` (`tools/agentic/commands.json`) | Keep for triage's cross-machine claim only |
| **C. `.git/agentic/claims/`** | Yes, mode `"x"` | Yes, with a pid to test | None: not versioned, one directory for every worktree | **Recommended** |
| **D. Service (rows, redis)** | Yes | Yes | None | Too much while agents run on one machine |

**Recommendation: C.** The git common dir is the one path every worktree shares
without syncing, and the harness already keeps its state and spend ledger there
(`harness.py:155-162`, `claude.py:44-45`). Its limit is the triage plan's gap 4:
another machine sees nothing. Agents run on this laptop today and the Air takes
only CI jobs, so that is acceptable. Move to D if agents ever start elsewhere.

A claim is `<key>.json` holding key, kind, paths, worktree, `session_id`,
`agent_id`, a session name for `SendMessage`, pid and pid start, note, claimed-at
and last-active.

- **Liveness.** A claim is dead only if its pid is gone or its start time
  differs. Idle is never dead: "no child under the session pid" was today's wrong
  inference, and the waiter was alive. A dead claim may be cleared; a live one is
  a question for its owner (`ListAgents`, then `SendMessage`), never a takeover.
- **Scope.** Paths are advisory: `claims check <paths>` prints who holds an
  overlapping area, and git still resolves real overlap. Only two things are
  enforced, because those are what cost us: no edit inside a worktree another live
  session holds, and no release commit outside `cut.sh`.
- **Writing it.** Hooks write claims, so agents need not remember, and the hook
  contract supports it: common input carries `session_id` and `cwd`, subagents add
  `agent_id`, and PreToolUse can deny an Edit or Bash call (docs read 2026-11-06).
  A deny-only hook does not rewrite input, so it should avoid the "no verdict"
  friction *(inferred)*.
- **`who`** merges claims, harness state and `git worktree list` locks into one
  table, and it is useful before anything else exists.

### 3. Heavy work off the laptop

| Work | Where | Why |
| --- | --- | --- |
| Full gate before landing | **Cluster**, `gate/*` branch | Queue near zero; 64 cores against a laptop at load 11 to 37 |
| Release builds | Stays as is | Already off the laptop |
| `server-bench` | **Air** | Headless, and `resource_group: macbook-air` gives it the machine alone, which neither the laptop nor the shared cluster node can |
| `game-soak` | Laptop for now, Air if a spike works | Needs a window. The Air has no proven display session |
| Inner-loop `cargo check`, one crate | Laptop, capped | Round trip to CI costs more than the build |

**Gate: a push to `gate/<slug>` runs fmt, game clippy, tests and the wasm check
as parallel jobs.** No MR, so neither "work on main" nor the draft-MR policy
changes. A draft MR per land would also get a pipeline and adds a review trail,
but it moves every rareicon land into a flow the user has not chosen. The
harness's `mr` route stays as it is.

Costs and risks:

- Six job pods is the ceiling, and each gate is several. Ten agents gating at once
  will queue, and this node also serves the game. Cap with `resource_group`s or
  accept a queue, and watch memory: tmpfs `target/` counts against RAM, and
  what the node has free was not read.
- A gate proves a sha, not the merge result. Main can move before the push. The
  cut's own test is the backstop.
- `GITLAB_PUSH_TOKEN` is in every pod, so agent-written `build.rs` and tests on a
  gate branch run beside a token that can push. MR pipelines already expose it;
  this just makes it routine. Work item 12 narrows it, and this must hold before
  triage's attacker-fed loop uses CI.
- The Air stays serial and release-critical. A benchmark delays a release by its
  own length, so bench jobs stay manual and short. Absolute numbers are not the
  M4's, and a fanless machine may throttle *(inferred; model not read)*, so compare
  base and change inside one job, never across jobs.

**For what stays local:** a tracked `.claude/settings.json` with
`env.CARGO_BUILD_JOBS` caps every session, subagent and harness run in one line.
The harness loads project settings (`claude.py:194-195`), though whether `env`
applies under `--bare` is *(unverified)*. Sharing target dirs is out (memory
`worktree-target-dir-poisons-cache`). A build-slot lock like soak's is a later
step, and only if load stays high: it needs a rewrite of agents' commands, which
is where today's hook friction came from.

Disk is not the binding limit now, with 579Gi free and `reclaim:sweep` working
(memory `disk-fills-from-target-dirs`). CI gating cuts it anyway, since a worktree
that never builds has no `target/`. Raise `AGENTIC_MIN_FREE_GB` above one
worktree's real cost.

### 4. Stalls and unfinished work

The evidence says fix the environment first, then the contract. Prompts alone
would not have changed any of the five failures.

**Harness must:**

- give every agent turn a deadline, default 45 min, then kill it and record
  `state: timed_out`;
- treat a missing structured answer as not done;
- require `--check`, except research;
- record a `blocked_on` kind (`sandbox`, `scope`, `check`, `other`), so the next
  failure tally needs no reading;
- offer `continue --with-check` once automatically on a failed check, under the
  existing budget.

**The sandbox must** stop being the reason: link `node_modules` for `--check`
from a tracked wrapper (it lived in a scratchpad, memory `agent-sandbox-limits`),
and allow loopback and temp-dir writes for tests.

**A brief must carry**, extending `tools/agy/spec.md`, which already has goal,
scope, contract, example and "done when":

- the base sha, after `git reset --hard origin/main` for anything fanned out
  (memory `parallel-agent-reverts-commits`, fourth case);
- a time budget, and what to do on hitting it: commit, then report;
- a required report: branch, sha, exact check command with exit code, what was
  not done, what was not verified;
- "could not run" as a stated outcome, never a pass;
- for isolated worktrees: plain commands, Read over shell, `/usr/bin/git`, and
  never trust an empty `rtk` result.

**For `Agent` subagents**, a `SubagentStop` hook can refuse to stop and hand back
a reason (`decision: "block"`, with `agent_id`, `agent_transcript_path` and
`last_assistant_message` in its input). A check that the worktree is clean and the
report names a sha is cheap. `stop_hook_active` is in the input; its exact meaning
was not read, so the hook must let a second stop through rather than loop.

### 5. Research agents

Cheapest parallelism on offer: no CPU worth counting, no `target/`, $1.45 a plan,
and a plan saves implementation runs from re-exploring (memory
`research-plans-in-docs-plans`). At that rate the $108 left under the cap buys
about 75 plans.

Recommend: count research separately (`AGENTIC_MAX_RESEARCH`, start at 6), since
it contends for API rate, not cores. Have the session that spots a large task run
research first and start implementation from the work list. Pin each plan to a
sha. The constraint then moves to landing: every research MR waits on a person.
Either plans commit straight to main as other docs do, or agent-roles' docs-only
class merges them (`docs/plans/agent-roles/README.md`, section E). That is open
question 3.

Research sees no CI or GitLab state, since `glab` is denied. Pass measurements in
with `--context`, or this plan's pipeline facts could not have been found.

## Work list

Each item is one MR. S under an hour, M a few hours, L a day. Items 1 and 2 need
nothing else. Item 1 is the bug that may already have fired.

**Now, no code.** Until item 4 lands, one named session cuts, and agents keep the
number main has. Main's `0047` has shipped, so the next wire change takes `0048`
and the three waiting changes share it. `[human]`

1. **Desktop supersede (S).** `apps/rareicon/ci.yml`: `.rareicon-game-dist` and
   `rareicon-steam-upload` stand down when main's
   `apps/rareicon/game/version.toml` differs from this pipeline's. `sync.sh
   upstream` needs a doc, which the client has not (`:717`), so read it with `git
   show FETCH_HEAD:...`. Keep manual runs exempt, as `.supersede` does. Check: CI
   Lint, then two game bumps seconds apart produce one upload.

2. **`who` (S).** `tools/agentic/claims.py who`, read-only: harness state and
   worktree locks. Test in `test_harness.py`'s style. Check: `python3 -m unittest
   discover -s tools/agentic -p 'test_*.py'`; it lists the 5 locked worktrees.

3. **`cut.sh status` (M).** `tools/version-sync/cut.sh`, read-only, takes `--at
   <sha>`: last cut, shipped id, main's id, wire moved, in flight, what it would
   do. Fixtures from history in a shell test. Check: `--at fcd1cfef` says bump to
   `0048`; `--at c051e655` says in flight; a web-only commit says web only. Settle
   the villager data paths here.

4. **`cut.sh rareicon` (M).** Fetch, refuse if in flight, bump with `sync.sh bump`,
   edit `dim2.rs:43` and `:2341` when the rule says so, commit explicit paths, and
   push once with `deploy-push.sh`'s retry from the new tip. Add `moon run
   version-sync:cut`. One commit replaces the pair. Check: dry-run flag against
   main; `moon run version-sync:check-drift` unaffected; `cargo test -p mmorpg_net`
   by the caller after a bump.

5. **The cut tests itself (S).** `.release-only` skips its shortcut under
   `RAREICON_CUT`; add `docs/project/rareicon-*.mdx` to `*game_sources` so a
   web-only cut creates the job. Check: a cut's `rareicon-game-test` takes minutes,
   not seconds, and images wait for it.

6. **Train (M, `[human]` creates the schedule).** Branch `release-train` with one
   job and `resource_group: rareicon-cut`, running hourly. Nothing to cut exits 0.
   Check: one scheduled run creates exactly one job and no others.

7. **Say so (S).** AGENTS.md section, the `dim2.rs:33` comment, and both skills:
   agents do not edit PROTOCOL_ID or rareicon versions. A CI job on main warns on
   any commit outside `cut.sh` that moves them. Check: `git grep` on the old
   wording; a test commit trips the job.

8. **Claims (M).** `claims.py claim|release|check|clear`, exclusive create, the
   liveness rule. The harness claims in `run`. Check: unit tests for two racing
   claims, a dead pid, a reused pid, and a live idle owner that must not clear.
   Confirm a worktree-isolated agent can write there, or do it from hooks only.

9. **Sweeps respect claims (S).** `harness.py` sweep and `tools/reclaim/reclaim.sh`
   skip a worktree with a live claim or lock; `remove_worktree` stops `rmtree`
   past a lock. Check: a test with a claimed, clean, pushed `land-*`.

10. **Tracked settings and hooks (M).** New `.claude/settings.json`: SessionStart
    prints `who`; PreToolUse denies Edit or Write in a worktree another live session
    holds; `env.CARGO_BUILD_JOBS`. Agree the Bash rules with issue #4 layer 2, which
    wants the same file. Check: a scripted hook call with sample input for each
    allow and deny; confirm `--bare` runs still behave.

11. **`gate/*` jobs (M).** `apps/rareicon/ci.yml`: fmt, game clippy, game and server
    tests and `game-check-wasm` as jobs with rule `$CI_COMMIT_BRANCH =~ /^gate\//`,
    no `changes:`. Measure what a gate costs and whether pods queue. Check: a push
    runs them; a seeded clippy failure goes red.

12. **Narrow the token (M, `[human]`).** A second runner or a protected-only
    variable, so `gate/*` pods do not carry `GITLAB_PUSH_TOKEN`
    (`values.yaml:150-156` says how). Check: `env` in a gate job lacks it; a deploy
    job still pushes. Before gates become routine.

13. **`server-bench` on the Air (S).** Manual job on `rareicon-game-dist-macos`'s
    setup with `resource_group: macbook-air`, base and head in one job, report as an
    artifact. Check: two runs on one sha agree closely enough to judge a change;
    record the spread here.

14. **Soak spike (S, `[human]`).** Can the Air open a window under its runner, and
    does a soak read `assets.pak` as the art? If not, soak stays local. Check: one
    report from the Air.

15. **Harness contract (M).** Deadline, strict `done`, required `--check`, `blocked_on`
    kinds and the auto-continue. Check: `python3 -m unittest discover -s
    tools/agentic -p 'test_*.py'`, with a fake engine that hangs and one that
    answers nothing.

16. **Sandbox gaps (M).** Tracked node-modules check wrapper; loopback and temp-dir
    allowance for tests. Check: rerun `ds-vote`'s spec shape; its loopback tests pass
    inside the agent.

17. **Brief template and `SubagentStop` (S).** Extend `tools/agy/spec.md` and
    `tools/agentic/research.md`; add the hook to item 10's file. Check: a subagent
    with a dirty tree and no sha is sent back once, then allowed to stop.

18. **Research slots (S).** `AGENTIC_MAX_RESEARCH`, counted apart in `wait_for_slot`.
    Check: a unit test where 3 running builds do not hold up a research run.

19. **Raise `AGENTIC_MIN_FREE_GB` (S).** Above a measured worktree cost. Check:
    the test on the constant.

Order: 1, 2 → 3 → 4 → 5 → 6 → 7. Then 8 → 9 → 10, and 11 → 12 → 13. Items 15 to 18
can run beside those, though 8, 9, 15 and 18 all touch `harness.py` and go one at a
time. Items 3 to 5 touch `sync.sh`'s neighbourhood and `ci.yml`: do not parallelise.

## Added after the merge wave

- **Rebase before each gate.** A gate on a stale base proved nothing: an agent's
  green was against a main that had moved. Fetch, rebase, then gate.
- **Split by system.** One owner per system, named files off limits to the others,
  so a wave lands without conflicts.
- **Regenerate `.binpb` on merge.** Never resolve baked output by hand. Keep both
  sides of the mdx, then run `registry-gen` and check with `--check`.

## Open questions

1. Is up to an hour's wait acceptable against "ship on green"? Keep a manual button for an urgent cut?
2. Do agents keep pushing to main directly, as AGENTS.md says, or use draft MRs, as `worktree-pr-policy` says? The two disagree, and practice today is a third route: agents into `land-*`, then pushed. This plan works with any of them and assumes main.
3. Should plans under `docs/plans/` land straight on main, or wait for agent-roles' reviewer merge?
4. May CI push the cut to main unattended? It already pushes deploy commits, but a cut is a bigger act.
5. Is over-bumping the protocol acceptable until 1.1, when a bump will cost players a forced update?
6. Which data paths besides `crates/` count as moving the wire?
7. How many `gate/*` runs may share the node with live game servers?
8. Should a failed cut page someone, and how? A red scheduled job is otherwise unseen.
9. Can the rtk hook skip worktree-isolated agents, or get `rtk grep` fixed for one file?
10. Who corrects the stale memories named above?
