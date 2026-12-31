# Vendored: Agones Unreal SDK

Upstream: https://github.com/googleforgames/agones — `sdks/unreal/Agones`
Pinned release: `release-1.62.0` (commit `3ef09728845c0624c66ce1926efcf97cf5bda336`),
the version of the cluster's chart in `kube/agones/application.yaml`
Plugin version: 2.1.0, as upstream declares it
License: Apache-2.0 (headers preserved on every source file)

Upstream ships CRLF line endings and this tree is LF. Otherwise it is a mirror
with these deliberate deviations:

- `Agones.uplugin` — added `"TargetAllowList": [ "Server" ]` on the `Agones`
  module so it compiles into dedicated-server targets only and is excluded from
  Client/Game builds. `UAgonesSubsystem::ShouldCreateSubsystem` already gates to
  dedicated server at runtime; the allowlist also keeps it out of client
  compiles. The KBVE-specific ROWS bridge is the `KBVEAgones` module of
  KBVEROWS, not here, to keep this mirror clean for upstream resyncs.
- `Source/Agones/Private/AgonesSubsystem.cpp`, neither sent upstream yet:
  - counter and list keys are percent-encoded in the URL path; upstream pastes
    them in as they are, so a `?` or `#` in a key asks for another resource.
  - `Deinitialize` clears the timers and watch callbacks, unbinds the watch
    WebSocket and closes it even while it is still connecting; upstream closes
    it only once connected and leaves the rest in place.

2.1.0 dropped the alpha player tracking calls (`PlayerConnect`,
`GetConnectedPlayers` and the others). Use a counter or a list instead.

## Resync

On every bump of the chart in `kube/agones/application.yaml`:

```
git clone --depth 1 --branch release-1.62.0 --filter=blob:none --sparse https://github.com/googleforgames/agones.git
cd agones && git sparse-checkout set sdks/unreal
# diff sdks/unreal/Agones against unreal/Agones with --strip-trailing-cr, re-apply the deviations above
```

Then set `version.toml` and the version on `docs/project/agones.mdx` to the
plugin version upstream declares.
`Version` in `Agones.uplugin` is that version as one number, not upstream's own
(`tools/unreal-check` prints the one it wants).

## CI

The module only builds in a dedicated-server target, so an editor build of
`unreal/Cleanroom` does not compile it.
