# windows

Setup and upkeep for our Windows hosts. Each folder holds one concern, and
the hosts are listed below. Scripts are PowerShell 7 (`pwsh`), and those
marked _admin_ need an elevated shell.

| Path                                | Does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [`vibeshine/`](vibeshine/README.md) | The Vibeshine game-stream host behind kbve.com's browser player: its tokens, firewall, login and its WoW Forever app.                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| [`machine/`](machine/README.md)     | One check a minute: what this machine is busy with, whether it is healthy, and a Vibeshine restart when it is not.                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| [`worker/`](worker/README.md)       | The account agent jobs run under, closed off from the owner's files and the CI builds.                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `kubeseal/install.ps1`              | Installs a checksum-verified `kubeseal` into `C:\Tools\kubeseal` and puts it on the user `PATH`. `moon run windows:install-kubeseal`                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `git/github-credential.ps1`         | Stores `GH_TOKEN` from the repo's `.env` in Git Credential Manager for github.com, and `FORGEJO_USER`/`FORGEJO_TOKEN` for the LFS host (checked on every push): the host in the repo's `.lfsconfig`, or the one named by `-LfsHost`. With no `FORGEJO_TOKEN` and kubectl access it mints a `write:repository` token named `<host>-lfs-<date>` in the Forgejo pod and adds it to `.env`. Revoke an old one under the user's Settings → Applications. It uses the `generic` provider, which keeps a PAT; a host-specific one may erase it as an expired OAuth token. |
| `check.ps1`                         | Parses every script here. `moon run windows:check`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

New Windows tooling goes in a folder here, not in a new `tools/` project:
moon registers only `tools/*` itself, one level deep.

## Your own values

What the scripts default to is an invented example (see [Hosts](#hosts)). Keep
the real names, networks and paths outside the repo and pass them in:

| Setting                                              | Read by                                  | Default                                           |
| ---------------------------------------------------- | ---------------------------------------- | ------------------------------------------------- |
| `-Allowed`, or `VIBESHINE_ALLOWED` (comma separated) | `vibeshine/firewall.ps1`                 | none: the script stops until it is given some     |
| `-Cert`, or `VIBESHINE_SEALED_CERT`                  | `vibeshine/tokens.ps1`                   | `kube/sealed-secrets/pub-cert.pem`                |
| `-File`, or `VIBESHINE_SEALED_FILE`                  | `vibeshine/tokens.ps1`                   | `kube/kbve/manifests/vibeshine-sealedsecret.yaml` |
| `-RunnerDir`, `-Close`                               | `worker/account.ps1`                     | `C:\actions-runner`, and no more folders          |
| `-LfsHost`                                           | `git/github-credential.ps1`              | the host of `lfs.url` in `.lfsconfig`             |
| `GH_TOKEN`, `FORGEJO_USER`, `FORGEJO_TOKEN`          | `git/github-credential.ps1`, from `.env` |                                                   |

The names the scripts own are fixed, not overridable: the `kbve-worker` account
and its `C:\kbve-worker` folder, the `kbve-machine` task and its
`C:\Program Files\kbve\machine` folder, `C:\ProgramData\kbve\vibeshine` and
`C:\Tools\kubeseal`.

## Hosts

The scripts were written for one machine: a Windows desktop that is the
Vibeshine stream host, a CI runner and a gaming PC. Its real name, address and
hardware are kept out of this repo. The entry below is an invented example in
the network plan of [`tools/wg/inventory.toml`](../wg/inventory.toml), so the
paths and defaults in these folders read the same way. Keep the real inventory
outside the repo and point the wg tools at it with `WG_INVENTORY`
([`tools/wg`](../wg/README.md)); each folder's README lists the names and
addresses its scripts let you override.

### desktop-c

A Windows 11 Pro desktop. It is the Vibeshine stream host, a CI runner, and a
gaming PC. WireGuard peer `desktop-c`, `10.200.0.4`. The tunnel is named
`kbve`, and the kube API is `https://10.200.0.1:6443`.

- **CI runner.** It runs from `C:\actions-runner`, a folder
  [`worker/`](worker/README.md) closes to the worker account (`-RunnerDir`
  names another), and [`machine/`](machine/README.md) notices when one of its
  jobs is running. Its registration and token stay in that folder, never in
  this repo.
- **No cluster access.** The machine holds no kubeconfig: secrets are sealed
  offline (see [`vibeshine/`](vibeshine/README.md)).
