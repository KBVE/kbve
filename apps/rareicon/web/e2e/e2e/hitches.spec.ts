import { test, expect, type Page } from '@playwright/test';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';
import os from 'node:os';
import { collect, jsonl, summarize, type Leg } from '../hitches';
import { run_name, SAVE_KEY } from '../../astro/src/lib/play-hitches';

/**
 * Every frame over budget and the systems that spent it, from the load on.
 *
 * Reports rather than holds a budget: it fails when nothing was measured.
 * `RAREICON_HITCH_QUERY` is added to the page's query, as `spawn=X,Y`.
 */

const OUT = resolve(
	dirname(fileURLToPath(import.meta.url)),
	'../../../../../dist/rareicon/hitches',
);
const COVER_LIFTS_WITHIN = 240_000;
/// Often enough that `dev::frames` never reaches the 3600 rows it keeps.
const DRAIN_EVERY = 500;

/// Keys held and for how many seconds, or panels opened and shut one by one.
type Step = { hold: string[]; seconds: number } | { panels: string[] };

const ROUTE: [string, Step[]][] = [
	[
		'town',
		[
			{ hold: ['KeyW'], seconds: 8 },
			{ hold: [], seconds: 3 },
			{ hold: ['KeyA'], seconds: 8 },
		],
	],
	['menus', [{ panels: ['KeyI', 'KeyC', 'KeyK', 'KeyJ', 'KeyM'] }]],
	[
		'seams',
		[
			{ hold: ['KeyD', 'ShiftLeft'], seconds: 20 },
			{ hold: ['KeyW', 'ShiftLeft'], seconds: 20 },
		],
	],
	[
		'back',
		[
			{ hold: ['KeyA', 'ShiftLeft'], seconds: 20 },
			{ hold: ['KeyS', 'ShiftLeft'], seconds: 20 },
		],
	],
];

/// The records stay on the page, for the save key to be tried on at the end.
const drain = async (page: Page, leg: Leg, seen: number) => {
	const taken = await page.evaluate(
		(seen) => ({
			frames: (window.rareiconFrames ?? []).splice(0).length,
			lines: (window.rareiconHitches ?? []).slice(seen),
		}),
		seen,
	);
	leg.frames += taken.frames;
	leg.lines.push(...taken.lines);
};

test('the hitches of a load, a town, menus and chunk seams', async ({ page }, testInfo) => {
	const renderer = testInfo.project.name;
	const extra = process.env['RAREICON_HITCH_QUERY'];

	const build = (await (await page.request.get('/play/build/build.json')).json()) as {
		version: string;
		wasm: string;
	};
	const name = run_name({ ...build, renderer });
	const file = resolve(OUT, name);
	mkdirSync(OUT, { recursive: true });
	// A run that fails must not leave an earlier one's files to be read as its own.
	for (const kind of ['jsonl', 'txt']) rmSync(`${file}.${kind}`, { force: true });

	const broken: string[] = [];
	page.on('pageerror', (error) => broken.push(error.stack ?? error.message));
	page.on('console', (message) => {
		if (/panicked|stopped while starting|falling back to WebGL2/.test(message.text())) {
			broken.push(message.text());
		}
	});

	const legs: Leg[] = [];
	const begin = (name: string): Leg => {
		const leg: Leg = { name, frames: 0, lines: [] };
		legs.push(leg);
		return leg;
	};
	const wait = async (leg: Leg, seconds: number) => {
		const until = Date.now() + seconds * 1_000;
		while (Date.now() < until) {
			await page.waitForTimeout(Math.min(DRAIN_EVERY, Math.max(0, until - Date.now())));
			await drain(page, leg, legs.flatMap((leg) => leg.lines).length);
			expect(broken, `the game stopped in ${leg.name}`).toEqual([]);
		}
	};

	const load = begin('load');
	await page.goto(`/play/?play=1&net=0&frames=1&renderer=${renderer}${extra ? `&${extra}` : ''}`);
	const lifting = Date.now();
	while (!(await page.evaluate(() => window.rareiconReady === true))) {
		expect(Date.now() - lifting, 'the cover did not lift').toBeLessThan(COVER_LIFTS_WITHIN);
		await wait(load, DRAIN_EVERY / 1_000);
	}
	await page.locator('canvas').first().click();
	await wait(load, 1);

	for (const [name, steps] of ROUTE) {
		const leg = begin(name);
		for (const step of steps) {
			if ('panels' in step) {
				for (const key of step.panels) {
					await page.keyboard.press(key, { delay: 100 });
					await wait(leg, 1.5);
					await page.keyboard.press(key, { delay: 100 });
					await wait(leg, 0.5);
				}
			} else {
				for (const key of step.hold) await page.keyboard.down(key);
				await wait(leg, step.seconds);
				for (const key of step.hold) await page.keyboard.up(key);
			}
		}
	}

	const summary = summarize(
		`${name}${extra ? ` (${extra})` : ''}, ${os.cpus()[0]?.model ?? 'unknown cpu'}, ${os.cpus().length} cores`,
		legs,
	);
	writeFileSync(`${file}.jsonl`, jsonl(collect(legs)));
	writeFileSync(`${file}.txt`, summary);
	console.log(`\n${summary}\n${file}.jsonl`);

	const download = page.waitForEvent('download');
	await page.keyboard.press(SAVE_KEY);
	const saved = await download;
	expect(saved.suggestedFilename()).toBe(`${name}.jsonl`);
	const records = readFileSync(await saved.path(), 'utf-8')
		.trimEnd()
		.split('\n');
	const read = legs.flatMap((leg) => leg.lines);
	expect(records.slice(0, read.length)).toEqual(read);
});
