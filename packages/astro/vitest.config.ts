import { defineConfig } from 'vitest/config';

export default defineConfig({
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		// The suite covers React components (LoginButtons, SiteGraph) alongside
		// plain modules, so it needs a DOM.
		environment: 'jsdom',
		globals: true,
		include: [
			'src/**/*.{test,spec}.{ts,tsx}',
			'sitemap/**/*.test.mjs',
		],
	},
});
