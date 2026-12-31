# worker

The Windows account agent jobs run under. Claude Code has no sandbox on
Windows, so the account is what keeps a job from the owner's files, `.env`
and the CI runner.

| File          | Does                                                                                                                                                                     |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `account.ps1` | _admin._ Makes `kbve-worker`, or repairs and rechecks it. Asks for its password. `-Remove` takes it away. `-RunnerDir` and `-Close` name folders to close to it (below). |
| `probe.ps1`   | Run as the worker by `account.ps1`: tries what it must not be able to do.                                                                                                |
| `test.ps1`    | Tests the probe. It closes a folder with `icacls` and reads the signed-in Windows identity, so it runs on Windows only. `moon run windows:worker-test`                   |

## What it sets

- A standard account, kept off the sign-in screen. It is switched on only once
  its folders are closed, and off again if the check fails.
- `C:\kbve-worker` for its clone and worktrees, open to it and administrators.
- No access to the CI runner's folder (`-RunnerDir`, default
  `C:\actions-runner`), `C:\Tools`, Vibeshine's config, and any folder named by
  `-Close`. By default any account may write in them, and CI runs what is in
  the runner's folder as SYSTEM.

It then signs in as the worker and tries: every other home folder, the repo's
`.env` and the runner's folder must refuse it, and it must not write in any
folder of `C:\` or of the machine `PATH` but its own (`ProgramData` aside).

It does not limit the network: a job can reach the internet and this machine's
own ports.

`-Remove` deletes the account and its profile, and with that its Claude
sign-in. It keeps `C:\kbve-worker`, which may hold work nobody pushed. Give it
the same `-RunnerDir` and `-Close` as the run that made the account, so their
folders are opened again.
