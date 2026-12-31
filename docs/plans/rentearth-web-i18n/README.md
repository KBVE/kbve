# rentearth.com — Languages

rentearth.com in the game's languages (`schemas/i18n/locales/locales.json`:
English, Español, Português, हिन्दी, 日本語) without Google reading a language
version as a copy of another. English is the site as it is; every step below
leaves it byte-for-byte the same until a second language is switched on.

## Rules

What Google needs to read the versions as one page in several languages:

| Rule | How it is held |
| --- | --- |
| One address per language: `/`, `/es/`, `/pt/`, `/hi/`, `/ja/` | Astro `i18n` routing, `prefixDefaultLocale: false`, so English keeps its addresses |
| `hreflang` to every version, itself included, and `x-default` to English | One `<Alternates>` in `Layout.astro`, from the list of languages the page exists in |
| Each version's canonical is itself | `Layout.astro` already builds it from `Astro.url` |
| A page exists in a language only once all of it is translated | The build fails on a missing key, and lists a page under a language only where its content is there; no fallback to English text under `/es/` |
| No redirect by IP or `Accept-Language` | A language switcher; the choice kept in `localStorage`, read only to mark the switcher |
| `<html lang>` and `og:locale` per version | `Layout.astro` |
| The sitemap lists each page's other versions | `@astrojs/sitemap` `i18n` |

## Where the words live

No words are written twice, and none are kept in the site.

| Words | Where | Precedent |
| --- | --- | --- |
| The page's own: nav, headings, buttons, table labels, footer | `schemas/i18n/locales/<lang>/web.rentearth.json`, English authoritative | `web.rareicon.json`, read by rareicon's `/play` |
| Feature rows' title and line; a take's alt and line | An `i18n:` block in the row, keyed by language and field | `docs/dialoguedb/zero-hour.mdx` |
| The design document | English only | Everyone working on the game reads English; it has no other versions and no `hreflang` |
| Rows on kbve.com the design document links | Linked as they are; kbve.com's own language is its concern | |

The `i18n:` block is not in `kbve.media.v1` or `kbve.article.v1` `Feature`
today, and the site refuses a key the proto lacks. It goes into the protos
first, as one `map`-free field, following `kbve.common.v1.LocaleTable`'s
reasoning for ordered entries.

## Steps

Each is its own merge request; nothing a visitor sees changes until 5.

1. **Proto.** `i18n` on `Media`'s `Take` and on `Feature`.
2. **Words out of the markup.** `web.rentearth.json` in English; the pages read
   it. The built English pages are identical to the live ones.
3. **Routing and alternates.** Astro `i18n`, `<Alternates>`, `lang`, the sitemap,
   the switcher; every page still English only, so no alternate is emitted.
4. **A test of the rules.** On the built site: every `hreflang` set is
   reciprocal and has `x-default`; every canonical is its own address; no page
   under a language prefix holds an English key's text.
5. **Español and Português.** Zero Hour already has both. The home page.
6. **हिन्दी and 日本語.** Geologica has neither script: Noto Sans Devanagari and
   Noto Sans JP, loaded only on those pages.

## To decide

- **Who translates.** A draft by an agent is quick; a language should not go
  live until someone who reads it has read it. Which languages have a reader?
