import { defineConfig, devices } from '@playwright/test';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// import.meta.url rather than __dirname: this package is type: module, and
// __dirname is a CommonJS global that simply is not there -- playwright fails
// to load the config at all rather than failing a test.
const workspaceRoot = resolve(
	dirname(fileURLToPath(import.meta.url)),
	'../../..',
);
const port = 4321;
const baseURL = `http://localhost:${port}`;

const cargoToml = readFileSync(
	resolve(workspaceRoot, 'apps/memesh/server/Cargo.toml'),
	'utf-8',
);
const version = cargoToml.match(/^version\s*=\s*"(.+)"/m)?.[1] ?? '0.1.0';

const killPort = `lsof -ti:${port} | xargs kill -9 2>/dev/null; sleep 1;`;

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
			name: 'docker',
			use: {
				...devices['Desktop Chrome'],
				baseURL,
			},
		},
	],
	webServer: {
		command: `${killPort} docker run --rm --name memesh-e2e-test -p ${port}:${port} ghcr.io/kbve/kbve/memesh-web:${version}`,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: 30_000,
	},
});
