---
audited: 2026-12-01
status: partial
issues: [103]
---

# agent roles — workers, reviewers and who merges

Tracked in [#103](https://gitlab.com/kbve/workspace/-/work_items/103).

Decision document for GitLab issue #4. What has landed is under
[Landed](#landed); #103 is the live run that proves it. Paths are
repo-relative. Facts marked *(inferred)* were not read from this repo; verify
them in the GitLab UI before relying on them.

## Landed

- D.1: `mr-gate` runs on every MR event with no `changes:`
  (`.gitlab/ci/gate.yml:9-31`), so a docs-only MR gets a pipeline.
- A2, as two bots `agent-worker` and `agent-reviewer`, not per engine. `mr`
  pushes and opens the MR as the worker when `.env.worker` holds
  `GITLAB_TOKEN`; without it, it pushes as the caller and says so
  (`tools/agentic/harness.py:1161-1186`).
- `review-mr` refuses the engine's own branch unless `--self`
  (`harness.py:772-777`). `--post` posts through the API as the reviewer, with
  a marker carrying engine, head sha and finding count (`harness.py:802-807`,
  `860-861`).
- `merge` (`harness.py:872-936`) merges as the reviewer only when the MR
  targets `main`, was not opened by the reviewer, its pipeline passed on the
  head sha, the task's check passed on it, and the reviewer posted a clean
  marker on that sha from an engine other than the branch's (`wt/*` counts as
  claude). The merge is pinned to that sha. This replaces E's path-class gate
  with a cross-engine one.
- `tools/hooks/pre-push` and `claude_guard.py`, listed below as out of scope.
- Not done: labels (C, items 5 and 8), `--approve` (item 6), the path classes
  of E. Branch protection and MR settings (item 2) are not readable from the
  repo.

## Where things stood before #4

- Every agent pushes as the one `kbve` account (issue #4). GitLab cannot tell a
  worker, a reviewer and the owner apart, so "only the owner merges" is
  instruction, not a lock. The harness's own check is a branch-name prefix
  (`review_mr` in `tools/agentic/harness.py`), which an agent controls.
- `mr` pushes the branch with `-o ci.skip`, then `glab mr create --draft
  --squash-before-merge --remove-source-branch`. It sets no labels. `mr_body`
  ends with "the agent's claims are not verified".
- `review-mr` fetches the MR, reviews `base_sha..head_sha`, and with `--post`
  posts one `glab mr note`. It does not label, approve or merge, and the note
  does not record which sha it reviewed.
- Agents inside a run cannot call `glab` at all: `glab`, `git push` and
  `git commit` are in the deny list (`tools/agentic/commands.json`). Only the
  harness process, outside the agent, talks to GitLab. That is the right place to
  enforce roles.
- Labels exist for `agent::agy|claude|human` and `status::needs-review|
  changes-requested|approved|blocked` (`tools/labels/labels.toml:119-155`). Nothing
  applies them. There is no `risk::` scope.
- Pipeline creation is gated by `workflow:rules` (`.gitlab-ci.yml:73-109`): MR
  events always create one, but jobs are per-project `ci.yml` files whose rules
  use `changes:` (for example `tools/agentic/ci.yml`, `agentic-test`). An MR whose
  paths match no job's `changes` has **no jobs**, so GitLab creates no pipeline
  and `head_pipeline` is null. This is the empty-pipeline trap: "no failed
  pipeline" reads as "green", and with *Pipelines must succeed* on, an MR with no
  pipeline is mergeable *(inferred)*. A docs-only MR is exactly the case that
  hits it.
- Auto mode blocks an agent approving or merging its own MR (per the task
  brief); that is a client-side block, not a GitLab one.
- GitLab Free *(inferred)*: protected branches with role-based push/merge are
  available; optional MR approvals (the Approve button) exist, but approval
  *rules*, "prevent approval by author", "remove approvals on new commits" and
  CODEOWNERS enforcement are Premium; scoped-label exclusivity is Premium.
  Project/group access tokens on gitlab.com Free are restricted. Confirm at
  Settings → Access tokens.

## Options

### A. Identities

1. **One account (today).** Free, and useless as a lock. Reject.
2. **Two bot identities via project access tokens** (`kbve-worker` Developer,
   `kbve-reviewer` Maintainer). Cleanest: bot users take no seat on Free *(inferred)*
   and tokens expire and rotate. Risk: if gitlab.com restricts them on this
   namespace, it is a dead end. Check first.
3. **Two ordinary user accounts** (`kbve-worker`, `kbve-reviewer`) with personal
   access tokens, added to the project by role. Works on any tier. Cost: two
   extra human-style accounts (check the ToS on machine accounts), PATs are only
   `api`-scoped *(inferred)*, so the reviewer token can do anything a Maintainer can.
4. **Per-engine identities** (agy, claude as separate users). Gives a real
   "agy reviewed claude" trail, which is what issue #4 asks for, but triples the
   tokens. Defer: put the engine in the `agent::*` label and the note header.

**Recommend 2, fall back to 3,** two identities (worker, reviewer), not per engine.
The lock that matters is Developer vs Maintainer on a protected `main`; engine
provenance is a label.

### B. What each role may do

| Action | Worker (Developer) | Reviewer (Maintainer) | Human |
| --- | --- | --- | --- |
| push `agy/*`, `wt/*`, `claude/*` | yes | yes (own fixes only) | yes |
| push / force-push `main`, push `*@*` tags | no (protected) | no | yes |
| open draft MR, push to its own MR | yes | no | yes |
| comment, set `status::` labels | `needs-review` only | all `status::` | all |
| mark ready, approve | no (approve is unreliable for a Developer author) | approve, never its own MR | yes |
| merge | no | only the low-risk classes below, via the harness | any |
| edit settings, tokens, labels.toml | no | no | yes |

Rules that make this hold: protect `main` as push *No one*, merge *Maintainers*;
protect `*@*` tags as create *Maintainers* with the reviewer *not* able to — the
reviewer is a Maintainer, so release tags need one more step: set tag protection
to *Owners*-only *(inferred; role "Owner" is not grantable to a bot, so the human
keeps it)*. Reviewer cannot merge its own MR: it never opens one (it pushes fixes
to a branch and the worker identity opens the MR, or the human merges).

### C. Labels as state

GitLab Free has no scoped-label exclusivity, so **the harness is the single
writer** and sets labels with one `PUT /merge_requests/:iid` carrying both
`add_labels` and `remove_labels`, never separate calls (two calls race and
leave two `status::` labels). A humane reader treats several `status::` labels as
`status::blocked`.

| Event | Done by | Labels afterwards |
| --- | --- | --- |
| `mr` creates the MR | worker | `agent::<engine>`, `status::needs-review` |
| worker pushes again | worker | `status::needs-review` (resets approved/changes-requested) |
| `review-mr --post`, findings | reviewer | `status::changes-requested` |
| `review-mr --post`, none, class not low-risk | reviewer | `status::approved` (human merges) |
| `review-mr --post`, none, low-risk, green | reviewer | `status::approved`, then `merge` |
| anything stuck | either | `status::blocked` plus a note saying why |

Because Free cannot drop approvals on a new commit, **the label is a hint, the sha
is the truth**: the review note carries `reviewed-sha: <head_sha>`, and `merge`
refuses unless the newest note by the reviewer identity names the current head.

### D. The empty-pipeline trap

Fix both ends.

1. **Make the pipeline never empty.** Add one always-on MR job, `mr-sanity`, in
   `.gitlab/ci/templates.yml` or a new `tools/agentic/ci.yml` entry with
   `rules: - if: $CI_PIPELINE_SOURCE == 'merge_request_event'` and no `changes:`.
   It does something cheap and true (reject conflict markers, check the title
   prefix). With it every MR has a real pipeline, so *Pipelines must succeed* is
   enforced by GitLab and not by hope.
2. **Make the reviewer read "green" positively.** `merge` requires
   `head_pipeline.status == "success"`, `head_pipeline.sha == diff_refs.head_sha`
   and at least one job. `null`, `skipped`, `manual`, `canceled`, `running` and
   `pending` all mean *wait or stop*, never pass. `canceled` is real here:
   `auto_cancel on_new_commit` cancels the superseded pipeline
   (`.gitlab-ci.yml:76-77`).

`mr`'s `-o ci.skip` on the first push (`harness.py:1228-1241`) is fine: the MR
event creates the pipeline. Do not extend `ci.skip` to later pushes.

### E. Merging low-risk classes on Free

There is no server-side way to say "this token may merge only docs": no
CODEOWNERS enforcement, no approval rules, and a Maintainer token can merge
anything the pipeline allows. So the gate is **a client-side check run by the
only holder of the Maintainer token**, over server-supplied data:

- class comes from `GET /merge_requests/:iid/changes` (the real diff paths), not
  from the title, the labels or the agent's claim;
- **docs-only** = every path under `docs/` or matching `*.md`, and none under
  `.claude/`, `AGENTS.md`, `.gitlab*`, `kube/`, `tools/`;
- **tests-only** = every path is a test file by name (`test_*.py`, `*_test.rs`,
  `tests/**`, `*.test.ts`), with no edit under `src/` and no `Cargo.toml`/lockfile
  change. Rust `#[cfg(test)]` in a `src/` file is *not* tests-only: it is
  indistinguishable from code by path;
- anything else, or any path in the deny set, is human-merge. Default is human.

Merge conditions, all required: class is low-risk; green per D.2;
`status::approved` and a `reviewed-sha` note by the reviewer identity at the
current head; MR author is not the reviewer (compare user ids, not branch
prefixes); no unresolved discussions; not draft (the reviewer marks it ready
itself, after the checks pass); `glab mr merge --sha <head_sha> --squash
--remove-source-branch` so a push between check and merge fails the merge.

Residual risk, stated plainly: a prompt-injected reviewer *process* that is
handed the Maintainer token can still merge anything. Mitigate by keeping the token
only in the harness (never in the agent's environment: `check_env` drops
tokens from the check, and `agent_env` and `worker_identity` drop
`KBVE_REVIEWER_TOKEN` from the agent's turn and the worker's push), by expiring
it in 30 days, and by keeping `glab` in the deny list. The class check is a guard against mistakes, not against a
compromised harness.

**Recommendation:** options A2/A3 (two identities), C (harness sole writer),
D (sanity job and positive green), E (class-gated merge, human for the rest).

## Work list

1. **Human: confirm tier limits and create identities.** Settings → Access
   tokens: can a project access token with role Developer/Maintainer be made?
   If so create `kbve-worker` (Developer, `api`, 30 d) and `kbve-reviewer`
   (Maintainer, `api`, 30 d); if not, two users with PATs. Store as
   `GITLAB_TOKEN_WORKER`/`GITLAB_TOKEN_REVIEWER` where the harness runs. Proof:
   `glab auth status` for each, run by the owner. **S, human.**
2. **Human: protect `main` and tags.** Settings → Repository → Protected
   branches: `main`, allowed to push *No one*, allowed to merge *Maintainers*,
   force push off. Protected tags `*@*`: create *Owner/Maintainers* as the
   token allows. Settings → Merge requests: *Pipelines must succeed* on, *All
   threads must be resolved* on, *Squash* encourage, *Delete source branch* on,
   *Skipped pipelines are considered successful* **off**. Check that CI jobs and
   release flows pushing to `main` have a bot that is allowed (list them first
   with `git grep -n "push.*main\|CI_JOB_TOKEN" -- .gitlab .gitlab-ci.yml '*/ci.yml'`).
   **S, human.**
3. **`mr-sanity` job.** Files: `.gitlab/ci/templates.yml` or `tools/agentic/ci.yml`.
   Always-on MR rule, no `changes`. Proof: open a docs-only MR and see a pipeline
   with one job (`glab ci status`, caller); `git diff` shows the rule has no
   `changes:`. **S.**
4. **Identity in the harness.** `tools/agentic/harness.py`: a `gl(role, *args)`
   wrapper that sets `GITLAB_TOKEN` from the role's variable and calls `glab`;
   `mr` uses `worker`, `review-mr`/`merge` use `reviewer`. Replace the
   branch-prefix check at `:540` with an author-id comparison from `mr_view`.
   Fail closed when the role's token is unset. Proof: `python3 -m unittest
   discover -s tools/agentic -p 'test_*.py'` (caller; add tests for role
   selection and fail-closed). **M.**
5. **Label writer.** `harness.py`: `set_status(iid, status)` = one API call with
   `add_labels`/`remove_labels` for every other `status::` value. `mr` applies
   `agent::<engine>` + `status::needs-review` on create and on re-push;
   `review-mr --post` sets `changes-requested`/`approved`. The review note gains
   a `reviewed-sha:` line in `review_note` (`:524`). Proof: unit test on the
   argument list, then one real MR. **M.**
6. **`review-mr --approve`.** Approve (`glab mr approve --sha`) only when there
   are no findings and the reviewer is not the author. Free has the button but
   not the rule, so this is a record, not a gate. **S.**
7. **`merge` command with class gate.** `harness.py`: `merge iid`: loads MR and
   changes, classifies (E), checks D.2 and the sha-note rule, undrafts, runs
   `glab mr merge --sha ... --squash --remove-source-branch`; refuses with the
   reason otherwise. Classifier is a pure function with a table test:
   docs-only, tests-only, mixed, `AGENTS.md`, `.claude/`, `Cargo.lock`, renames
   (use both old and new paths). Proof: the unit tests above. **M.**
8. **Sync labels.** Add `risk::docs`, `risk::tests`, `risk::other` to
   `tools/labels/labels.toml` if the owner wants the class visible; apply it in
   `merge`. Proof: `python3 -m unittest discover -s tools/labels` (caller). **S,
   optional.**
9. **Document it.** AGENTS.md section (roles, who merges, never self-approve) and
   update `.claude/skills/agy/SKILL.md` and `claude-headless/SKILL.md` commands.
   Pre-push hook and PreToolUse hook from issue #4 layer 2 are **out of scope** here;
   with item 2 done they only catch honest mistakes. **S.**

Order: 1, 2 (human) → 3 → 4 → 5 → 6, 7 → 9. Items 4-7 touch one file; do them
sequentially, not in parallel.

## Open questions

1. Are project access tokens usable on this gitlab.com namespace's tier, or must the bots be ordinary users?
2. May the owner hold two extra machine accounts under GitLab's ToS?
3. Should agy review claude's MRs and the reverse (cross-review), or one reviewer identity for all? This plan gives one identity and records the engine in a label.
4. Is docs-only/tests-only the right initial set, and is `AGENTS.md`/`.claude/` correctly treated as high-risk?
5. Which existing CI jobs or release flows push to `main`, and which identity do they use under protection?
6. Who creates release `*@*` tags once `main` is protected: the owner only?
7. Is a 30-day token expiry acceptable, with the owner rotating, or should it be longer?
8. Should the reviewer be allowed to push small fixes to `main` (issue #4) or only via a worker MR? This plan says only via MR.
