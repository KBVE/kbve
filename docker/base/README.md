# base

The images our Rust services and websites start from.

| Image | Holds |
| --- | --- |
| `ghcr.io/kbve/kbve/base-builder` | Debian with Rust, cargo-chef, sccache, mold, protoc, Node and pnpm |
| `ghcr.io/kbve/kbve/base-runtime` | Chiseled Ubuntu 24.04 with jemalloc, libpq and CA certificates; no shell |

```dockerfile
FROM ghcr.io/kbve/kbve/base-builder:<version> AS builder
FROM ghcr.io/kbve/kbve/base-runtime:<version>
```

To release, raise `version.toml` and merge to `main`. Both images share the
version, and a published one never changes. Name a version, never `latest`.
