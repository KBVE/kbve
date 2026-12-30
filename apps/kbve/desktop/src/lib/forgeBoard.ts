/** Filtering, facets and grouping for the board's issue and merge request lists. */

export interface BoardItem {
	number: number;
	title: string;
	labels: string[];
	author: string;
	assignees?: string[];
}

/** The catalog's status:: labels (tools/labels/labels.toml), in board order. */
export const STATUS_GROUPS = [
	'status::blocked',
	'status::changes-requested',
	'status::in-progress',
	'status::needs-review',
	'status::approved',
] as const;
/** Group key for items with no status:: label; deliberately not label-shaped. */
export const NO_STATUS = 'none';
/** Group key for items an agent session is on, shown above every status. */
export const WORKING = 'working';

/** Facet scopes shown first, in this order; any other scope follows. */
const SCOPE_ORDER = ['status', 'type', 'area', 'priority', 'agent'];
export const UNSCOPED = 'other';

export interface Indexed<T extends BoardItem> {
	item: T;
	text: string;
	scopes: Map<string, string[]>;
	status: string;
}

export function scopeOf(label: string): string {
	const at = label.indexOf('::');
	return at > 0 ? label.slice(0, at) : UNSCOPED;
}

/** Done once per fetched list, so typing in search only compares strings. */
export function indexItems<T extends BoardItem>(items: T[]): Indexed<T>[] {
	return items.map((item) => {
		const scopes = new Map<string, string[]>();
		for (const label of item.labels) {
			const scope = scopeOf(label);
			const list = scopes.get(scope);
			if (list) list.push(label);
			else scopes.set(scope, [label]);
		}
		const status =
			STATUS_GROUPS.find((s) => item.labels.includes(s)) ?? NO_STATUS;
		const text = [
			`#${item.number}`,
			item.title,
			item.author,
			...(item.assignees ?? []),
			...item.labels,
		]
			.join(' ')
			.toLowerCase();
		return { item, text, scopes, status };
	});
}

export interface Facet {
	scope: string;
	labels: { label: string; count: number }[];
}

export function facetsOf<T extends BoardItem>(indexed: Indexed<T>[]): Facet[] {
	const counts = new Map<string, Map<string, number>>();
	for (const { scopes } of indexed) {
		for (const [scope, labels] of scopes) {
			let byLabel = counts.get(scope);
			if (!byLabel) counts.set(scope, (byLabel = new Map()));
			for (const label of labels)
				byLabel.set(label, (byLabel.get(label) ?? 0) + 1);
		}
	}
	const rank = (scope: string) => {
		const i = SCOPE_ORDER.indexOf(scope);
		if (i >= 0) return i;
		return scope === UNSCOPED ? SCOPE_ORDER.length + 1 : SCOPE_ORDER.length;
	};
	return [...counts.entries()]
		.sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
		.map(([scope, byLabel]) => ({
			scope,
			labels: [...byLabel.entries()]
				.map(([label, count]) => ({ label, count }))
				.sort((a, b) => b.count - a.count || a.label.localeCompare(b.label)),
		}));
}

/**
 * Every search word must appear; within a scope any chosen label matches,
 * and every scope with a choice must match.
 */
export function filterItems<T extends BoardItem>(
	indexed: Indexed<T>[],
	query: string,
	selected: ReadonlySet<string>,
): Indexed<T>[] {
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	const wanted = new Map<string, Set<string>>();
	for (const label of selected) {
		const scope = scopeOf(label);
		const set = wanted.get(scope);
		if (set) set.add(label);
		else wanted.set(scope, new Set([label]));
	}
	if (words.length === 0 && wanted.size === 0) return indexed;
	return indexed.filter(({ text, scopes }) => {
		for (const word of words) if (!text.includes(word)) return false;
		for (const [scope, labels] of wanted) {
			const have = scopes.get(scope);
			if (!have || !have.some((l) => labels.has(l))) return false;
		}
		return true;
	});
}

export type Row<T extends BoardItem> =
	| { kind: 'group'; key: string; status: string; count: number; open: boolean }
	| { kind: 'item'; key: string; entry: Indexed<T> };

/** Items being worked first, then status groups in catalog order, then the unlabelled; empty groups are left out. */
export function buildRows<T extends BoardItem>(
	indexed: Indexed<T>[],
	collapsed: ReadonlySet<string>,
	working: ReadonlyMap<number, unknown> = new Map(),
): Row<T>[] {
	const groups = new Map<string, Indexed<T>[]>();
	for (const entry of indexed) {
		const key = working.has(entry.item.number) ? WORKING : entry.status;
		const list = groups.get(key);
		if (list) list.push(entry);
		else groups.set(key, [entry]);
	}
	const rows: Row<T>[] = [];
	for (const status of [WORKING, ...STATUS_GROUPS, NO_STATUS]) {
		const list = groups.get(status);
		if (!list) continue;
		const open = !collapsed.has(status);
		rows.push({ kind: 'group', key: `g:${status}`, status, count: list.length, open });
		if (open)
			for (const entry of list)
				rows.push({ kind: 'item', key: `i:${entry.item.number}`, entry });
	}
	return rows;
}

/** Whether a refetch changed anything the board shows, so an unchanged one costs no render or write. */
export function sameList<T extends { number: number; updated_at: string }>(
	a: T[],
	b: T[],
): boolean {
	if (a.length !== b.length) return false;
	for (let i = 0; i < a.length; i++)
		if (a[i].number !== b[i].number || a[i].updated_at !== b[i].updated_at)
			return false;
	return true;
}

const DATE = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
export function formatDate(iso: string): string {
	const d = new Date(iso);
	return Number.isNaN(d.getTime()) ? iso : DATE.format(d);
}
