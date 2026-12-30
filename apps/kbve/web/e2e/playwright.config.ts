import { defineConfig, devices } from '@playwright/test';
import { resolve } from 'path';
import { fileURLToPath } from 'url';

// import.meta.url, not __dirname: the package is `"type": "module"`, so
// __dirname is not defined here.
const here = fileURLToPath(new URL('.', import.meta.url));
const workspaceRoot = resolve(here, '../../../..');
const port = Number(process.env['E2E_PORT']) || 8080;
// A server already running, such as astro dev, in place of the full build below.
const external = process.env['E2E_BASE_URL'];
// Serves with astro dev instead of the full build, for a spec that needs only its own page.
const dev = process.env['E2E_SERVER'] === 'dev';
const baseURL = external ?? `http://localhost:${port}`;

export default defineConfig({
	testDir: '.',
	fullyParallel: true,
	forbidOnly: !!process.env['CI'],
	retries: process.env['CI'] ? 2 : 0,
	workers: process.env['CI'] ? 1 : undefined,
	reporter: 'html',
	use: {
		trace: 'on-first-retry',
	},
	projects: [
		{
			name: 'dev',
			use: {
				...devices['Desktop Chrome'],
				baseURL,
			},
		},
	],
	webServer: external
		? undefined
		: dev
			? {
					// --ignore-lock also keeps it in the foreground when an agent runs this.
					command: `pnpm exec astro dev --ignore-lock --port ${port}`,
					cwd: resolve(here, '..'),
					url: `${baseURL}/favicon.ico`,
					reuseExistingServer: false,
					stdout: 'pipe',
					// It reads every docs/ row before it listens.
					timeout: 480_000,
				}
			: {
					command: `HTTP_PORT=${port} moon run kbve-web:server-dev`,
					cwd: workspaceRoot,
					url: `${baseURL}/health`,
					reuseExistingServer: false,
					// server-dev depends on the build, and the build is ~7k pages.
					timeout: process.env['CI'] ? 1_800_000 : 900_000,
				},
});
