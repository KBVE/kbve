import { defineConfig } from 'vitest/config';
import path from 'node:path';

export default defineConfig({
	resolve: {
		alias: Object.fromEntries(
			[
				'canvas-worker',
				'db-worker',
				'ws-worker',
				'supabase-shared-worker',
				'supabase-db-worker',
			].map((name) => [
				`/workers/${name}`,
				path.resolve(__dirname, `src/lib/workers/${name}.ts`),
			]),
		),
	},

	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		environment: 'jsdom',
		setupFiles: ['src/setup-vitest.ts'],
		include: ['src/**/*.{test,spec}.ts'],
	},
});
