# docker/godot

`ghcr.io/kbve/kbve/base-godot`: `base-builder` with the Godot
4.8 editor at `/usr/local/bin/godot`, for CI jobs that run a project with
`--headless`. `GODOT` names the binary, as the projects' test scripts expect.

It is an image of its own because every service Dockerfile pulls `base-builder`,
and none of them wants an engine. It carries no export templates and no Android
SDK, so it runs projects and does not export them.

A Godot upgrade changes `GODOT_VERSION` and both checksums. Any change to the
image needs a bump of `version.toml`, which is what publishes it.
