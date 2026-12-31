# Manifest parity check

`moon run version-sync:check-manifests` checks the current checkout's
`docs/project/*.mdx` against their referenced source files. Without a local
`kube/` directory, Moon skips this check by default. Calling
`sh tools/version-sync/check-manifests.sh` directly does not skip it.

To opt in to an external deployment source tree:

```sh
VERSION_SYNC_MANIFEST_ROOT='/path/to/deployment source' moon run version-sync:check-manifests
```

Only references beginning `kube/` resolve under `<root>/kube/`. Project docs
and all other references, including non-kube `version_toml` and
`version_target` inputs, remain in the current checkout. Relative roots resolve
from the script's invocation directory (the workspace root when run via Moon).
Spaces are supported; quote shell arguments. An explicitly empty root, a missing
or non-directory root, or a root without a `kube/` directory fails. Missing
referenced files fail without falling back to the checkout's `kube/`.
Opted-in `kube/` references containing a `..` path component are rejected
before reading referenced files, including components separated by backslashes.
The stricter manifest-reference existence checks apply only with the opt-in;
without it, unused references and missing deployments retain their original
check semantics.

This is a read-only source comparison: no networking, cluster access, deployment,
or copying of the external tree. It reads and may print information from source
inputs, including project names, reference paths, ports, versions and SSH host
key fingerprints. Use only approved source inputs and treat output accordingly.
The external check is uncached and is not part of the default `check` CI task.
`version-sync:test` includes offline synthetic manifest tests.
Those tests also check the local checkout when it has `kube/`, or report a skip
otherwise. They explicitly unset `VERSION_SYNC_MANIFEST_ROOT` before that check
and never use an inherited external deployment root.
