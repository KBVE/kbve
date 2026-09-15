# Sweeping the frozen tree of protos that finished migrating

Eleven files leave `packages/data/proto` under one rule, checked the same way
for each:

> The domain's Zod already reads `packages/proto`, and no data generator, UE C++
> generator, `build.rs`, or moon task reads the frozen file or its descriptor.

| Deleted | Canonical |
| --- | --- |
| `kbve/ci_registry.proto` | `kbve.ci.v1` + `kbve.bento.v1` |
| `kbve/discordsh.proto` | `kbve.discordsh.v1` (+ `kbve.git.v1`) |
| `kbve/forum.proto` | `kbve.forum.v1` |
| `kbve/chat.proto` | `kbve.chat.v1` |
| `kbve/vm.proto` | `kbve.vm.v1` |
| `kbve/firecracker.proto` | `kbve.vm.v1` (`vm_fleet.proto`) |
| `kbve/mc/mc_lot.proto` | `kbve.mc.v1` |
| `icon/icons.proto` | `kbve.icon.v1` |
| `git/github.proto` | `kbve.git.v1` |
| `git/forgejo.proto` | `kbve.git.v1` |
| `git/git_common.proto` | `kbve.git.v1` |

`packages/data/proto/git/` is gone entirely, and `icon/` keeps nothing but a
README describing a file that no longer exists — so that goes too.

40 protos → 29.

## The proof is the absence of a diff

Every one of these entries already carried `canonicalPackages`, which makes
`gen-all.mjs` read `packages/proto/descriptor.binpb` rather than the frozen
descriptor. The frozen `.proto` was still compiled to `descriptors/<name>.binpb`
on every run and still hashed by `check-descriptors.mjs`, for an artefact that
fed nothing.

So: regenerating after the deletion changes **no** `generated/*-schema.ts`
except one header line, where `git-schema.ts` records the config path that was
renamed. Anything still sourced from the frozen tree would have moved.

`check-descriptors.mjs` goes 33 → 21 descriptors, derived from the same
registry, so there is no second list to keep in step.

## Two `descriptorOnly` entries disappear rather than lose a field

`git_common` and `forgejo` existed only to have descriptors compiled; their Zod
was skipped because `github`'s canonical package emits all four canonical files
at once. With no frozen file there is nothing to compile and no schema of their
own, so the entries go. `firecracker` was the same shape against `vm` and goes
the same way.

What is left is renamed `github` → `git`, because it is now one entry for one
canonical package rather than the first of three; its config is renamed to
match (`github-zod-config.json` → `git-zod-config.json`, the only reason
`git-schema.ts`'s header moved).

## A live drift found on the way

`packages/npm/devops/src/lib/forum/forum-schema.ts` carried this header:

```
 * Source: ../descriptors/forum.binpb
 * Generated: 2026-03-27T20:35:43.897Z
```

It was vendored by hand and never regenerated — 283 lines against the
pipeline's 729. `@kbve/devops` re-exports it publicly through
`src/lib/forum/index.ts`, so every consumer was working from a forum schema
missing:

- `ThreadStatus` — `draft`, `scheduled`
- `CommentStatus` — `draft`
- `SpaceStatus` — `suspended`
- `ThreadType` — `status`, `megathread`
- `VoteDirection` and `ReactionKind` entirely

This is the same defect `ci_registry` had, and the same fix: a `vendorTo` entry
so `gen-all.mjs` maintains it. All 45 names `index.ts` re-exports still resolve
against the regenerated file, and `devops:build` is clean.

Finding it is what forced the issue — deleting `descriptors/forum.binpb` while a
checked-in file still claimed to be generated from it was not an option.

## One more orphan generator

`gen-discordsh-zod.mjs` read `descriptors/discordsh.binpb`, so it went with it.
Nothing invoked it; `gen-all.mjs` does the same work from the canonical
descriptor. That leaves `gen-osrs-zod.mjs` and `gen-argocd-zod.mjs` in the same
state, both still standing because their descriptors do. `README.md` in
`packages/data/codegen` no longer has `gen-discordsh-zod.mjs` to offer as the
template for adding a proto, which is worth revisiting when those two go.

## What is still frozen, and why

- **`meme/meme.proto`** — `apps/memes/astro-memes` runs its own hand-rolled
  proto *text* parser (`codegen/proto-to-zod.mjs`) over it, on the critical path
  of that site's build and check. `generated/meme-schema.ts` is meanwhile
  produced from `kbve.meme.v1`. Two generators, two outputs, one domain.
  Repointing the astro-memes one is its own change.
- **`npcdb` / `itemdb` / `questdb` / `spelldb` / `professiondb` / `mapdb`** —
  `gen-*-data.mjs` and `gen-*-uecpp.mjs` read their descriptors.
- **`kbve/common.proto`** — imported by 16 remaining frozen files, and
  `lib/i18n-slice.mjs` reads `descriptors/common.binpb` for
  `kbve.common.LocaleTable`.
- **`kbve/kbve.proto`** — `packages/python/kbve` compiles it directly in its
  moon task.
- **`rows/rows.proto`, `ows/ows.proto`, `jobboard/jobboard.proto`** —
  `apps/rows/build.rs` and `apps/jobboard/build.rs` compile them under
  `BUILD_PROTO`.
- **`osrs`, `agents`, `argocd`, `rcon`, `profile`, `snapshot`, `pool`,
  `telemetry`, `workflow`, `kbveproto`, `referral`, `empire`, `wallet`,
  `mc_blocks`/`mc_items`/`mc_enchants`** — not migrated yet.

## Verification

- `moon run data-proto:generate-zod` → no generated schema changes but the one
  renamed config path in `git-schema.ts`'s header, plus the forum vendor fix.
- `check-descriptors.mjs` — 21 descriptors match their sources (was 33).
- `check-data-artifacts.mjs` — 7 artifact sets match their MDX sources.
- `barrel-check.ts` clean. `devops:build` clean.
- `moon run protobuf:lint` green — format, build, verify-gen (ts 99, rust 40,
  csharp 97, python 97), breaking against `dev`.
- `buf lint packages/data/proto` reports 473 lines against 506 on `dev`,
  measured by stashing rather than assumed. No new diagnostic, no
  missing-import error; the frozen tree's lint failure is pre-existing on both
  sides.
- `astro-kbve:check` — 798 files, 0 errors, 0 warnings.
- `public/data/dashboard/proto.json` regenerated with the script the daily
  content route runs: 39 → 28 protos.
