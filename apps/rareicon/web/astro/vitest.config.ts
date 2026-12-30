import { defineConfig } from 'vitest/config';
import { fileURLToPath } from 'node:url';

export default defineConfig({
	resolve: {
		alias: {
			'@': fileURLToPath(new URL('./src', import.meta.url)),
		},
	},
	// The widget imports @kbve/droid, which lives outside this project and
	// reaches for a worker by URL. Vite's file allow-list is derived from the
	// working directory, and moon runs tasks from apps/rareicon.
	server: {
		fs: {
			allow: [fileURLToPath(new URL('../../../..', import.meta.url))],
		},
	},
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		// The nav auth widget is DOM built by hand against a nanostore; there
		// is no browser to drive it in, and no session to reach one with.
		environment: 'jsdom',
		globals: true,
		include: ['src/**/*.{test,spec}.{ts,tsx}'],
	},
});
