import { esc } from './html';
import { readFilters, writeFilters, type Filters } from './clickhouseView';

/** A named filter preset; `query` is the page's own search string for it. */
export interface SavedView {
	id: string;
	name: string;
	query: string;
}

export const VIEWS_KEY = 'clickhouse:views';
export const VIEW_NAME_MAX = 40;
const VIEWS_MAX = 24;

export const SEEDED_VIEWS: readonly SavedView[] = [
	{ id: 'errors-24h', name: 'Errors · 24h', query: '?range=24h&level=error' },
	{ id: 'all-6h', name: 'All · 6h', query: '' },
	{ id: 'warnings-24h', name: 'Warnings · 24h', query: '?range=24h&level=warn' },
];

/** A bucket window is a moment, not a preset, so it is never saved. */
export function viewQuery(f: Filters): string {
	return writeFilters({ ...f, from: 0, to: 0 });
}

function slug(name: string): string {
	return name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'view';
}

function isView(v: unknown): v is SavedView {
	const o = v as SavedView;
	return !!o && typeof o.id === 'string' && typeof o.name === 'string' && typeof o.query === 'string';
}

/** The seeds until the browser has a list of its own; after that, its list, removals included. */
export function parseViews(raw: string | null): SavedView[] {
	if (raw == null) return [...SEEDED_VIEWS];
	try {
		const parsed: unknown = JSON.parse(raw);
		if (!Array.isArray(parsed)) return [...SEEDED_VIEWS];
		return parsed
			.filter(isView)
			.slice(0, VIEWS_MAX)
			.map((v) => ({ ...v, name: v.name.slice(0, VIEW_NAME_MAX), query: viewQuery(readFilters(v.query)) }));
	} catch {
		return [...SEEDED_VIEWS];
	}
}

export function loadViews(store: Pick<Storage, 'getItem'> | null = globalThis.localStorage ?? null): SavedView[] {
	try {
		return parseViews(store?.getItem(VIEWS_KEY) ?? null);
	} catch {
		return [...SEEDED_VIEWS];
	}
}

export function storeViews(views: readonly SavedView[], store: Pick<Storage, 'setItem'> | null = globalThis.localStorage ?? null): void {
	try {
		store?.setItem(VIEWS_KEY, JSON.stringify(views));
	} catch {
		/* quota or storage off: the list still holds for this visit */
	}
}

/** Saving under a name already taken, case aside, moves that view to the new filters. */
export function saveView(views: readonly SavedView[], name: string, f: Filters): SavedView[] {
	const clean = name.trim().replace(/\s+/g, ' ').slice(0, VIEW_NAME_MAX);
	if (!clean) return [...views];
	const query = viewQuery(f);
	const same = views.find((v) => v.name.toLowerCase() === clean.toLowerCase());
	if (same) return views.map((v) => (v === same ? { ...v, name: clean, query } : v));
	const ids = new Set(views.map((v) => v.id));
	const base = slug(clean);
	let id = base;
	for (let n = 2; ids.has(id); n++) id = `${base}-${n}`;
	return [...views, { id, name: clean, query }].slice(-VIEWS_MAX);
}

export function dropView(views: readonly SavedView[], id: string): SavedView[] {
	return views.filter((v) => v.id !== id);
}

export function activeView(views: readonly SavedView[], f: Filters): SavedView | undefined {
	const q = writeFilters(f);
	return views.find((v) => v.query === q);
}

export function viewsHtml(views: readonly SavedView[], activeId: string | undefined): string {
	return views
		.map((v) => {
			const on = v.id === activeId;
			return `<li class="chx-view"${on ? ' data-active' : ''}><button type="button" class="chx-view__pick" data-ch-saved="${esc(v.id)}" aria-pressed="${on}">${esc(v.name)}</button><button type="button" class="chx-view__x" data-ch-saved-drop="${esc(v.id)}" aria-label="Remove saved view ${esc(v.name)}">×</button></li>`;
		})
		.join('');
}
