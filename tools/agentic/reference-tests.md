# Optional local reference checks

The normal Agentic tests are unchanged. A separate, manual runner checks the
11 read-only table/model methods listed in `reference_tests.py`. It runs the
public checkout baseline first and stops if that fails.

From the public checkout, using an already installed Python:

```powershell
python -I -B -X utf8 tools\agentic\reference_tests.py
python -I -B -X utf8 tools\agentic\reference_tests.py --reference-root $env:AGENTIC_REFERENCE_ROOT
```

Windows requires `-X utf8` because the unchanged public baseline tests read
UTF-8 product files using Python's default text encoding. Without UTF-8 mode,
the runner exits with a generic corrective message before reading test or
reference data. This does not depend on an environment setting.

Set `AGENTIC_REFERENCE_ROOT` locally to an explicit absolute, separate local
checkout. The variable is only a shell convenience: the runner does not read
it automatically. Do not put its value in tracked configuration, command logs,
issues, or pull requests.

Only missing product trees named by `test_triage.NOT_MOVED` can supply
supplementary data. Public files win. The public tool modules, triage table,
and Agentic Moon inputs remain authoritative. Reference workspace mappings,
product task definitions, indexed file names, and model-test/fixture text are
read as data; no reference Python, JavaScript, product command, Git filter,
hook, or executable is run. The host Git reads local indexes with optional
locks and fsmonitor disabled. No fetch, install, build, cluster, network, or
CI/workflow integration is provided.

The overlay is in memory; no reference files are copied into the checkout.
Bytecode writes are disabled. Reads through symlinks and fixture imports that
escape the selected roots are refused. Use a trusted, stable local checkout;
this is not a sandbox against concurrent filesystem replacement.

Output contains only aggregate counts, never assertion text, traceback,
subtest labels, or skip reasons. Exit codes: 0 passed, 1 test failure, 2 invalid
arguments, missing Windows UTF-8 mode, or suppressed setup error.
Do not replace this runner with verbose
unittest output when using private data. No external data or report is saved.

These checks do not prove full-suite or runtime compatibility. Public Moon
inputs intentionally do not cover products that have not migrated; a
supplementary input-coverage assertion may therefore fail. That is a reported
limitation, not permission to borrow reference tool configuration or enable
product/CI tasks. Missing or unindexed reference inputs can still skip checks.
