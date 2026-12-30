// Does the game start, and stay up?
//
// Usage: node apps/rareicon/web/e2e/boot.mjs [base url] [webgpu|webgl2]
//
// Nothing else in the suite runs the game: it checks the page around it. A
// threaded build that dies on its first frames passes every other spec, and
// 0.1.40 shipped that way -- the frame blocked on a lock a worker held, which
// Chromium reports as "Atomics.wait cannot be called in this context".
//
// Offline, so a red here is the build and never the game server. `PLAYWRIGHT_FROM`
// names a directory to resolve playwright from, for CI, where the checkout has
// no node_modules.
import { createRequire } from 'node:module';
import { join } from 'node:path';

const base = (process.argv[2] ?? 'http://localhost:4323').replace(/\/$/, '');
const renderer = process.argv[3];
const from = process.env.PLAYWRIGHT_FROM
	? join(process.env.PLAYWRIGHT_FROM, 'package.json')
	: import.meta.url;
const { chromium } = createRequire(from)('@playwright/test');

/// Software rendering compiles every pipeline on the CPU, so the cover can take minutes.
const COVER_LIFTS_WITHIN = 240_000;
/// Long enough for the worker pool to take chunks, tufts and canopies while the frame reads the same world.
const STAYS_UP_FOR = 30_000;
/// What WebGL2 promises and no more. Software rendering reports far higher, so
/// 0.1.125 passed here and was a black screen on Safari, which has exactly 12
/// fragment uniform blocks. Sizes stay real: no GPU that runs this has a
/// 2048 texture limit, and a floor nothing has would only cry wolf.
const WEBGL2_FLOOR = {
	0x8a2b: 12, // MAX_VERTEX_UNIFORM_BLOCKS
	0x8a2d: 12, // MAX_FRAGMENT_UNIFORM_BLOCKS
	0x8a2e: 24, // MAX_COMBINED_UNIFORM_BLOCKS
	0x8a2f: 24, // MAX_UNIFORM_BUFFER_BINDINGS
	0x8872: 16, // MAX_TEXTURE_IMAGE_UNITS
	0x8b4c: 16, // MAX_VERTEX_TEXTURE_IMAGE_UNITS
	0x8b4d: 32, // MAX_COMBINED_TEXTURE_IMAGE_UNITS
};

// A CI service starts beside the job, not before it.
for (let tries = 0; ; tries++) {
	const up = await fetch(`${base}/health`).then((r) => r.ok, () => false);
	if (up) break;
	if (tries === 60) {
		console.error(`boot: ${base}/health did not answer within a minute`);
		process.exit(1);
	}
	await new Promise((resolve) => setTimeout(resolve, 1_000));
}

const browser = await chromium.launch({
	// Chromium no longer falls back to SwiftShader for WebGL by itself, and a CI node has no GPU.
	args: ['--enable-unsafe-swiftshader'],
});
const page = await browser.newPage();
const failures = [];
// What a hang leaves behind: no error, so the last thing said is where it stuck.
const said = [];
const SAID_KEPT = 40;
const started = Date.now();
// What the cover waited on, in the order each held: kept apart from `said`,
// whose last lines a long load scrolls them out of, and printed on success.
const covered = [];
const heard = (from, message) => {
	const text = message.text();
	// Bevy's log styles its lines with `%c` and a CSS argument each.
	const line = `${from} ${message.type()}: ${text.replace(/%c/g, '').replace(/ (color|background|font-style): .*$/, '')}`;
	const cover = /under the cover: [^%]*|the cover lifts/.exec(text);
	if (cover) covered.push({ at: (Date.now() - started) / 1000, line: cover[0].trim() });
	const last = said.at(-1);
	if (last?.line === line) {
		last.times += 1;
	} else {
		said.push({ at: (Date.now() - started) / 1000, line, times: 1 });
		if (said.length > SAID_KEPT) said.shift();
	}
	if (/stopped while starting|falling back to WebGL2: the game stopped/.test(text)) {
		failures.push(`console: ${text}`);
	}
	if (/worker failed to start|panicked/.test(text)) failures.push(`console: ${text}`);
	// Only logged: the game carries on and the frame stays black.
	if (/Caught (rendering|DeviceLost) error/.test(text)) failures.push(`console: ${text}`);
};
page.on('pageerror', (error) => failures.push(`page error: ${error.stack || error.message}`));
// A pool worker's console is its own, and a job that traps there says so nowhere else.
page.on('console', (message) => message.worker?.() || heard('page', message));
page.on('worker', (worker) => {
	const from = `worker ${worker.url().split('/').pop()}`;
	worker.on('console', (message) => heard(from, message));
});

const fail = async (why) => {
	console.error(`boot: ${why} (${((Date.now() - started) / 1000).toFixed(1)}s in)`);
	for (const failure of failures) console.error(`  ${failure.slice(0, 500)}`);
	console.error(`boot: the last ${said.length} console lines:`);
	for (const { at, line, times } of said) {
		console.error(`  ${at.toFixed(1)}s ${line.slice(0, 500)}${times > 1 ? ` (x${times})` : ''}`);
	}
	await browser.close();
	process.exit(1);
};

// The game's worker owns the context, so this has to run inside it.
if (renderer === 'webgl2') {
	await page.route(/\/game-worker\.[0-9a-f]+\.js$/, async (route) => {
		const response = await route.fetch();
		const floor = `{
			const limit = WebGL2RenderingContext.prototype.getParameter;
			const floor = ${JSON.stringify(WEBGL2_FLOOR)};
			WebGL2RenderingContext.prototype.getParameter = function (name) {
				const value = limit.call(this, name);
				return name in floor ? Math.min(value, floor[name]) : value;
			};
		}\n`;
		await route.fulfill({ response, body: floor + (await response.text()) });
	});
}

await page.goto(`${base}/play/?play=1&net=0${renderer ? `&renderer=${renderer}` : ''}`);
const isolated = await page.evaluate(() => self.crossOriginIsolated);
if (!isolated) await fail('the page is not cross-origin isolated, so the threaded build cannot run');

const lifting = Date.now();
while (!(await page.evaluate(() => window.rareiconReady === true))) {
	if (failures.length > 0) await fail('the game stopped before the cover lifted');
	if (Date.now() - lifting > COVER_LIFTS_WITHIN) {
		await fail(`the cover did not lift within ${COVER_LIFTS_WITHIN / 1000}s`);
	}
	await page.waitForTimeout(500);
}
console.log(`boot: the cover lifted after ${((Date.now() - lifting) / 1000).toFixed(1)}s`);
for (const { at, line } of covered) console.log(`  ${at.toFixed(1)}s ${line}`);

// Walked away from the spawn, never back: standing still, the world finishes
// building under the cover and the workers fall idle, and that is how 0.1.40
// passed this check offline.
await page.locator('canvas').first().click();
for (const key of ['ArrowRight', 'ArrowDown']) {
	await page.keyboard.down(key);
	await page.waitForTimeout(STAYS_UP_FOR / 2);
	await page.keyboard.up(key);
	if (failures.length > 0) await fail('the game stopped while walking');
}

console.log(`boot: walked for ${STAYS_UP_FOR / 1000}s with no error`);
await browser.close();
