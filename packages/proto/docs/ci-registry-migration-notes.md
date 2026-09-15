# `ci_registry` migration notes

Captured 2026-09-15 from `kbve/kbve` @ `packages/data/proto/kbve/ci_registry.proto`
(399 lines).

**Status: landed as `kbve/ci/v1/`, with the presentation half split out to
`kbve/bento/v1/`. The Zod half moved with it.**

---

## 1. Ten of the sixteen messages were not CI

`BentoDoc` and its nine sub-messages are the bento splash layout for a
documentation page: a hero, a stat strip, feature cards, cross-links, a code
panel, an FAQ. The file already said what they were:

> Presentation-only: ignored by CI dispatch tooling.

They lived in `kbve.ci` because the first pages to use the layout were project
pages, and the CI registry is what describes a project. They are
`kbve.bento.v1` now, and `kbve.ci.v1.CiProject.bento` still points at them, so
no page frontmatter changes. The names lost their `Bento` prefix inside the
package -- `kbve.bento.v1.Cta`, not `BentoCta` -- because the package already
says it.

## 2. Nine value sets were agreed everywhere except the schema

`ci_registry-zod-config.json` hand-wrote nine `z.enum([...])` field overrides
for fields the proto typed as `string`, and `project-schema.ts` wrote several
of them a second time. The values were settled; the schema was the last place
to hear about it.

| field | was | is |
|---|---|---|
| `CiProject.status` | `string` | `ProjectStatus` |
| `KubeMetadata.stack` | `string` | `KubeStack` |
| `KubeMetadata.environment` | `string` | `KubeEnvironment` |
| `KubeMetadata.tier` | `string` | `KubeTier` |
| `KubeMetadata.criticality` | `string` | `KubeCriticality` |
| `ExternalPublish.modrinth_version_type` | `string` | `ReleaseChannel` |
| `ExternalPublish.curseforge_release_type` | `string` | `ReleaseChannel` |
| `ExternalPublish.google_play_track` | `string` | `GooglePlayTrack` |
| `GameEngineConfig.license_method` | `string` | `UnityLicenseMethod` |
| `GameEngineConfig.server_config` | `string` | `UnrealBuildConfig` |
| `GameEngineConfig.client_config` | `string` | `UnrealBuildConfig` |

Modrinth and CurseForge both documented alpha / beta / release in a comment,
and the Astro side wrote the same `z.enum` twice. One `ReleaseChannel` serves
both.

`UnrealBuildConfig` keeps UE's own capitalisation -- `Development`,
`DebugGame` -- through `valueOverrides`, because the value is handed to UBT
verbatim. `server_config` and `client_config` had no override in the generated
schema at all, only in the Astro copy, so the generated one accepted any
string.

Every authored value in `docs/project/` falls inside its new enum: 90 pages
active and 22 beta; environment prod 31, beta 7, dev 2; tier api 23, server 9,
web 5, database 3; stack agones 20, application 17, infrastructure 2, data 1;
criticality high 18, medium 10, low 10, critical 2.

`KubeMetadata.owner`, `.component` and `.part_of` stay strings: they are a
GitHub login and two free-form names, not a value set.

## 3. A repeated field spelled as text

`modrinth_game_versions` and `modrinth_loaders` were `string`, holding a JSON
array: `'["1.21.11"]'`, `'["fabric"]'`. They are `repeated string`.

This is safe because the consumer was already written to take either shape:

```
jq -c '.modrinth_loaders // "[\"fabric\"]" | if type=="string" then fromjson else . end'
```

`utils-external-publish.yml` has parsed both since it was written, which makes
the string encoding vestigial rather than load-bearing. One page authors these
-- `docs/project/mc.mdx` -- and it now writes two YAML lists.

## 4. Three fields the pages author and no schema carried

`GameEngineConfig` was missing three fields that `docs/project/` authors and
`utils-unreal-build.yml` declares as inputs:

| field | authored | read by |
|---|---|---|
| `use_logging_in_shipping` | `unreal-chuck-beta.mdx` | UBT args, three places |
| `debug_symbols` | `unreal-chuck-beta.mdx` | gates four steps |
| `verify_baked_config` | `unreal-chuck-beta.mdx` | gates three steps |

`z.object()` strips what it does not know, so all three were dropped on the way
through any schema that parsed the page. The inline copy in `project-schema.ts`
had the first two and not the third, which is how the drift is visible from
inside the repository.

They are not all the same type, and typing them as though they were would have
been the easy mistake. `use_logging_in_shipping` and `debug_symbols` are `"0"`
or `"1"` -- the workflow compares them against the literal `'1'` -- while
`verify_baked_config` is compared against `'true'`. So the first two are an
`UnrealToggle` enum whose values override to `"0"` and `"1"`, and the third is
a `bool`.

## 5. The inline re-declarations are gone

`project-schema.ts` re-declared `SteamApp`, `FactorioMod`, the whole of
`ExternalPublish`, and the whole of `GameEngineConfig` inline, shadowing the
generated schemas that `ICiProjectSchema` already carries. That is where the
`use_logging_in_shipping` / `debug_symbols` divergence lived. The file keeps
only what is genuinely Astro-side: `title`, `tags`, `featured`, `sidebar` and
`verticals`.

## 6. Names were held on the TypeScript side

`schemaNames` and `typeNames` keep `BentoCtaSchema`, `BentoStat` and the rest
over the renamed messages, so `ICiProjectSchema` and every component that
imports them are untouched. All eighteen names resolve.

## 7. Recorded, not done

1. **The registry exists twice.** `docs/project/` is 129 MDX pages validated by
   `ICiProjectSchema`; `packages/npm/devops/src/lib/ci/registry.ts` is a
   TypeScript literal array of 34 entries parsed by the same generated schema.
   Neither is derived from the other.
2. **`verify_baked_config` still does not reach the workflow.** The engine blob
   `ci-unreal.yml` receives comes from the project's own `ENGINE_CONFIG` in
   `moon.yml` rather than from the MDX-derived manifest, and chuck's
   `ENGINE_CONFIG` carries `use_logging_in_shipping` and `debug_symbols` but
   not `verify_baked_config` -- while the MDX carries all three. Two
   hand-maintained copies of one config, already disagreeing. Reconciling them
   changes what CI does, so it is a decision rather than a cleanup.
3. **`verticals`** is a whole authored sub-structure -- slug, label, status,
   sort order, disciplines, tools, skills -- with no message. It is used by one
   page (`jobboard.mdx`) and reads like profile content rather than CI, so it
   probably belongs in its own domain rather than in `kbve.ci.v1`.
