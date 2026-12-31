---
audited: 2026-11-26
status: partial
issues: [129]
---

# rareicon i18n

Tracked in #129.

Every line the player reads is written so it can later be shown in another
language. This is groundwork, not a translated game: English is the only
shipping locale until the steps below are done, and none of them should
change what an English player sees.

## Where it stands

- Every string on screen is English written into the code (bevy_ui through
  `ui/widget.rs`, `Text2d` in `ui/floater.rs` and `net/talk.rs`). The most
  are in `ui/mail.rs`, `ui/thievery.rs`, `scenery/harvest.rs`,
  `mail/mod.rs`, `ui/help.rs`, `ui/bed.rs` and `ui/bag.rs`.
  `rareicon_world` has a few too (`great_doors.rs` warden lines and
  `money.rs`).
- Data text (item, npc, map names, dialogue, villager `flavor_text`) comes
  from `docs/*db` rows through `kbve-registry`. Some rows already have
  `i18n:` blocks (`docs/dialoguedb/cleric.mdx` es/ja, itemdb es/pt, npcdb).
  registry-gen bakes them beside the English registries (step 4).
- The wire mostly sends ids and keys. `Saying { line, args }`
  (`mmorpg_net/src/dim2.rs`) carries a row line's
  `npcdb.<ref>.flavor_text.<trigger>.<n>` or a `say.*` key of
  `game.rareicon.json`; the exception left is `Heard.who`, an NPC name.
- `play.astro` has its own English loader text (browser check, menus, the
  sideways prompt) and sets `<html lang="en">`.
- The bundled Lora and Playfair faces (`ui/theme.rs`) cover Latin-1. Neither
  has CJK or Devanagari.
- `schemas/i18n` has en/es/hi/pt/ja catalogs, but only for friendslop, and
  nothing reads them yet.

## The rules it keeps

- **Two sources, split by owner.** Text the code produces (menus, prompts,
  refusals, HUD) goes in `schemas/i18n/locales/<lang>/game.rareicon.json`.
  Text a row produces stays on the row, in its `i18n:` block. A
  translator of the cleric's lines edits the cleric's file, beside the
  English, so the two cannot drift. This follows the rule that game data
  lives in mdx.
- **English is authoritative.** A key exists when `en` has it. Any other
  locale may be incomplete, and a missing key falls back to English, never
  to a blank.
- **Keys are checked at build time.** A key that `en` does not have is a
  compile error, not a runtime miss. The reader generates the key set from
  `en`.
- **Whole sentences, named slots.** A key holds a full sentence with
  `{{name}}` slots, so a language can reorder it. Code never glues
  fragments, possessives or articles together. Use `{{name}}` consistently;
  friendslop mixes `{name}` and `{{name}}`, and that should be fixed when it
  migrates.
- **Plurals by CLDR category.** Use `key_one` / `key_other` (plus
  `_few`/`_many` where a locale needs them), picked by a count slot. This
  is the strategy the `schemas/i18n` README asks for before the first
  plural.
- **Ids on the wire, words on the client.** The server sends a line key and
  its arguments, never a sentence. Player-chosen text (names, mail bodies)
  passes through as is.
- **Numbers, money and dates are formatted in one place.** Copper, silver and
  gold, the almanac date and the clock each get one formatter that reads its
  pattern from the catalog.

## Steps

Each step is one change, kept small enough to review, and none of them
changes English output.

### 1. The reader, and one panel through it

Done. `crates/kbve-i18n` is generic and not tied to rareicon: its core has
no engine dependency, and Bevy support is behind a feature, so any game,
server or tool reads `schemas/i18n` the same way. `ui/help.rs` is the first
panel through it.

- Add `game.rareicon.json` with `en` only, starting with `ui/help.rs` (the
  controls list, about 20 strings, with no plurals and no slots).
- Add a small reader crate, `crates/kbve-i18n`, kept generic so any Rust
  surface can use it:
  - A build script flattens `en` into key constants.
  - `t!(key)` and `t!(key, name = value)` do the lookup.
  - Fallback goes locale, then `en`.
  - `include_str!` keeps the catalog in the binary, so there is no fetch on
    wasm. If the catalog grows large, a non-`en` locale can come from the
    asset pack later.
- Add a `Locale` resource, fixed to `en` for now.
- Update the `schemas/i18n` README consumer table.

### 2. Move the plain strings

Move panel titles, tabs, HUD labels, connection status, hotbar and converse
"(Leave.)" / "(Go on.)" to keys, one or two files per change. Untangle the
spots that resist translation as they come up:

- `net/status.rs` builds "re" + "connecting" as a prefix.
- `ui/bed.rs` builds `"{name}'s bag"`.
- `ui/thievery.rs` writes `"a {}"` with a fixed article.
- `ui/craft.rs` has `"That wants {profession} {level}."`.
- `ui/bag.rs` and `ui/character.rs` show `{:?}` debug names.
- `ui/help.rs` shows `KeyCode` debug names.

### 3. Plurals and formatters

Done. `I18n::count` picks a `_one`/`_other` family by the locale's CLDR
rules, and `keys.rs` names the family, never a form. Money goes through
`rareicon_world::money::told` with the catalog's coin words (`i18n::money`),
the almanac date is one sentence with slots, and the bag and craft lowercasing
was already Unicode `to_lowercase`.

- Add `t!` with a count: `ui/bag.rs` "match/matches" is the first case,
  then the skills `"{} xp"`.
- Make `money.rs` read its unit pattern from the catalog.
- Make `ui/almanac.rs` read its date order from the catalog.
- Search lowercasing (`craft.rs`, `bag.rs`) switches to a case fold that
  does not assume Latin.

### 4. Data text keeps its translations

Done. registry-gen bakes each row's `i18n:` block
to `crates/kbve-registry/data/i18n/<locale>.json`, a flat kbve-i18n catalog
keyed `<table>.<ref>.<field>`, and `rareicon_world::translated` reads it over
the row's English. `ui/converse.rs` reads its lines and choices through it.
`{{player}}` is the name the server settled on in `JoinAccepted`, and
"traveller" only until it has.

- Teach registry-gen to read row `i18n:` blocks instead of dropping them.
- Bake them as a per-locale overlay table keyed by row id and field
  (`name`, `texts`, `label`, `flavor_text`), so the English protos stay
  as they are.
- `rareicon_world` lookups take the locale and fall back to the row's
  English.
- A registry test checks that every overlay key names a real node, choice
  or field. A translation for a node that no longer exists is the same
  dead end that `dialoguedb::check` already refuses for `next_node_id`.
- Replace the hard-coded "traveller" in `{{player}}` (`ui/converse.rs`)
  with the player's name.

### 5. Lines over the wire

- Done: `Saying { line, args }` names a row's `flavor_text` line
  (`rareicon_world::spoken`) or a `say.*` key (warden, thief and watch
  lines); `net/talk.rs` reads it in the chosen locale.
- It rides the PROTOCOL_ID already moved since the last cut, so it ships with
  that paired server and web cut.

### 6. Picking a locale

Done. The page writes its choice as a `rareicon:lang` tag, which the game's
worker is handed with the rest (`RAREICON_LANG` natively); the game embeds
whichever `game.rareicon.json` catalogs exist and reads the choice once, at
start. The loader's words are `web.rareicon.json`. Only locales with a game
catalog are offered, so today that is English and the picker stays hidden.
The sign-in row and panel (`play-auth.ts`) are still English in code.

- Choose the locale in this order: `?lang=`, then a saved setting, then
  `navigator.language` matched against `locales.json`, then `en`.
- The page passes the locale to the worker the same way it passes tokens
  (`game/src/page.rs`).
- `play.astro` reads its loader strings from the same catalog when Astro
  builds, and sets `<html lang>`.
- Add a picker that lists endonyms from `locales.json`. It stays hidden
  until a second locale is complete enough to ship.

### 7. Fonts

- Ship a Noto Sans Latin subset in the asset pack, which covers es and pt.
- CJK and Devanagari are megabytes each. Load them only for their locale,
  never in the default pack.
- Check that cosmic-text shapes Devanagari conjuncts correctly in a headless
  capture before hi is offered.
- `fixed_label` widths need room for longer text. German-length strings
  are the test, even though no German is planned.

## Not yet

- Right-to-left layout. No RTL locale is planned.
- Translated docs and landing pages (the Astro content collection).
- Machine translation in CI. Translations are reviewed by people or they do
  not ship.
- Translated server logs and metrics. Those stay English.
