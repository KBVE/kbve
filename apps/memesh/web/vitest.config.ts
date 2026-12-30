import { defineConfig } from 'vitest/config';

export default defineConfig({
	// Anchored explicitly. moon runs tasks from the project root (apps/memesh),
	// not from this directory, and vitest resolves `include` against `root` --
	// which would otherwise be the invocation directory and match nothing.
	root: __dirname,

	// No resolve.alias for @kbve/astro. The tree this came from pointed it at
	// ../../../packages/npm/astro/src/index.ts by hand; here it is a workspace:*
	// dependency, so pnpm links it and the package's own export map decides what
	// the entry point is.
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		globals: true,
		environment: 'node',
		include: ['src/**/*.test.ts', 'src/**/*.spec.ts'],
	},
});
