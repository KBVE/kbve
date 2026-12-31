import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	resolve: {
		alias: {
			'react-native': 'react-native-web',
			'react-native-reanimated': fileURLToPath(
				new URL('./vitest/reanimated-stub.ts', import.meta.url),
			),
			'react-native-svg': fileURLToPath(
				new URL('./vitest/svg-stub.tsx', import.meta.url),
			),
		},
	},
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		environment: 'jsdom',
		include: ['**/*.test.ts', '**/*.test.tsx'],
		globals: true,
		server: { deps: { inline: ['react-native-web'] } },
		coverage: {
			provider: 'v8',
			reporter: ['text', 'json', 'html'],
			include: ['src/**/*.{ts,tsx}'],
			exclude: [
				'src/**/*.test.{ts,tsx}',
				'src/**/__tests__/**',
				'src/**/index.ts',
			],
		},
	},
});
