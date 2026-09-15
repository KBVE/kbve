# Descriptors — Compiled Proto Artifacts

This directory contains **compiled protobuf descriptors** (`.binpb` files) generated from the source `.proto` definitions in [`../../proto/`](../../proto/).

## Files

`manifest.json` is the list: it maps every descriptor here to the `.proto`
closure it was built from, and `check-descriptors.mjs` verifies the pair. A
table kept by hand alongside it went stale the first time a proto was added.

## Notes

- These are **build artifacts**, not source files. They should be regenerated when their source `.proto` changes.
- The codegen scripts in the parent directory (`../`) consume these descriptors to produce typed schemas.
- To regenerate: compile the source `.proto` with `protoc` using `--descriptor_set_out`.
