import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { CREDITS, credits } from './credits';
import { paper } from './faces.fixture';
import { LINE, places } from './screens';
import { words } from './words';

globalThis.document = paper() as Document;

const file = readFileSync(join(import.meta.dirname, '../public/CREDITS.txt'), 'utf8');

describe('the credits', () => {
	it('have a line for each work in CREDITS.txt, and name nobody it does not', () => {
		const works = file.split('\n').filter((l) => /^\S/.test(l) && l !== 'CREDITS');
		expect(CREDITS).toHaveLength(works.length);
		for (const { who } of CREDITS)
			for (const name of who.match(/\b[A-Z][\w]*[a-z0-9]\w*\b|\b[a-z]+[A-Z0-9]\w*\b|sikoro|gennai/g) ?? []) if (!/^(The|Met|Smithsonian)$/.test(name)) expect(file).toContain(name);
	});

	it('fit across and down the smallest picture there is', () => {
		const screen = credits();
		for (const { name, by } of screen.lines!) {
			expect(name.length).toBeLessThanOrEqual(20);
			expect(by.length).toBeLessThanOrEqual(46);
		}
		const { heading, lines, rows } = places(screen, 480, 360);
		expect(lines).toBeGreaterThan(heading + 20);
		expect(rows[0].y).toBeGreaterThan(lines + CREDITS.length * LINE);
		expect(rows[0].y + rows[0].h).toBeLessThanOrEqual(360);
		expect(screen.rows[0].name).toBe(words('screens.back'));
	});
});
