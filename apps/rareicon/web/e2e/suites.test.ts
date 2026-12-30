import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vitest';
import { canvasSelector } from './e2e/helpers/canvas';

const here = dirname(fileURLToPath(import.meta.url));
const cli = createRequire(import.meta.url).resolve('@playwright/test/cli');

/** The specs that need more than the site, by the one config that starts it. */
const OWN: Record<string, string> = {
	'playwright.frames.config.ts': 'frames.spec.ts',
	'playwright.hitches.config.ts': 'hitches.spec.ts',
	'playwright.netplay.config.ts': 'netplay.spec.ts',
};
const MAC_ONLY = ['playwright.frames.config.ts', 'playwright.hitches.config.ts'];

const own = Object.values(OWN);
const site = readdirSync(join(here, 'e2e'))
	.filter((name) => name.endsWith('.spec.ts') && !own.includes(name))
	.sort();
const configs = readdirSync(here).filter((name) => /^playwright\..*config\.ts$/.test(name));

const listed = (config: string): string[] => {
	const out = execFileSync(
		process.execPath,
		[cli, 'test', `--config=${join(here, config)}`, '--list', '--reporter=json'],
		{ encoding: 'utf-8', cwd: here, maxBuffer: 64 * 1024 * 1024 },
	);
	const report = JSON.parse(out) as { suites: { file: string }[] };
	return [...new Set(report.suites.map((suite) => suite.file))].sort();
};

describe('a config lists the specs it can run', () => {
	test('every own suite has its config', () => {
		expect(configs).toEqual(expect.arrayContaining(Object.keys(OWN)));
	});

	for (const config of configs) {
		const skip = MAC_ONLY.includes(config) && os.platform() !== 'darwin';
		test.skipIf(skip)(
			config,
			() => {
				const spec = OWN[config];
				expect(listed(config)).toEqual(spec ? [spec] : site);
			},
			60_000,
		);
	}
});

describe('the canvas', () => {
	test('is one the play page carries', () => {
		const page = readFileSync(join(here, '../astro/src/pages/play.astro'), 'utf-8');
		expect(page).toContain(`<canvas id="${canvasSelector().slice(1)}"`);
	});

	test('follows the loader', () => {
		expect(canvasSelector("const canvas = document.getElementById('other');")).toBe('#other');
	});

	test('is an error when the loader names none', () => {
		expect(() => canvasSelector('')).toThrow(/no longer finds its canvas/);
	});
});
