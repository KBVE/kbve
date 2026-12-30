import { getCategoryNames } from '@/data/types/ItemCategoryTypes';
import { RARITY_META } from './itemNav';

/** The rarity colours the item pages already use, so a tile and its page agree. */
export const RARITY_THEME: Record<string, { accent: string; accent2: string }> = {
	common: { accent: '#94a3b8', accent2: '#cbd5e1' },
	uncommon: { accent: '#22c55e', accent2: '#4ade80' },
	rare: { accent: '#3b82f6', accent2: '#60a5fa' },
	epic: { accent: '#a855f7', accent2: '#c084fc' },
	legendary: { accent: '#f59e0b', accent2: '#fbbf24' },
	mythic: { accent: '#f43f5e', accent2: '#fb7185' },
};

/** The types a reader filters by, in the order a game wiki lists them;
 *  Combat and Skilling are on most items and narrow nothing. */
export const TYPE_FILTERS = [
	'Weapon',
	'Armor',
	'Tool',
	'Food',
	'Drink',
	'Potion',
	'Material',
	'Resource',
	'Magic',
	'Quest',
	'Utility',
] as const;

/** Item tags that name a game, with how each is written. */
export const GAMES: Record<string, string> = {
	rareicon: 'RareIcon',
	isometric: 'Isometric',
	herbmail: 'Herbmail',
	discordsh: 'DiscordSH',
	arpg: 'ARPG',
	vanguard: 'Vanguard',
};

export interface CatalogRow {
	slug: string;
	name: string;
	rarity: string;
	types: string[];
	primary: string;
	price: number;
	img: string;
	games: string[];
	blurb: string;
}

interface Entry {
	id: string;
	data: Record<string, unknown>;
}

const slugOf = (id: string) => id.replace(/\.(mdx|md)$/i, '');

export function buildRows(entries: readonly Entry[]): CatalogRow[] {
	return entries
		.filter((e) => slugOf(e.id) !== 'index' && e.data.key !== 0 && e.data.drafted !== true)
		.map((e) => {
			const d = e.data;
			const mask = Number(d.type_flags) || 0;
			const all = mask ? (getCategoryNames(mask) as string[]) : [];
			const types = TYPE_FILTERS.filter((t) => all.includes(t));
			const tags = Array.isArray(d.tags) ? (d.tags as unknown[]).map(String) : [];
			const blurb = String(d.description ?? '').trim().split(/\n+/)[0] ?? '';
			return {
				slug: slugOf(e.id),
				name: String(d.name ?? slugOf(e.id)),
				rarity: String(d.rarity ?? 'common'),
				types,
				primary: types[0] ?? all.find((t) => t !== 'Combat' && t !== 'Skilling') ?? all[0] ?? 'Item',
				price: Number(d.buy_price) || 0,
				img: typeof d.img === 'string' ? d.img : '',
				games: tags.filter((t) => t in GAMES),
				blurb,
			};
		});
}

/** Two letters for an item with no art: the initials of its first two
 *  words, or the first two letters of a single word. */
export function monogram(name: string): string {
	const words = name.replace(/[^\p{L}\p{N}\s]/gu, '').trim().split(/\s+/).filter(Boolean);
	if (!words.length) return '?';
	if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
	return (words[0][0] + words[1][0]).toUpperCase();
}

export const RARITY_ORDER = RARITY_META.map((m) => m.key);

export type SortId = 'name' | 'price-asc' | 'price-desc';

export interface Filters {
	q: string;
	rarity: string;
	type: string;
	game: string;
	sort: SortId;
}

const SORTS = new Set<string>(['name', 'price-asc', 'price-desc']);

export function readFilters(search: string): Filters {
	const p = new URLSearchParams(search);
	const rarity = p.get('rarity') ?? '';
	const type = p.get('type') ?? '';
	const game = p.get('game') ?? '';
	const sort = p.get('sort') ?? '';
	return {
		q: (p.get('q') ?? '').slice(0, 80),
		rarity: RARITY_ORDER.includes(rarity) ? rarity : '',
		type: (TYPE_FILTERS as readonly string[]).includes(type) ? type : '',
		game: game in GAMES ? game : '',
		sort: (SORTS.has(sort) ? sort : 'name') as SortId,
	};
}

export function writeFilters(f: Filters): string {
	const p = new URLSearchParams();
	if (f.q) p.set('q', f.q);
	if (f.rarity) p.set('rarity', f.rarity);
	if (f.type) p.set('type', f.type);
	if (f.game) p.set('game', f.game);
	if (f.sort !== 'name') p.set('sort', f.sort);
	const s = p.toString();
	return s ? `?${s}` : '';
}

/** What a tile carries for the filter to read, so the page filters its own
 *  markup and the full list still stands without script. */
export interface TileData {
	name: string;
	rarity: string;
	types: string;
	games: string;
	price: number;
}

const fold = (s: string) => s.toLowerCase().normalize('NFKD').replace(/[̀-ͯ]/g, '');

export function matches(t: TileData, f: Filters): boolean {
	if (f.rarity && t.rarity !== f.rarity) return false;
	if (f.type && !t.types.split(' ').includes(f.type)) return false;
	if (f.game && !t.games.split(' ').includes(f.game)) return false;
	if (f.q) {
		const words = fold(f.q).split(/\s+/).filter(Boolean);
		const hay = fold(t.name);
		if (!words.every((w) => hay.includes(w))) return false;
	}
	return true;
}

export function compare(sort: SortId) {
	return (a: TileData, b: TileData) =>
		sort === 'price-asc'
			? a.price - b.price || a.name.localeCompare(b.name)
			: sort === 'price-desc'
				? b.price - a.price || a.name.localeCompare(b.name)
				: a.name.localeCompare(b.name);
}

export const priceText = (n: number) => `${n.toLocaleString('en-US')} $KHash`;
