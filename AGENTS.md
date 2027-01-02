# AGENTS.md

For every agent and person working in `KBVE/kbve`. This repository is **public**.

## Where things stand

**This repository is live.** Argo CD deploys the cluster from `kube/` on `main`,
so merging `dev` into `main` changes production. It no longer reads GitLab: a
manifest fixed or a version released there deploys nothing.

KBVE is moving here from a private GitLab repo, one piece at a time
([#17559](https://github.com/KBVE/kbve/issues/17559)). Still on GitLab:

| What | Until it moves |
| --- | --- |
| Most images the cluster runs | Manifests that name `registry.gitlab.com` still pull from it. Moving one to ghcr.io is its own PR: see [live-move](docs/plans/live-move/README.md), step 4 |
| Database migrations | Merging one here does not apply it. For now a maintainer copies it to GitLab and applies it there; [`migrations-prod.yml`](kube/github/dbmate-runner/README.md) replaces that once it is turned on |
| Windmill scripts, the SQL drift check | They run from GitLab's copy |

To see which folders have moved:

```bash
node tools/ci/current.mjs           # every folder that has moved: work in these
```

Anything it does not list is an old copy that its GitLab version will replace, so
a fix to it is lost. If you need one, say so on #17559 first. Some old copies sit
beside the current one:

| Current | Old copy |
| --- | --- |
| `schemas/proto` | `packages/proto`, `packages/data/proto` |
| `packages/<name>` | `packages/npm/<name>` |
| `packages/kbve-py` | `packages/python/kbve` |
| `packages/proto-zod` (imported as `@kbve/proto`) | `packages/data/codegen/generated` |
| `docker/base`, `docker/runner` | `packages/docker/chisel-ubuntu-axum`, `packages/docker/arc-runner` |

A move is picked up by itself: a crate by its `version.toml` with a `publish` line,
an npm package by its line in `pnpm-workspace.yaml`. Only another kind of folder
needs a line in `tools/ci/current.txt`.

## Before you start

1. Read #17559 and the [open PRs](https://github.com/KBVE/kbve/pulls). Someone
   may already be on it.
2. Comment on the issue with the folder you are taking, or open a draft PR
   early. One folder has one owner at a time.
3. Do not run a mirror push or import GitLab's history.

## Set up

Install [proto](https://moonrepo.dev/proto) and `git-lfs`. proto reads the tool
versions in `.prototools`; without `git-lfs` the push hook refuses a push that
changes LFS files.

Work in a worktree cut from `dev`, never on `dev` or `main`:

```bash
git fetch origin dev
GIT_LFS_SKIP_SMUDGE=1 git worktree add ../kbve-<task> \
  -b trunk/<task>-$(date +%s) origin/dev
cd ../kbve-<task>
pnpm install          # skip it for docs, workflow or Rust-only changes
```

`./kbve.sh -worktree <task>` does all of that. Keep `<task>` to `[a-z0-9-]`.

`GIT_LFS_SKIP_SMUDGE=1` is required. Game assets stay as small pointer files,
because their store is private: a file starting with `version https://git-lfs`
is one of those, not a corrupt asset. With access, name what you need:
`git lfs pull -I '<path>/**' -X ''`. Without `-X ''` it downloads
nothing and reports no error.

## Find your way

```bash
moon query projects                 # every project, as JSON
moon project <id>                   # one project: its folder, tasks and deps
moon run <project>:<task>           # run a task from anywhere in the tree
```

Use moon rather than the tool under it, and check `--help` before guessing a
flag. A project's tasks are in its `moon.yml`, plus what it inherits from
`.moon/tasks/`.

## Check your change

See what CI will run for your commits, then run those tasks:

```bash
EVENT=pull_request BASE_REF=dev node tools/moon/ci-plan.mjs
moon run <project>:lint <project>:test
```

| You changed | Also run |
| --- | --- |
| `schemas/proto` | `moon run proto:lint kbve-proto:generate kbve-proto:descriptor proto-zod:generate`, and commit what it writes |
| `.github/workflows` | `actionlint` |
| `docker/<image>` | `docker build` it, then its `smoke.sh` |
| a new or renamed project | `moon run commit:sync`, and commit the scope list |

- Protos are public, and `schemas/proto` is the only source: edit them there like
  any other file. There is no mirror to update and no extra sign-off.
- CI checks the current folders, what directly uses one you changed, and any old
  project whose own folder you changed. The Plan job lists the affected projects
  it leaves out, so run those yourself if your change could break them.
- A moved JavaScript package is a pnpm workspace member: a line under `packages:`
  in `pnpm-workspace.yaml`, versions as `"catalog:"`, other members as
  `"workspace:*"`, and a `tsconfig.json` that extends `tsconfig.workspace.json`.
  Old packages use the root `package.json` and `tsconfig.base.json`; do not mix them.
- A folder in `crates/` or `schemas/` is a project automatically. Anywhere else,
  add it to `.moon/workspace.yml`.

## Commit and open the PR

```bash
git add <paths>                     # by name, never -A
git commit -m "fix(scope): what is different now" -- <paths>
node tools/commit/validate.mjs --title "fix(scope): what is different now"
git push -u origin HEAD
gh pr create --draft --base dev
```

- The scope is a moon project id, or one from `tools/commit/scopes.yml`.
- PRs go to `dev`. Never open one to `main`: the release workflow takes a fixed
  snapshot of `dev` for each main PR, and a maintainer merges it as a merge
  commit. Later dev commits go into the next release. Once it is switched on,
  `release-approve.yml` approves a release that holds only @h0lybyte's own pull
  requests; any other waits for a person.
- In the PR, say what changed, what you ran and how it ended, and what you could
  not check.
- **`All passed`** is the check that counts. Do not merge while it is red.
- A maintainer's PR merges itself once it is ready for review and every check
  is green. Keep it a draft while it should wait, or when it needs a merge
  commit: the automatic merge is a squash. `tools/ci/auto-merge.mjs` lists the
  maintainers. Paths in `.github/CODEOWNERS` still wait for their owner.
- `area::` labels come from the paths you touch. The full list is
  `tools/labels/labels.toml`; change labels there, never in GitHub's settings.
- No attribution: no `Co-Authored-By`, no "Generated with", no link to an AI
  tool, in commits, PRs or comments. Turn off any tool default that adds one.

## Public means public

A push is public at once, and deleting it later does not undo that. Never commit:

- passwords, tokens, keys, or a real `.env`
- private hostnames, internal IP addresses, or how our servers and backups are
  laid out
- anyone's personal details
- bought art, or game assets whose licence you have not checked

Tests and examples use invented names. If something leaks, tell a maintainer
privately right away; do not open an issue about it.

## Workflows

- PR jobs run on GitHub's own machines and get no secrets. A self-hosted runner
  never runs PR code.
- `permissions: {}` at the top; each job asks for only what it needs.
- `pull_request_target` is blocked on this repository. Do not work around it.
- An image is a folder with a `Dockerfile` and a `version.toml` that names it:
  `image = "chat-relay"`. Add `context = "."` if it needs the whole repo, and a
  `smoke.sh IMAGE` that runs it. No workflow to write.
- To release an app: `moon run version-sync:sync -- bump <app> <version>`, as a
  pull request to `dev`. It raises the version in the app's page, `version.toml`
  and manifests. `dev` then publishes `ghcr.io/kbve/kbve/<name>:<version>`, once
  per version, and merging `dev` into `main` deploys it. Refer to an image by
  version, never `latest`.
- An app's first release here also moves its image from GitLab's registry to
  ghcr.io. The two are separate builds, so check the settings it needs first.
- To release crates: raise `version` in `Cargo.toml` and `version.toml`, then a
  maintainer runs the Publish crates workflow on `main`, one crate at a time. It is
  a dry run unless `publish` is ticked. Only crates in `tools/release/crates.txt`
  can go out; `node tools/release/crates.mjs` shows where each stands.
- To release an npm package: raise `version` in its `package.json`, `version.toml`
  and `docs/project` page, then a maintainer runs the Publish npm workflow on
  `main`, the same way. The packages export TypeScript inside this repo;
  `tools/release/npm.mjs` builds what npm gets. Only packages in
  `tools/release/npm.txt` can go out.
- Pushing a git tag releases nothing.

## Code

- Match the file you are in, except for its comments.
- Write no comments. Say it with a name, a type or a test, and put the reason for a
  change in its commit message and PR.
- Rust docs (`///`, `//!`) are fine when they are short and about the item they sit
  on: what it does, not its history or how the rest of the system works.
- The only other comments allowed are ones a tool reads or a licence requires: linter
  and compiler directives, `SAFETY:` notes, editor tags such as `/* wgsl */`, and
  copyright headers.
- CI fails a PR that adds or rewords one: `node tools/ci/comments.mjs` lists them.
  Delete an old comment that no longer fits instead of rewording it. A folder moving
  from GitLab with its comments goes in `tools/ci/comments-allowed.txt`.
- Old comments are leaving one small folder per PR. Keep that apart from other
  changes, and leave generated files and applied SQL migrations as they are.
- Never edit generated files by hand; change the source and run its generator.
- Keep a PR to one thing, small enough to review.
