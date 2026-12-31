import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { ArticleSchema, FeatureSchema } from '@kbve/proto/article-schema';
import { MediaSchema } from '@kbve/proto/media-schema';
import { exact } from './lib/exact';

// kbve.media.v1, narrowed to what this site shows. The shape is changed in
// schemas/proto, never here.
const media = defineCollection({
	loader: glob({ pattern: '*.mdx', base: './src/content/media' }),
	schema: exact(MediaSchema)
		.refine((m) => m.project === 'rentearth', {
			path: ['project'],
			message: 'a picture on this site is of rentearth',
		})
		.refine((m) => (m.kind === 'screenshot') === Boolean(m.screenshot), {
			path: ['screenshot'],
			message: 'a screenshot has its screenshot part, and nothing else has one',
		})
		.refine((m) => new Set(m.screenshot?.takes.map((t) => t.name)).size === (m.screenshot?.takes.length ?? 0), {
			path: ['screenshot', 'takes'],
			message: 'two takes have one name',
		}),
});

// kbve.article.v1's Feature: the tabs and the table, one row each.
const features = defineCollection({
	loader: glob({ pattern: '*.mdx', base: './src/content/features' }),
	schema: exact(FeatureSchema).refine((f) => f.project === 'rentearth', {
		path: ['project'],
		message: 'a feature on this site is of rentearth',
	}),
});

// The design document, a kbve.article.v1 Article a page.
const gdd = defineCollection({
	loader: glob({ pattern: '**/*.mdx', base: './src/content/gdd' }),
	schema: exact(ArticleSchema),
});

export const collections = { media, features, gdd };
