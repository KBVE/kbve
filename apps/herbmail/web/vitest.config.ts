/// <reference types="vitest/config" />
import { fileURLToPath } from 'node:url';
import react from '@astrojs/react';
import { getViteConfig } from 'astro/config';

const root = fileURLToPath(new URL('.', import.meta.url));

export default getViteConfig(
	{
		test: {
			root: fileURLToPath(new URL('..', import.meta.url)),
			fsModuleCachePath: 'node_modules/.vitest-cache',
			environment: fileURLToPath(new URL('./vitest.environment.ts', import.meta.url)),
			include: ['web/src/**/*.test.{ts,tsx}'],
		},
	},
	{ root, configFile: false, integrations: [react()] },
);
