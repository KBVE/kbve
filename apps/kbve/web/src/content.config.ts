import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { docsSchema } from '@astrojs/starlight/schema';
import { docsLoader } from '@astrojs/starlight/loaders';
import { withExternalDocs } from '@kbve/astro/content/external-docs';
import { EXTERNAL_DOCS_SECTIONS } from '@/lib/external-docs.mjs';
// TODO: Re-enable once starlight-site-graph supports Zod 4 / Astro 6
// import { pageSiteGraphSchema } from 'starlight-site-graph/schema';
import { glob } from 'astro/loaders';
import { ArticleSchema, FeatureSchema } from '@kbve/proto/article-schema';
import { MediaSchema } from '@kbve/proto/media-schema';

import {
	IObjectSchema,
	IQuestSchema,
	IMapObjectSchema,
	IFactionSchema,
	INpcSchema,
	ISpellSchema,
	IDialogueSchema,
	IProfessionEntrySchema,
	ITileSchema,
	OSRSExtendedSchema,
	ICiProjectSchema,
	MCItemSchema,
	McEnchantSchema,
	McBlockSchema,
	MCSchematicFrontmatterSchema,
	MCLotFrontmatterSchema,
	MCPoiFrontmatterSchema,
	MCMobSchema,
	PalShopSchema,
} from '@/data/schema';

import { ProjectSchemaWithEngine } from '@/data/ci/project-schema';

// A YouTube id is eleven characters; a typo of ten or twelve plays nothing.
const ytTrack = z.object({
	id: z.string().regex(/^[A-Za-z0-9_-]{11}$/),
	title: z.string().min(1),
});

const OSRSFrontmatterSchema = OSRSExtendedSchema;

export function validateItemUniqueness(items: z.infer<typeof IObjectSchema>[]) {
	const seenIds = new Set<string>();
	const seenKeys = new Set<number>();
	const seenRefs = new Set<string>();

	for (const item of items) {
		if (seenIds.has(item.id)) {
			throw new Error(`Duplicate id detected: ${item.id}`);
		}
		if (seenKeys.has(item.key)) {
			throw new Error(`Duplicate key detected: ${item.key}`);
		}
		if (seenRefs.has(item.ref)) {
			throw new Error(`Duplicate ref detected: ${item.ref}`);
		}
		seenIds.add(item.id);
		seenKeys.add(item.key);
		seenRefs.add(item.ref);
	}
}

const application = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/application',
	}),
});

const gdd = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/gdd',
	}),
});

const project = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/project',
	}),
	schema: ProjectSchemaWithEngine,
});

// Each app's own rows, read where they live so kbve.com never keeps a copy.
const features = defineCollection({
	loader: glob({
		pattern: 'apps/*/web/astro/src/content/features/*.mdx',
		base: '../../..',
	}),
	schema: FeatureSchema,
});

const media = defineCollection({
	loader: glob({
		pattern: 'apps/*/web/astro/src/content/media/*.mdx',
		base: '../../..',
	}),
	schema: MediaSchema,
});

const itemdb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/itemdb',
	}),
	schema: IObjectSchema,
});

const questdb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/questdb',
	}),
	schema: IQuestSchema,
});

const mapdb = defineCollection({
	loader: glob({
		pattern: '*.mdx',
		base: '../../../docs/mapdb',
	}),
	schema: IMapObjectSchema,
});

const factions = defineCollection({
	loader: glob({
		pattern: '*.mdx',
		base: '../../../docs/mapdb/factions',
	}),
	schema: IFactionSchema,
});

const npcdb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/npcdb',
	}),
	schema: INpcSchema,
});

// Conversations are authored apart from the NPCs that hold them, so several
// NPCs can share one and a quest can drop the player into the middle of one.
const dialoguedb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/dialoguedb',
	}),
	schema: IDialogueSchema,
});

const spelldb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/spelldb',
	}),
	schema: ISpellSchema,
});

const professiondb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/professiondb',
	}),
	schema: IProfessionEntrySchema,
});

const tiledb = defineCollection({
	loader: glob({
		pattern: '**/*.mdx',
		base: '../../../docs/tiledb',
	}),
	schema: ITileSchema,
});

export const collections = {
	docs: defineCollection({
		loader: withExternalDocs(docsLoader(), EXTERNAL_DOCS_SECTIONS),
		schema: docsSchema({
			extend: z.object({
				canonical: z.string().url().optional(),
				itemdb: z.array(IObjectSchema).optional(),
				questdb: z.array(IQuestSchema).optional(),
				mapdb: z.array(IMapObjectSchema).optional(),
				npcdb: z.array(INpcSchema).optional(),
				osrs: OSRSFrontmatterSchema.optional(),
				mc_item: MCItemSchema.optional(),
				mc_enchant: McEnchantSchema.optional(),
				mc_block: McBlockSchema.optional(),
				mc_schematic: MCSchematicFrontmatterSchema.optional(),
				mc_lot: MCLotFrontmatterSchema.optional(),
				mc_poi: MCPoiFrontmatterSchema.optional(),
				mc_mob: MCMobSchema.optional(),
				palshop: PalShopSchema.optional(),
				// Stock/ETF reference metadata. Drives the /stock/ sector rail,
				// the leaf hero stats and the chart symbol. Defined inline for
				// the same zod-boundary reason as the social overlay below. A
				// vehicledb row's `stock` is its fitted parts, a list: not this.
				stock: z.preprocess(
					(v) => (Array.isArray(v) ? undefined : v),
					z
						.object({
							ticker: z.string(),
							exchange: z.string().optional(),
							symbol: z.string().optional(),
							name: z.string().optional(),
							sector: z.string().optional(),
							industry: z.string().optional(),
							kind: z.enum(['etf', 'equity']).optional(),
							expense_ratio: z.number().optional(),
							dividend_yield: z.number().optional(),
							inception: z.string().optional(),
							issuer: z.string().optional(),
							website: z.string().optional(),
						})
						.optional(),
				),
				'yt-tracks': z.array(ytTrack).optional(),
				'yt-sets': z.array(ytTrack).optional(),
				// Journal post metadata consumed by the RSS feed
				// (src/pages/rss.xml.ts). Without these the docs schema strips
				// them from entry.data.
				date: z.coerce.date().optional(),
				img: z.string().optional(),
				category: z.string().optional(),
				tags: z.array(z.string()).optional(),
				sem: z.number().int().optional(),
				// Project-page software metadata consumed by Head.astro to
				// derive SoftwareSourceCode JSON-LD. Without these the docs
				// schema strips them from entry.data and no node is emitted.
				source_path: z.string().optional(),
				app_name: z.string().optional(),
				version: z.string().optional(),
				license: z.string().optional(),
				author: z.string().optional(),
				// Per-page social-meta overrides consumed by
				// src/components/navigation/Head.astro. Astro silently strips
				// nested z.object fields imported across zod-package boundaries
				// (project memory), so the SocialMetaOverlay shape is defined
				// inline here using astro:content's z instance.
				ogTitle: z.string().optional(),
				ogDescription: z.string().optional(),
				ogImage: z.string().optional(),
				twitterTitle: z.string().optional(),
				twitterDescription: z.string().optional(),
				twitterImage: z.string().optional(),
				noindex: z.boolean().optional(),
				// A kbve.article.v1 article; title and description are
				// Starlight's own. Head.astro derives the page's head and
				// JSON-LD from it, so a page carrying it needs no jsonld: block.
				article: ArticleSchema.omit({
					title: true,
					description: true,
				}).optional(),
				jsonld: z
					.object({
						disable: z.boolean().optional(),
						type: z.enum(['WebPage', 'Article']).optional(),
						image: z.string().optional(),
						datePublished: z.string().optional(),
						dateModified: z.string().optional(),
						author: z.string().optional(),
						section: z.string().optional(),
						keywords: z.array(z.string()).optional(),
						breadcrumb: z
							.array(
								z.object({
									name: z.string(),
									path: z.string(),
								}),
							)
							.optional(),
						faq: z
							.array(
								z.object({
									question: z.string(),
									answer: z.string(),
								}),
							)
							.optional(),
					})
					.optional(),
			}),
		}),
	}),
	itemdb,
	questdb,
	npcdb,
	dialoguedb,
	spelldb,
	professiondb,
	application,
	gdd,
	project,
	features,
	media,
	mapdb,
	factions,
	tiledb,
};
