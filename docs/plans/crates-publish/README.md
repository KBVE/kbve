---
audited: 2026-12-01
status: proposed
issues: [99, 50]
---

# crates-publish — our public Rust crates on crates.io

**Update, 2026-12-31:** the separate git mirror is retired, because this whole
repository is public. Where this plan waits for the mirror or lists crates in
`tools/git-mirror/public.toml`, that part needs a new decision.

Tracked in [#99](https://gitlab.com/kbve/workspace/-/work_items/99). Blocked on
the public mirror, [#50](https://gitlab.com/kbve/workspace/-/work_items/50).
Related: `docs/plans/chrono-to-jiff/README.md`.

Decision document. No code changes yet. Merging it settles the four "To decide"
items in #99; closing it sends them back to the issue.

## Decisions (proposed 2026-12-01)

- **A human presses publish.** One manual job, protected, on `main` only. A
  `version.toml` bump does not publish by itself, unlike images: a crates.io
  upload cannot be replaced or deleted, so a crate bumped while private by
  accident would be public for good. Automatic publish on a bump is revisited
  once the opt-in list has held for a few releases.
- **Public is opt-in.** A crate publishes only if it is listed as a `[[crate]]`
  entry in `tools/git-mirror/public.toml`, beside the `[[mirror]]` entries. One
  list means a crate cannot reach crates.io before its source is mirrored and
  reviewed (#50). Every crate not listed says `publish = false`, and a check
  fails while a crate is neither.
- **The first list:** `holy-derive`, `holy`, `bevy_supa`, `kbve-proto`, `jedi`,
  `kbve`, and `erust` unless it is deleted (Open questions). `kbve-proto` is not
  in the #99 table but `jedi` depends on it (`crates/jedi/Cargo.toml:15`), so it
  publishes before `jedi`.
- **One mirrored repo, `kbve.com/git/kbve/crates`.** The crates use path
  dependencies and `workspace = true`, so a clone of one crate folder does not
  build; one repo holding the listed crates and a trimmed root `Cargo.toml` does.
  The `[[crate]]` entries are what feed it, so `[[mirror]]` keeps taking one
  path. The workspace `repository` (`Cargo.toml:82`) moves to that URL when the
  mirror is live.
- **Token: a scoped, protected CI variable.** A crates.io token limited to
  publish-update on the listed crates, masked, exposed to protected `main`
  pipelines only, never to a branch or MR pipeline. Trusted publishing replaces
  it if crates.io accepts our GitLab's OIDC tokens (not checked).

Rejected: publishing on a `version.toml` bump now (above), and waiting for #50
before deciding anything: the opt-in list, manifests and MR checks can land
before it; only the publish job waits.

## Where things stand

- Nothing runs `cargo publish`; `git grep` finds it only in `docs/journal/`
  dry-run notes. `docs/application/git.mdx:337` onward still describes the
  GitHub-era `utils-rust-publish-crate.yml`.
- `publish = false` is on `bevy_dungeon`, `bevy_span_clock`, `hexglobe`,
  `kbve-registry`, `lpc`, `manaseed`, `spritepack` only.
- Path dependencies without a version: `mmorpg_ai` (`bevy_behavior`,
  `bevy_pathfinder`, `mmorpg_world`) and `mmorpg_rules` (`combat`).
  `rareicon_world` depends on `kbve-registry`. Under the list above all three
  become `publish = false`, which clears these.
- Every crate on the first list has a `version.toml`.
- crates.io versions are from #99 and were not checked here (no network).

## Work items (one MR each)

1. **Decisions.** This document.
2. **Opt-in list (M).** `[[crate]]` entries in `tools/git-mirror/public.toml`,
   `publish = false` on every other crate, and a test in
   `tools/git-mirror/test_mirror.py` that each `crates/*/Cargo.toml` is listed
   or unpublishable. Check: the test, `cargo check --workspace`.
3. **`crates` mirror repo (M).** Build `kbve/crates` from the `[[crate]]`
   entries with a root `Cargo.toml` holding only their members and the
   `[workspace.dependencies]` they use. Check: a signed-out clone builds with
   `cargo check`.
4. **Versions (S each).** `jedi` 0.2.4, `kbve` 0.2.0 (jiff is breaking), a new
   `holy`; `version.toml` kept equal. Check: `cargo check -p <crate>`.
5. **MR checks (M).** `cargo publish --dry-run` per listed crate,
   `cargo semver-checks` against the published version, and a refusal when the
   in-tree version is already published with different contents. Needs network
   to crates.io from the runner.
6. **Publish job (M).** Manual, protected, `main` only, in dependency order
   (`holy-derive`, `holy`, `bevy_supa`, `kbve-proto`, `jedi`, `erust`, `kbve`),
   skipping versions crates.io already has. Waits on #50 and the token.
7. **Docs (S).** Replace the stale section of `docs/application/git.mdx`.

## Open questions

- Does `erust` stay? Nothing in the workspace depends on it, and chrono-to-jiff
  step 6 deletes unused code rather than porting it.
- Is `kbve-proto` already on crates.io, and under whose account?
- Does crates.io trusted publishing accept GitLab self-managed or gitlab.com
  OIDC for this project? If not, who mints the scoped token?
- Does the CI runner reach crates.io (item 5)?
