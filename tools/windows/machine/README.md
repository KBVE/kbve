# machine

The `kbve-machine` scheduled task checks this machine once a minute, as SYSTEM.
It needs neither the network nor the cluster.

| File          | Does                                                                                                              |
| ------------- | ----------------------------------------------------------------------------------------------------------------- |
| `install.ps1` | _admin._ Installs or updates the task in `C:\Program Files\kbve\machine`. `-KeepToken` skips the Vibeshine login. |
| `watch.ps1`   | One check: writes `status.json`, and restarts Vibeshine when needed.                                              |
| `decide.ps1`  | The rules, with no side effects.                                                                                  |
| `test.ps1`    | Tests the rules. `moon run windows:machine-test`                                                                  |

## Rules

| Seen                                                                                     | Done                                            |
| ---------------------------------------------------------------------------------------- | ----------------------------------------------- |
| The service is stopped                                                                   | restarted at once                               |
| No answer five checks in a row                                                           | restarted                                       |
| HEVC gone three checks in a row, nobody on the host                                      | restarted, up to three times until HEVC is back |
| HEVC gone, but someone is streaming, an app is still running, or the viewers are unknown | left alone                                      |
| Three restarts within an hour                                                            | left alone, `action` is `gave-up`               |

It never reboots the machine. Vibeshine finds its encoders when it starts, so
a restart is what makes it look for HEVC again.

## status.json

`busy` holds any of `stream`, `game` and `ci`, the last meaning a CI runner is
running a job (a `Runner.Worker.exe` process); `problems` any of
`vibeshine-down`, `no-hevc`, `viewers-unknown` and `disk-low`. A
`checked_at` older than a few minutes means the task is not running. A job
can read it to pick how many cores a build gets. What it did
and why is in `watch.log` beside it.
