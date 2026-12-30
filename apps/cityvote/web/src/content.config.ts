import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { glob } from 'astro/loaders';
import { ArticleSchema, ArticleKindSchema, BylineSchema, ImageSchema, ProvenanceSchema, SourceSchema } from '@kbve/proto/article-schema';
import { SPACES } from './lib/forum';
import { TOPIC_SLUGS } from './lib/topics';
import { ulidProblem } from './lib/ulid';

const slugs = [...TOPIC_SLUGS] as [string, ...string[]];

// A story is a kbve.article.v1 Article; this only narrows it to what CityVote
// prints. The shape itself is changed in schemas/proto, never here.
const stories = defineCollection({
	loader: glob({ pattern: ['*.mdx', 'es/*.mdx'], base: './src/content/stories' }),
	schema: ArticleSchema.extend({
		// Made once, by `new-story.mjs`, and never changed: it is the id of the
		// story's forum thread.
		// A translation has none: it shares its original's thread.
		ulid: z
			.string()
			.check((ctx) => {
				const problem = ulidProblem(ctx.value);
				if (problem) ctx.issues.push({ code: 'custom', input: ctx.value, message: `the ulid ${problem}; node new-story.mjs makes one` });
			})
			.optional(),
		lang: z.enum(['es']).optional(),
		kind: ArticleKindSchema.extract(['news', 'opinion', 'satire']).default('news'),
		topics: z.array(z.enum(slugs)).min(1),
		authors: z.array(BylineSchema).min(1),
		made: ProvenanceSchema,
		sources: z.array(SourceSchema).default([]),
		image: ImageSchema.extend({ text_shadow: z.boolean().default(false) })
			.refine((i) => Boolean(i.unsplash) !== Boolean(i.src), 'an image takes an unsplash id or a src, not both')
			.optional(),
		// A sample shows the shape of a story in development and is never built
		// into the published site.
		sample: z.boolean().default(false),
		// A draft is kept out of the build until a person has reviewed it.
		draft: z.boolean().default(false),
		// An editor turned it down: kept as the record of the work, never built.
		rejected: z
			.object({ by: z.string().regex(/^@[a-z0-9_-]+$/i, 'an editor is named by their @handle'), date: z.coerce.date(), reason: z.string().trim().min(1) })
			.optional(),
		developing: z.boolean().default(false),
		// Shared and posted on its own, so short enough for a card.
		summary: z.string().trim().min(20).max(240).optional(),
		// It would stand in for the file's name as the story's address.
		slug: z.never({ error: 'a story takes its address from its file name' }).optional(),
		// Where its forum thread lives; without this it has none.
		forum: z
			.object({ space: z.enum(SPACES), also_in: z.array(z.enum(SPACES)).max(2).default([]) })
			.refine((f) => !f.also_in.includes(f.space) && new Set(f.also_in).size === f.also_in.length, 'a space is named once')
			.optional(),
		// News added after it ran, which brings the story back up the page; a
		// correction sets `updated` alone and does not.
		updates: z.array(z.object({ date: z.coerce.date(), text: z.string().min(1), source: z.url().optional() })).default([]),
	}).refine((s) => Boolean(s.lang) === Boolean(s.original), {
		path: ['original'],
		message: 'a translation names its lang and the original it translates, together',
	}).refine((s) => (s.original ? !s.ulid && !s.forum : Boolean(s.ulid)), {
		path: ['ulid'],
		message: 'a story needs a ulid (start it with node new-story.mjs <name>); a translation takes none, nor a forum, and shares its original\'s thread',
	}).refine((s) => s.kind !== 'satire' || !s.forum || (s.forum.space === 'lounge' && s.forum.also_in.length === 0), {
		path: ['forum'],
		message: 'satire is discussed in the lounge and nowhere else',
	}).refine((s) => !(s.rejected && s.draft), {
		path: ['rejected'],
		message: 'a rejected story is no longer a draft; take draft: true out',
	}).refine((s) => s.draft || s.rejected || s.original || s.made !== 'ai-reviewed' || s.reviewed_by, {
		path: ['reviewed_by'],
		message: 'a story drafted with AI names the person who reviewed it before it runs',
	}),
});

export const collections = { stories };
