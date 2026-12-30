import * as path from 'node:path';
import { defineConfig } from 'vitest/config';

import { registryData } from './registry-data';

export default defineConfig({
	plugins: [registryData(path.resolve(__dirname, '../../..'))],
	test: {
		fsModuleCachePath: 'node_modules/.vitest-cache',
		globals: true,
		watch: false,
		environment: 'node',
		include: ['src/**/*.{test,spec}.{ts,tsx}'],
		reporters: ['default'],
	},
});
