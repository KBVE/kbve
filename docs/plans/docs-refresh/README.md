---
audited: 2026-11-26
status: partial
issues: [145]
---

# docs/ — keeping the published pages true to the code

Tracked in [#145](https://gitlab.com/kbve/workspace/-/work_items/145).

Plan for an agent loop that rewrites one drifted page per MR. Paths are
repo-relative. "Inferred" marks anything not read directly.

Landed: the claim checker (item 2), the census (item 3), wave 1 (item 6), wave 2
(item 7), the CI job (item 11), the `kbve-registry` CI job (item 12) and the
research route. Out-of-tree project pages are `status: archived`, which the
checker reads as a record of where the code was. Open: items 8 and 9. The
measurements and line numbers in §1 are the audit at `6e8c5fdd`; `census.md`
has today's, from `moon run docs-claims:census`.

## 1. Where things stand

### What is in docs/

7952 files. The site renders 37 sections, listed in
`apps/kbve/web/src/lib/external-docs.mjs:1-41`. Anything not on that list
(`plans`, `superpowers`, `skills`, `arcade`, `palworld`, `market`, `store`,
`grounddb`, `habitatdb`, `dialoguedb`) is read by code or agents but not
published as a route. Some pages inside rendered sections are dropped by
`IGNORE` (`external-docs.mjs:46-72`), for example `dashboard/argo/**`.

| Area | Pages | Kind | What checks it |
| --- | ---: | --- | --- |
| `osrs/` | 4074 | generated item records (`osrs:` frontmatter, `mdx_version`) | `OSRSExtendedSchema` (`content.config.ts:162`) |
| `mc/` | 2216 | generated records ("auto-generated" in the description, e.g. `mc/enchants/loyalty.mdx:5`) | `mc_*` schemas (`content.config.ts:163-168`) |
| `itemdb/` `npcdb/` `mapdb/`(+`factions/`) `professiondb/` `spelldb/` `callingdb/` `statusdb/` `grounddb/` `habitatdb/` `dialoguedb/` | 371 / 151 / 125 / 94 / 9 / 6 / 3 / 5 / 4 / 14 | game data rows, baked into `.binpb` | `kbve-registry` (`crates/kbve-registry/moon.yml:25-63`; drift test `src/lib.rs:225`) **and** the site's Zod schemas (`content.config.ts:78-150`) |
| `questdb/` `tiledb/` `abilitydb/` | 11 / 17 / 4 | game data rows, site-only | `IQuestSchema`, `ITileSchema` (`content.config.ts:86-92,144-150`) |
| `journal/` | 367 | dated entries | `date`/`tags` fields (`content.config.ts:194-198`) |
| `project/` | 140 | hand-written prose under machine-read frontmatter | `ProjectSchemaWithEngine` (`content.config.ts:70-76`, `apps/kbve/web/src/data/ci/project-schema.ts:11`); semver on `version` (`packages/proto-zod/src/ci_registry-schema.ts:403`); version-sync reads and writes it (`tools/version-sync/sync.sh:80,195`); `check-manifests` checks `ports:`/`ssh_host_key:` against `kube/` (`tools/version-sync/check-manifests.sh:64-66`) |
| `stock/` | 96 | ticker metadata plus prose | inline `stock:` schema (`content.config.ts:173-188`) |
| `application/` | 44 | hand-written tool guides, 1.3 MB (javascript.mdx alone is 119 KB) | none past Starlight's base schema |
| `dashboard/` | 41 | component shells, plus 8 frozen "daily auto-generated" reports (`report.mdx:4`, `releases.mdx:4`) | none |
| `plans/` `superpowers/` | 35 / 12 | decision records | none (not rendered) |
| `legal/` | 16 | licences, ToS, privacy (`tos.mdx:60`: TermsFeed-generated) | none |
| `guides/` `gdd/` `theory/` `music/` `arcade/` `gaming/` and the rest | 4 / 7 / 9 / 11 / 9 / 6 / ~60 | hand-written prose | none |

The checks that exist:

- `moon run kbve-web:sync` (`apps/kbve/web/moon.yml:32-43`) is `astro sync`, which validates every collection's frontmatter. CI runs it on any `docs/**` MR (`apps/kbve/web/ci.yml:5-29`). It checks frontmatter only: nothing validates body text or internal links (no link validator in `astro.config.mjs` or `package.json`).
- `moon run kbve-registry:check` (`crates/kbve-registry/moon.yml:59-63`) fails if the baked `.binpb` is behind the rows. **No CI job runs it, or the crate's tests, when only a `docs/*db` row changes.** There is no `crates/kbve-registry/ci.yml`, and the only rule naming the crate is `crates/rareicon_world/ci.yml:10`, which watches the crate's own files, not `docs/`. (Inferred from grep. A global job I missed would change this.)
- `moon run version-sync:check-manifests` runs in CI (`tools/version-sync/ci.yml:40-56`).

### Who reads which pages

No traffic data flows into the repo (`docs/plans/seo/seo-sem-lighthouse.md:38-40`). Readership below is by consumer, which is a proxy:

- **Project pages are read by agents and tools, not only people.** `graph:ask doc` returns a project's `docs/project` page (AGENTS.md, "Asking the graph"; `services/graph/kbve_graph/projects.py:51-57`). version-sync treats the page as the release index (`sync.sh:39-45`). `Head.astro:156-163` turns `source_path` into a `codeRepository` link to `gitlab.com/kbve/workspace/-/tree/main/<source_path>`.
- `guides/` is the site's front door (getting-started).
- `application/` is long-tail tutorial traffic. Only 14 of its 44 pages name repo code at all (by `rg` for `crates/|apps/|services/|packages/|kube/|moon run|nx run`).

### Drift, measured read-only

The docs tree came from `github.com/KBVE/kbve` on 2026-09-17 (`6499c221`), plus `osrs`/`mc`/`crypto`/`abilitydb` on 2026-10-02 (`c14c6e04`) (`docs/README.md`). Since `6499c221`, only 10 of about 120 hand-written pages in `application`, `guides`, `gdd`, `dashboard`, `skills`, `theory`, `arcade`, `rareicon`, `legal`, `api` and `advanced` have had a commit (`git log --name-only 6499c221..HEAD`). Meanwhile the code moved: Nx → moon, GitHub Actions → GitLab CI, ghcr → `registry.gitlab.com`, `apps/kube` → `kube/`, nested projects → one-segment tiers.

**Page dates lie for project pages.** Every release commit edits `version:`, so `git log -1 -- docs/project/rows.mdx` is 2026-10-29, the same day as the code, while the prose was last touched in `f3b49b60` (2026-10-07). A drift check has to look at body changes, not commit dates.

Project pages (140):

- 66 of the 129 that declare `source_path` name a directory not in this tree: `packages/unreal/*`, `packages/docker/*`, `packages/npm/*`, `apps/agones/*`, `apps/mc*`, `apps/chuckrpg/*`, `apps/cryptothrone*`, `apps/rentearth/*`, `apps/rareicon/{api,unity,unreal}`, `apps/herbmail/game`, `apps/kbve/astro-kbve` and others. Each one publishes a dead `codeRepository` link (`Head.astro:161-163`). `projects.py:47-50` already works around the stale paths.
- 108 link into `github.com/KBVE/kbve/tree|blob`. That includes pages for crates that do live here: `kbve-crate.mdx:43` points at `packages/rust/kbve` (the crate is at `crates/kbve`), and `bevy-tasker-crate.mdx:46` is the same case. Only 4 link the GitLab tree.
- Frontmatter was migrated but prose was not. Example: `jobboard.mdx` frontmatter says `image: registry.gitlab.com/kbve/workspace/jobboard`, while the body says nx `project.json` (`:305`), `moon run jobboard:container` (`:308`; `apps/jobboard/moon.yml` has no such task), `.github/ci-dispatch-manifest.json`, `ci-docker.yml` and `ghcr.io` (`:338`).
- `kubectl.mdx:175` names `kube/agones/factorio/manifests/rotation-cronjob.yaml`. That file never existed in this repo; the rotator is `rotation-deployment.yaml`. `:184,194` name the GitHub registry's `kubectl`, but every manifest runs `registry.gitlab.com/kbve/workspace/kubectl:0.1.13` (e.g. `rotation-deployment.yaml:39`). A human fixed this page on 2026-10-29 (`4544f94a`) and missed both.
- `iot-edge-worker.mdx:141` describes a `project.json` Nx lint target. `services/iot` has `moon.yml` with `lint`/`check`.
- Moon task claims: `python-kbve.mdx:87-89` uses `python-kbve:*`, but the project id is `kbve-py` (inferred from the directory name; `.moon/workspace.yml:107-131` does not rename it). `fudster.mdx:91-93` uses `python-fudster:*`, and that project is not in this tree. `unity-rareicon.mdx:174` and `unreal-chuck-beta.mdx:166` use `astro-kbve:sync-ci-manifest`, a project that does not exist.
- Accurate on spot-check: `rows.mdx:147` (image and manifest path), `graph.mdx` (its `moon run graph:test|graph|ask` match `services/graph/moon.yml:27,40,49`), `discordsh-web.mdx:74`, and the `kbve-crate.mdx:31` feature list against `crates/kbve/Cargo.toml:13-21`.

Hand-written prose outside `project/`:

- `guides/getting-started.mdx`: 3 of its 5 code claims are wrong. `:5` says Nx, `:145` clones `github.com/KBVE/kbve.git`, and `:192` tells readers to run `pnpm clean`, which root `package.json` does not define. `:163` `moon run kbve-web:dev` is right (`apps/kbve/web/moon.yml:68`).
- `application/rust.mdx`: `:552` says Bevy 0.18 and `apps/arcade/isometric`; the workspace is on `bevy = '0.20.1'` (`Cargo.toml:84`) and the path is gone. `:797` uses `moon run q:build-mac`, which `crates/q/moon.yml` does not define. `:837-860` use `astro-memes` and `apps/memes/axum-memes`, neither of which exists.
- `application/git.mdx`: `:311,369` `.github/actions`, `:1434-1458` describe Nx `project.json`, `:1447` `q:build-mac`, `:1521,1578` `.github/ci-dispatch-manifest.json`. There is no `.github/` in this tree.
- `application/argocd.mdx`: `:174,186` say `apps/kube`; `:178` links `/dashboard/argo/`, which `external-docs.mjs:51` excludes from the build.
- `application/windmill.mdx:284`: `.github/workflows/deploy.yml`. Its `moon run windmill:ship` is real (`services/windmill/moon.yml:131`).
- `application/kubernetes.mdx` was edited 6 times since migration and is mostly right: 10 of the 11 `kube/` paths I checked exist. `:803,849,873` name `tools/kube/ns-audit.sh`, which is not in the tree.
- `skills/agent-issue-workflow.mdx` (not rendered) gives six `moon run agent-issues:*` commands (`:524-527,610-611`) for a project that does not exist. Read further, it is a design (`:1319` "Register the `agent-issues` Moon project"), not a stale reference. The page never says the tool was never built.
- `dashboard/report.mdx`, `releases.mdx`, `ci-health.mdx`, `security.mdx`, `deps.mdx` (and siblings) call themselves daily auto-generated. They have not changed since `6499c221`, no generator exists in this repo (`git grep` finds none outside `docs/`), and they are still published. `report.mdx` lists 29 paths such as `packages/npm/devops/...` and `apps/kbve/astro-kbve/...`.

**Estimated drift rate.** Of 14 hand-written pages whose body I checked against code, 10 have at least one wrong claim; rows, graph, discordsh-web and kbve-crate are the exceptions. Counting stale source links as well, nearly every project page drifts (108/140 link the old tree). This is a sample, not a census. The source-path and GitHub-link counts are full counts.

### The agent route

`<engine>.py research` is in `tools/agentic/harness.py`, and its brief for an existing page is `tools/agentic/research.md`. `run` takes `--check`, a command the harness runs outside the agent, and that is where the content checks plug in. Engines spend against a ledger (`tools/claude/claude.py`, `spend`). The ledger is outside the tree, so the token figures below are not calibrated against it.

## 2. Options

**A. Agent rewrites whole pages, one per MR, ranked (the brief's loop).**
It fixes prose as well as paths, and each MR is small and reviewable. Cost: the most tokens, and on a 40-120 KB page a full rewrite is a large diff that buries the few lines that were wrong. Risk: a fluent rewrite can bring in new wrong claims. The only automatic check, `astro sync`, sees frontmatter and not prose. Breaks: nothing in code, but it races release commits on `project/` frontmatter (rows saw 3 releases in 2026-10-28..29).

**B. Mechanical sweeps by class first (links, `nx run` → moon, ghcr → GitLab), then A for what remains.**
Cheap and uniform. It shrinks every later per-page MR. Risk: a class rule is wrong for some pages. `discordsh-web.mdx:74` really does run ghcr, and the 66 pages for code that stayed in KBVE/kbve should keep a GitHub link. So each sweep needs a per-page exception list, and that exception list is itself the human decision in work item 1.

**C. Claim checker first, then A driven by its findings.**
A small script lists, per hand-written page, every repo path in backticks or links, every `moon run p:t`, and every old-repo URL, and resolves them against the tree (`git ls-files`, moon.yml task keys plus the inherited `build`/`test`/`lint` from `.moon/tasks/rust.yml`). Cost: one M-sized tool. Gains: (1) the drift census becomes a command instead of a sample; (2) it is the `--check` an agent MR must pass, which covers the gap that `astro sync` cannot see prose; (3) it tells a large page which sections to touch, so a 84 KB `git.mdx` gets a section edit, not a rewrite; (4) run in CI on `docs/**`, it stops new drift. Risk: false positives on paths that are examples, not claims. Mitigation: a per-page allowlist comment and a baseline file.

**Recommend C, then A, with B's link sweep only after the owner decides the fate of the out-of-tree project pages.** A without C has no check that sees what it changes. B before that decision would rewrite 66 pages twice.

Design decisions for the loop, with reasons:

- **Body only; frontmatter must be byte-identical.** version-sync rewrites `version:` with a line-anchored sed (`sync.sh:195`) and finds pages by `^app_name: *<app>$` (`sync.sh:80`). graph matches `source_path|app_name|key` (`projects.py:39`). check-manifests reads `ports:`/`ssh_host_key:`. A reformatted frontmatter line can silently unhook a release. Frontmatter fixes, such as a wrong `source_path`, go in a separate human-reviewed MR.
- **The file:line evidence goes in the MR description, not the page.** Readers of kbve.com do not want line numbers that go stale on the next commit, while a reviewer needs them. The page may link the GitLab tree path; the MR carries a table of claim → `path:line` at the base commit.
- **A claim that cannot be verified is deleted or softened, never kept as is.** Keeping it is how the 2026-10-29 `kubectl.mdx` fix still missed `rotation-cronjob.yaml`.
- **One page per MR, merged within the day.** Release bumps touch `project/` pages several times a week, and a short-lived MR rebases cleanly.

### Never agent-rewritten

| Pages | Why |
| --- | --- |
| `docs/*db/**` that kbve-registry bakes (`moon.yml:30-40`), plus `questdb`, `tiledb`, `abilitydb` | Rows are game data. A changed number is a balance change, and the registry treats frontmatter as truth (`crates/kbve-registry/README.md`). Index pages carry `drafted`. |
| `osrs/`, `mc/`, `stock/` frontmatter | Generated records. Edits are overwritten or corrupt data the site charts. |
| `legal/` | Licence texts and the ToS/privacy agreement. Changing them is a legal act, not a docs fix. |
| `journal/`, `blog/`, `plans/`, `superpowers/` | Dated records. "Correcting" them falsifies what was decided or written at the time. |
| `dashboard/` auto-generated reports | Their generator is gone. Delete, ignore or regenerate them (human decision); do not hand-maintain them. |
| Any `project/` frontmatter key | See above. version-sync, graph and check-manifests parse those lines. |

## 3. Work list

Ordered. Each item is one MR for one agent unless marked.

1. **Decide the 66 out-of-tree project pages.** *Human decision.* Choose one: (a) keep them, pin links to `github.com/KBVE/kbve/tree/7d7fd4b0/...` (the frozen tip, `docs/README.md`) and stop `Head.astro` emitting a GitLab `codeRepository` for them; (b) take them off the site but keep them in `docs/`, which needs an ignore list that `apps/kbve/web/src/lib/external-docs.mjs` does not have; (c) delete them. Output: a list committed into this plan. Size S.

2. *Landed.* **Claim checker** `tools/docs-claims/` (new tools-tier project with `moon.yml` and `version.toml`; no `.moon/workspace.yml` edit, per AGENTS.md). Python, `toolchain: system`. `report` mode prints `page:line kind claim verdict` for the hand-written sections (`project`, `application`, `guides`, `gdd`, `theory`, `skills`, `dashboard` minus the reports). `--page <file>` mode exits non-zero on any unresolved claim in that page. `--base <rev>` mode fails if a changed page's frontmatter block differs from base. Check: `moon run docs-claims:test`, with fixtures that reproduce `jobboard.mdx:308`, `kubectl.mdx:175`, `getting-started.mdx:145`, `python-kbve.mdx:87` as failures and `graph.mdx`, `discordsh-web.mdx:74` as passes. Size M.

3. *Landed.* **Commit the census.** Run `moon run docs-claims:census` and commit `docs/plans/docs-refresh/census.md`, per page: unresolved claim count, plus the last commit that touched the page body (not frontmatter). That replaces the sample estimate in §1 and is the ranking input for 6-9. Size S.

4. **Page-refresh prompt for the research route.** It encodes the decisions in §2: keep the frontmatter byte-identical, body only, verify each code claim against the tree, put a claim → `path:line` table in the MR description, delete what cannot be verified, never touch the pages in the table above, and for pages over 30 KB edit only the sections the checker flags. The `--check` for a page MR is `moon run docs-claims:check -- --page <file> --base origin/main` then `moon run kbve-web:sync`, plus `moon run version-sync:check-manifests` when the page is under `project/`. Size S.

5. **Pilot, 3 MRs:** `guides/getting-started.mdx`, `project/kubectl.mdx`, `project/jobboard.mdx` (the last at 41 KB, the large-page case). Record ledger spend per MR (`claude.py spend --json`) into this plan, and recalibrate the token table below. Check: as in item 4, plus `review-mr --post`. Size S each.

6. *Landed.* **Wave 1: `project/` pages whose code is here** (about 63, minus the four verified accurate), ranked by census count. Batches of 10 MRs; the next batch opens when the previous one has merged. Size S each (M for `kinetree-crate`, `marketplace`, `godot-friendslop`, `reel`, all over 24 KB).

7. *Landed.* **Wave 2: `application/` pages that name repo code** (14): `git`, `rust`, `argocd`, `windmill`, `kubernetes`, `ml`, `unity`, `blender`, `cubejs`, `ios`, `unreal`, `wireguard`, `redis`, `intel-nuc-talos`. Section-scoped edits only. The other 30 pages are general tutorials with no repo claims and are out of scope. Size S-M each.

8. **`skills/agent-issue-workflow.mdx`.** *Human decision:* label the page as an unbuilt design, or move it to `docs/plans/`. Do not rewrite it into a description of a tool that does not exist. Size S.

9. **Dashboard reports.** *Human decision:* delete the frozen reports that remain (`docs/dashboard/releases.mdx`, `docs/dashboard/ci-health.mdx`), or rebuild a generator. Check with `moon run kbve-web:sync`. Size S.

10. **Out-of-tree project link sweep** (after item 1), one MR applying the decision. Check: `docs-claims` reports zero old-tree links outside the decided exceptions. Size M.

11. *Landed.* **CI wiring.** A `tools/docs-claims/ci.yml` job on `docs/**` MRs that runs `--page` for changed pages only. A whole-tree run would fail on day one; it can become blocking once waves 1-2 land. Size S.

12. *Landed.* **Side item, not docs prose:** `crates/kbve-registry/ci.yml` runs the registry check and `cargo test -p kbve-registry` on `docs/<table>/**` changes, so an edited row without regeneration fails on its own MR.

### Ranking

Drift × readership, highest first. Readership is the consumer proxy from §1.

| Rank | Area | Drift | Readership | Pages to do |
| ---: | --- | --- | --- | ---: |
| 1 | `guides/` | 3 of 5 claims wrong | front door | 1-2 |
| 2 | `project/` (code here) | about 70% of sampled bodies; nearly all links | agents via `graph:ask doc`, release tooling, JSON-LD, readers | ~60 |
| 3 | `project/` (code elsewhere) | 66 dead source links | the same, but readers only | decision, then 1 sweep |
| 4 | `application/` (repo-naming) | 6 of 6 sampled | search long-tail | 14 |
| 5 | `dashboard/` reports | frozen since migration | published, low | decision |
| 6 | `gdd/`, `theory/`, `arcade/`, the rest | 4 pages name any repo code | low | as the census finds |

### Tokens per page (inferred; calibrate in item 5)

There are no ledger numbers in the tree. The basis: plans in `docs/plans` are 5-23 KB of output (`rows-authz` 23 KB with about 120 file:line refs is the high end), and each drew on dozens of reads. A page refresh verifies about 10-30 claims, each a grep plus a ~50-line read (~1.5k tokens), on top of the page itself (project pages average 7.4 KB ≈ 2k tokens; `application/` averages ~29 KB ≈ 7k tokens) and per-turn context.

| Page | Cumulative input | Output |
| --- | ---: | ---: |
| small `project/` page (≤ 6 KB) | 80-150k | 3-5k |
| large `project/` page (15-50 KB) | 250-500k | 8-15k |
| `application/` page, section-scoped | 150-300k | 4-10k |

The whole plan comes to roughly 10-15M input tokens for waves 1-2. Treat that as an order of magnitude until the pilot replaces it.

## 4. Open questions

1. What happens to the 66 project pages whose code stayed in KBVE/kbve: keep with pinned GitHub links, take them off the site, or delete them?
2. Is the `agent-issues` design still planned, or should its page move to `docs/plans/`?
3. Should the frozen dashboard reports leave the site, or will a generator come back?
4. Can Search Console data (`seo-sem-lighthouse.md:141`) land before wave 2, so readership is measured rather than proxied?
5. Should `Head.astro` stop emitting `codeRepository` when `source_path` is not in the tree, which would need the path list at build time?
6. Which `CLAUDE_TURN_USD` budget per page MR is acceptable for the waves?
7. Should `docs-claims` stay a tools project, or should `docs` become the explicit `sources` entry that `docs/README.md` anticipates?
