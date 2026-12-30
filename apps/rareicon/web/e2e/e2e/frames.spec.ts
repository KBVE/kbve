import { test, expect, type Page } from '@playwright/test';
import os from 'node:os';
import { canvasSelector } from './helpers/canvas';

/**
 * What a frame costs in the browser, and which part of the game spent it.
 *
 * The target is 16.7ms, held -- not on average. An average over a second is the
 * operation that hides the frames a player actually feels, so this reports the
 * distribution and the worst tail, and attributes the worst frames to the
 * `GameSet` that owned them.
 *
 * Measured on one laptop, through a real Chrome on its own GPU -- see the note
 * in `playwright.frames.config.ts` for why it is pinned there. That is what
 * makes the budget assertable at all: 16.7ms is a claim about a machine, and
 * this suite only ever runs on the machine it is a claim about.
 *
 * `RAREICON_FRAME_BUDGET=0` reports without failing, which is what to use while
 * chasing a number down rather than defending one. `RAREICON_FRAME_QUERY` is
 * added to the page's query, to measure somewhere or something in particular:
 * `spawn=-540,-520&dragon_live=1` is the walk round a dragon drawn live.
 */

/// The budget, and the thing the whole exercise is about: sixty frames a second.
const TARGET = 1_000 / 60;

/// How far past the target a frame goes before it is a frame anybody felt.
const SLOP = 0.5;

/// Seconds of walking that a measurement is taken over. Walking rather than
/// standing: an idle camera streams nothing, and the streaming is a suspect.
const WALK = 30;

const CANVAS = canvasSelector();

declare global {
	interface Window {
		rareiconReady?: boolean;
		/// One row per frame: the frame's own cost, then a span per `GameSet`.
		rareiconFrames?: number[][];
		/// What the columns of a row are, written by the client beside them.
		rareiconFrameNames?: string[];
	}
}

const percentile = (sorted: number[], at: number) =>
	sorted.length === 0 ? 0 : sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * at))]!;

const column = (rows: number[][], at: number) => rows.map((row) => row[at] ?? 0);

const stats = (values: number[]) => {
	const sorted = [...values].sort((a, b) => a - b);
	return {
		mean: values.reduce((sum, value) => sum + value, 0) / Math.max(1, values.length),
		p50: percentile(sorted, 0.5),
		p95: percentile(sorted, 0.95),
		p99: percentile(sorted, 0.99),
		max: sorted[sorted.length - 1] ?? 0,
	};
};

const ms = (value: number) => value.toFixed(2).padStart(7);

/// Columns `dev::frames` writes beside the spans, which are counts of work and
/// not milliseconds. Summing them into the frame was a `(the rest)` of minus
/// 1403ms and a worst-frames line that blamed `pushed`.
const COUNTERS = ['pushed', 'popped', 'finished'];

/**
 * Walks the player around with the frame trace on, and hands back the rows.
 *
 * The first second is dropped: the frame a world is first drawn on pays for
 * every pipeline the renderer compiles, and that is a real cost exactly once.
 */
const walk = async (page: Page, renderer: string) => {
	const extra = process.env['RAREICON_FRAME_QUERY'];
	await page.goto(`/play/?play=1&frames=1&renderer=${renderer}${extra ? `&${extra}` : ''}`);
	await expect
		.poll(() => page.evaluate(() => window.rareiconReady === true), { timeout: 180_000 })
		.toBe(true);
	await page.locator(CANVAS).click();

	await page.waitForTimeout(1_000);
	await page.evaluate(() => {
		window.rareiconFrames = [];
	});

	// A lap rather than one direction: a straight line crosses chunk
	// boundaries, and turning also exercises what the camera and the sorting do.
	const lap = ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp'];
	const each = (WALK * 1_000) / lap.length;
	for (const key of lap) {
		await page.keyboard.down(key);
		await page.waitForTimeout(each);
		await page.keyboard.up(key);
	}

	const rows = await page.evaluate(() => window.rareiconFrames ?? []);
	const names = await page.evaluate(() => window.rareiconFrameNames ?? []);
	expect(
		rows.length,
		'no frame rows; is `?frames=1` reaching the client and is this build current?',
	).toBeGreaterThan(60);
	return { rows, names };
};

const report = (renderer: string, rows: number[][], names: string[]) => {
	const frames = column(rows, 0);
	const whole = stats(frames);
	// `TARGET + SLOP`, because a vsync-locked 60Hz frame is delivered at 16.67
	// and the target is 16.666...: counting those said half of a held 60fps was
	// over budget, which is a fact about arithmetic and not about the game.
	const over = frames.filter((frame) => frame > TARGET + SLOP).length;

	const lines = [
		``,
		// The machine is part of the measurement, and a number in a scrollback
		// with no machine beside it is a number nobody can compare against.
		`frames on ${renderer}${process.env['RAREICON_FRAME_QUERY'] ? ` (${process.env['RAREICON_FRAME_QUERY']})` : ''}: ${rows.length} over ${WALK}s`,
		`  ${os.cpus()[0]?.model ?? 'unknown cpu'}, ${os.cpus().length} cores, macOS ${os.release()}, 1280x720 @1x`,
		`  ${'span'.padEnd(11)}${'mean'.padStart(7)}${'p50'.padStart(8)}${'p95'.padStart(8)}${'p99'.padStart(8)}${'max'.padStart(8)}`,
		`  ${'frame'.padEnd(11)}${ms(whole.mean)}${ms(whole.p50)}${ms(whole.p95)}${ms(whole.p99)}${ms(whole.max)}`,
	];

	// Column 0 is the frame; then the sets, in the order the client chained
	// them; then the pool's counters, which are not a cost and are not summed.
	const spans = names
		.map((name, at) => ({ name, at }))
		.filter((column) => column.at > 0 && !COUNTERS.includes(column.name));

	let counted = 0;
	for (const { name, at } of spans) {
		const set = stats(column(rows, at));
		counted += set.mean;
		lines.push(
			`  ${name.padEnd(11)}${ms(set.mean)}${ms(set.p50)}${ms(set.p95)}${ms(set.p99)}${ms(set.max)}`,
		);
	}
	lines.push(
		`  ${'(update)'.padEnd(11)}${ms(counted)}`,
		`  ${'(the rest)'.padEnd(11)}${ms(whole.mean - counted)}   renderer, and whatever bevy does outside Update`,
	);

	// Which set owned the worst frames. A set that is fine on average and
	// enormous on the frames that were slow is the one to go and look at, and
	// it is invisible in the means above.
	const worst = [...rows].sort((a, b) => (b[0] ?? 0) - (a[0] ?? 0)).slice(0, Math.max(1, Math.floor(rows.length / 100)));
	const blame = spans
		.map(({ name, at }) => ({ name, mean: stats(column(worst, at)).mean }))
		.sort((a, b) => b.mean - a.mean);
	lines.push(
		`  worst ${worst.length} frames (${ms(stats(column(worst, 0)).mean).trim()}ms mean): ` +
			blame.map((entry) => `${entry.name} ${entry.mean.toFixed(2)}`).join(', '),
	);
	lines.push(
		`  over ${(TARGET + SLOP).toFixed(1)}ms: ${over} of ${frames.length} (${((over / frames.length) * 100).toFixed(1)}%)`,
		``,
	);
	console.log(lines.join('\n'));
	return whole;
};

test.describe('frames', () => {
	test('a walk around the world holds its budget', async ({ page }, testInfo) => {
		// The project name is the renderer the page is asked for, so one config
		// covers both modules.
		const renderer = testInfo.project.name === 'webgpu' ? 'webgpu' : 'webgl2';
		const { rows, names } = await walk(page, renderer);
		const whole = report(renderer, rows, names);

		// The goal, and the default: sixty frames a second, held. Not the mean
		// -- a mean of 16.7 with a fat tail is a game that stutters, and the
		// stutter is the thing anybody notices.
		const asked = process.env['RAREICON_FRAME_BUDGET'];
		const budget = asked === undefined ? TARGET : Number(asked);
		test.skip(budget === 0, 'reporting only (RAREICON_FRAME_BUDGET=0)');
		expect(
			whole.p95,
			`p95 was ${whole.p95.toFixed(2)}ms against a ${budget.toFixed(1)}ms budget`,
		).toBeLessThanOrEqual(budget);
	});
});
