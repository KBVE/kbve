import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	// Mirrors tsconfig `paths`; without it any module under test that imports
	// `@/lib/...` fails to resolve, because vitest does not read tsconfig.
	resolve: {
		alias: {
			'@': fileURLToPath(new URL('./src', import.meta.url)),
		},
	},
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		// Testing Library registers its afterEach cleanup only when a global
		// afterEach exists. Without it, renders leak across tests in a file and
		// text queries find several matches.
		globals: true,
		root: fileURLToPath(new URL('.', import.meta.url)),
		// e2e/ is Playwright's: it needs a browser and the built site.
		exclude: ['e2e/**', 'node_modules/**', 'dist/**'],
	},
});
