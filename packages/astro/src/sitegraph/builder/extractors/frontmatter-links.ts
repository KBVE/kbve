import type { Extractor, ExtractorResult } from '../../types';

export interface FrontmatterLinksOptions {
	field?: string;
	relationship?: string;
}

export function frontmatterLinksExtractor(
	options: FrontmatterLinksOptions = {},
): Extractor {
	const field = options.field ?? 'links';
	const defaultRelationship = options.relationship;

	return (entry, currentSlug): ExtractorResult => {
		const raw = (entry.data as Record<string, unknown>)[field];
		if (!Array.isArray(raw) || raw.length === 0) return { links: [] };

		const links = new Set<string>();
		const edges: Record<string, string> = {};

		for (const item of raw) {
			let slug: string | null = null;
			let relationship: string | undefined = defaultRelationship;

			if (typeof item === 'string') {
				slug = item;
			} else if (item && typeof item === 'object') {
				const obj = item as { slug?: string; relationship?: string };
				if (typeof obj.slug === 'string') slug = obj.slug;
				if (typeof obj.relationship === 'string')
					relationship = obj.relationship;
			}

			if (!slug) continue;
			const normalized = slug
				.replace(/^\/docs\//, '')
				.replace(/^\//, '')
				.replace(/\/$/, '');
			if (!normalized || normalized === currentSlug) continue;

			links.add(normalized);
			if (relationship) edges[normalized] = relationship;
		}

		return Object.keys(edges).length > 0
			? { links: [...links], edges }
			: { links: [...links] };
	};
}
