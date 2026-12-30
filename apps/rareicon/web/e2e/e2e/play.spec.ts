import { test, expect } from '@playwright/test';
import { canvasSelector } from './helpers/canvas';

/// What `src/lib/play-auth.ts` puts on the page for the game to ask for. The
/// declaration is repeated here rather than imported: this suite drives the
/// built site over HTTP and shares no tsconfig with it.
declare global {
	interface Window {
		rareiconToken?: () => Promise<string | null>;
	}
}

const CANVAS = canvasSelector();

// The game's page, against the real server.
//
// Headers are the whole subject here, and they are the one thing a unit test
// on the router proves less about than it looks: the router's tests assert
// what the middleware inserts, and what a browser sees is whatever survives
// the layer order, the compression lookup and the static handler underneath.
// This asks the thing that ships.
test.describe('the game page', () => {
	test('is a cross-origin-isolated context', async ({ request }) => {
		const response = await request.get('/play/');
		expect(response.status()).toBe(200);

		// Both, or the browser reports `crossOriginIsolated` false and says
		// nothing about which one was missing. That silence is why this is
		// asserted as a pair rather than as two tests.
		expect(response.headers()['cross-origin-opener-policy']).toBe('same-origin');
		expect(response.headers()['cross-origin-embedder-policy']).toBe('require-corp');
	});

	test('the browser agrees that it is', async ({ page }) => {
		await page.goto('/play/');
		// The headers are the input; this is the verdict, and it is the only
		// thing that actually gates SharedArrayBuffer. A proxy that strips one
		// header on the way out passes the request-level check above and fails
		// here, which is the failure worth catching.
		expect(await page.evaluate(() => self.crossOriginIsolated)).toBe(true);
	});

	test('falls back to WebGL2 on a browser without WebGPU', async ({ page }) => {
		await page.goto('/play/');
		// Playwright's Chromium has WebGPU off by default, so this is the path
		// CI actually takes -- and it is the path the second module exists for.
		// Before it existed the loader stopped here with a sentence about
		// needing WebGPU; a loader that still stops is one that shipped a
		// fallback nobody reaches.
		const boot = page.locator('#why');
		await expect(boot).toBeVisible();
		await expect(boot).not.toHaveText(/checking this browser/);

		// The renderer row is the verdict: the page picked the other module
		// rather than giving up on the browser.
		const renderer = page.locator('[data-check="renderer"]');
		await expect(renderer).toHaveText(/WebGL2/);
		await expect(renderer).not.toHaveAttribute('data-state', 'wait');

		// And it did not tell the player to go and find WebGPU.
		await expect(boot).not.toHaveText(/needs it: Chrome or Edge/);
	});

	test('carries the canvas the loader hands to the game', async ({ page }) => {
		// 0.1.6 exists because of this test not existing. The binary was built
		// with `canvas: Some("#game")` and shipped on a page that had no
		// `#game`; bevy could not find the element, panicked inside its start
		// function, and the loader reported it as unreachable code in
		// `__wbindgen_start` -- a message that says nothing about a canvas.
		//
		// The game now names no canvas and the loader finds it by id, so the
		// two that have to agree are the loader's lookup and the served
		// markup, with nothing between them. That is the same shape as the version
		// drift `release.spec.ts` is for, and it is checked the same way:
		// read one, assert the other.
		//
		// Needs no WebGPU, which is the point. Everything below about the game
		// actually running is unavailable in CI's Chromium; this is not, and
		// it is what would have caught the bug.
		await page.goto('/play/');
		await expect(
			page.locator(CANVAS),
			`the page serves no ${CANVAS} for the game to draw into`,
		).toHaveCount(1);
	});

	test('asks before it downloads anything', async ({ page }) => {
		// The module is tens of megabytes. A player who wants WebGL2, or who
		// wants to play offline, should be able to say so without first
		// fetching the build they did not want -- so the menu stands in front
		// of the download rather than after it.
		const asked: string[] = [];
		page.on('request', (r) => asked.push(r.url()));

		await page.goto('/play/');
		await expect(page.locator('#menu')).toBeVisible();
		await expect(page.locator('#start')).toBeVisible();

		expect(
			asked.filter((u) => u.includes('rareicon_bg') || u.includes('.wasm')),
			'the module was fetched before the player chose anything',
		).toHaveLength(0);
	});

	test('offers only the renderers this browser has', async ({ page }) => {
		// Playwright's Chromium has WebGPU off, so the WebGPU button is the one
		// that must not be offered. Offering it would trade a page that picks
		// the working renderer for one that lets a player pick the broken one.
		await page.goto('/play/');
		await expect(page.locator('#pick-renderer button[data-value="webgpu"]')).toBeDisabled();
		await expect(page.locator('#pick-renderer button[data-value="webgl2"]')).toBeEnabled();
	});

	test('a chosen renderer survives the reload it causes', async ({ page }) => {
		// The menu applies a choice by writing the URL and reloading, because
		// the boot path already reads exactly those parameters. This is that
		// round trip: press WebGL2, and come back on WebGL2 with no menu.
		await page.goto('/play/');
		await page.locator('#pick-renderer button[data-value="webgl2"]').click();
		await page.locator('#start').click();

		await page.waitForURL(/renderer=webgl2/);
		expect(new URL(page.url()).searchParams.get('play'), 'the reload came back to the menu').toBe(
			'1',
		);
		await expect(page.locator('#menu')).toBeHidden();
		await expect(page.locator('[data-check="renderer"]')).toHaveText(/WebGL2/);
	});

	test('a debug flag survives the menu', async ({ page }) => {
		// `?bake=0` is how a phone's drawing is told apart from the rest, and
		// the menu rebuilt the URL from its own picks and dropped it.
		await page.goto('/play/?bake=0');
		await page.locator('#start').click();

		await page.waitForURL(/play=1/);
		expect(new URL(page.url()).searchParams.get('bake')).toBe('0');
	});

	test('an untouched renderer is left to the page', async ({ page }) => {
		// The menu opens on what detection chose, and Play with nothing pressed
		// must not turn that into `?renderer=`: a forced renderer gives up the
		// WebGPU-to-WebGL2 fallback.
		await page.goto('/play/');
		await expect(page.locator('#pick-renderer [aria-pressed="true"]')).toHaveText('WebGL2');
		await page.locator('#start').click();

		await page.waitForURL(/play=1/);
		expect(new URL(page.url()).searchParams.has('renderer')).toBe(false);
	});

	test('offers a local server only when one answers', async ({ page }) => {
		await page.goto('/play/');
		await expect(page.locator('#menu')).toBeVisible();
		await expect(page.locator('#pick-net [data-value="local"]')).toBeHidden();
	});

	test('the checks fold away once the menu is up', async ({ page }) => {
		// A red WebGPU row is no problem once WebGL2 has taken over, which is
		// CI's Chromium exactly.
		await page.goto('/play/');
		await expect(page.locator('#menu')).toBeVisible();
		await expect(page.locator('#checks summary')).toHaveText(/ready/);
		await expect(page.locator('#checks')).not.toHaveAttribute('open');
	});

	test('the sign-in island loads inside the isolated page', async ({ page }) => {
		// The one thing moving this page from `public/` to an Astro route put
		// at risk. `COEP: require-corp` blocks a subresource that does not opt
		// in, and it blocks it silently as far as the document is concerned --
		// so a bundle that stopped being served with CORP would not throw
		// here, it would simply never run, and sign-in would be missing with
		// nothing logged.
		//
		// `window.rareiconToken` is what the game asks for, so its presence is
		// the assertion: the module ran, inside an isolated context, having
		// come from /_astro.
		await page.goto('/play/?net=1');
		await expect
			.poll(() => page.evaluate(() => typeof window.rareiconToken), {
				message: 'play-auth.ts never ran; check CORP on /_astro',
			})
			.toBe('function');

		// No session in CI, so the honest answer is null rather than a throw.
		// A rejected promise here would leave the game unable to knock at all.
		expect(await page.evaluate(() => window.rareiconToken!())).toBeNull();
	});

	test('a player with no session is told they are a guest', async ({ page }) => {
		await page.goto('/play/?net=1');

		// The row exists before anything answers it, so "pending" would mean
		// the island never reported -- which is a different failure from
		// reporting "guest", and the two must not look alike.
		const signin = page.locator('[data-check="signin"]');
		await expect(signin).toHaveText(/guest/);
		await expect(signin).not.toHaveAttribute('data-state', 'wait');
	});

	test('the menu offers a way to stop being a guest', async ({ page }) => {
		// The panel lives in the menu, so this is the state a player actually
		// sees it in: nothing decided by the URL, every choice still open.
		await page.goto('/play/');
		await expect(page.locator('#menu')).toBeVisible();
		await expect(page.locator('#signin-panel button[data-value="discord"]')).toBeVisible();
		await expect(page.locator('[data-check="signin"]')).toHaveText(/guest/);
	});

	test('the offline game does not ask about sign-in', async ({ page }) => {
		// A world with nobody in it has nothing for a session to buy, and the
		// boot script says so. The sign-in island must not overwrite that with
		// an answer to a question nobody asked -- it did, which is why this is
		// here.
		await page.goto('/play/?play=1');
		await expect(page.locator('[data-check="signin"]')).toHaveText(/offline/);
	});

	test('a deep link still skips the menu', async ({ page }) => {
		// `?renderer=webgpu` was the escape hatch out of a stale demotion long
		// before there was a menu, and links to the game exist in the wild.
		// The menu must not swallow either.
		await page.goto('/play/?net=1');
		await expect(page.locator('#menu')).toBeHidden();
	});

	test('a demotion does not outlive the renderer it chose', async ({ page }) => {
		// One bad WebGPU load writes `webgl2` and every load for a fortnight
		// reads it back. On Safari that module panics inside wgpu's GLES
		// backend before its first frame, so the stored choice was sending the
		// player to the one renderer that could not work, over and over --
		// and clearing the cache did not help, because none of this is cached.
		await page.goto('/play/');
		await page.evaluate(() => {
			localStorage.setItem(
				'rareicon:renderer',
				JSON.stringify({ r: 'webgl2', at: Date.now() }),
			);
		});
		// The module failing to arrive stands in for the module failing to run:
		// both are the dead end this clears, and only one of them can be asked
		// for on demand.
		await page.route('**/play/build-gl2/**', (route) => route.abort());

		await page.goto('/play/?play=1');
		await expect(page.locator('#why')).toHaveClass(/bad/, { timeout: 60_000 });
		expect(await page.evaluate(() => localStorage.getItem('rareicon:renderer'))).toBeNull();
	});

	test('the rest of the site is deliberately not isolated', async ({ request }) => {
		// `require-corp` blocks every third-party subresource that does not opt
		// in. On a marketing page that is a silent breakage, so the isolation
		// stops at the game's subtree and this is what holds it there.
		const response = await request.get('/');
		expect(response.status()).toBe(200);
		expect(response.headers()['cross-origin-embedder-policy']).toBeUndefined();
	});
});
