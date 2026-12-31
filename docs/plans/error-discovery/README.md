# Error discovery

Errors the cluster logs become issues on their own, one issue per cause, and
the agent fleet fixes them like any other issue. Nothing here mutes an error:
a line leaves the queue when its cause is fixed, or when it is traced to an
upstream bug and written into the skip list with its link.

## Where it starts

`met triage` (`services/metrics/src/triage.rs`) already runs hourly in the
cluster and keeps one GitLab issue per client error fingerprint: a hidden
marker per fingerprint, a floor on events or sessions, at most
`TRIAGE_MAX_NEW` new issues a run, a note only when the count doubles, and a
reopen only when a closed error recurs. The desktop dashboard's Errors card
reads pod-log error groups (`observability.logs_distributed`) that nothing
files yet.

## Steps

1. **Pod-log groups in `met triage`.** The filer reads every error signature
   of the last day (masked exactly as jedi's `error_groups`, so keys match
   the dashboard), with the days each appeared on over the last week. A group
   is filed at `TRIAGE_LOG_MIN_LINES` (100) lines a day **or** when it shows
   on `TRIAGE_LOG_MIN_DAYS` (3) days: a rare error that keeps coming back is
   filed, a one-off blip is not. New issues are capped at
   `TRIAGE_LOG_MAX_NEW` (3) a run; the rest wait for the next run, never
   dropped. Issues carry `type::bug`, `priority::medium`, `area::kube`, or
   `area::chuckrpg` when the namespace names that game.
   Nothing is skipped silently: `services/metrics/src/triage_log_skips.txt`
   lists only traced upstream bugs, each naming its open tracking issue
   (#396, #397), and their daily count is noted there when it doubles.
   A `talos` or `cnpg-system` line keeps its cause in `metadata.error`, so the
   masked error is part of its signature, and a skip row names the whole
   error: the same line with a timeout or a disk error is filed. A
   Longhorn CSI line ends with its gRPC error, past the 200 characters a
   signature keeps, so it gets the same.
   CI job output is filed like the rest. `TRIAGE_LOGS` is `off`, `dry` or
   `on`; it ships as `dry`, and goes `on` once a dry run lists only issues
   worth filing.
2. **The Errors card links each row to its issue.** The card finds the issue
   by the same fingerprint marker, so a row reads filed or not filed, and
   opens it in one click.
3. **The fleet picks them up.** The master assigns `area::kube` triage issues
   to workers within capacity. A worker's contract for one: find what
   produces the line and fix that; never filter or silence it. An upstream
   bug goes into the skip list in the same MR, with its link.

## Watching the dry run

`kubectl logs -n kbve job/<latest metrics-triage job>` prints each
`[dry-run]` action under `triage-logs`. The first runs (2026-12-18) filed by hand
as #391 and #392; with the persistence floor about 54 groups qualify, half
of them CI job output such as `ReferenceError: Worker is not defined` in the
dashboard fetchers.

## Later

Warnings as a source of their own, dry first, once errors are under control.
