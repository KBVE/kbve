import { defineConfig, devices } from '@playwright/test';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// The real pair, not `astro dev`: rareicon-web serving web/astro/dist on the
// port the image exposes. Every spec here asserts on something the container
// has to do -- the directory-to-index rewrite, the 404 status, the JSON
// endpoints -- and a dev server answers some of those differently.
//
// The project is `"type": "module"`, so there is no __dirname here.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');
const port = 4323;
const baseURL = `http://localhost:${port}`;

export default defineConfig({
	testDir: './e2e',
	// Each needs a game module or server that its own config starts.
	testIgnore: /\/(frames|hitches|netplay)\.spec\.ts$/,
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
		// Builds the site first, through the task's own dep.
		command: 'moon run rareicon-web:server-dev',
		cwd: workspaceRoot,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: process.env['CI'] ? 900_000 : 300_000,
	},
});
