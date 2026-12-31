# backup

Every backup the workspace runs, as `kbve.platform.v1` `BackupTarget` rows in `targets.json`, and the
Rust tool that holds the rows to the rules, makes the copies and watches them.

- **Host copies** (`src/host`): a member machine pulls a cluster volume (`tar` over `kubectl exec`)
  on a schedule, keeps the copies under their retention and reports them to the Pushgateway.
- **Member copies** (`src/member`, `src/drive`): each WireGuard member seals its own files (7z, AES)
  to an enrolled drive, uploads them to the rows' HOST destinations and restores them.
- **Generators**: `backup rbac` prints the RBAC the host rows' `access` blocks ask for, and
  `backup alerts` one overdue alert per copy each row promises, so no row is left unwatched.
- **`backup check`**: holds every row to the rules both proto readers apply
  (`crates/kbve-proto`, `schemas/proto/kbve/platform/v1/backup.proto`), the drives and members the
  rows name to `drives.json` and `inventory.toml`, and, given the host jobs, each HOST row to its job.

## Layout

| Path | What |
| --- | --- |
| `src/` | the `backup` crate; `tests/run.rs` runs a host copy against a fake `kubectl` (unix only) |
| `targets.json`, `drives.json`, `inventory.toml` | the rows, the drives and the WireGuard inventory: **a sample with invented names** |
| `fixtures/` | what `backup rbac` and `backup alerts` print for the sample rows |
| `alerts.test.yaml`, `alerts-test.sh` | promtool tests of the generated alerts |
| `install-host.sh`, `kubeconfig.sh` | the host credential, and the kubeconfig a host job reads it through |
| `test_scripts.py`, `fake_host.py` | those scripts and the save gate's scripts, tested against fakes |
| `moon.yml` | the tasks |

## The sample, and your own data

The committed rows, drives and inventory describe an imaginary deployment: members `host-a` to
`host-d`, addresses from the documentation block `192.0.2.0/24`, a game-server and a Git-server
volume, a database and a drive. The tests, the fixtures and `alerts.test.yaml` use the same names.
A deployment keeps its real files outside the repository and tells the tool where they are:

| Variable | Read by | Meaning |
| --- | --- | --- |
| `BACKUP_DATA_DIR` | `backup`, `install-host.sh` | the folder holding `targets.json`, `drives.json` and `inventory.toml`; default `tools/backup` (the sample). `--targets FILE` still names another rows file |
| `BACKUP_HOST_JOBS` | `backup check`, `test_scripts.py` | optional: the pipeline file whose `backup-host-<member>` jobs run the host copies. Unset, `check` says so and leaves the jobs and their runner tags unchecked, and one test is skipped (see below) |
| `BACKUP_READERS_FILE` | `src/host/run.rs`, `test_scripts.py` | optional: the manifest holding the `gate.py` and `save.py` scripts of the game-server readers. Unset, the `SaveGate` tests and the hold-time test are skipped |
| `BACKUP_ALERTS_FILE` | `alerts-test.sh` | the generated alert rule to test; default `fixtures/backup-target-alerts.yaml` |
| `REPO` | `install-host.sh` | the GitLab project the host job runs in, `group/name`; no default |
| `BACKUP_HOST_SERVER` | `install-host.sh`, `kubeconfig.sh` | the cluster API URL the hosts reach, `https://HOST:6443`; no default |
| `KUBECONFIG`, `KUBECTL` | `backup run/post/report` | the scoped kubeconfig (required) and the kubectl to use (default `kubectl`) |
| `KBVE_MEMBER`, `KBVE_WG_DIR` | `backup whoami` and the member commands | the member this machine is, and where `wg:join` keeps its key |
| `BACKUP_HOST_NAME`, `BACKUP_HOST_TARGET` | `moon run backup:host-run` | the member to copy for, and one row to force |

The host jobs file is any pipeline file with a top-level job per member:

```yaml
backup-host-host-a:
    tags:
        - macos
        - arm64
    variables:
        BACKUP_HOST_NAME: 'host-a'
```

`check` needs that job to exist for each HOST row's member, to name it in `BACKUP_HOST_NAME` and to
list each runner tag of the row. `test_scripts.py` also looks in the file for the
`environment: backup-host` block the credential is scoped to.

## Windows CI and private member probe

`backup-windows.yml` runs the crate tests and sample-inventory check on GitHub-hosted Windows for
relevant pull requests and pushes. The private member's `whoami` and `drives` probes are a separate
manual job, disabled unless `BACKUP_WINDOWS_ENABLED=true`; it never runs pull-request code.

Before enabling that job, promote the workflow to protected `main`, create a `backup-windows`
environment restricted to protected `main`, and register a dedicated Windows runner labeled
`backup-windows`. The runner name and labels appear in GitHub Actions and must not disclose private
hostnames. Install the pinned Rust toolchain on the runner. Create a private, ACL-restricted
`%USERPROFILE%\.config\kbve\backup-windows.json` with absolute `data_dir`, `wg_dir` and `log_dir`
paths outside the checkout and a `member` name from the private inventory. The log directory must
already exist and be ACL-restricted; probe output remains there, not in GitHub artifacts.
Coordinate runner use with GitLab before enabling the job.

## The generated manifests

The RBAC and the alert rule are applied from a cluster repository that is not this one. Here the
tool's output for the sample rows is committed as `fixtures/backup-host-rbac.yaml` and
`fixtures/backup-target-alerts.yaml`, and two tests in `src/main.rs` fail when they are stale.
After a row changes:

```sh
cargo run -p backup -- rbac > tools/backup/fixtures/backup-host-rbac.yaml
cargo run -p backup -- alerts > tools/backup/fixtures/backup-target-alerts.yaml
```

A deployment does the same against its own rows and manifests, for instance
`BACKUP_DATA_DIR=/path/to/data backup rbac | diff - /path/to/its/backup-host-rbac.yaml`, and
points `BACKUP_ALERTS_FILE` at the alert rule it applies to test it.

## Tasks

`moon run backup:<task>`. The CI plan runs the tasks named `test`, `check`, `lint` and `format` of an
affected project, and nothing else, so `alerts-test` and `scripts-test` are in CI as the deps of `test`.

| Task | What | CI |
| --- | --- | --- |
| `test` | `cargo test` (the sample rows, the golden tests, `tests/run.rs`), after `alerts-test` and `scripts-test` | yes |
| `check` | `backup check` | yes |
| `lint`, `format` | `cargo clippy -- -D warnings`, `cargo fmt --check` | yes |
| `alerts-test` | `promtool test rules` over the generated alerts, in the Prometheus image pinned in `alerts-test.sh` (docker; a promtool on `PATH` is used instead) | with `test` |
| `scripts-test` | `python3 -m unittest discover`: `install-host.sh`, `kubeconfig.sh` and the save gate's scripts against fakes; needs `git` and `jq` | with `test` |
| `host-run`, `host-post` | a host copy, and the post hooks again after a cancelled one | no |
| `test-windows` | `cargo test`, `check`, `whoami` and `drives` on a Windows member | no |
| `local`, `local-dry-run`, `restore` | this member's own files to its drives, what that would seal, and back again | no |
| `drives`, `drive-report`, `enroll`, `eject` | the enrolled drives: where they are, their copies for the dashboard, a new one, power off | no |
| `whoami` | which inventory member this machine is | no |
| `install-host` | the host credential and its schedule, on GitLab (owner only) | no |
| `install-host-github` | provision the GitHub environment credential (owner only) | no |

The Python tests that run the scripts need a Unix shell and skip on Windows.

## What moved from GitLab

The GitLab `ci.yml` of this folder had these jobs, none of which is copied:

| GitLab job | Here |
| --- | --- |
| `backup-test` | `test` and `check` |
| `backup-alerts-test` | `alerts-test`, with docker in place of the job's image |
| `backup-scripts-test` | `scripts-test` |
| `backup-host-<member>` | `host-run` and `host-post`; the opt-in GitHub `backup-host` workflow needs private runners and cutover |
| `backup-windows` | hosted Windows tests and an opt-in private member probe |

### Host copies and `install-host.sh`

The host copy is a scheduled job on a member's own runner, with a cluster credential that only that
job can read. `install-host.sh` still provisions that credential for the GitLab project in `REPO`: a token for the
ServiceAccount the HOST rows name, stored as the CI variable they name, plus the hourly schedule.
It reads those three names from the rows, so they are the rows' and not the script's.

### GitHub host schedule

The `backup-host` workflow is disabled unless `BACKUP_HOST_ENABLED=true`. Before enabling:

1. Promote the workflow to `main`, protect `main`, and create the `backup-host` environment with
   deployment restricted to protected `main`. Store the scoped kubeconfig as its
   `BACKUP_HOST_GITHUB_KUBECONFIG` secret. Do not define that name at repository or organization
   scope: GitHub falls back to broader secrets when the environment secret is missing.
2. Register one dedicated self-hosted runner per member, all with the `backup-host` label and each
   with a distinct non-sensitive label. Set `BACKUP_RUNNER_LABELS` to a JSON array of those unique
   labels. Runner names and labels appear in GitHub Actions; do not put private hostnames in them.
3. On each host, install Python 3, the pinned Rust toolchain, and a verified kubectl. Put the real
   `targets.json`, `drives.json`, and `inventory.toml` outside the checkout. Create the private
   `~/.config/kbve/backup-github.json` with mode `0600`:

   ```json
   {"host":"host-a","data_dir":"/private/backup-data","kubectl":"/private/bin/kubectl"}
   ```

   The names and paths above are examples. An optional `target` forces one row; remove it afterward.
4. Stop the corresponding GitLab schedules and coordinate any other users of the hosts before
   enabling the GitHub schedule. GitHub concurrency does not lock GitLab. Enable the workflow,
   dispatch it manually, and verify the host's private report and logs; the hourly schedule may
   also start as soon as it is enabled.

The job keeps output and its report under `~/.local/state/kbve-backup`, not GitHub artifacts, because
they may contain private infrastructure details. Protect and rotate those local logs. On failure or
cancellation it stops the copy's process group and retries the post hooks; a machine crash or forced
runner termination cannot guarantee cleanup. The GitLab-specific `install-host.sh` does not provision
GitHub secrets or turn on the GitHub schedule.

The schedule is the one described `backup hosts, hourly`, active on the default branch, hourly in UTC,
with the one variable `BACKUP_HOST=due`. A schedule made earlier under another description that
starts the host jobs is found too, but is not that one: the script stops and shows what it has, and
renaming it once is enough.

### GitHub credential provisioning

After the GitHub host workflow and this installer have been promoted to protected `main`, an owner
with cluster-admin kubectl and GitHub administrative access can set `BACKUP_GITHUB_REPO` to the
GitHub `owner/name`, `BACKUP_HOST_SERVER` to the cluster's HTTPS origin, and `BACKUP_DATA_DIR` to
the absolute path of the private deployment inventory outside the checkout. Then run
`moon run backup:install-host-github`. `BACKUP_CREDENTIAL_DAYS` defaults to 90 (15–365).

The installer requires a pre-existing `backup-host` GitHub environment restricted to protected
branches, no environment approvals or wait, and no secret named `BACKUP_HOST_GITHUB_KUBECONFIG`
at repository scope or among organization secrets available to this repository. Do not define that
name at any broader scope: GitHub can fall back to it if the environment secret is absent. It
checks the checkout against `origin/main`, creates a separate time-limited, Secret-bound service
account token, checks named-pod access and rejects cluster-wide pod exec, then writes the kubeconfig
to that environment secret. Values are not printed.

Immediately before anchor creation, the installer prints and flushes a local, non-secret opaque
attempt receipt. Retain it locally: the same fresh random ID is included in the initial anchor's
`kbve.com/backup-github-attempt` label, so an owner can correlate the attempt with a candidate
anchor even if creation or upload fails or returns an ambiguous result. No receipt is uploaded to
GitHub, and the receipt contains no credential or deployment identity. If creation never reached
the cluster, there may be no matching anchor.

The receipt identifies **only a candidate**: it does not prove which credential GitHub holds and
**cannot authorize revocation**. Concurrent or uncertain operations remain owner-coordinated;
neither a receipt nor a successful upload response establishes which attempt won a concurrent
update. Do not treat a receipt as a cleanup instruction.

GitHub does not expose the stored secret value or an atomic compare-and-swap for secret updates.
Unlike the GitLab installer, this command **does not revoke earlier credentials**: active jobs may
still use them, and an uncertain upload must not strand backups. After confirming a successful
GitHub backup and that no jobs use an old credential, an administrator must retire old GitHub-labeled
anchors separately. Failed or concurrent installations may leave unused anchors until retired or
expired. This command neither enables the GitHub schedule nor disables GitLab.
