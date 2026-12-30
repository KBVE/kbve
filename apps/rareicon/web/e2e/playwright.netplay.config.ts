import { defineConfig, devices } from '@playwright/test';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// The online suite: the browser game, the real game server, and a relay that
// makes the link between them as long as a transatlantic one.
//
// Three processes rather than one container, and all three built from this
// tree. The game server is what `cargo` builds here, not the published image:
// netcode drops a client whose protocol id disagrees with the server's without
// a word, and an image tagged from the last release carries the last release's
// protocol. A suite that silently played offline would pass every assertion
// about a body standing still.
//
// The relay is `lag.mjs`, which explains why it is not `tc netem`.
//
// The project is `"type": "module"`, so there is no __dirname here.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');

const site = 4323;
const baseURL = `http://localhost:${site}`;

// Where `play.astro`'s `?net=local` sends a browser. The relay answers on
// these; the server itself is moved out of the way, behind it.
const WS_FRONT = 5011;
const DOOR_FRONT = 7992;
const WS_BACK = 5031;
const DOOR_BACK = 7993;

export default defineConfig({
	testDir: './e2e',
	testMatch: /netplay\.spec\.ts/,
	// One browser at a time: these specs measure a link, and two tabs sharing
	// the relay would measure each other.
	fullyParallel: false,
	workers: 1,
	forbidOnly: !!process.env['CI'],
	retries: 0,
	reporter: 'list',
	timeout: 180_000,
	use: {
		...devices['Desktop Chrome'],
		baseURL,
		trace: 'on-first-retry',
		launchOptions: {
			// A headless browser has no GPU, and chromium refuses software
			// WebGL unless told to allow it. Without these the module loads,
			// finds no context and stops -- which reads as the game being
			// broken rather than the browser having no way to draw.
			args: ['--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
		},
	},
	webServer: [
		{
			// `--force` on the build, and it is load-bearing. moon hashes a
			// task's inputs through git, and `public/play/build` is gitignored
			// -- the module is 48MB of build output, not source. So a freshly
			// built client does not change `web-build`'s hash, moon restores
			// the cached `dist`, and the suite measures whatever client was
			// there when the cache was filled. That is a measurement of the
			// wrong binary reported as a measurement of this one, which is
			// worse than no suite. Cost is an astro build per run.
			command: 'moon run --force rareicon-web:build && moon run rareicon-web:server-dev',
			cwd: workspaceRoot,
			url: `${baseURL}/health`,
			reuseExistingServer: false,
			timeout: 900_000,
		},
		{
			command: 'cargo run -p rareicon-server --release',
			cwd: workspaceRoot,
			env: {
				// Thirty-two zero bytes for a signing key, which the server
				// refuses to use without being told this is a laptop.
				RAREICON_DEV: '1',
				RAREICON_WS_PORT: String(WS_BACK),
				RAREICON_HTTP_PORT: String(DOOR_BACK),
				RAREICON_ALLOWED_ORIGINS: baseURL,
				RUST_LOG: 'warn,rareicon_server=info',
			},
			url: `http://127.0.0.1:${DOOR_BACK}/healthz`,
			reuseExistingServer: false,
			timeout: 900_000,
		},
		{
			command: 'node apps/rareicon/web/e2e/lag.mjs',
			cwd: workspaceRoot,
			env: {
				RAREICON_LAG_PAIRS: `${WS_FRONT}:${WS_BACK},${DOOR_FRONT}:${DOOR_BACK}`,
				// Overridable, and overridden by the spec's own baseline run:
				// see `netplay.spec.ts`.
				RAREICON_LAG_MS: process.env['RAREICON_LAG_MS'] ?? '55',
				RAREICON_JITTER_MS: process.env['RAREICON_JITTER_MS'] ?? '8',
			},
			// Through the relay, so a passing check means the whole chain is up.
			url: `http://127.0.0.1:${DOOR_FRONT}/healthz`,
			reuseExistingServer: false,
			timeout: 60_000,
		},
	],
});
