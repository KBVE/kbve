import { defineConfig, devices } from '@playwright/test';
import { fileURLToPath } from 'url';

const port = Number(process.env['E2E_PORT']) || 4321;
const baseURL = `http://localhost:${port}`;
const name = 'discordsh-web-e2e-test';
// The tag `moon run discordsh:web-containerx` leaves on this machine.
const image = process.env['DISCORDSH_IMAGE'] || 'kbve/discordsh-web:latest';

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
		command: `docker rm -f ${name} 2>/dev/null; docker run --rm --name ${name} -e HTTP_PORT=${port} -p ${port}:${port} ${image}`,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: 30_000,
	},
	globalTeardown: fileURLToPath(
		new URL('docker-teardown.ts', import.meta.url),
	),
});
