import { authedApiFetch } from '@/lib/apiFetch';
import { esc } from '../dashboard/html';
import { REEL_PATH } from './reelService';

export type ReelKind = 'movies' | 'tv' | 'audio';

export interface ReelFound {
	info_hash: string;
	name: string;
	source: string;
	kind: ReelKind;
	size: number;
	/** Null where neither the source nor a tracker could say. */
	seeders: number | null;
	leechers: number | null;
	web: boolean;
	added: number | null;
	licence: string;
	page: string;
	add: string;
}

export interface ReelSourceOutcome {
	label: string;
	ok: boolean;
	count: number;
	error?: string;
}

export interface ReelSearchDocument {
	query: string;
	kind: ReelKind | null;
	count: number;
	sources: Record<string, ReelSourceOutcome>;
	results: ReelFound[];
}

export const REEL_KINDS: { value: ReelKind | ''; label: string }[] = [
	{ value: '', label: 'Everything' },
	{ value: 'movies', label: 'Films' },
	{ value: 'tv', label: 'TV' },
	{ value: 'audio', label: 'Audio' },
];

export async function searchReels(
	query: string,
	kind: ReelKind | '',
): Promise<ReelSearchDocument> {
	const params = new URLSearchParams({ q: query });
	if (kind) params.set('kind', kind);
	return authedApiFetch<ReelSearchDocument>(`${REEL_PATH}/search?${params}`);
}

export type ReelSort = 'match' | 'seeders' | 'newest' | 'size';

/** Adding an order is a line here. */
const ORDERS: Record<ReelSort, (a: ReelFound, b: ReelFound) => number> = {
	match: () => 0,
	seeders: (a, b) =>
		(b.seeders ?? -1) - (a.seeders ?? -1) ||
		(b.leechers ?? -1) - (a.leechers ?? -1),
	newest: (a, b) => (b.added ?? 0) - (a.added ?? 0),
	size: (a, b) => b.size - a.size,
};

export const REEL_SORTS: { value: ReelSort; label: string }[] = [
	{ value: 'match', label: 'Best match' },
	{ value: 'seeders', label: 'Most seeders' },
	{ value: 'newest', label: 'Newest' },
	{ value: 'size', label: 'Largest' },
];

/** The results in another order; ties keep reel's. */
export function sorted(results: ReelFound[], by: ReelSort): ReelFound[] {
	return [...results].sort(ORDERS[by] ?? ORDERS.match);
}

/** Seeders and leechers, as the trackers counted them. */
export function swarm(f: ReelFound): string {
	if (f.seeders === null) return 'peers unknown';
	return `${f.seeders} seed · ${f.leechers ?? 0} leech`;
}

/** The sources that could not be asked, named. */
export function unreachable(doc: ReelSearchDocument): string[] {
	return Object.values(doc.sources)
		.filter((s) => !s.ok)
		.map((s) => s.label);
}

/** The result rows, written as markup for the find binder. */
export function foundRows(
	doc: ReelSearchDocument,
	held: Set<string>,
	adding: Set<string>,
	size: (n: number) => string,
	by: ReelSort = 'match',
): string {
	return sorted(doc.results, by)
		.map((f) => {
			const label = held.has(f.info_hash)
				? 'Added'
				: adding.has(f.info_hash)
					? 'Adding…'
					: 'Fetch';
			const off = held.has(f.info_hash) || adding.has(f.info_hash);
			return `<li class="rl-row"><div class="rl-row__main"><a class="rl-row__name" href="${esc(f.page)}" target="_blank" rel="noopener noreferrer">${esc(f.name)}</a><span class="rl-row__facts"><span>${esc(f.licence)}</span><span title="Everything the torrent holds. Less may be fetched, and only that is charged.">${f.size > 0 ? `up to ${size(f.size)}` : 'size unknown'}</span><span title="Seeders and leechers the trackers know of">${esc(swarm(f))}</span>${f.web ? '<span title="Also comes straight from the source over the web">direct</span>' : ''}<span>${esc(doc.sources[f.source]?.label ?? f.source)}</span></span></div><div class="rl-row__actions"><button type="button" class="bd-btn" data-add="${esc(f.info_hash)}"${off ? ' disabled' : ''}>${label}</button></div></li>`;
		})
		.join('');
}
