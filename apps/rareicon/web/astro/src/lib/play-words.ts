/**
 * The loader's words, out of `schemas/i18n`, read when Astro builds `/play`.
 *
 * The page is one static file for every player, so the English is written
 * into its markup and every offered locale rides along as JSON for the
 * page's own script to swap in. English is beneath every locale: a key a
 * translation lacks shows the English, never a blank.
 */
import listed from '../../../../../../schemas/i18n/locales/locales.json';

type Tree = { [key: string]: string | Tree };

const web = import.meta.glob<Tree>('../../../../../../schemas/i18n/locales/*/web.rareicon.json', {
	eager: true,
	import: 'default',
});
const game = import.meta.glob('../../../../../../schemas/i18n/locales/*/game.rareicon.json');

const code_of = (path: string) => path.split('/').at(-2) ?? '';

const flatten = (tree: Tree, prefix = '', into: Record<string, string> = {}) => {
	for (const [name, value] of Object.entries(tree)) {
		const key = prefix ? `${prefix}.${name}` : name;
		if (typeof value === 'string') into[key] = value;
		else flatten(value, key, into);
	}
	return into;
};

const catalogs = Object.fromEntries(
	Object.entries(web).map(([path, tree]) => [code_of(path), flatten(tree)]),
);

// Offered once the game itself can speak it: a loader in Spanish in front of
// a game in English is a promise the game does not keep.
const playable = new Set(Object.keys(game).map(code_of));

export const OFFERED: { code: string; name: string }[] = listed.filter(({ code }) =>
	playable.has(code),
);

export const ENGLISH: Record<string, string> = catalogs.en ?? {};

/** What the page's script reads: every offered locale's words, English first. */
export const WORDS = {
	offered: OFFERED,
	words: Object.fromEntries(
		OFFERED.map(({ code }) => [code, catalogs[code] ?? {}]).concat([['en', ENGLISH]]),
	),
};

/** English, for the markup the page is built with. */
export const t = (key: string): string => {
	const text = ENGLISH[key];
	if (text === undefined) throw new Error(`web.rareicon.json has no ${key}`);
	return text;
};
