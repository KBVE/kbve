import { defineConfig } from 'vitest/config';
import path from 'node:path';

export default defineConfig({
	// src/index.ts and SupabaseGateway import their workers as
	// `./lib/workers/<name>?worker&url`, which vite turns into a URL string
	// beginning `/workers/`. Nothing resolves that on its own -- the tree this
	// came from carried these aliases in vite.config.ts, and without them
	// droid.spec.ts hangs for its full timeout waiting on a worker whose module
	// never loaded.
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
		// Half this package is web workers, comlink endpoints and a Dexie-backed
		// store, none of which exist under node. jsdom plus @vitest/web-worker
		// gives the suite a DOM and a real Worker constructor; fake-indexeddb
		// (pulled in by the setup file) stands in for the browser's.
		//
		// Files get an environment each, deliberately. The original set
		// `threads: false`, but under vitest 3's equivalent -- one shared thread
		// -- droid.spec.ts tears down the window that state/toasts.spec.ts and
		// state/ui.spec.ts then try to dispatch events on, and 22 tests that pass
		// in isolation fail on a global they did not touch.
		environment: 'jsdom',
		setupFiles: ['src/setup-vitest.ts'],
		include: ['src/**/*.{test,spec}.ts'],
	},
});
