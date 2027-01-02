import type {
	Extractor,
	SiteGraphData,
	SiteGraphEntry,
	SiteGraphNode,
} from '../types';

export { markdownExtractor } from './extractors/markdown';
export { mdxAnchorExtractor } from './extractors/mdx-anchor';
export { frontmatterLinksExtractor } from './extractors/frontmatter-links';
export type { FrontmatterLinksOptions } from './extractors/frontmatter-links';
export { collectionRefsExtractor } from './extractors/collection-refs';
export type {
	CollectionRefField,
	CollectionRefsOptions,
} from './extractors/collection-refs';

export interface BuildSiteGraphOptions {
	extractors: Extractor[];
	slugifyId?: (id: string) => string;
	titleOf?: (entry: SiteGraphEntry, slug: string) => string;
}

const DEFAULT_SLUGIFY = (id: string): string =>
	id.replace(/\/index$/, '').replace(/\.mdx?$/, '');

const DEFAULT_TITLE = (entry: SiteGraphEntry, slug: string): string => {
	const title = (entry.data as Record<string, unknown>).title;
	if (typeof title === 'string' && title.length > 0) return title;
	const last = slug.split('/').pop() ?? slug;
	return last.replace(/-/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());
};

export function buildSiteGraph(
	entries: SiteGraphEntry[],
	options: BuildSiteGraphOptions,
): SiteGraphData {
	const slugify = options.slugifyId ?? DEFAULT_SLUGIFY;
	const titleOf = options.titleOf ?? DEFAULT_TITLE;
	const graph: SiteGraphData = {};

	for (const entry of entries) {
		const slug = slugify(entry.id);
		const title = titleOf(entry, slug);

		const linkSet = new Set<string>();
		let edges: Record<string, string> | undefined;

		for (const extract of options.extractors) {
			const result = extract(entry, slug);
			for (const link of result.links) linkSet.add(link);
			if (result.edges) {
				edges = { ...(edges ?? {}), ...result.edges };
			}
		}

		const node: SiteGraphNode = {
			title,
			links: [...linkSet],
			backlinks: [],
		};
		if (edges && Object.keys(edges).length > 0) node.edges = edges;
		graph[slug] = node;
	}

	for (const [slug, node] of Object.entries(graph)) {
		for (const target of node.links) {
			if (graph[target]) graph[target].backlinks.push(slug);
		}
	}

	for (const node of Object.values(graph)) {
		node.backlinks = [...new Set(node.backlinks)];
	}

	return graph;
}
