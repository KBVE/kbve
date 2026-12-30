# schemas/i18n

Translation strings for every KBVE surface, kept as plain JSON so consumers in
different languages read the same source of truth.

`locales/en` is authoritative: a key exists when English has it, and a locale is
allowed to be incomplete — anything missing falls back to English rather than
rendering blank.

```
locales/
  locales.json              # shipping locales, named in their own language
  en/
    common.json             # shared across surfaces
    game.friendslop.json    # one namespace per surface
    game.rareicon.json
    web.rareicon.json
```

## Consumers

| Surface          | How it reads this                                                                                        |
| ---------------- | -------------------------------------------------------------------------------------------------------- |
| godot-friendslop | `moon run godot-friendslop:i18n-sync` copies `locales/` into `assets/i18n/`, read by the `I18n` autoload |
| rareicon         | `game.rareicon.json` is embedded with `include_str!` and read through `crates/kbve-i18n`; `build.rs` turns its keys into constants |
| rentearth        | `game.rentearth.json` (the menus) is embedded by `build.rs`, which turns its keys into constants, and read through `crates/kbve-i18n`; `moon run rentearth:fonts` cuts the Japanese face to what it says |
| chuckrpg         | `game.chuckrpg.json` is bundled by Vite and read through `apps/chuckrpg/game/src/words.ts`, whose keys are typed from English; `words.test.ts` holds the code and the catalog to each other |
| cityvote.com     | `web.cityvote.json` is imported when Astro builds (`apps/cityvote/web/src/lib/i18n.ts`); a missing key fails the build, and `catalog.test.ts` holds Spanish to English's keys and slots |
| rareicon web     | `/play` imports `web.rareicon.json` when Astro builds (`src/lib/play-words.ts`): English in the markup, every offered locale as JSON for the loader to swap in |
| TypeScript       | not wired yet — `desktop-kbve` still has its own `src/i18n/en.json`                                      |

Friendslop and desktop-kbve have not migrated to this workspace yet, so
rareicon is the only surface reading these catalogs today. Theirs are migrated
ahead of them because a catalog that arrives with the app that needs it
arrives as a copy, and then there are two.

Godot only packs files that live under its own project directory, which is why
the game gets a synced copy rather than a path reference. The copy is committed
so an export never depends on the sync having been run.

A rareicon locale is offered -- to `?lang=`, the saved pick, the browser's
preference and the picker on `/play` -- once it has a `game.rareicon.json`.
The game embeds every `locales/*/game.rareicon.json` it finds, so a
translation ships by adding its files; the page hands the game its choice as
`rareicon:lang` (`RAREICON_LANG` natively).

## Conventions

- Nested objects, addressed with dotted keys (`settings.camera_name.first_person`).
- Interpolation is `{{name}}`, matching the existing `desktop-kbve` helper.
- Language names in `locales.json` are endonyms and are never translated: a
  picker is read by someone who cannot yet read the rest of the UI.

## Plurals

A sentence that changes with a count is a family of keys, one per CLDR
cardinal category, with the count in a `{{count}}` slot:

```json
"matches_one": "{{count}} match",
"matches_other": "{{count}} matches"
```

- The suffixes are `_zero`, `_one`, `_two`, `_few`, `_many` and `_other`. A
  locale writes the categories its own language has: English needs `_one` and
  `_other`, Spanish and Portuguese add `_many` for round millions, Japanese
  has only `_other`.
- English must have `_other`, since every locale falls back to it.
- Each form is a whole sentence. A count that changes more than the noun
  (`0 matches -- nothing answers to that`) is written into each form, never
  glued on.
- Code names the family (`bag.matches`) and the count, never a form; the
  reader picks the form. The suffixes are reserved: a key that is not a
  plural form does not end in one.
- `web.rareicon.json`'s `checks.problems` was the first family.
