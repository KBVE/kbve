import type { Bump } from './depsView';

export interface PlatformItem {
	name: string;
	current: string;
	latest: string;
	behind: Bump | null;
	/** A newer patch of the minor in use, when `latest` is further off. */
	patch: string | null;
	/** The node could not be asked; a pinned client's version stands in. */
	assumed: boolean;
}

export interface PlatformView {
	generatedAt: string;
	total: number;
	behind: Record<Bump, number>;
	unread: string[];
	items: PlatformItem[];
}

const BUMPS: Bump[] = ['major', 'minor', 'patch'];
const isBump = (b: unknown): b is Bump => BUMPS.includes(b as Bump);
const text = (v: unknown): string | null => (typeof v === 'string' && v ? v : null);

function item(raw: unknown): PlatformItem | null {
	const r = (raw ?? {}) as Record<string, unknown>;
	const name = text(r['name']);
	const current = text(r['current']);
	const latest = text(r['latest']);
	if (!name || !current || !latest) return null;
	return { name, current, latest, behind: isBump(r['behind']) ? r['behind'] : null, patch: text(r['patch']), assumed: r['assumed'] === true };
}

export function platformView(raw: unknown): PlatformView | null {
	const r = (raw ?? {}) as Record<string, unknown>;
	if (r['schema'] !== 1 || typeof r['generated_at'] !== 'string' || !Array.isArray(r['items'])) return null;
	const rank = (i: PlatformItem) => (i.behind ? BUMPS.indexOf(i.behind) : BUMPS.length);
	const items = r['items'].map(item).filter((i): i is PlatformItem => i !== null);
	items.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
	return {
		generatedAt: r['generated_at'],
		total: items.length,
		behind: Object.fromEntries(BUMPS.map((b) => [b, items.filter((i) => i.behind === b).length])) as Record<Bump, number>,
		unread: Array.isArray(r['unread']) ? r['unread'].filter((n): n is string => typeof n === 'string') : [],
		items,
	};
}
