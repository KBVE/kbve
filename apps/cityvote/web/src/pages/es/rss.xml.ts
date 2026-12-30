import type { APIContext } from 'astro';
import { storyFeed } from '../../lib/rss';

export const GET = (context: APIContext) => storyFeed('es', context.site!);
