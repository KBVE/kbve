# Vendored: Godot ECS

Upstream: https://github.com/godothub/godot-ecs, `addons/GodotECS` and
`addons/GodotUtils`
Pinned release: `3.2.0` (commit `6eb5ea649a06acf627c189837af33f7ebb84d282`)
License: MIT, in each addon

`addons/KBVEECS` is ours, from Friendslop. The rest is a mirror with one
deviation:

- `GodotECS/test_suite.gd`: after a removal, "Query Cache Reactive" asks
  `multi_view` again. Upstream looks at the array it had, which has been a copy
  since 3.2.0, and so fails two of its own checks.

Upstream's `main` has a rewrite of `packer.gd` past 3.2.0, in no release yet.

## Resync

    git clone --depth 1 --branch 3.2.0 https://github.com/godothub/godot-ecs.git
    # diff its two addons against addons/, and make the deviation again

Then set `version.toml` to the release, and run the tests.
