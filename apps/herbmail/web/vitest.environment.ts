import { builtinEnvironments, type Environment } from 'vitest/runtime';

/** jsdom for the islands, with .astro files compiled for the server so a test can render them. */
export default {
	...builtinEnvironments.jsdom,
	name: 'astro-jsdom',
	viteEnvironment: 'ssr',
} satisfies Environment;
