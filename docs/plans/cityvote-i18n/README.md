# cityvote.com — Español first

cityvote.com in Spanish, then the other languages in
`schemas/i18n/locales/locales.json`. English stays the site as it is: every
step below leaves the English pages byte-for-byte the same until Spanish is
switched on. The rules are the ones in
[rentearth-web-i18n](../rentearth-web-i18n/README.md); this plan adds what a
newsroom needs on top of them.

## Rules

| Rule | How it is held |
| --- | --- |
| One address per language: `/…`, `/es/…`, same slug under the prefix | Astro `i18n`, `prefixDefaultLocale: false`; a version's address is derived, never stored |
| `hreflang` to every version that exists, itself included, `x-default` to English | One `<Alternates>` in `Layout.astro`, fed the versions the page has |
| Each version's canonical is itself | `Layout.astro` already builds it from `Astro.url` |
| No English under `/es/` | The build fails on a missing key; a page exists in Spanish only once all of it is |
| No redirect by IP or `Accept-Language` | A switcher in the masthead, to the page's other version or else that language's front page |
| `<html lang>`, `og:locale`, `inLanguage` per version | `Layout.astro`, `lib/seo.ts` |
| Sitemaps list each page's other versions | `@astrojs/sitemap` `i18n`; the news sitemap writes `<news:language>es` |

## Where the words live

| Words | Where |
| --- | --- |
| The site's own: masthead, nav, footer, buttons, empty states, dates' wording | `schemas/i18n/locales/<lang>/web.cityvote.json`, English authoritative |
| Topic names and lines (`lib/topics.ts`) | Same catalog, `topics.<slug>.name` / `.line` |
| About page: flow cards, ladder, standards | Same catalog |
| A story | Its own file per language: `content/stories/es/<slug>.mdx` |
| Legal | kbve.com/legal, as it is; English only |

A story is not a string table: a translation is its own document, checked and
signed off like the original. It carries two new fields in
`kbve.article.v1.Article`:

```proto
optional string lang = 15;      // BCP 47; absent is "en"
optional string original = 16;  // slug of the story this translates
```

The build refuses a translation whose `original` does not exist, and one whose
structured facts differ from the original's: vote counts, timeline dates,
sources.

## How a Spanish story is made

The same flow as on /about/, one step longer: the signed-off English story is
translated (AI agents draft it, as they proofread now), and a person who reads
Spanish signs the translation off before it runs. It is dated on its own, and a
correction to the original is owed to the translation the same day; the build
lists translations older than their original's last update.

The About page says so in both languages, and the AI note on a story says what
was translated and by whom it was checked.

## The forum

One thread per story, in whichever language a reader writes. The Spanish story
links the original's thread; the doorbell keys on the story, so a translation
never opens a second one.

## Steps

Steps 1 to 6 shipped together in cityvote-web 1.0.24, the Nvidia story the first in Spanish. Step 7 waits.

1. **Proto.** `lang` and `original` on `Article`; both regenerated, the mirror
   review updated.
2. **Words out of the markup.** `web.cityvote.json` in English; the layout,
   pages and topics read it. The built English site is identical to the live one.
3. **Routing and alternates.** Astro `i18n`, `<Alternates>`, `lang`, the
   switcher, the sitemaps; every page still English only, so no alternate is
   emitted and the switcher is hidden.
4. **A test of the rules** on the built site: every `hreflang` set reciprocal
   with `x-default`; every canonical its own address; no English catalog text
   under `/es/`; every translation's facts match its original's.
5. **Español, the site.** `es/web.cityvote.json`; `/es/`, `/es/about/`, the
   topic pages, `/es/rss.xml`. `/es/` lists Spanish stories only and links the
   English edition; a topic is listed in Spanish once it has a Spanish story.
6. **Español, the stories.** Chosen ones only: a story is translated when an
   editor picks it, starting with the Nvidia story. Each needs its reader's
   sign-off.
7. **Português, हिन्दी, 日本語** by the same steps. The two non-Latin scripts
   need Noto Sans Devanagari and Noto Sans JP, loaded only on their pages.

## To decide

- **Who signs off Spanish.** Nothing goes live in Spanish until someone who
  reads it has read it. Who is that reader?
- **Which Spanish.** Neutral Latin American Spanish, written for readers in the
  US, is the default this plan assumes.
