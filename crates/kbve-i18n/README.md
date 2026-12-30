# kbve-i18n

The Rust reader for `schemas/i18n`, for any Rust surface: a Bevy game, a
server, a CLI. The catalogs are plain JSON, and TypeScript and Godot read the
same files.

## What is here

- `Catalog`: one locale's namespace files, merged and addressed by dotted key.
  If two namespaces define the same key, the catalog is refused, so neither
  silently wins.
- `I18n`: the chosen locale layered over English. A key the locale lacks
  falls back to English. `fmt` fills `{{name}}` slots.
- `I18n::count`: a plural family (`bag.matches_one`, `bag.matches_other`)
  picked by a count under the locale's CLDR cardinal rules, with `{{count}}`
  filled beside any other slots. A form the locale lacks falls back to its own
  `_other`, then to the form English gives that count.
- `Plural`: the CLDR categories and the integer rules for en, es, pt (and
  pt-PT), hi and ja, written out by hand. A locale with no rules here counts
  everything as `other`.
- `Catalog::check_against`: checks a translation against English. It finds
  keys English no longer has, slots English does not offer, and slots
  English fills that the translation leaves out. A plural form
  is checked against every slot of its English family, plus `{{count}}`, so a
  locale may have a form English does not.
- `Catalog::check_plurals`: an English family must have `_other`, and no key
  may be both a sentence and a family's name.
- `keys::generate`: used from `build.rs`. It writes one `&str` constant per
  English key, in modules that mirror the catalog's groups
  (`keys::help::panel::BAG`), so a key English lacks fails to compile. A
  plural family gets one constant for its own name (`keys::bag::MATCHES` is
  `"bag.matches"`), never one per form, so a call site cannot pick a form by
  hand.

With the `bevy` feature, `I18n` is a resource. Without it, the crate has no
engine dependency.

## What is not

Number, money and date formatting. Those stay with the surface that owns the
unit, reading their patterns from its catalog.
