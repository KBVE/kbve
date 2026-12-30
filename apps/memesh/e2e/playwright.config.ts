import { defineConfig, devices } from '@playwright/test';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// import.meta.url rather than __dirname: this package is type: module, and
// __dirname is a CommonJS global that simply is not there -- playwright fails
// to load the config at all rather than failing a test.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const port = Number(process.env['E2E_PORT']) || 4321;
const baseURL = `http://localhost:${port}`;
// CI has no moon, so its job builds the site and names the server binary here.
const server = process.env['E2E_SERVER'] || 'moon run memesh:server-dev';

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
	webServer: {
		command: `HTTP_PORT=${port} ${server}`,
		cwd: workspaceRoot,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: process.env['CI'] ? 600_000 : 120_000,
	},
});
