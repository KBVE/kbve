# git-mirror

Screens the folders `public.toml` lists for anything that must never be published:
credentials, internal hosts and addresses, hidden or secret-named files, binaries,
oversize files, and bytes nobody has read.

## What changed

On GitLab this was the public mirror of a private monorepo. A folder was private until
`public.toml` listed it, and `mirror.py build` wrote each listed folder as a static git
repo, served read-only at `kbve.com/git/kbve/<repo>`.

This repository is public as a whole, so listing a folder no longer publishes it, and
nothing here is private by omission. What carries over is the screen:

- `plan` reads each listed folder and fails when a file trips a rule in the guard
  table of `public.toml`, is not in its reviewed list, or has changed since it was.
- The `check` task runs `plan` over the checkout, which needs no git, whenever
  `tools/git-mirror` or a listed folder changes.
- The `test` task runs the leak tests.
- `build` and `export` are unchanged and still tested, but nothing in this repository
  runs them. `apps/kbve/web/src/lib/git-mirror.ts` reads the `index.json` that
  `export` writes.

## Listed folders

| repo          | path                       | license |
| ------------- | -------------------------- | ------- |
| `proto`       | `schemas/proto`            | MIT     |
| `unreal-ulid` | `unreal/KBVEULID`          | SUL     |

`plan` also fails when `moon.yml` does not list a folder as `/<path>/**/*`, because
a change there would go unscreened. Keep the `published` file group in step with
`public.toml`.

`[guard]` in `public.toml` applies to every entry: the size limit, the denied file names
and content patterns, and `deny_roots`, the top-level folders no entry may list. They are
unchanged from GitLab. `mirror.py` adds the credential shapes and the high-entropy check.

## Reviewing

`reviewed/<repo>.txt` holds `sha256  path` for each file a person read. A file that is
not in it, or whose bytes differ, is held back and `plan` fails. After reading the change:

```sh
moon run git-mirror:review
```

`review` reads the committed tree and refuses while a file is held for any reason
other than being new or changed, so fix or exclude those first. To read edits that
are not committed yet, pass `-- --tree "$(git rev-parse HEAD)" "$(date -u +%FT%TZ)"`.

Any change to a listed folder needs its list re-pinned, as it did on GitLab.

`licenses/<name>.txt` is the license `build` writes into each repo as `LICENSE`.
The source `schemas/proto/LICENSE` is excluded to avoid writing it twice; it matches
`licenses/MIT.txt`. `SUL.txt` was a symlink to the plugin license on GitLab and is a
copy of `unreal/LICENSE-SUL.txt` here.

## Build

```sh
moon run git-mirror:build
```

Writes each listed folder to `dist/git-mirror/kbve/<repo>.git`, a snapshot commit each time
its tree changes with an `Upstream:` trailer naming the source commit, with `--carry
<previous root>` to continue its history and `--files <dir>` to write the trees and
`index.json` the site reads. The snapshots are authored by `GIT_MIRROR_NAME` (default
`KBVE`) and `GIT_MIRROR_EMAIL` (default `mirror@example.invalid`, a placeholder), so set
both for a build whose history is served.

No task here publishes the result or restores previously deployed clone URLs or
snapshot history. A local build can use `--out` and `--files` to write into a
scratch directory without changing the deployed site.

## Tests

```sh
moon run git-mirror:test
```

The leak tests plant a credential, host or address of every kind in a scratch copy of the
folder and expect it to be held back and absent from everything `build` writes. They need
git and a POSIX host, for symlinks and file modes. The planted values are assembled at
runtime, so no file here holds a string GitHub push protection would reject.
