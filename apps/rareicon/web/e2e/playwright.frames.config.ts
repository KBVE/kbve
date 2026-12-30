import { defineConfig, devices } from '@playwright/test';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';
import os from 'node:os';

// What a frame costs in the browser, measured on this laptop and nowhere else.
//
// Pinned on purpose. A frame budget is a statement about a machine -- a GPU, a
// core count, a thermal envelope -- so a number measured somewhere else is not
// a looser version of this measurement, it is a different one. This suite is
// never going to run on a runner, so it does not compromise for one: a real
// Chrome, a real window, WebGPU on the Mac's own GPU. `runInCI: false` on the
// moon task says the same thing.
//
// What that buys, against the headless SwiftShader the other suites use: the
// drawing numbers mean something. SwiftShader rasterizes on the CPU, so under
// it the renderer's share of a frame is a fact about a software rasterizer.
//
// The project is `"type": "module"`, so there is no __dirname here.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');

if (os.platform() !== 'darwin') {
	throw new Error(
		'the frame suite is pinned to the Mac it was written on; see the note at the top of this file',
	);
}

const port = 4323;
const baseURL = `http://localhost:${port}`;

// Fixed, and not the window's own size: fill rate is pixels, so a measurement
// taken at whatever size the window opened at is not comparable with the one
// before it. A scale factor of one for the same reason -- on a retina display
// the default is two, which is four times the pixels.
const viewport = { width: 1280, height: 720 };

const chrome = {
	...devices['Desktop Chrome'],
	channel: 'chrome',
	headless: false,
	viewport,
	deviceScaleFactor: 1,
};

export default defineConfig({
	testDir: './e2e',
	testMatch: /frames\.spec\.ts/,
	// A suite that measures frames cannot share a machine with another browser,
	// and barely wants to share it with anything else.
	fullyParallel: false,
	workers: 1,
	retries: 0,
	reporter: 'list',
	timeout: 300_000,
	use: {
		baseURL,
		trace: 'off',
	},
	projects: [
		{
			name: 'webgpu',
			use: {
				...chrome,
				launchOptions: { args: ['--enable-unsafe-webgpu'] },
			},
		},
		// The other module, which is what a browser without WebGPU gets. Still
		// this Chrome and still this GPU -- only the backend differs, which is
		// the comparison worth having.
		...(process.env['RAREICON_WEBGL2'] === '1'
			? [{ name: 'webgl2', use: { ...chrome } }]
			: []),
	],
	webServer: {
		// `--force`, for the reason `playwright.netplay.config.ts` gives at
		// length: the module is gitignored, so a rebuilt client does not change
		// `web-build`'s hash and moon would serve the cached one.
		command: 'moon run --force rareicon-web:build && moon run rareicon-web:server-dev',
		cwd: workspaceRoot,
		url: `${baseURL}/health`,
		reuseExistingServer: false,
		timeout: 900_000,
	},
});
