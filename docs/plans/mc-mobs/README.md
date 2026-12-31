# Minecraft mobs section

A `/mc/mobs/<slug>/` page per vanilla mob, so the mob is the primary page:
its spawn egg, drops and the dead `/mc/items/<mob>` urls Search Console lists
all point at it.

## Where things stand

- mc pages: `docs/mc/{items,blocks,enchants,lots,poi,schematics}`, no mobs.
  Spawn eggs are items (81 under `docs/mc/items/*-spawn-egg.mdx`, category
  `spawn_egg`, listed by `docs/mc/items/spawn-eggs.mdx`).
- Item, block and enchant shapes are site-local zod
  (`apps/kbve/web/src/data/schema/mc/{items,blocks,enchants}.ts`) beside
  protos that nothing generates from. `mc_lot` and `mc_players` are the
  proto-first ones: `packages/proto-zod/config/mc_lot.json` generates
  `packages/proto-zod/src/mc_lot-schema.ts`. Mobs follow the proto-first path.
- `schemas/proto/kbve/mc/v1/mc_item.proto:187` already names "mobs ... that
  drop this, by ref": those refs get a page to land on.
- The section to copy is enchants: `docs/mc/enchants/index.mdx`,
  `components/mcdb/MCEnchants{Index,Grid,Browser}`, `MCEnchantPanel.astro`,
  `pages/api/mc-enchants.json.ts`, `content.config.ts:190`, `mcNav.ts:36`.
- No generator for the mc records is in the repo; they were produced once.

## Source data

PrismarineJS minecraft-data at a pinned commit, `pc/1.21.11` (the server's
release):

- `entities.json`: 157 entities, 89 of them living mobs (types `hostile`,
  `animal`, `passive`, `water_creature`, `ambient`, `mob`). Gives numeric id,
  ref, display name, hitbox width/height, hostile/passive.
- `entityLoot.json` is only published for `pc/1.20`: 81 tables, some empty
  (fox). Mobs added after 1.20 (creaking, bogged, breeze, armadillo) have none.
- Not provided: health, attack damage, spawn biomes, neutral behaviour.

All 81 spawn eggs map to a mob ref; copper golem is not in 1.21.5.

The Minecraft Wiki (minecraft.wiki, CC BY-NC-SA 3.0) fills the gap, as the
OSRS Wiki did for `docs/osrs` (`docs/plans/osrs/enrichment-runbook.md`). One
`action=parse&prop=wikitext&section=0` call per mob returns its
`{{Infobox entity}}`: health, armor, damage per difficulty, behavior, mobtype,
spawn biomes, speed, size, knockback resistance, usable items. The intro
paragraph follows it. The wiki tracks the current release, ahead of the
server, so the generator reads each page as it stood on the release date of
the version `apps/mc/server/Dockerfile` runs (`ENV VERSION=1.21.11`, released
2025-12-09): `prop=revisions&rvstart=<date>&rvdir=older`. Fox at that date
(revision 3307113) spawns in five taiga and grove biomes; today's page adds
Dappled Forest, which the server does not have.

Licence, as settled for OSRS (`v4-thin-content.md` §3.2): facts are taken
freely; wiki text, copied or adapted, needs a `source` block (url, licence,
revision, fetch date), a rendered credit and ShareAlike line, and no ads on
that page (NC). Prose written in our own words from the facts needs neither.

## Work items

Each lands as its own commit with its check.

1. **Proto.** `schemas/proto/kbve/mc/v1/mc_mob.proto`: `Mob { id, ref, slug,
   display_name, kind (hostile/neutral/passive/boss), behavior, width, height,
   max_health, armor, attacks (per difficulty), movement_speed,
   knockback_resistance, spawn_biomes, spawn_egg (item ref), drops and
   usable_items (item refs), variants, about, faq,
   wiki (url, revision_id, fetched_at), data_version }`,
   `MobRegistry`. Config `packages/proto-zod/config/mc_mob.json`.
   Regenerate kbve-proto, proto-zod and `descriptor.binpb`.
   Check: proto-contract and `mirror.py plan` clean. Needs the owner's mirror
   review hash in `tools/git-mirror/reviewed/proto.txt`.
2. **Facts.** (done) A generator in kbve-py (`kbve.mc.mobs`, console script
   `kbve-mc-mobs`) writes
   `docs/mc/mobs/<slug>.mdx` for the server's mobs: ids and hitbox from a
   pinned minecraft-data download of the server's version, the infobox
   fields from the wiki at that release
   (`wiki: {url, revision_id, fetched_at}` kept in the record),
   `spawn_egg` resolved against `docs/mc/items`. A field the infobox lacks is
   left out, never guessed. Kind is hostile/neutral/passive/boss from the
   infobox `behavior`. Check: every record parses against the generated
   schema; every `spawn_egg`, drop and usable-item ref is an existing page.
   Records and pages land together: `llms.txt`, `api/docs-meta.json` and
   `api/sitegraph.json` list every docs entry, Starlight drafts included, so a
   record without a page would be advertised as a 404. Rerun `kbve-mc-mobs --root .` to regenerate them; the wiki and
   minecraft-data reads are cached under `~/.cache/kbve/mc`.
   Left out, because the page does not state one plain value: max_health of
   iron golem, magma cube, slime, wolf, panda; movement_speed of panda,
   vindicator, wither skeleton; refs with no item page yet (enchanted golden
   apple, nautilus armor, harness, music discs, tipped arrows, wool).
   Kind: boss when the intro links "boss mob", neutral when the behavior
   names neutral anywhere, else the behavior's first word.
3. **Prose.** (done: written per batch, then each batch fact-checked
   against its wiki page and record by a second agent; `about`, `faq` and
   `variants` survive a regenerate) description/lore/faq per mob, like the item records, written
   from step 2's facts (runbook beside this file, batches by subagent).
   Check: no field states a fact step 2 does not hold.
4. **Pages.** (done) `content.config.ts` gains `mc_mob`; `MCMobPanel.astro`,
   `MCMobsIndex/Grid/Browser`, `docs/mc/mobs/index.mdx`, `mcNav.ts` entry,
   `pages/api/mc-mobs.json.ts`. Check: astro build, page count +84.
5. **Links both ways.** (done: `MCMobLinks` on item and block panels) Spawn egg panel: "Spawns: <mob>". Mob panel: its
   egg, its drops. Check: e2e or a unit test on the link builders.
6. **Redirects (phase D).** (done: build.rs `MOBS`, villager professions
   from the record's `variants`) build.rs derives `/mc/items/<mob>` →
   `/mc/mobs/<mob>/` for each mob with no item or block page of the same slug.
   Salmon, cod, pufferfish and tropical fish are items as well as mobs: their
   item url stays the item. Check: the 10 Search Console urls (fox, villager,
   iron-golem, snow-golem, creaking, allay, camel, sniffer, llama, bee)
   redirect; `/mc/items/salmon/` does not.

## Decided

- Full prose ships with the section (step 3), not a later pass.
- Kinds: hostile, neutral, passive, boss.
- Villager professions are sections of the villager page;
  `/mc/items/librarian` goes to `/mc/mobs/villager/#librarian`.
- Stats come from the Minecraft Wiki infobox.
- Prose is written in our own words from the wiki's facts: no `source`
  credit block, ads stay. The record still keeps the wiki url and revision it
  was read at.
- The records are the server's source of truth: they describe the release
  `apps/mc/server` runs, read from the wiki as it stood then, and move with
  the server. `ref` is the join key with the server's entity registry; stat
  fields are named after the vanilla attributes (`max_health`,
  `movement_speed`, `armor`, `knockback_resistance`). The server's own
  creature kinds (pet dog, capital guard) are a later layer keyed on `ref`.
  The 1.21.5 item records can move up separately.
