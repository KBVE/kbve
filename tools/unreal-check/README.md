# unreal-check

Holds every plugin under one folder to one baseline: a license, a version and a URL.

## Rules

- `LICENSE` is `unreal/LICENSE-SUL.txt`, byte for byte. `UNLICENSED` names
  the plugins whose license is not settled, which must have none, and `THIRD_PARTY`
  the ones that keep their owner's.
- `VersionName` in the `.uplugin` is the `version` in `version.toml`, and `Version` is
  the integer the engine compares (`1.2.3` is `1002003`). `VERSION_HELD` names the
  plugins that wait, and the check fails when one no longer needs to.
- `SupportURL` is `https://kbve.com/project/<plugin>/` with the plugin's name in lower
  case.
- No file of a plugin, outside `ThirdParty` and the build folders, holds a
  `gitlab.com/kbve` URL.
- `KBVEMover`'s console variables sit under `#if !UE_BUILD_SHIPPING`.

## Running

```sh
moon run unreal-check:test
moon run unreal-check:check
```

The tests build plugin trees in a temp folder and read nothing of this repository.
