# kbve-registry

The MDX content tables under `docs/` as the proto registries a game decodes.

`docs/spelldb/holy-shield.mdx` is where a spell is written down. It is MDX so
the site can render it, and its frontmatter is the source of truth for
everything else: `schemas/proto` says what shape that truth has, `kbve-proto`
turns the schema into Rust types, and this turns the rows into instances of
them.

```
docs/spelldb/*.mdx         ──registry-gen──▶  data/spelldb.binpb       ──▶  SpellDb
docs/professiondb/*/*.mdx  ──registry-gen──▶  data/professiondb.binpb  ──▶  ProfessionDb
docs/npcdb/*.mdx           ──registry-gen──▶  data/npcdb.binpb         ──▶  NpcDb
docs/itemdb/*.mdx          ──registry-gen──▶  data/itemdb.binpb        ──▶  ItemDb
                           ──registry-gen──▶  src/item.rs              ──▶  item::DAISY
```

A row's `i18n:` block is baked beside its registry as `data/i18n/<locale>.json`,
one flat catalog per locale keyed `<table>.<ref>.<field>`
(`dialoguedb.cleric.nodes.menu.choices.ask_here.label`), read with
`translations::Translations` over the row's English. A translation naming a
node, choice or field the row does not have, or whose `{{slots}}` are not
English's, fails the generation.

`src/item.rs` names each item row's `key` as a constant, so code holds an
`ItemKey` rather than spelling a ref: `item::HOLY_SHIELD_RUNE` is a typo the
compiler catches, `"holy-shield-rune"` one that panics at runtime.

## Using it

The encoded registry is committed and baked in, so a consumer needs no build
script, no protoc, and no `docs/` in its checkout:

```rust,ignore
use bevy_spells::SpellDb;

let book = SpellDb::from_bytes(kbve_registry::SPELLDB).expect("it decodes");
let shield = book.get_by_ref("holy-shield").expect("a row for it");
assert_eq!(shield.mana_cost, Some(20));
```

That is the same registry a server decodes, which is the point of putting the
numbers in the schema rather than in a game: one row, one encoding, and no
client holding a private opinion about what a spell costs.

## Regenerating

```sh
moon run kbve-registry:generate   # rewrite data/*.binpb and src/item.rs from docs/
moon run kbve-registry:check      # fail if the committed output is behind
```

Committed output can drift from the rows it came from, so the drift is a test:
`the_baked_registry_is_what_the_tables_say_today` regenerates in memory and
compares. `check` is the same assertion for anything that is not cargo.

## Going over the items

An item row's `reviewed` is the day someone last went over it by hand: picture,
words, prices, stack and grid. `'2024-01-01'` means nobody has. Set it to today
when you have, quoted, and leave it alone in an edit across many rows.

```sh
moon run kbve-registry:due                              # never gone over
moon run kbve-registry:due -- --tag=chuckrpg            # one game's
moon run kbve-registry:due -- --before=2026-06-30       # and those not since
```

## What it refuses

Every field a spell needs is required, and a row missing one fails the whole
generation. A row whose `ref` is not its filename, an `id` that is not a ULID,
and a `school` the schema does not codify are each a named fault carrying the
row and the field, and so are two item rows sharing a `key`, a key wider than
a `u16`, and two refs that spell one constant. Two rows of `itemdb`, `mapdb`,
`npcdb` or `questdb` may not share a field kbve.com's `/api/<table>.json` looks
them up by (`src/sole.rs` lists them); the fault names both files. The alternative — skip the bad row and carry on — produces
a registry that decodes cleanly and is quietly missing a spell.

A row marked `drafted` is the exception: that is the tables' own way of saying
a row is not content yet, and each table's `index.mdx` uses it.

## Adding a table

`front.rs` reads any of these tables and `Fault` describes any of them; only
`spelldb.rs` knows what a spell is, `professiondb.rs` a profession, `npcdb.rs`
a creature and `itemdb.rs` an item. Nodes and tiles are a module beside them
and a line in `main.rs`.
