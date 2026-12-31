---
audited: 2026-12-24
status: partial
issues: [383, 140]
---

# remote workers — machines that ask the cluster for work

Tracked in [#383](https://gitlab.com/kbve/workspace/-/work_items/383). Builds on
[kbve-claude-service](../kbve-claude-service/README.md) (#140).

Decision document. No code yet. Paths are repo-relative at `ca0c9b626`.

This replaces the plan of 2026-12-16, in which the Pro started tmux sessions on
other members over SSH, the Air first. Two things changed: the GMKtec comes
first, running Windows itself, and coordination moves off the Pro.

## Why

- Every agent runs on the MacBook Pro. More machines add CPU, memory and builds
  the Pro cannot do, such as Windows. They add no Claude quota.
- What keeps workers apart lives on the Pro: skipped issues and reviewer claims
  are files in its temp directory (`devops/relay.rs` `state_dir()`), and the
  heavy-build slot is read from its tmux sessions (`devops/capacity.rs`
  `heavy_in_use()`). No other machine sees them, and a crash of the Pro stops
  everything.
- handy drives workers through tmux, which Windows does not have.

## Before the service: one machine by hand

The GMKtec has the Claude desktop app, signed in to the owner's plan, and access
to GitLab. Its Remote Control setting lets a session there be started and
steered from elsewhere; the docs do not say so for Windows in particular, so
trying it is the first thing to do. One machine that is handed one issue at a
time needs no coordinator. The service below is for more than one, or for work
nobody hands out.

Until then the machine should hold the worker token, not the owner's login: with
the owner's, a worker could push to `main` or merge as them.

## Shape

`services/agent` (`kbve-agent`, #140) is the coordinator. It already has staff
auth, a spend ledger and shared notes, and a Job builder; it has no task API
yet. That API gets two kinds of runner:

| Runner | How it gets a task |
| --- | --- |
| Cluster Job (#140) | the service creates it |
| Machine (this plan) | a small runner on the machine asks for one |

A machine only calls out, over HTTPS. Nothing connects to it, so it needs no
SSH server, no open port and no tmux.

### What the service keeps

| Thing | Rule |
| --- | --- |
| Task | queued, held, done, failed or lost; one holder at most, taken in one transaction |
| Lease | a holder checks in every minute; after 10 minutes of silence the task is `lost` and shown, and only then may it be queued again |
| Attempt | each lease has a number; a result from an older one is refused, so a machine that wakes up cannot overwrite its successor |
| Lock | by name (`proto`, `main-push`), held by a lease and freed with it |
| Heavy slot | one per machine for rareicon, rentearth and unreal, in place of one for all |
| Inbox | messages to a task, read by its runner between turns |

These are rows beside the ledger, in the same SQLite file. One replica is
enough, so there is no kilobase migration. Postgres is the move if a second
replica is ever needed.

### How agents communicate

Through the service, never with each other directly.

- To a worker: its task's inbox. A message arrives between turns, not in the
  middle of one.
- From a worker: state, a summary and questions. A question sets the task to
  waiting and reaches the owner through the master.
- "Wait for my go" is a lock. "This file is mine" is a lock.
- What an agent learned and others can use goes to the shared notes
  ([agent-memory](../agent-memory/README.md)).
- Code, reviews and decisions stay in GitLab.

A message is never an approval. Production SQL, format sign-offs, releases and
merges stay with the owner and the reviewer gate, whatever a message says.

## The runner on a machine

One loop: ask for a task that suits this machine (`windows`, `rust`, `web`),
make the worktree with `tools/agentic/harness.py`, run the engine, run the
check, send the result, clean up. The harness stays the only copy of that logic.

It takes no task while the machine is busy: a GitLab job is running, someone is
streaming, a game is running, or disk is short. On the GMKtec that is `busy` and
`problems` in the `status.json` that `tools/windows/machine` writes each minute;
each check-in carries it, so the service knows which machines can take work. The
runner only reads it: restarting Vibeshine stays with that watchdog, which needs
neither the runner nor the service.

### Secrets

The GMKtec runs GitLab jobs and is a gaming PC. `.gitlab/ci/gmktec.yml` already
keeps GitLab tokens off it. The runner keeps it that way:

- **No push token.** The runner sends a git bundle; the publish step in the
  cluster checks it, pushes `claude/<slug>` and opens the draft MR. #140 already
  splits publishing from the agent for the same reason.
- **No vendor key.** The engine goes through the service's proxy with a token
  that is worth one task's budget and dies with it (#140, item 4).
- **One machine key**, which can take tasks and report on its own, nothing else,
  and can be revoked alone.
- **Its own Windows account**, without administrator rights and apart from the
  account the GitLab runner uses, or a CI job could read the machine key.

### Windows

- Done in !1557: `tools/agentic/claims.py` locks without `fcntl` and no longer
  asks after a process with signal 0, which is Ctrl-C there. The harness and
  `tools/hooks/claim_guard.py` load, and `agentic-test-windows` tests the
  process and lock calls on the GMKtec.
- The hooks in `.claude/settings.json` go through `tools/hooks/python.sh`, which
  passes over the store's `python3` placeholder. Without a python a worker is
  refused and anyone else warned.
- Open: the machine has no `python` or `uv` on its PATH.
- Open: only those four tests run on Windows, not the harness's own suite.
- `tools/agentic/runner.py` reads the watchdog's `status.json` and takes nothing
  while it is missing or stale, starts the engine through `uv`, which must be on
  PATH, and stops its whole process tree when the lease is lost.
- Claude Code has no sandbox on Windows, so the worker's own account is the
  fence: `tools/windows/worker/account.ps1` makes it and checks it. Open: running it.
- 18 of 174 `moon.yml` files call `sh` or `bash`. Git for Windows may be enough;
  untested.
- Rust builds use their own target directory, not the CI job's `C:\b\target`:
  worktree builds poison a shared one.

### Mac

`tools/agentic/mac.py`, beside `windows.py`; `moon run agentic:mac -- <what>`.

- `busy`: why a Mac takes no task now. A process under `gitlab-runner` or
  `forgejo-runner` is a job (a shell-executor job is its `su kbve -c bash -l`
  child, seen on the Air); disk under 30 GB; `kern.memorystatus_level` under
  25%; battery power. The runner asks it before each take.
- `yield -- <cmd>` (or `--pid`): while a job runs, the worker's process tree
  is at background priority (`taskpolicy -b`, CPU and disk), lifted when the
  runner is idle. The runner starts its engine under it, so a task already
  taken does not slow the job.
- `doctor`: toolchains, every `.prototools` pin and the rust channel, the glab
  sign-in, the role pre-push hook, `.env.worker`, sleep and power.
- Worktree builds already use their own `target/` (`harness.worktree_env`),
  apart from the runner's `~/builds`.
- `tools/agentic/runner.py` (`moon run agentic:runner -- add|once|loop|list`)
  is the runner, any platform: it asks the platform's busy, takes one task,
  runs `tools/<engine>/<engine>.py run` (under `mac.py yield` on a Mac),
  checks in every minute and stops the engine if the lease is lost, then opens
  the MR. Tasks come from kbve-agent when the gitignored `.env.machine` (or
  the environment) holds `KBVE_AGENT_URL` and the machine's `KBVE_MACHINE_KEY`;
  without them, from a local queue file with the store's rules. `loop` reads
  the file again each pass, so a key put there is used without a restart.
- A worker machine runs `tools/claude` as `CLAUDE_AUTH=login`: its own Claude
  Code sign-in pays, with no `--bare`, no API key and no spend ledger. The
  default stays the API key, for work handed out from the Pro. Tried on the
  Air: `runner.py once` took a trial task and the engine answered on the login.
- `mac -- install|remove|status`: a LaunchAgent (`com.kbve.agentic.runner`)
  keeps `runner.py loop` running as `CLAUDE_AUTH=login` and
  `KBVE_AGENT_ROLE=worker`, restarted at login and when it ends; logs beside
  the queue in the agentic state directory. Installed on the Air.
- The Air joins kbve-agent as `mac-1-air`, named like the inventory
  (`win-2-gmktec`), with tags `macos rust`. Each look its runner reports
  `idle` or `busy: <reasons>` and each check-in `running <slug>`, so
  `/dashboard/agents/queue/` shows every machine online or not and why it
  takes nothing.
- Open on the Air: `.env.worker` (the owner's).

## From the dashboard

The dashboard is where work is handed out and watched; `kbve-agent` is the one
queue. No second queue (GitLab labels, a file) stands in for it.

```
/dashboard/agent/ -> dashboard-proxy (slug `agent`) -> kbve-agent <- runner.py (calls out)
```

| Piece | What | Who |
| --- | --- | --- |
| `kbve.agent.v1` proto | every route in one file, so one mirror review | drafted by a worker; owner signs `tools/git-mirror/reviewed/proto.txt` |
| Routes in `services/agent` | staff: add, list, message, cancel, requeue; machine: take, check in, ask, finish | worker |
| Runner client | `runner.py` reads the routes in place of its queue file | Mac side |
| dashboard-proxy | `Svc::Agent`, upstream, gateway match; read `DASHBOARD_VIEW`, write `DASHBOARD_MANAGE` | worker |
| Page | `docs/dashboard/agent/`: queue, machines, questions to answer | worker |
| Deploy | Dockerfile, image CI, `kube/agent` with a volume for the SQLite file, route | owner |

Machines reach it over HTTPS through the gateway on the machine routes only,
each with its own revocable key. WireGuard reaches the node and its API today,
not Services, so WireGuard-only would first need the service on `10.10.0.1`.

## Steps

1. **Harness on Windows.** The lock is done (!1557). Left: the hooks of
   `.claude/settings.json`, and the harness tests on the `gmktec` runner.
2. **Tasks in `kbve-agent`.** Take, check in, finish, lose, take again; locks and
   inbox. Tests: two takers cannot both win, and a late result is refused.
3. **Engine proxy and publish from a bundle** (#140 items 3 to 5).
4. **Deploy** (#140 item 6), reachable by machine keys only.
5. **The runner**, tried on the Pro with one harmless issue.
6. **The GMKtec**: one task at a time, Windows and Rust work first.
7. **handy uses the service** for claims, skips, locks and heavy slots, and shows
   every machine's workers. Only then may handy and machines share one queue.

Until step 7 the service hands out only issues the owner marked for it, and
handy skips those, so the two never take the same one.

The Air can join after step 6 with the same runner. It is also the arm64 CI host,
so the pause while a job runs matters there too.

## For the owner

1. **Which account pays?** Decided for machines the owner keeps for work (the
   Air) and for the GMKtec: their own Claude Code sign-in
   (`CLAUDE_AUTH=login`), which `runner.py` sets by itself on Windows. The
   GMKtec also runs CI jobs, so the worker's own Windows account keeps that
   sign-in from them. For cluster Jobs, recommended: the API key, through the
   proxy, with a cap per task and in total.
2. **May the service be reached from outside the cluster over the WireGuard
   network only?** Recommended: yes. The GMKtec is already a member.
3. **Spend cap** for machine tasks: none runs until one is set.
