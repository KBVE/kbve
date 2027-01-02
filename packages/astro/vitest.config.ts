import { defineConfig } from 'vitest/config';

export default defineConfig({
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		environment: 'jsdom',
		globals: true,
		include: [
			'src/**/*.{test,spec}.{ts,tsx}',
			'sitemap/**/*.test.mjs',
		],
	},
});
