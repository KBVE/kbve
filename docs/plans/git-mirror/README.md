---
audited: 2026-12-16
status: partial
issues: [57, 50]
---

# git-mirror — chosen folders of the monorepo, served read-only at kbve.com/git

Tracked in [#57](https://gitlab.com/kbve/workspace/-/work_items/57); release checks in [#50](https://gitlab.com/kbve/workspace/-/work_items/50).

Decision document. No code changes yet.

## Decisions (2026-11-18)

- **GitLab `kbve/workspace` stays the source of truth and stays private.**
  Public code is a reviewed export of chosen folders, never the repo itself.
- **Opt-in per folder.** A path is private until it is listed in the allowlist.
  Listing it is the review.
- **Forgejo stays closed and out of the path.** It is in-house only:
  `REQUIRE_SIGNIN_VIEW: true` (`kube/forgejo/application.yaml:76`) and the SSO
  gate are not loosened, and nothing public reads from it.
- **kbve-web is the one place (2026-11-18).** The site already reads
  `schemas/proto` at build time for `/api/proto`; the bare repos are built in
  the same image, so the pages and the clone come from one checkout and there
  is no second store. Each release carries the previous image's repos forward,
  the way `_kbve` bundles are carried, so history continues.
- **One gate for every public schema (2026-11-19).** `build --files` writes the
  published tree back out of the commit a clone gets; the image's Astro stage
  reads it (`GIT_MIRROR_FILES`) for `/api/proto` and `kbve.binpb`, so a
  `.proto` is public there only once it is screened and reviewed. Local builds
  without the variable read `schemas/proto`.
- **The public sees a static copy.** `kbve.com/git/kbve/<repo>/` (browse) and
  `kbve.com/git/kbve/<repo>.git` (clone over git's dumb HTTP protocol) are
  plain files. No request from the internet reaches Forgejo.
- **Lowercase `kbve` is the public URL namespace only.** Forgejo org names are
  case-insensitive, so letter case is never the separation; the static copy is.
- **Snapshots, not rewritten history.** Each export is one commit carrying an
  `Upstream: <gitlab sha>` trailer. `git subtree split` / `filter-repo` would
  publish old commit messages, which can name private paths and infra.

## Where things stand

- Forgejo: `git.kbve.com`, `ROOT_URL` at `kube/forgejo/application.yaml:57`,
  `DEFAULT_PRIVATE: private` at `:99`. The `KBVE` org holds LFS blobs for the
  monorepo. `/KBVE/`, `/api/`, `/v2/` bypass the gate
  (`kube/forgejo/manifests/httproute.yaml`); everything else is gated.
- kbve.com routing: `kube/kbve/manifests/kbve-gateway.yaml`. No `/git` rule
  today, so `/git/*` falls through to kbve-web.
- Live on kbve-web 1.0.453 (checked signed out 2026-12-15): `/git/`,
  `/git/kbve/proto/` and its history page render with the clone command;
  `proto.git` and `unreal-ulid.git` clone; `/api/proto/kbve/item/v1/item.proto`
  and `/api/proto/kbve.binpb` serve from the published tree, so the image's
  `build --files` stage ran; `git.kbve.com` still answers 401.
- kbve-cdn (`services/cdn`) already pulls from an in-cluster origin and serves
  under one kbve.com prefix (`/_kbve`). Its bundle store is write-once, which
  does not fit git refs; a mirror needs its own mutable directory.
- First candidate: `schemas/proto` (`kbve/` and `meme/` packages, `buf.yaml`).
  kbve-web already serves item/npc schemas at `/api/proto` (04244e2dc).

## Shape

```
gitlab kbve/workspace (private), checkout at release
   │  kbve-web image, stage git-mirror: public.toml + tripwires
   │  carries /app/dist/git from the previous kbve-web image
   ▼
/app/dist/git/kbve/<repo>.git   bare, packed, update-server-info
/app/dist/git/kbve/<repo>/      browse pages (Astro, same checkout)
   │  gateway catch-all already sends /git to kbve-web
   ▼
kbve.com/git/kbve/<repo>.git    git clone over dumb HTTP, no sign-in
```

## Allowlist

`tools/git-mirror/public.toml`, one entry per public repo:

```toml
[[mirror]]
path    = "schemas/proto"
repo    = "proto"            # kbve.com/git/kbve/proto
license = "MIT"
exclude = []
```

Each export writes the entry's LICENSE and a README stating it is a read-only
mirror and where to send changes. The folder's own `README.md` ships as
`SOURCE.md`.

## Tripwires

Held back, never published, and `plan` (the CI check) fails while any are:

- secret shapes: private keys; AWS, GitHub, GitLab, Slack, Stripe, Google,
  npm, HuggingFace, Supabase, age, Discord and LLM keys; JWTs; credentials
  in URLs; `password|secret|token|api_key` assigned a value with letters and
  digits, quoted or not; hex runs of 32+; random-looking mixed-case runs;
  email addresses other than example.*
- `deny_content`: cluster DNS, RFC 1918, CGNAT/Tailscale, link-local, IPv6
  ULA, internal host suffixes (`.lan`, `.internal`, `.svc`, ...)
- `deny_paths`, any path component, any case; any hidden file or directory
- binaries, files over `max_bytes`, symlinks, submodules
- a file whose bytes are not in `reviewed/<repo>.txt` (sha256 per file):
  new files wait for review; an edited file keeps its last reviewed version
  public until the edit is reviewed

How bytes travel: what is screened is what is written — git blobs are read
raw with `cat-file`, never through `git archive`, so attributes
(`export-subst`, `ident`, filters) cannot rewrite them. The builder's git
ignores system and global config.

The carry takes the previous copy's packs, re-indexed, and its `main`; its
config, hooks and stray files are left behind, and a pack holding anything
`main` does not reach is rewritten without it. Every blob in carried history is
re-scanned and a hit stops the build, since public history cannot be taken
back. Each build prunes unreachable objects and strips `hooks/`,
`info/exclude` and reflogs, so a clone can fetch nothing but `main`.

Entry paths may not be dot-paths, `..`, or under `kube/`, `docker/`,
`hardware/` (any case).

`tools/git-mirror/test_mirror.py` holds each of these as a test, including
the leaks an independent review reproduced (2026-11-18); `git-mirror-test`
runs it on the stage's own image.

## Work items (one MR each)

1. **Allowlist + builder.** Done (30af853 and the commit after it):
   `moon run git-mirror:plan` lists the files, `build` writes
   `<root>/kbve/<repo>.git`; `--tree SHA DATE` reads a checkout without
   `.git`, `--carry` continues from a previous root. Same source builds the
   same commit sha.
2. **Image stage.** Done: kbve-web `Dockerfile` stage `git-mirror`, carried
   from the live release by its version tag (`LIVE_SITE`, read from
   the deployment manifest; nothing uses `:latest`), `GIT_SHA`/`GIT_DATE` from CI. Verified
   live on 1.0.453 (2026-12-15): a signed-out clone of `proto.git` gets 28
   snapshots, each with its `Upstream:` trailer, and no two carry the same
   tree. Not yet checked: that a release without a proto change keeps the
   head. One clone cannot show it; record the `proto.git` head commit id on
   two consecutive releases with no proto change between them, and they must
   match.
3. **Tripwires.** Done: `public.toml [guard]` plus built-in secret shapes.
   A file is held back (never published) for a denied name, size, binary,
   secret, internal address, or for being absent from
   `tools/git-mirror/reviewed/<repo>.txt`. The image build publishes the
   rest; `git-mirror-check` in CI fails while anything is held, and
   `moon run git-mirror:review` records new files once a person has read
   them. Checked against ten planted fakes.
4. **Browse pages.** Done: `/git/`, `/git/kbve/<repo>/` and one page per file,
   rendered from the published tree's `index.json` (`src/lib/git-mirror.ts`),
   so they list exactly what a clone holds; versioned protos link their
   `/api/proto` raw copy. A build without `GIT_MIRROR_FILES` has no pages.
5. **License.** Done: text in `tools/git-mirror/licenses/<id>.txt`, `license`
   on the entry. proto is MIT (2026-11-19). The Unreal plugins are under the
   Sustainable Use License; `licenses/SUL.txt` links `unreal/LICENSE-SUL.txt`,
   the one copy every KBVE plugin's LICENSE matches.
6. **Packs cached at the edge.** `objects/pack/pack-<sha>.{pack,idx}` are
   named by their content, so kbve-web can send them `immutable` the way it
   sends `/_kbve`, and Cloudflare holds them. Refs, `HEAD` and
   `objects/info/packs` stay revalidated. Origin half done: live packs answer
   `public, max-age=31536000, immutable`. Edge half left: Cloudflare still
   answers `cf-cache-status: DYNAMIC` on a repeat fetch, because `.pack` and
   `.idx` are not extensions it caches by default; it needs a cache rule for
   `kbve.com/git/*.git/objects/pack/*`, set in the Cloudflare dashboard (the
   repo holds no Cloudflare config). Still `DYNAMIC` on 2026-12-16. Check: a
   second fetch shows `HIT`.
7. **Incremental packs.** Done: the carry keeps the previous release's packs
   under the same names and `tidy` runs `repack -d`, so a release adds one pack
   holding only its new objects. Past `MAX_PACKS` (20) packs, or when a pack
   holds an unreachable object, `repack -a -d` writes one pack again and the
   next pull downloads the whole repo. The tests pull over dumb HTTP: one small
   pack across one release, none when unchanged. Verified 2026-12-16: live
   `proto.git` lists six packs, one of 265 KB and five releases of 3 to 17 KB.
8. **Clone over HTTP/2.** Done (525a6d235, 000237493): macOS curl (8.7.1)
   fails a dumb clone's second 404 over HTTP/2 with nghttp2 -902 and then
   misreads the shared connection, so the clone hangs before the pack. Misses
   in `*.git/` carry no body, and each repo ships empty
   `objects/info/alternates` and `http-alternates`, leaving one loose-object
   404, which curl survives. Verified 2026-12-15: a default `git clone` from
   macOS finishes.
9. **History, tarball, graph.** Done: `index.json` carries each repo's
   snapshot history and every file's last-changed snapshot; `<repo>.tar.gz`
   sits beside the bare repo, reproducible per snapshot; `/git/index.json`
   lists the repos. There is one graph, the monorepo's (`/graphify`, built
   from GitLab): the explorer marks the folders kbve.com/git publishes and
   links their public copy, and `/git/kbve/<repo>/-/graph/` opens it on that
   folder. A separate graph built from the public copies waits until
   `/graphify` stops being public (decided 2026-11-19).

## Smart HTTP, later (2026-11-19)

Dumb HTTP keeps serving: the static files with items 6 and 7 cover a full
clone and a pull. Revisit when a repo needs what only git's own protocol
gives: shallow (`--depth`) or partial (`--filter`) clones, or a pull that sends
only the missing objects from a repo too large to repack per release. The
Unreal plugin move (about 30 repos, some with vendored libraries) is the
likely trigger.

Static stays faster per request: no CPU, cacheable at the edge, nothing to
attack. Smart wins on transfer for pulls and big repos, and costs:

- **No server in gix.** gix-protocol (0.68) is client-only (fetch,
  handshake, ls-refs). Serving means writing the ref advertisement,
  `want`/`have` negotiation and pack streaming over gix-packetline and
  gix-pack ourselves, which is public-facing protocol parsing.
- **Or `git upload-pack` in the runtime image.** That means a git binary and a
  process spawned per request in a container that today serves only files.
  The repo config must stay locked down (`uploadpack.allowAnySHA1InWant`,
  `allowFilter`, and `allowReachableSHA1InWant` stay off, as does the hidden
  refs policy).
- **CPU and memory per clone** are an amplification vector. Responses can't
  be cached at Cloudflare. The router's 12 s timeout and `concurrency_limit`
  were sized for files.
- **Two paths stay live**, because dumb HTTP is the fallback the client takes
  whenever `info/refs?service=` doesn't answer with the smart content type.

If it comes to that, the shape is a read-only `upload-pack` (protocol v2,
`ls-refs` + `fetch`), with packs for whole clones built at release time and
served as files, and with only negotiated pulls computed live, under their
own concurrency cap.

## Open questions

- A lost previous image (registry wipe) restarts each repo's history at one
  root commit; existing clones then need a re-clone. Acceptable for now.
- Folders after `schemas/proto`.
