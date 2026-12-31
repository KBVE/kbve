---
audited: 2026-11-26
status: not-started
issues: [105]
---

# agent-credit — cheaper headless agents per useful change

Tracked in [#105](https://gitlab.com/kbve/workspace/-/work_items/105).

Decision document. No code changes yet. Paths are repo-relative; line numbers
are at `2461f6d2`.

Data: the Claude spend ledger (57 rows, 2026-10-31, about 5.9 h) and a per-task
usage table built from the task states. Both were supplied as copies; the live
files are `.git/agentic/claude-spend.ndjson` and `.git/agentic/<slug>.json`.
No OpenRouter ledger and no stream logs (`.git/agentic/<slug>.ndjson`) were
available, so nothing below is measured per API call.

## Where things stand

### What the harness records

- One ledger row per turn or review: `{at, task, usd}` and nothing else
  (`tools/claude/claude.py:244-248`). No model, no turn number, no usage, no
  run/continue/review kind.
- The task state keeps `usage` from the last turn only; each turn overwrites it
  (`tools/agentic/harness.py:349`). `cost_usd` is summed across turns
  (`harness.py:352-353`). `drop` and the sweep delete the state
  (`harness.py:684-685`, `:745`), so the token data this plan needs disappears
  with the worktree.
- `usage` and `total_cost_usd` come from the CLI's final `result` event
  (`claude.py:221-233`). The usage is the sum over every API call in the
  `claude -p` run, not one call (inferred: a single turn reports 2.98 M cache
  reads, far beyond one context).

### Where the money went

Ledger total **$43.91**: 30 tasks $38.00, 16 reviews $5.91, probes $0.00.
26 of 30 tasks cost under $2; the median task is $0.58. Five tasks are 65% of
task spend:

| task | $ | change (squash commit) | kind |
| --- | --- | --- | --- |
| ds-listing (Opus) | 15.42 (2 rows) | 16 files, +3009 −1079 | Rust SSR + React split, `f19b3e42` |
| route-spread | 3.38 | 4 files, +272 −38 | rareicon perf |
| error-triage | 2.08 | 8 files, +970 −4 | new service code |
| rows-authz-plan | 2.01 | 1 file, +288 | plan (read-heavy) |
| kbve-hybrid-audit | 1.97 | 1 file, +242 | plan (read-heavy) |

The cheap end is tests and tooling under `tools/` with a known layout:
labels-tests $0.12 (+203), agentic-tests $0.24 (+448), engine-codex $0.20
(+385), engine-openrouter $0.21 (+395), core-tests $0.24 (+705), tools-ci
$0.12 (+84). That is $0.0003–0.0014 per changed line. Plans and rareicon perf
work run $0.007–0.011 per changed line, about 10× more. ds-listing at $0.0038
per line is not an outlier per line; it is a big change on the most expensive
model.

Per changed line is a rough proxy (inferred): a plan's value is not its line
count. The pattern still holds: cost follows how much the agent has to read
before it knows where to write, not how much it writes.

Spend with no merged result: ds-nav $0.15, ds-grid $0.62, ds-vote $0.84,
kh-kanban $1.11, $2.71 together. Each ended `failed` (usage table); the reason
(check, `done: false`, or budget) is in the states, which were not available.

The review of ds-listing (`review-mr !297`) cost $2.0066 against the default
$2 turn cap (`claude.py:20`): it almost certainly ran into the budget (inferred;
the CLI checks `--max-budget-usd` between calls, so it overshoots by up to one
call). The other 15 reviews are $0.06–0.65, median $0.24.

### Where the tokens went

Single-turn Sonnet tasks (usage table), with the re-read multiplier
cache_read ÷ cache_write, which is roughly how many later calls re-read each
token that entered the context:

| task | $ | cache_read | cache_write | output | cache_read share of tokens | re-reads |
| --- | --- | --- | --- | --- | --- | --- |
| kh-dashhome | 1.13 | 2,982,035 | 121,396 | 52,538 | 94.5% | 24.6 |
| kh-kanban | 1.11 | 2,761,517 | 126,393 | 51,974 | 94.0% | 21.8 |
| kh-graphlist | 0.64 | 1,382,894 | 80,803 | 30,193 | 92.6% | 17.1 |
| kh-report | 0.37 | 690,325 | 64,781 | 13,549 | 89.7% | 10.7 |
| kh-liveslots | 0.38 | 607,413 | 75,840 | 12,661 | 87.3% | 8.0 |
| kh-mctex | 0.25 | 478,327 | 47,490 | 8,036 | 89.6% | 10.1 |

Uncached input is 30–76 tokens per run, so caching works; the question is how
much context each call carries and how many calls there are.

Cache reads are 87–95% of tokens but not of dollars. These five clean rows fit
`cost ≈ k · (cache_read + 12.5·cache_write + 50·output)` (the 5-minute cache
ratios: read 0.1×, write 1.25×, output 5× of input) with k = $0.158–0.172 per
million, ±5% (inferred fit; the absolute k does not match a list price I could
check, see open questions). On that fit the dollar split is:

| task | cache read | cache write | output |
| --- | --- | --- | --- |
| kh-dashhome | 42% | 21% | 37% |
| kh-graphlist | 35% | 26% | 39% |
| kh-report | 32% | 37% | 31% |
| kh-mctex | 32% | 40% | 27% |
| kh-liveslots | 28% | 43% | 29% |

So each third of the bill has its own lever: reads scale with calls × context,
writes with how much enters the context, output with how much is generated.

Why reads are large: they grow with calls × average context. kh-dashhome's
context ended near its 121k of writes, so it averaged roughly 70–80k per call
over roughly 35–40 calls (inferred from the totals; the stream log would give
the exact count). Every 10k-token file read early in such a run costs
$0.02 to write and is then re-read ~25 times, another $0.04, plus its share of
pushing later calls up.

What it is **not**: AGENTS.md. It is 7,306 bytes, about 1.8k tokens. Read once
and re-read on ~37 calls that is ~68k of kh-dashhome's 2.98 M reads, 2.3%.
It is re-read on every continue, because the harness prefixes the full
preamble to continue feedback (`harness.py:301`) and the Claude preamble opens
with "Read AGENTS.md before anything else" (`claude.py:174`); the conversation
already holds it. A review asks for it twice (`claude.py:174` and
`harness.py:477`). Both are cheap to fix and save little.

What it likely is (inferred, unverified without stream logs): whole-file Reads
of the files in scope and their neighbours, and full-file Writes. ds-listing's
in-scope files were 33–779 lines before the change
(`git grep -c "" 2f500d9a^1`); `ReactListingPage.tsx` alone was 779 lines,
around 8–10k tokens per read. kh-dashhome and kh-kanban produced ~52k output
tokens each for 13 and 7 files, which reads as whole files written rather than
edited.

### Continue, `--resume` and the cache

`continue` passes `--resume <session>` (`claude.py:210-211`,
`harness.py:469`). The conversation prefix is reused only while the prompt
cache is warm. The five continued Sonnet tasks show the 5-minute TTL:

| task | gap between turn ends | turn-2 cache_write | turn-2 cache_read |
| --- | --- | --- | --- |
| kh-webmaster | 101 s | 2,968 | 153,714 |
| ds-grid | 613 s | 49,568 | 191,106 |
| ds-vote | 617 s | 48,158 | 329,800 |
| kh-auth | 1,826 s | 70,401 | 201,519 |
| kh-header | 1,882 s | 43,024 | 85,175 |

Inside 5 minutes the second turn wrote 3k new tokens; past it, the whole
conversation was written again (43–70k). The real gap is shorter than the
column (it includes turn 2's own run), but 10+ minutes is past 5 either way.
A miss on a 70k context costs about 70k × 11.5 × k ≈ $0.13 on Sonnet. 6 of the
7 continues in the ledger (with rbac-hardening at 580 s and ds-listing at
1,695 s) landed in the 5–60 minute window.

The harness runs the check after the agent ends (`harness.py:331`, timeout
1800 s, `harness.py:897`). A cold cargo build in a fresh worktree is often
longer than 5 minutes, so a `continue --with-check` after a failed check
usually starts cold even if the caller is instant (inferred). The agent's
build and the check's build also differ in `RUSTC_WRAPPER`
(`harness.py:252-253` vs `:287-288`), which may make the check rebuild rather
than reuse the agent's `target/` (inferred; not verified).

### The ledger likely double-counts continued tasks

Inferred, and the most valuable thing to verify. For every continued task the
second ledger row is close to the first row plus what the turn-2 usage would
cost on the fit above:

| task | row 1 | row 2 | row 2 − row 1 | turn-2 usage priced at k=0.158 |
| --- | --- | --- | --- | --- |
| kh-webmaster | 0.343 | 0.373 | 0.030 | 0.035 |
| kh-header | 0.192 | 0.338 | 0.146 | 0.122 |
| kh-auth | 0.527 | 0.766 | 0.239 | 0.205 |
| ds-grid | 0.224 | 0.391 | 0.167 | 0.147 |
| ds-vote | 0.323 | 0.516 | 0.193 | 0.178 |

Read as per-turn costs, kh-webmaster's second turn spent $0.37 on 154k cache
reads, 3k writes and 691 output tokens, which the fit prices at $0.035. Read
as a running session total, every row agrees. So `total_cost_usd` after
`--resume` probably includes the earlier turns of the session, and
`settle` (`claude.py:244-248`) and `turn` (`harness.py:352-353`) add it
again. If so:

- the ledger overstates by the first-turn cost of each continued task:
  $8.54 of the $43.91 (ds-listing $6.70, the six others $1.84); real spend
  ≈ $35.37;
- ds-listing cost ≈ $8.72, not $15.42;
- `--max-budget-usd` on a resumed turn (`claude.py:207-208`) is compared with
  the session total, so a continue on a session that has spent $1.80 gets
  $0.20 under the default $2 cap. That also explains how ds-listing's first
  turn could reach $6.70 only with a raised `--budget`.

The cap guard (`claude.py:154`) errs safe under this bug: it refuses work
early, it never overspends.

### Budgets and models today

- `--budget` defaults to `CLAUDE_TURN_USD` = $2 for every model, run or review
  (`claude.py:20`, `:134-140`). The total cap is $180 (`claude.py:21`).
- Model default is Sonnet (`claude.py:131`). The skill says Haiku for
  mechanical edits, Opus "only when the task is worth its price"
  (`.claude/skills/claude-headless/SKILL.md:39-40`), with no test for "worth".
- Only ds-listing is known to have run on Opus; hitch-haul was running on Opus
  with no usage yet. The ledger has no model column, so the model of every
  other row is inferred from the usage table (Sonnet for the 12 listed).
- OpenRouter free models: default `nvidia/nemotron-3-ultra-550b-a55b:free`
  (`tools/openrouter/openrouter.py:123`). A free run drops `--max-budget-usd`
  (`openrouter.py:181-185`) and records $0 (`openrouter.py:191-195`), and every
  CLI model slot is pinned to the free model so nothing falls back to a paid
  Claude (`openrouter.py:168-175`). There is no data on its pass rate.
- Codex runs on the ChatGPT login (`tools/codex/codex.py:75-85`) and records no
  cost, so it is outside this ledger.

### Context the agent gets and cannot get

- `--bare` skips CLAUDE.md discovery (`claude.py:173`). The nested context
  files `apps/rareicon/game/AGENTS.md` (10.5 KB) and `services/rows/CLAUDE.md`
  (7.4 KB) are never loaded unless the agent finds them.
- AGENTS.md tells agents to ask the graph first (`AGENTS.md:71-80`), but
  `moon run` is on the deny list (`tools/agentic/commands.json:29`), so a
  headless agent cannot run `moon run graph:ask` (`services/graph/moon.yml:49-50`)
  and has to grep and read instead. `--bare` most likely also skips the `graph`
  MCP server in `.mcp.json` (`AGENTS.md:82`) (inferred).
- Each project has a page under `docs/project/<id>.mdx` (2–8 KB, e.g.
  `discordsh-web.mdx` 3.6 KB, `rareicon.mdx` 8.3 KB). Nothing points the agent
  at it.
- The spec template (`tools/agy/spec.md`) asks for in-scope paths, the contract
  inline and a validator. It does not ask for line ranges, for what not to
  read, or for the expected validator runtime. The kh-* tasks came from a plan
  with file:line references (`docs/plans/hybrid-islands/README.md:64`,
  `:176-183`) and ran at re-read multipliers of 8–25; plan-writing tasks,
  which have to find their own lines, were the expensive ones.

## Options

### A. Fix measurement first, then tune (recommended)

Record model, kind, turn, usage and the per-turn cost delta in the ledger; fix
the resume double-count and resume budget; then change defaults with numbers.
Cost: two S items. Risk: none to runs; the ledger format grows a few fields,
which `ledger_rows` already tolerates (`claude.py:66-70` reads only `usd`
strictly). Breaks nothing.

Why first: every other decision here is made on six clean rows and an
inferred price fit. One more day of runs with this logging answers the open
questions with data, and the resume fix alone changes the "Opus cost $15"
headline to ~$8.7.

### B. Cut context per call

A context pack the harness prepends: the owning project's `docs/project` page
path, the nested AGENTS.md/CLAUDE.md on the in-scope paths, and the in-scope
files with line counts, so the agent reads slices instead of whole files.
Cost: M. Risk: a pack that is too large is paid on every call (a 3k-token pack
over 37 calls ≈ 111k cache reads ≈ $0.02 a task); it pays off if it saves one
10k-token whole-file read or two exploratory calls. Breaks nothing; opt-in by
reading the spec's "In scope" section.

Allowing `moon run graph:ask` instead would need the `moon run` deny
(`commands.json:29`) split into specific denies, because a deny prefix wins
over an allow. That widens what the agent can run, so it needs a human
decision; the harness can run `graph:ask doc` itself and inline the answer
with no new permission.

### C. Cut calls per task

Per-model turn budgets, auto-continue on a failed check while the cache is
warm, a spec template that names line ranges and the validator's runtime.
Cost: S–M each. Risk: a tighter budget ends turns early; with the resume fix a
continue picks up where it stopped, so the loss is one cache rewrite.

### D. Route by model

Free OpenRouter model for mechanical tasks with a strong check and for a first
review pass; Sonnet by default; Opus only by rule. Cost: S to document, M for
the bake-off that justifies the free tier. Risk: free models are rate-limited
and untested on this harness's tool use; a failed free run that falls back to
Sonnet costs the Sonnet run plus wall time.

### E. 1-hour prompt cache

Rejected for now. A 1-hour write costs 2× input instead of 1.25×, so every
turn's writes cost 60% more: on kh-dashhome's 121k writes that is about
121k × 7.5 × k ≈ $0.15. It only pays back when a continue lands 5–60 minutes
later: one avoided rewrite is ≈ $0.09–0.13. Only 7 of 30 tasks were continued
(6 in that window), so the expected saving per task is ~$0.02 against ~$0.09
extra. Auto-continue (C) gets the warm-cache benefit for the common case, a
failed check, without paying the premium on every turn. Revisit if continued
tasks pass ~70% of runs.

**Recommendation: A, then C and B, with D as the documented rule.** A is
cheap and changes what the other numbers mean. C and B attack the two biggest
dollar shares (cache reads and writes); D stops the single biggest line item,
an Opus run on work Sonnet might have done, from being a judgment call.

### Model-selection rule

To go in `.claude/skills/claude-headless/SKILL.md` (work item 8):

1. **Free OpenRouter** when the change is mechanical and the check proves it
   completely: tests added beside existing ones, a `ci.yml` job, a rename, a
   data-file edit. The cheapest Sonnet tasks in the ledger are this shape
   (labels-tests $0.12, tools-ci $0.12). Only after the bake-off (item 9)
   shows it passes; until then, Haiku in this slot.
2. **Sonnet** by default: a feature or fix inside one project with a spec
   that names files and lines. Most tasks here were Sonnet and under $1.50.
3. **Opus** only when one of these holds, and say which in the run's subject
   or spec:
   - the change spans two languages or layers with design latitude (server
     render and client islands, as ds-listing did), or more than ~1,000
     changed lines; or
   - the same spec failed its check on Sonnet twice (escalate with
     `continue --model`, which reuses the worktree; the conversation is
     model-bound, so expect one cache rewrite).
   Give Opus an explicit `--budget`; the default is sized for Sonnet.
4. **Reviews** on Sonnet with a budget scaled to the diff (item 4); a free
   model may take the first pass on small diffs once item 9 shows its
   findings hold.
5. **Plans and audits** (read-heavy, $2 each here) on Sonnet with a context
   pack (item 6); not Opus, since their cost is reading, and Opus reads at a
   higher price per token.

## Work list

1. **Ledger rows carry model, kind, turn and usage** (S).
   `tools/claude/claude.py:241-248`, `tools/openrouter/openrouter.py:194-207`,
   `tools/agentic/harness.py:311` and `:494` (pass what `settle` needs), and
   `spend_report` (`claude.py:85-103`) to total by model and by kind.
   Row: `{at, task, kind: run|continue|review, model, turn, usd, usage}`.
   Old rows without the fields still count (`ledger_rows` keys on `usd` only).
   Check: `python3 -m unittest discover -s tools/agentic -p 'test_*.py'` with
   new cases beside `test_totals_and_task_order` (`test_harness.py:736`).

2. **A resumed turn records its own cost, and its budget is on top of what the
   session spent** (S; needs one human-run live check). Store the session's
   last reported `total_cost_usd` in the state; on a turn with a
   conversation, `settle` and `turn` record `cost − prior` (floor 0), and
   `command` passes `--max-budget-usd prior + budget`.
   Files: `harness.py:292-360`, `claude.py:176-215`, `:241-248`; OpenRouter
   inherits it. First confirm the double-count: one two-turn Sonnet task with
   a tiny spec, then compare both ledger rows against each turn's `result`
   usage in `.git/agentic/<slug>.ndjson`. Check: unit tests feeding two
   `result` events through `turn` with a fake stream; the live run (~$0.10)
   is the human step.

3. **A continue does not re-read AGENTS.md** (S).
   `harness.preamble` (`harness.py:118-131`) takes whether the turn resumes;
   `Claude.preamble` (`claude.py:172-174`) returns "" then, since the
   conversation already holds it. Drop the second "Read AGENTS.md" from the
   review prompt (`harness.py:477`). Check: unittest next to
   `test_claude_starts_with_agents_line` (`test_harness.py:675`).

4. **Turn budget defaults per model and per kind** (S; numbers need a human
   decision). `claude.py:20`, `:134-140`: `--budget` defaults to None and
   resolves to `CLAUDE_TURN_USD` if set, else Haiku $0.50, Sonnet $1.50,
   Opus $8. A review gets $0.50 plus $0.50 per 1,000 diff lines, capped at
   $3 (!297 at 4,088 lines hit $2; the median review is $0.24). Observed
   Sonnet task turns max out at $1.13, so $1.50 cuts none of them. Depends on
   item 2, or a resumed turn's budget is starved. Check: unittest on the
   resolved `--max-budget-usd` per model and per diff size.

5. **Auto-continue on a failed check while the cache is warm** (M).
   `run --retries N` (default 0): after `turn` returns with a failed check,
   call the `continue_` path with `--with-check` at once. The gap is then the
   check's runtime, so a check under 5 minutes resumes warm. Files:
   `harness.py:375-435`, `:444-469`, `:907-926`. Stop when the check passes,
   the agent says `done: false` with `blocked_on`, or the retries or the total
   cap run out. Check: unittest with stubbed `stream` and `run_check` showing
   one retry and its feedback carrying the check tail.

6. **A context pack for the files in scope** (M). The harness reads the
   spec's `## In scope` paths (the template already has the section,
   `tools/agy/spec.md:7-12`) and prepends: each path's line count; the
   nearest nested `AGENTS.md`/`CLAUDE.md` path; the owning project's
   `docs/project/<id>.mdx` path. Paths and counts only, not contents, so the
   pack stays under ~1k tokens and the agent reads what it needs by slice.
   Files: `harness.py:118-131`, `:232-237`, a helper beside them. Check:
   unittest on a fixture spec; then rerun one past kh-* spec and compare
   cache_read with the table above (human, ~$0.40).

7. **The spec template asks for what cuts exploration** (S).
   `tools/agy/spec.md`: under In scope, line ranges to read
   (`path:120-180`), a "Do not read" line for large neighbours, the
   validator's expected runtime, and "edit existing files with Edit, do not
   rewrite them with Write". Mirror it in
   `.claude/skills/claude-headless/SKILL.md:38-40`. Check: none beyond
   review; it is prose.

8. **The model-selection rule goes in the skill** (S).
   `.claude/skills/claude-headless/SKILL.md:39-40` replaced with the rule
   above. Check: review.

9. **A bake-off for the free OpenRouter model** (M; needs a human to run and
   judge). Rerun three cheap past specs (labels-tests, tools-ci, kh-harness)
   through `tools/openrouter/openrouter.py run` with the same `--check`.
   Record pass/fail, turns and wall time in this plan. It decides whether
   rule 1 says "free" or "Haiku". Check: the three checks themselves.

10. **Let agents ask the graph** (S; needs a human decision on permissions).
    Either replace the `moon run` deny (`commands.json:29`) with denies for
    the tasks that write (`moon run version-sync:sync`, …) and allow
    `moon run graph:ask`, or have the harness run
    `graph:ask doc <in-scope path>` once and inline the answer in the item 6
    pack. The second widens nothing. Check: unittest on the generated
    permission list or pack.

## Open questions

- What are the per-token prices of `claude-sonnet-5-5`, `claude-opus-5-5`
  and `claude-haiku-5-5`? The fit implies ~$0.16/M cache reads on Sonnet,
  which matches no list price I could check.
- Does `claude -p --resume` report `total_cost_usd` for the whole session?
  (Item 2's live check answers it.)
- Why did ds-nav, ds-grid, ds-vote and kh-kanban fail: check, `done: false`,
  or budget?
- What budget did ds-listing run with, and how many API calls did each turn
  make? (Its state and stream log.)
- Does the claude CLI expose the 1-hour cache TTL as a flag or env var, in
  case continued tasks become common?
- Does the check rebuild from scratch because its `RUSTC_WRAPPER` differs from
  the agent's (`harness.py:252-253` vs `:287-288`)?
- Is widening the allow list to `moon run graph:ask` acceptable, or should
  the harness inline its answer instead (item 10)?
