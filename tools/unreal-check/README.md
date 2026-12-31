# unreal-check

Holds every plugin under one folder to one baseline: a license, a version and a URL.

## Rules

- `LICENSE` is `tools/git-mirror/licenses/SUL.txt`, byte for byte. `UNLICENSED` names
  the plugins whose license is not settled, which must have none, and `THIRD_PARTY`
  the ones that keep their owner's.
- `VersionName` in the `.uplugin` is the `version` in `version.toml`, and `Version` is
  the integer the engine compares (`1.2.3` is `1002003`). `VERSION_HELD` names the
  plugins that wait, and the check fails when one no longer needs to.
- `SupportURL` is `https://kbve.com/project/<plugin>/` with the plugin's name in lower
  case, or `https://kbve.com/git/kbve/<repo>/` for a plugin `tools/git-mirror/public.toml`
  lists.
- No file of a plugin, outside `ThirdParty` and the build folders, holds a
  `gitlab.com/kbve` URL.
- `KBVEMover`'s console variables sit under `#if !UE_BUILD_SHIPPING`.

## What changed

On GitLab the plugins were in `unreal/` at the repository root, and the check ran when
that folder, `tools/unreal-check` or `tools/git-mirror/public.toml` changed. Here they are
in `packages/unreal` and nothing is at `unreal/`, so:

- The folder is `--root`, a folder of the repository, and `unreal/` when it is not given.
  While that is not in the checkout the check says so and exits 0, so the `check` task
  passes without checking anything. A `--root` that is not a folder of the repository
  exits 2. `public.toml` entries count as published when they sit directly under it.
- The license comes from `tools/git-mirror/licenses/SUL.txt`, which was
  `unreal/LICENSE-SUL.txt`.
- The URL that is wrong in a plugin is now `gitlab.com/kbve`. It was `github.com/KBVE`,
  which is where this repository is.
- Problems print their paths with `/` on every host.

## Running

```sh
moon run unreal-check:test
moon run unreal-check:check
moon run unreal-check:check -- --root packages/unreal
```

The tests build plugin trees in a temp folder and read nothing of this repository.

## Where it stands

`--root packages/unreal` reports 139 problems in all 30 plugin folders, which is why it
is not the default: a `check` that failed would fail every change to a plugin.

| problems | what                                                                       |
| -------- | -------------------------------------------------------------------------- |
| 36       | `KBVEMover` console variables outside `!UE_BUILD_SHIPPING`                 |
| 29       | `SupportURL` is not the baseline one, mostly `github.com/KBVE/kbve/issues` |
| 28       | no `LICENSE`                                                               |
| 22 + 22  | `VersionName` and `Version` that do not follow `version.toml`              |
| 1 + 1    | `KBVEWebSurface` has another `LICENSE`, `KBVEUnr` has no `version.toml`    |

The rules are the GitLab ones, held there by the plugins as they were. Bringing the
plugins here up to them, or changing a rule, is for their owner. Set `UNREAL` in
`check.py` to `packages/unreal` and add that folder to the `check` inputs in `moon.yml`
once they hold.
