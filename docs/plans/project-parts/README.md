# One project page, several released parts

A product page (`docs/project/rentearth.mdx`) should describe every deployable
it is made of (a web image, a game, a server), each released on its own, so
related pages can be merged instead of kept apart only because each file holds
one release.

## Today

Each `docs/project/*.mdx` carries at most one release unit, at the top level of
its frontmatter: `app_name`, `version`, `image`, `version_toml`,
`version_target`, `deployment_yaml(s)`, `pipeline`, `runner`, `key`, `kube`.
70 of 144 pages have one; no `app_name` repeats.

Everything in CI is keyed by **app_name**, never by the doc's path: `sync.sh
stamp|version|deploy|upstream <app>`, `release_superseded`, the
`deploy/<app>-<ver>` branches and their prune. One function turns an app into a
doc and its fields, `tools/version-sync/sync.sh:80-111`.

### What assumes one unit per file

| Consumer | Assumption |
| --- | --- |
| `sync.sh:80` | `grep -l "^app_name: *$APP$"`: a nested app_name is never found |
| `sync.sh` `front()` | reads the first column-0 `key:` in the frontmatter |
| `sync.sh` bump | `sed s/^version: *".*"/` rewrites every column-0 `version:` line in the doc |
| `.gitlab/ci/templates.yml:521` `.release-only` | only a column-0 `version:` change counts as release-only; an indented one runs the tests (fails safe) |
| `apps/kbve/web/src/data/ci/manifest-builder.ts` | one entry per doc, indexed by `key` and doc id, throws on a duplicate key; `version_source` is the doc path |
| `schemas/proto/kbve/ci/v1/ci.proto` `CiProject` | flat; the zod is not strict, so an unknown key is dropped silently |
| kbve-web `Head.astro`, `PackagesBento`, `DocsDirectory` | one version and one SoftwareSourceCode per page |
| `tools/dashboard-feeds/feeds.py` | its line parser reads a list of scalars, not a list of mappings |
| `services/graph/kbve_graph/projects.py` | column-0 regex, so nested keys are missed (it already returns many per doc) |
| `tools/version-sync/check-manifests.sh` | labels by file name; reads scalar `deployment_yaml` |
| `apps/memesh/e2e/release.spec.ts` | first `version` line, indented ones included |
| `apps/rareicon/web/e2e/e2e/release.spec.ts` | column-0 `version` in `rareicon-web.mdx` |

Already plural, and so precedent: `deployment_yamls:` (12 docs, read by
sync.sh, feeds.py, the proto and manifest-builder); repeated messages in the
proto (`SteamApp`, `ServicePort`); feeds.py keying rows by `version_toml`;
`toml_superseded` giving a unit with no doc a release path (the rareicon game).

## Proposal

A page keeps its top-level release unit, unchanged, and may add `parts:`, a
list of further units of the same shape:

```yaml
app_name: rentearth-web # the page's own unit, as today
version: "0.1.14"
image: registry.gitlab.com/kbve/workspace/rentearth-web
parts:
    - app_name: rentearth-server
      version: "0.1.0"
      image: registry.gitlab.com/kbve/workspace/rentearth-server
      version_toml: apps/rentearth/server/version.toml
      deployment_yaml: kube/rentearth/manifests/rentearth-server-deployment.yaml
```

Single-unit pages need no edit, the CI jobs keep calling `sync.sh <verb> <app>`,
and a merge is the second page's frontmatter moved under `parts:` plus a
redirect. The shape is defined in `ci.proto` first, as `repeated ReleasePart
parts` on `CiProject`, and regenerated into Rust and zod.

Rejected: one file per release under a new directory beside the pages. It
removes the parsing work but splits a product's facts across two trees, which
is the drift the merge is for.

## Steps

Each lands green on its own; nothing uses `parts:` until step 4.

1. **Schema.** `ReleasePart` in `ci.proto`, `parts` on `CiProject`; regenerate
   kbve-proto and proto-zod; kbve-web's project schema accepts it.
2. **sync.sh.** The lookup finds an app at the top level or as a part's
   `app_name`; `front()` reads that unit's block; bump rewrites only that unit's
   `version:` line. A test script runs every verb against a fixture page with
   two parts. `.release-only` accepts an indented `version:` line.
3. **Readers.** manifest-builder emits one entry per unit (key and id from the
   unit); feeds.py, graph `projects.py` and check-manifests read parts; the two
   e2e release specs read the unit they mean by app_name.
4. **Pages.** kbve-web lists a page's parts (name, version, image, status) on
   the page and in its structured data.
5. **Merges,** one commit each, a redirect per removed page:
   rareicon + rareicon-web, discordsh + discordsh-web. Then the dead pages fold
   into their product as history: axum-rentearth and unreal-rentearth into
   rentearth.

## Dead release fields to settle first

Pages whose paths no longer exist, so their release fields describe nothing:
agones-palworld(-relay, -savetool), agones-factorio(-relay), agones-shim,
chisel, kasm-void, steamcmd-ubuntu, firecracker-python-net,
firecracker-python-web, godot-friendslop, herbmail-game, unity-rareicon,
unreal-rareicon, unreal-rentearth, unreal-chuck-beta, unreal-chuck-dev
(source_path and version_toml); api, axum-rentearth, rareicon,
friendslop-server (version_target); axum-rentearth, aria2-proxy,
cryptothrone-server, arc-runner (deployment manifests).
