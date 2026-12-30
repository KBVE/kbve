import { test, expect, type Page } from '@playwright/test';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';
import { canvasSelector } from './helpers/canvas';
import { rustConst } from './helpers/rust';

const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../..');

/**
 * How far a body keeps going after the player lets go, online.
 *
 * The complaint this suite exists for is a slide of a few pixels on every stop.
 * There are two reasons a body can do that and they are fixed in opposite
 * directions, so the suite reports the numbers that tell them apart rather than
 * only the distance:
 *
 *  - **Input delay.** `net::connect` lets this client hold its own input back
 *    by up to six ticks before it starts predicting past the link. A release
 *    held back six ticks stops the body 200ms late, on a perfect connection,
 *    by design. `delay` in the trace is that number.
 *  - **The server walking on without an input.** lightyear's server repeats the
 *    last input it has for a tick it has nothing for, and the native input's
 *    decay is a no-op, so a release that arrives late leaves the server walking
 *    and the client is dragged forward by the correction. `rollbacks` and
 *    `correction` in the trace are that one.
 *
 * Two profiles per measurement: a link with nothing on it, and one with an
 * ocean. The difference between them is what latency costs, which is the thing
 * a threshold can be set against later.
 */

/// Where `lag.mjs` takes a profile.
const CONTROL = 'http://127.0.0.1:7994/lag';

/// The one this is written for: a US player against the server in Germany.
const OCEAN = { ms: 55, jitter: 8 };

/// Ticks a second, from the protocol both ends are written against.
const TICK_HZ = rustConst(workspaceRoot, 'crates/mmorpg_net/src/lib.rs', 'TICK_HZ');

/// Read out of the source the module is compiled from rather than repeated: a
/// suite that agrees with itself proves nothing about the binary.
const WALK_SPEED = rustConst(workspaceRoot, 'crates/mmorpg_net/src/dim2.rs', 'WALK_SPEED');

const CANVAS = canvasSelector();

/** One row of `window.rareiconTrace`, written once per simulation tick. */
interface Sample {
	tick: number;
	at: number;
	x: number;
	y: number;
	simX: number;
	simY: number;
	vx: number;
	vy: number;
	correction: number;
	rtt: number;
	jitter: number;
	delay: number;
	synced: boolean;
	rollbacks: number;
	rollbackTicks: number;
}

declare global {
	interface Window {
		rareiconReady?: boolean;
		rareiconProbe?: Sample;
		rareiconTrace?: Sample[];
	}
}

const lag = async (ms: number, jitter: number) => {
	const response = await fetch(`${CONTROL}?ms=${ms}&jitter=${jitter}`, { method: 'POST' });
	expect(response.ok, 'the relay is not answering; is lag.mjs up?').toBe(true);
};

/// `play=1` skips the menu, `net=local` points the page at the server behind
/// the relay, `probe=1` turns on `net::probe`, and `renderer=webgl2` is what a
/// headless browser can actually draw with.
const boot = async (page: Page, extra = '') => {
	await page.goto(`/play/?play=1&net=local&probe=1&renderer=webgl2${extra}`);

	await expect
		.poll(() => page.evaluate(() => window.rareiconReady === true), { timeout: 120_000 })
		.toBe(true);

	// The canvas has to have the keyboard before a key means anything: winit
	// listens on the element, not the document.
	await page.locator(CANVAS).click();

	// A probe row means the server has handed this client a body and the input
	// marker is on it. Synced means the clocks agree, which is what input delay
	// is computed from -- measuring before that is measuring the handshake.
	await expect
		.poll(() => page.evaluate(() => window.rareiconProbe?.synced === true), { timeout: 120_000 })
		.toBe(true);
};

const settle = async (page: Page, seconds: number) => {
	await page.waitForTimeout(seconds * 1_000);
	const probe = await page.evaluate(() => window.rareiconProbe);
	expect(probe, 'the probe stopped writing').toBeTruthy();
	return probe!;
};

/** What one press and release did. */
interface Stop {
	/// Pixels the simulation travelled after the key came up.
	slide: number;
	/// Pixels the body was *drawn* travelling after the key came up.
	///
	/// The one a player is complaining about, and not the same number: the
	/// simulation can stop on the tick it is told to while the visual
	/// correction goes on easing the drawn body towards a server that walked
	/// on without the release. Measured at 2px of simulation against 23px
	/// drawn, so a suite that only asserted the first passed while the slide
	/// was still there to see.
	drawn: number;
	/// Ticks it kept moving for.
	ticks: number;
	/// Pixels it covered while the key was held, which says the press was
	/// actually steering something.
	walked: number;
	delay: number;
	rtt: number;
	jitter: number;
	rollbacks: number;
	/// The largest correction still being eased out during the stop.
	correction: number;
}

/**
 * Holds a key, lets go, and measures from the trace rather than from the clock.
 *
 * The release is stamped with the page's own `Date.now`, which is the clock the
 * probe writes into every row, so the row the release landed between is found
 * rather than guessed.
 */
const stop = async (page: Page): Promise<Stop> => {
	await page.evaluate(() => {
		window.rareiconTrace = [];
	});

	await page.keyboard.down('ArrowRight');
	await page.waitForTimeout(1_500);
	const released = await page.evaluate(() => {
		// Read inside the page: a timestamp taken in node is on another clock.
		const at = Date.now();
		return at;
	});
	await page.keyboard.up('ArrowRight');
	// Long enough for the release to reach the server and the answer to come
	// back, plus whatever correction that starts.
	await page.waitForTimeout(2_000);

	const trace = await page.evaluate(() => window.rareiconTrace ?? []);
	expect(trace.length, 'the probe wrote nothing; is ?probe=1 on the page?').toBeGreaterThan(10);

	const held = trace.filter((row) => row.at <= released);
	const after = trace.filter((row) => row.at > released);
	expect(held.length, 'no trace from before the release').toBeGreaterThan(0);
	expect(after.length, 'no trace from after the release').toBeGreaterThan(0);

	const first = held[0]!;
	const last = held[held.length - 1]!;
	const rest = after[after.length - 1]!;

	const moving = after.filter((row) => Math.hypot(row.vx, row.vy) > 0);

	return {
		slide: Math.hypot(rest.simX - last.simX, rest.simY - last.simY),
		drawn: Math.hypot(rest.x - last.x, rest.y - last.y),
		ticks: moving.length,
		walked: Math.hypot(last.simX - first.simX, last.simY - first.simY),
		delay: last.delay,
		rtt: Math.round(last.rtt),
		jitter: Math.round(last.jitter),
		rollbacks: rest.rollbacks - last.rollbacks,
		correction: Math.max(...after.map((row) => row.correction)),
	};
};

const report = (label: string, stop: Stop) =>
	console.log(
		`${label}: slide ${stop.slide.toFixed(1)}px (drawn ${stop.drawn.toFixed(1)}px) over ${stop.ticks} ticks ` +
			`(walked ${stop.walked.toFixed(0)}px, rtt ${stop.rtt}ms +${stop.jitter}ms, ` +
			`input delay ${stop.delay} ticks, ${stop.rollbacks} rollbacks, ` +
			`correction ${stop.correction.toFixed(1)}px)`,
	);

test.describe('stopping, online', () => {
	test('a body stops where the player let go', async ({ page }) => {
		await lag(0, 0);
		await boot(page);

		// Settled first, for the reason the delay test is about: the client's
		// first ping estimates are taken while a 50 MB module is still being
		// unpacked, so a measurement taken on arrival is of the handshake and
		// not of the link this test names.
		await settle(page, 20);

		// The short link first, and on the same page load: the two profiles
		// differ by the relay's delay and by nothing else -- not by a fresh
		// handshake, a different spawn or a re-download of the module.
		const near = await stop(page);
		report('no lag', near);

		await lag(OCEAN.ms, OCEAN.jitter);
		await settle(page, 20);
		const far = await stop(page);
		report(`${OCEAN.ms * 2}ms rtt`, far);

		// The press has to have steered something, or a body that never moved
		// would pass every assertion about it stopping.
		const step = WALK_SPEED / TICK_HZ;
		expect(near.walked, 'the key was held and the body did not move').toBeGreaterThan(step * 10);
		expect(far.walked, 'the key was held and the body did not move').toBeGreaterThan(step * 10);

		// What the measurement is for. The bound is one tick of walking -- a
		// body that stops on the tick it was told to, give or take the tick the
		// telling lands on -- and it is deliberately the same bound on both
		// links: the whole complaint is that distance grows with latency.
		expect(near.slide, 'the body slid on a link with nothing on it').toBeLessThanOrEqual(step);
		expect(far.slide, `the body slid ${far.slide.toFixed(1)}px across an ocean`).toBeLessThanOrEqual(
			step,
		);
	});
});

/// What lightyear derives input delay from: the link's own rtt and jitter, plus
/// four times the jitter and a tick of margin, in ticks, capped by
/// `maximum_input_delay_before_prediction`. Repeated here because the whole
/// question is whether the client is applying the delay its link earned.
const derive = (rtt: number, jitter: number) => {
	const tick = 1_000 / TICK_HZ;
	return Math.ceil((rtt + 4 * jitter + tick) / tick);
};

/// What the delay test asks the client for with `?delay=`.
///
/// The shipped cap is nought, so the client holds nothing back at any latency
/// and there is no derived number left to check -- but the derivation is still
/// what a cap means when one is set, and it is still worth a test. Not read out
/// of `connect.rs` for once: this is the suite's own number, not the client's.
const DERIVING_CAP = 6;

test.describe('input delay', () => {
	test('follows the link rather than the handshake', async ({ page }) => {
		// Every measurement in this file is `delay` ticks of walking, so a delay
		// that does not come back down when the link improves is a slide nobody
		// is paying latency for. lightyear recomputes it only when the local
		// timeline shifts by a whole tick -- not every tick -- and off the
		// link's stats rather than the ping manager's, so a value measured
		// during a cold handshake can outlive the conditions that earned it.
		await lag(0, 0);
		await boot(page, `&delay=${DERIVING_CAP}`);

		const quiet = await settle(page, 20);
		const wanted = Math.min(DERIVING_CAP, derive(quiet.rtt, quiet.jitter));
		console.log(
			`quiet link: rtt ${Math.round(quiet.rtt)}ms +${Math.round(quiet.jitter)}ms, ` +
				`delay ${quiet.delay} ticks, derivation says ${wanted}`,
		);

		await lag(OCEAN.ms, OCEAN.jitter);
		const far = await settle(page, 20);
		const farWanted = Math.min(DERIVING_CAP, derive(far.rtt, far.jitter));
		console.log(
			`ocean: rtt ${Math.round(far.rtt)}ms +${Math.round(far.jitter)}ms, ` +
				`delay ${far.delay} ticks, derivation says ${farWanted}`,
		);

		// And back, which is the half a stale value fails: a delay that only
		// ever climbs is one every player keeps for the session after one bad
		// minute.
		await lag(0, 0);
		const again = await settle(page, 30);
		const againWanted = Math.min(DERIVING_CAP, derive(again.rtt, again.jitter));
		console.log(
			`quiet again: rtt ${Math.round(again.rtt)}ms +${Math.round(again.jitter)}ms, ` +
				`delay ${again.delay} ticks, derivation says ${againWanted}`,
		);

		// A tick of slack: the two ends measure the link at different moments
		// and the derivation is a ceiling.
		expect(quiet.delay, 'the delay on a quiet link is not the one it earned').toBeLessThanOrEqual(
			wanted + 1,
		);
		expect(
			again.delay,
			`the delay stayed at ${again.delay} ticks after the link came back to ${Math.round(again.rtt)}ms`,
		).toBeLessThanOrEqual(againWanted + 1);
	});
});
