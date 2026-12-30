import { defineConfig, devices } from '@playwright/test';
import { resolve } from 'path';
import { fileURLToPath } from 'url';

// import.meta.url, not __dirname: this config is ESM -- the package is
// `"type": "module"` -- so __dirname is not defined and loading the config threw
// before a single test ran.
const here = fileURLToPath(new URL('.', import.meta.url));
const workspaceRoot = resolve(here, '../../../..');
const port = Number(process.env['E2E_PORT']) || 4321;
const baseURL = `http://localhost:${port}`;
// CI has no moon, so its job builds the site and names the server binary here.
const server = process.env['E2E_SERVER'] || 'moon run discordsh:server-dev';

export default defineConfig({
	testDir: '.',
	fullyParallel: true,
	forbidOnly: !!process.env['CI'],
	retries: process.env['CI'] ? 2 : 0,
	workers: process.env['CI'] ? 4 : undefined,
	reporter: 'html',
	use: {
		trace: 'on-first-retry',
	},
	projects: [
		{
			name: 'dev',
			testIgnore: /toast-welcome/,
			use: {
				...devices['Desktop Chrome'],
				baseURL,
			},
		},
	],
	webServer: {
		command: `HTTP_PORT=${port} ${server}`,
		cwd: workspaceRoot,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: process.env['CI'] ? 600_000 : 120_000,
	},
});
