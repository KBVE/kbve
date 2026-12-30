import { defineConfig, devices } from '@playwright/test';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// The same suite against the published container rather than a local build.
// The tag is read out of the crate's own manifest, so this runs what a release
// would actually ship rather than whatever `latest` happens to be.
// The project is `"type": "module"`, so there is no __dirname here.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');
const port = 4323;
const baseURL = `http://localhost:${port}`;

// version.toml, not Cargo.toml: the tag CI publishes comes from version.toml,
// so that is the one that names an image the registry actually has.
const versionToml = readFileSync(
	resolve(workspaceRoot, 'apps/rareicon/web/server/version.toml'),
	'utf-8',
);
const version = versionToml.match(/^version\s*=\s*"(.+)"/m)?.[1] ?? '0.1.0';

const killPort = `lsof -ti:${port} | xargs kill -9 2>/dev/null; sleep 1;`;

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
			name: 'docker',
			use: {
				...devices['Desktop Chrome'],
				baseURL,
			},
		},
	],
	webServer: {
		command: `${killPort} docker run --rm --name rareicon-web-e2e -p ${port}:4323 ghcr.io/kbve/kbve/rareicon-web:${version}`,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: 60_000,
	},
});
