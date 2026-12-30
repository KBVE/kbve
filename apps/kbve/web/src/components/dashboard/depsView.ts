export type Bump = 'major' | 'minor' | 'patch';
export type Ecosystem = 'npm' | 'cargo';

export interface DepItem {
	name: string;
	current: string;
	latest: string;
	wanted?: string;
	type?: string;
	bump: Bump | null;
	breaking: boolean;
	deprecated: boolean;
	dependents: string[];
}

export interface DepsGroup {
	count: number;
	breaking: number;
	items: DepItem[];
}

export interface DepsView {
	generatedAt: string;
	total: number;
	breaking: number;
	npm: DepsGroup;
	cargo: DepsGroup;
}

const BUMP_RANK: Record<Bump, number> = { major: 0, minor: 1, patch: 2 };

function parts(v: string): number[] | null {
	const m = /(\d+)\.(\d+)\.(\d+)/.exec(v);
	return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

// Schema 1 feeds carry only `major`; these derive what schema 2 states.
export function bumpOf(current: string, latest: string): Bump | null {
	const c = parts(current);
	const l = parts(latest);
	if (!c || !l) return null;
	if (c[0] !== l[0]) return 'major';
	if (c[1] !== l[1]) return 'minor';
	return c[2] !== l[2] ? 'patch' : null;
}

export function breakingOf(current: string, latest: string): boolean {
	const c = parts(current);
	const l = parts(latest);
	if (!c || !l) return false;
	if (c[0] || l[0]) return c[0] !== l[0];
	if (c[1] || l[1]) return c[1] !== l[1];
	return c[2] !== l[2];
}

function item(raw: Record<string, unknown>): DepItem | null {
	const name = raw['name'];
	const current = raw['current'];
	const latest = raw['latest'];
	if (
		typeof name !== 'string' ||
		typeof current !== 'string' ||
		typeof latest !== 'string'
	)
		return null;
	const bump = (raw['bump'] as Bump | null | undefined) ?? bumpOf(current, latest);
	return {
		name,
		current,
		latest,
		wanted: typeof raw['wanted'] === 'string' ? raw['wanted'] : undefined,
		type: typeof raw['type'] === 'string' ? raw['type'] : undefined,
		bump,
		breaking:
			typeof raw['breaking'] === 'boolean'
				? raw['breaking']
				: breakingOf(current, latest),
		deprecated: raw['deprecated'] === true,
		dependents: Array.isArray(raw['dependents'])
			? (raw['dependents'] as unknown[]).filter(
					(d): d is string => typeof d === 'string',
				)
			: [],
	};
}

// Breaking first, then the widest-reaching: the top of each table is the next
// upgrade worth a pass, not the first name in the alphabet.
export function sortItems(items: DepItem[]): DepItem[] {
	return [...items].sort(
		(a, b) =>
			Number(b.breaking) - Number(a.breaking) ||
			(a.bump ? BUMP_RANK[a.bump] : 3) - (b.bump ? BUMP_RANK[b.bump] : 3) ||
			b.dependents.length - a.dependents.length ||
			a.name.localeCompare(b.name),
	);
}

function group(raw: unknown): DepsGroup {
	const list = Array.isArray((raw as { items?: unknown })?.items)
		? ((raw as { items: Record<string, unknown>[] }).items
				.map(item)
				.filter(Boolean) as DepItem[])
		: [];
	const items = sortItems(list);
	return {
		count: items.length,
		breaking: items.filter((i) => i.breaking).length,
		items,
	};
}

export function depsView(raw: unknown): DepsView | null {
	if (!raw || typeof raw !== 'object') return null;
	const r = raw as Record<string, unknown>;
	const npm = group(r['node']);
	const cargo = group(r['rust']);
	return {
		generatedAt: typeof r['generated_at'] === 'string' ? r['generated_at'] : '',
		total: npm.count + cargo.count,
		breaking: npm.breaking + cargo.breaking,
		npm,
		cargo,
	};
}

export function bumpMix(items: DepItem[]): Record<Bump, number> {
	const mix: Record<Bump, number> = { major: 0, minor: 0, patch: 0 };
	for (const i of items) if (i.bump) mix[i.bump]++;
	return mix;
}

export function widestBreaking(
	view: DepsView,
	n: number,
): (DepItem & { eco: Ecosystem })[] {
	return [
		...view.npm.items.map((i) => ({ ...i, eco: 'npm' as const })),
		...view.cargo.items.map((i) => ({ ...i, eco: 'cargo' as const })),
	]
		.filter((i) => i.breaking && i.dependents.length > 0)
		.sort(
			(a, b) =>
				b.dependents.length - a.dependents.length ||
				a.name.localeCompare(b.name),
		)
		.slice(0, n);
}

export function registryUrl(eco: Ecosystem, name: string): string {
	return eco === 'npm'
		? `https://www.npmjs.com/package/${name}`
		: `https://crates.io/crates/${encodeURIComponent(name)}`;
}
