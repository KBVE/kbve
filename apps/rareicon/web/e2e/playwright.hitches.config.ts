import { defineConfig } from '@playwright/test';
import frames from './playwright.frames.config';

// The frame suite's Mac, window and Chrome, over a module that names systems.
const site = 'dist/rareicon/hitches/site';
const server = frames.webServer;
if (!server || Array.isArray(server)) throw new Error('the frame suite serves one site');

export default defineConfig({
	...frames,
	testMatch: /hitches\.spec\.ts/,
	timeout: 600_000,
	projects: (frames.projects ?? []).filter((project) => project.name === 'webgpu'),
	webServer: {
		...server,
		// A copy of the site, so the `clock` module is never where another suite or a share reads.
		// No `build-gl2`: a fallback to a module without `clock` has to fail.
		command: [
			`rm -rf ${site}`,
			`cp -R apps/rareicon/web/astro/dist ${site}`,
			`rm -rf ${site}/play/build ${site}/play/build-gl2`,
			`cp -R dist/rareicon/hitches/build ${site}/play/build`,
			'cargo run -p rareicon-web',
		].join(' && '),
		env: { STATIC_DIR: site, STATIC_PRECOMPRESSED: 'false' },
	},
});
