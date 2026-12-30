/**
 * What the site says about the game, out of the `facts.json` the game writes.
 *
 * The pages used to type these lists by hand and drifted from the build that
 * shipped. The game's own test now writes `src/data/facts.json` and fails when
 * it is not equal to the game, so a page that renders from here cannot state
 * a mode, a seat count or a platform the game does not have.
 *
 * Words arrive as keys into the game's catalog and are read in English from
 * it, so a renamed mode is renamed here by the same edit that renames it in
 * the menu.
 */
import raw from '../data/facts.json';
import game from '../../../../../../schemas/i18n/locales/en/game.rareicon.json';
import { GameFactsSchema, type ContentRef } from '../schemas/generated/facts.zod';

type Tree = { [key: string]: string | Tree };

// Parsed at build time, so a facts.json the generated schema no longer
// describes fails the build rather than rendering undefined into a page.
const parsed = GameFactsSchema.safeParse(raw);
if (!parsed.success) {
	throw new Error(
		`src/data/facts.json does not match kbve.rareicon.v1.GameFacts -- regenerate it with the game's facts test:\n${parsed.error.message}`,
	);
}
const facts = parsed.data;

const listed = <T>(name: string, list: T[] | undefined): T[] => {
	if (!list?.length) throw new Error(`src/data/facts.json lists no ${name}`);
	return list;
};

/** English for a key in game.rareicon.json, e.g. `front.alone`. */
export const word = (key: string): string => {
	let at: string | Tree = game as Tree;
	for (const part of key.split('.')) {
		if (typeof at === 'string') break;
		at = at[part];
	}
	if (typeof at !== 'string') throw new Error(`game.rareicon.json has no ${key}`);
	return at;
};

const NUMBERS = [
	'zero', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten',
	'eleven', 'twelve', 'thirteen', 'fourteen', 'fifteen', 'sixteen', 'seventeen',
	'eighteen', 'nineteen', 'twenty',
];

/** A count as prose writes it: words to twenty, digits past it. */
export const spell = (n: number): string => NUMBERS[n] ?? String(n);

export const capital = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

/** "a, b and c", or with `or`. */
export const series = (items: string[], last = 'and'): string =>
	items.length < 2 ? (items[0] ?? '') : `${items.slice(0, -1).join(', ')} ${last} ${items.at(-1)}`;

// The menu writes a note as one lowercase clause around an em dash; a page
// writes it as sentences.
const sentences = (note: string): string =>
	note
		.split(/\s*—\s*/)
		.map(capital)
		.join('. ') + '.';

const where = (browser: boolean, steam: boolean): string =>
	browser && steam ? 'Browser and Steam' : browser ? 'Browser' : steam ? 'Steam' : 'Neither build';

export type Mode = {
	ref: string;
	name: string;
	/** The menu's note as sentences, ending in a full stop. */
	note: string;
	browser: boolean;
	steam: boolean;
	needsHost: boolean;
	/** Which builds offer it, e.g. "Browser and Steam". */
	where: string;
};

/** The modes in the start menu's order. */
export const modes: Mode[] = listed('modes', facts.modes).map((m) => ({
	ref: m.ref,
	name: word(m.name_key),
	note: sentences(word(m.note_key)),
	browser: m.browser,
	steam: m.steam,
	needsHost: m.needs_host,
	where: where(m.browser, m.steam),
}));

export const mode = (ref: string): Mode => {
	const found = modes.find((m) => m.ref === ref);
	if (!found) throw new Error(`src/data/facts.json has no mode ${ref}`);
	return found;
};

export const tagline = word(facts.tagline_key);

export const lobby = {
	fewest: facts.lobby.fewest_seats,
	most: facts.lobby.most_seats,
};

export const warSim = {
	sides: facts.war_sim.sides,
	squads: facts.war_sim.squads_per_side,
	bodies: facts.war_sim.bodies_per_squad,
	generals: facts.war_sim.generals_per_side,
};

const names = (list: ContentRef[]) => list.map((c) => c.name);

export const professions: string[] = names(listed('professions', facts.professions));
export const callings: string[] = names(listed('callings', facts.callings));

const PLATFORMS: Record<string, string> = {
	windows: 'Windows',
	linux: 'Linux',
	'macos-arm64': 'macOS on Apple silicon',
};

export type SteamApp = {
	appId: number;
	free: boolean;
	platforms: string[];
	/** "Windows, Linux and macOS on Apple silicon". */
	platformText: string;
	store: string;
};

const app = (role: 'full' | 'demo'): SteamApp => {
	const found = listed('steam apps', facts.steam_apps).find((a) => a.role === role);
	if (!found) throw new Error(`src/data/facts.json has no ${role} Steam app`);
	const platforms = listed(`platforms for ${role}`, found.platforms).map((p) => {
		const label = PLATFORMS[p];
		if (!label) throw new Error(`facts.ts has no label for the Steam platform ${p}`);
		return label;
	});
	return {
		appId: found.app_id,
		free: found.free,
		platforms,
		platformText: series(platforms),
		store: `https://store.steampowered.com/app/${found.app_id}/RareIcon/`,
	};
};

export const steam = { full: app('full'), demo: app('demo') };

export const realm = {
	ref: facts.realm.ref,
	primary: facts.realm.primary,
	secondary: facts.realm.secondary,
	tertiary: facts.realm.tertiary,
};

export type RelicMark = {
	/** The item's name, as the game shows it. */
	name: string;
	/** How one is come by, in English. */
	found: string;
	itemRef: string;
};

/**
 * The catalog variants the game paints a relic from, at "term/variant". Read
 * from the relic table through the game, so a variant is marked here exactly
 * when a relic is painted from it.
 */
export const relicsByVariant: Map<string, RelicMark> = new Map(
	listed('relics', facts.relics).map((r) => {
		if (!r.term_ref || !r.variant_ref || !r.name || !r.item_ref) {
			throw new Error(`src/data/facts.json has an incomplete relic ${r.item_ref}`);
		}
		return [`${r.term_ref}/${r.variant_ref}`, { name: r.name, found: word(r.found_key), itemRef: r.item_ref }];
	}),
);
if (relicsByVariant.size !== facts.relics?.length) {
	throw new Error('src/data/facts.json paints two relics from one catalog variant');
}
