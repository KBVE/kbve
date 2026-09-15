# Retiring the jedi family and `kbve.staff` from the frozen tree

Six files leave `packages/data/proto`: `jedi/jedi.proto`, `jedi/twitch.proto`,
`jedi/redis.proto`, `jedi/groq.proto`, `jedi/clickhouse.proto` and
`kbve/staff.proto`. Nothing is written in `packages/proto` to replace them —
the replacements landed some time ago and the originals were never deleted.

## The consumer already moved

`crates/jedi/src/proto.rs` is explicit about it:

```rust
//! These used to be produced by a build script in this crate, from schemas that
//! lived in another repository, into ten files committed under `src/proto`.
//! That arrangement compiled without protoc and without the schemas, which is
//! also why nothing noticed when the two drifted apart.

pub use kbve_proto::kbve::clickhouse::v1 as clickhouse;
pub use kbve_proto::kbve::groq::v1 as groq;
pub use kbve_proto::kbve::jedi::v1 as jedi;
pub use kbve_proto::kbve::redis::v1 as redis;
pub use kbve_proto::kbve::staff::v1 as staff;
pub use kbve_proto::kbve::twitch::v1 as twitch;
```

The Zod half had moved too. Each of the six registry entries already carried
`canonicalPackages`, which makes `gen-all.mjs` read
`packages/proto/descriptor.binpb` instead of the frozen descriptor. The frozen
`.proto` was still compiled to `descriptors/<name>.binpb` on every run, and
`check-descriptors.mjs` still hashed it — for an artefact that fed nothing.

That is the measurable claim in this change: **regenerating after the deletion
produces no diff in any `generated/*-schema.ts`.** If the frozen files had still
been the source of anything, they would have changed.

## Coverage, checked name by name

| Frozen | Canonical | messages | enums | services |
| --- | --- | --- | --- | --- |
| `jedi/jedi.proto` | `kbve.jedi.v1` | 5 → 5 | 2 → 2 | 0 → 0 |
| `jedi/twitch.proto` | `kbve.twitch.v1` | 13 → 13 | 0 → 0 | 0 → 0 |
| `jedi/redis.proto` | `kbve.redis.v1` | 22 → 22 | 0 → 0 | 1 → 1 |
| `jedi/groq.proto` | `kbve.groq.v1` | 6 → 6 | 0 → 0 | 0 → 0 |
| `jedi/clickhouse.proto` | `kbve.clickhouse.v1` | 16 → 16 | 1 → 1 | 1 → 1 |
| `kbve/staff.proto` | `kbve.staff.v1` | 10 → 10 | 1 → 1 | 0 → 0 |

Only `clickhouse` differs in spelling, and only where buf's RPC naming rules
required it: `LogQueryRequest`/`LogQueryResponse` → `QueryLogsRequest`/
`QueryLogsResponse`, `DdlRequest` → `ExecuteDdlRequest`, `TailRequest` →
`TailLogsRequest`. Same count, same one-to-one.

## Registry entries with no `protoFile`

The six entries keep their `canonicalPackages` and drop `protoFile`/`package`,
which is the shape `dialoguedb` already had for a domain that was authored
canonically from the start. `gen-all.mjs` skips descriptor compilation for
those, and `check-descriptors.mjs` derives its set from the same registry, so
it now verifies 33 descriptors rather than 39 without any second list to keep
in step.

## One orphan generator went with it

`gen-clickhouse-zod.mjs` read `descriptors/clickhouse.binpb`, so it had to go.
It was already dead: nothing runs it, and `gen-all.mjs` does the same work from
the canonical descriptor.

Three siblings are in the same state and are **not** touched here, because
their descriptors survive: `gen-discordsh-zod.mjs`, `gen-osrs-zod.mjs`,
`gen-argocd-zod.mjs`. No moon task, workflow, or package script invokes any of
them. `packages/data/codegen/README.md` still offers `gen-discordsh-zod.mjs` as
the template for adding a new proto, which is how the pattern kept spreading.

`packages/data/proto/meme/README.md` claimed the meme Zod schema was generated
by `gen-clickhouse-zod.mjs` — a copy-paste that outlived the script. Corrected
to the task that actually produces it.

## What stays in `jedi/`

`argocd.proto` only. It has no canonical counterpart yet, and
`packages/npm/devops` consumes its generated schema.

## Verification

- `moon run data-proto:generate-zod` → **no diff in any generated schema**, the
  whole point.
- `check-descriptors.mjs` — 33 descriptors match their sources (was 39).
- `check-data-artifacts.mjs` — 7 artifact sets match their MDX sources.
- `barrel-check.ts` clean.
- `cargo check -p jedi` clean.
- `moon run protobuf:lint` green — format, build, verify-gen (ts 99, rust 40,
  csharp 97, python 97), breaking against `dev`.
- `buf lint packages/data/proto` reports 506 lines against 596 on `dev`; the
  90-line drop is the six deleted files, with no new diagnostic and no
  missing-import error. The frozen tree's lint failure is pre-existing on both
  sides.
- `astro-kbve:check` — 795 files, 0 errors, 0 warnings.
- `public/data/dashboard/proto.json` regenerated with the script the daily
  content route runs: 45 → 39 protos.
