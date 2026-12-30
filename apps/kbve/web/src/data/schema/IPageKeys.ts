import { z } from 'astro/zod';

/**
 * The frontmatter a docs/*db row carries for the page it renders as rather
 * than for the thing it describes. A table schema accepts these and nothing
 * else beside its proto message, so a key the contract has no field for fails
 * `astro sync` on the change that writes it instead of riding along unread.
 *
 * i18n is here because kbve-registry bakes it into catalogs beside the
 * registry, not into a field.
 */
export const IPageKeys = z.object({
	template: z.string().optional(),
	sidebar: z.unknown().optional(),
	tableOfContents: z.unknown().optional(),
	editUrl: z.unknown().optional(),
	lastUpdated: z.unknown().optional(),
	next: z.unknown().optional(),
	prev: z.unknown().optional(),
	ogTitle: z.string().optional(),
	ogDescription: z.string().optional(),
	ogImage: z.string().optional(),
	jsonld: z.unknown().optional(),
	i18n: z.unknown().optional(),
});
