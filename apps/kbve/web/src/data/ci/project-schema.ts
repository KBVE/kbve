import { z } from 'astro/zod';
import { ICiProjectSchema } from '@/data/schema';

// `engine` and `external_publish` used to be re-declared inline here, on top
// of the generated schemas ICiProjectSchema already carries. The two copies
// drifted: the inline engine object had use_logging_in_shipping and
// debug_symbols, which the proto did not, and neither had verify_baked_config,
// which project pages author and utils-unreal-build.yml reads. All three are
// fields on kbve.ci.v1.GameEngineConfig now, so the inline copies are gone and
// ICiProjectSchema's are what validate.
export const ProjectSchemaWithEngine = ICiProjectSchema.extend({
	title: z.string().optional(),
	description: z.string().optional(),
	tags: z.array(z.string()).optional(),
	featured: z.boolean().optional(),
	sidebar: z
		.object({
			label: z.string().optional(),
			order: z.number().optional(),
			hidden: z.boolean().optional(),
			badge: z.unknown().optional(),
		})
		.optional(),
	verticals: z
		.array(
			z.object({
				slug: z
					.string()
					.regex(/^[a-z0-9]+(-[a-z0-9]+)*$/)
					.max(50),
				label: z.string().min(1).max(100),
				description: z.string().max(500).optional(),
				status: z
					.enum(['inactive', 'active', 'featured'])
					.default('active'),
				sort_order: z.number().int().nonnegative().default(0),
				disciplines: z
					.array(z.tuple([z.string(), z.string()]))
					.optional(),
				tools: z.array(z.tuple([z.string(), z.string()])).optional(),
				skills: z.array(z.tuple([z.string(), z.string()])).optional(),
			}),
		)
		.optional(),
});
