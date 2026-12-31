export default {
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		include: ['e2e/**/*.spec.ts'],
		testTimeout: 30_000,
		hookTimeout: 60_000,
	},
};
