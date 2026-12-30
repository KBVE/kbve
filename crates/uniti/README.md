# uniti

C FFI bridge from KBVE Bevy game logic crates to Unity via `csbindgen`.

Builds as a `cdylib` (`libuniti.dylib` / `uniti.dll` / `libuniti.so`) and is consumed by the Unity-side `Uniti.g.cs` bindings inside `apps/rareicon/unity/`.

## Bundled Surface

- `bevy_pathfinder` — grid flow-field navigation
- `bevy_inventory` — item / slot persistence
- `bevy_battle` — combat resolution
- `bevy_skills` — skill / proc tables
- `rusqlite` (bundled) — save-archive persistence, no system libsqlite3 dep
- `zstd` (default-features off) — compression for save blobs

## Build

```sh
moon run uniti:build
```

The per-platform targets (`build-macos` / `build-windows` / `build-linux` /
`build-all`) that copied the artifact into the Unity project's `Plugins/` tree
and re-codesigned it adhoc on macOS were removed. Copy the resulting library into the Unity project separately.

## Bindings

The Unity project keeps its C# wrapper in the following file. Building this crate does not regenerate it.

```
apps/rareicon/unity/Assets/_RareIcon/Scripts/Native/Uniti.g.cs
```

## License

MIT
