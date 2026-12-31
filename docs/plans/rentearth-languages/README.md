# RentEarth — Languages

The game speaks one `Language` (`game/src/language.rs`), picked in the menu's
Settings tab and kept in `settings.json`; otherwise the machine's own, otherwise
English. The story follows it mid-scene. This plan is what is left between that
and a game a player in any of our languages, or the next ones, can read.

## How text is lettered

| Surface | Faces, first that has the letter |
| --- | --- |
| Story balloons, names, choices, prompt | Comic Neue, Noto Sans Devanagari, Noto Sans JP (`story/panel.rs` `FONTS`) |
| Menu words (tabs, settings, the bag and hold, the drone's case, the galley, the engineering board, the scanner) | `schemas/i18n/locales/<code>/game.rentearth.json`, through `kbve_i18n::I18n`, English beneath; a ship's or a drone's misfit and a mount's name come from the registry in English |
| Menus through `ui::text` | Fira Mono, Noto Sans Devanagari, Noto Sans JP (`ui::faces`) |
| Every other `TextFont` (HUD, prompts, loading, weapons, tooltips) | Fira Mono alone: Bevy's default face, replaced at start-up with the whole of it |

`moon run rentearth:fonts` (kbve.story.fonts) makes the Noto faces from pinned sources (bold instances;
Japanese cut to kana, General Punctuation, full-width forms and the kanji our
catalogs and language names say) and copies Fira and every licence beside them.
Tests: every letter of every catalog and English line in the story faces;
every item name and description, and every language's own name, in the menu
faces; each `.ttf` has its `-OFL.txt`.

There are no system fonts: `system_font_discovery` and
`complex_script_segmentation` are off, so a letter no listed face has is a box.

## Next

Found by a font audit on 2026-11-26.

| # | What | Why | Fix | Test |
| --- | --- | --- | --- | --- |
| 1 | ~~Hindi and Japanese on the surfaces with Fira alone~~ done: any text in the default face falls through to Noto (`language::lettered`) | Translated HUD, loading and tooltips would be boxes | Use `ui::faces()` in every `TextFont`, once those surfaces read a catalog | Catch any `TextFont { .. default() }` left |
| 2 | ~~Item names and descriptions in the bag~~ done: `ItemDefs` is said in the language spoken, English beneath | `inventory_ui` reads `ItemDefs`, not the catalog | Read `itemdb.<ref>.name` / `.description` through the language | The existing item letter test, per language |
| 3 | ~~The tooltip cuts a description at 140 `char`s~~ done: at a letter (`language::first`) | Can split a Devanagari cluster and leave a stray mark | Cut at a grapheme | Yes |
| 4 | One face order for every language | Chinese would get Japanese shapes for the same codepoint; `Language::of` drops script and region (`zh-Hant`, `pt-BR`) | A face list per language; keep script and region | Each language's list starts with its own CJK face |
| 5 | ~~Japanese lines take `… — “ ”` from Comic Neue~~ done: the story reaches for a language's own face first | Latin-baseline ellipsis and short dash in Japanese | Put the JP face first for `ja` (with 4) | Which face draws each letter |
| 6 | Vietnamese, Turkish, Cyrillic | Comic Neue lacks Latin Extended Additional, ğ/İ and Cyrillic; per-letter fallback would mix faces inside a word | One face covering the whole language per locale | Coverage, and one face per word |
| 7 | Thai, Lao, Khmer | No spaces between words; parley does not break them without `complex_script_segmentation` | Turn the feature on with the first such language, add the face | A line with no spaces wraps |
| 8 | Arabic, Hebrew | parley shapes and orders them, but balloons use `Justify::Left`/`Center`, the name tag sits `left:`, choices read `N   label` | `Justify::Start`; mirror the tag and the choice number | Layout of a right-to-left line |
| 9 | ~~Typing cuts a Hindi letter~~ done: the typed part ends at a letter (`language::whole`) | Revealed per `char`, 1.4 to a cluster | Reveal by grapheme | Yes |
| 10 | Japanese sits ~0.05 em low, Devanagari pokes 0.05 em above the line; the name tag's padding is 0.001 h | Measured; nothing clips today | More padding on the tag | Screenshots |
| 11 | Emoji | No emoji face is registered | Only if players can type or we write them | Coverage already catches them in catalogs |
| 12 | Translations | Zero Hour has none in Hindi or Japanese yet | A translator; run `moon run rentearth:fonts` after, the tests say when | Already |
| 13 | Licences in release builds | Not checked how `assets/fonts/*.txt` are packaged | Confirm they ship; add a third-party notice to `LICENSE.md` | A packaging check |
