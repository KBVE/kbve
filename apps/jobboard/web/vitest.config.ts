import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	resolve: {
		alias: { '@web': fileURLToPath(new URL('./src', import.meta.url)) },
	},
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		environment: 'node',
		include: ['{web,astro}/src/**/*.test.{ts,tsx}'],
	},
});
