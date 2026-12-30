import type { GraphEntity, SiteGraphInput } from './buildGraphIndex';

export type Scope = 'all' | 'moon' | 'graphify' | 'site';

export interface DocRow {
	slug: string;
	title: string;
}

// buildGraphIndex emits no entity for a doc that matches no project, so the
// build-time rows are the pages the site graph links most; the rest of the docs
// corpus has its own search and would only bury the projects.
export const SITE_ROWS = 50;

export function topSiteDocs(
	site: SiteGraphInput,
	limit: number = SITE_ROWS,
): DocRow[] {
	return Object.entries(site)
		.map(([slug, node]) => ({
			slug,
			title: node.title || slug,
			weight: (node.backlinks?.length ?? 0) + (node.links?.length ?? 0),
		}))
		.filter((r) => r.slug && r.weight > 0)
		.sort((a, b) => b.weight - a.weight || a.slug.localeCompare(b.slug))
		.slice(0, limit)
		.map(({ slug, title }) => ({ slug, title }));
}

export const scopeMatch = (e: GraphEntity, s: Scope): boolean => {
	if (s === 'all') return true;
	if (s === 'moon') return !!e.moon;
	if (s === 'graphify') return !!e.graphify;
	return !!(e.docs && e.docs.length) || e.kind === 'doc';
};

/** Cheap relevance: exact > prefix > substring over name/root/dir/doc titles. */
export function score(e: GraphEntity, q: string): number {
	if (!q) return e.kind === 'project' ? 2 : 1;
	const name = e.name.toLowerCase();
	if (name === q) return 100;
	if (name.startsWith(q)) return 80;
	if (name.includes(q)) return 60;
	if (e.root?.toLowerCase().includes(q)) return 40;
	if (e.graphify?.label.toLowerCase().includes(q)) return 30;
	if (e.docs?.some((d) => d.title.toLowerCase().includes(q))) return 20;
	return 0;
}

/** Whether a server-written doc row stays visible; `q` is trimmed and lowercased. */
export function docRowVisible(row: DocRow, q: string, scope: Scope): boolean {
	if (scope === 'moon' || scope === 'graphify') return false;
	if (!q) return true;
	return (
		row.title.toLowerCase().includes(q) || row.slug.toLowerCase().includes(q)
	);
}
