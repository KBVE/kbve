import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { credits } from './credits';
import { paper } from './faces.fixture';
import { long } from './letters';
import type { Save } from './save';
import { halted, leaving, outdated, places, type Screen } from './screens';
import { erasing, naming } from './title';
import { Face } from './ui';
import { languages, speak } from './words';

type Said = { text: string; x: number; y: number; size: number };
/** What a screen writes, and where. */
function drawn(screen: Screen, width: number, height: number): Said[] {
	const g = new Proxy({}, { get: () => () => {}, set: () => true });
	const face = new Face({ width: 0, height: 0, getContext: () => g } as unknown as HTMLCanvasElement);
	const all: Said[] = [];
	vi.spyOn(face, 'say').mockImplementation((text, x, y, size = 13) => (all.push({ text, x, y, size }), 0));
	face.screen({ screen, on: 0, side: false }, width, height);
	return all;
}
const bare = (text: string) => text.replace(/\s/g, '');
/** The lines under a heading, down to the first row. */
const noted = (screen: Screen, width: number, height: number) => drawn(screen, width, height).filter(({ size, text }) => size === 12 && bare(screen.note!).includes(bare(text)));

const PICTURES = [[480, 270], [640, 360], [854, 480]];
const save = { version: 1, seed: 1, when: 0, at: { x: 5, z: 5 }, kept: { grids: {} }, allies: [{}, {}] } as unknown as Save;
const others = (): Record<string, Screen> => ({ elsewhere: halted('elsewhere'), out: halted('out'), outdated: outdated(), leaving: leaving(), naming: naming(0, '', true), erasing: erasing(1, save, 1e12), credits: credits() });

describe('the note of a screen', () => {
	beforeAll(() => void vi.stubGlobal('document', paper()));
	afterAll(() => {
		speak('en');
		vi.unstubAllGlobals();
	});

	it.each(languages.map(({ code }) => code))('goes in the picture whole, clear of the heading and the rows, in %s', (code) => {
		speak(code);
		for (const [w, h] of PICTURES)
			for (const [name, screen] of Object.entries({ ...others(), both: halted('both') })) {
				const at = `${name} at ${w}`;
				const lines = noted(screen, w, h);
				const { heading, rows } = places(screen, w, h);
				expect(lines.map(({ text }) => bare(text)).join(''), at).toBe(bare(screen.note!));
				for (const { text, x, size } of lines) expect(Math.abs(x - w / 2) + long(text, size) / 2 + 1, `${at}: ${text}`).toBeLessThanOrEqual(w / 2);
				lines.forEach(({ y }, i) => expect(y - (i ? lines[i - 1].y : heading), at).toBeGreaterThanOrEqual(14));
				if (!screen.lines) expect(lines.at(-1)!.y + 5, at).toBeLessThanOrEqual(rows[0].y);
				expect(rows.at(-1)!.y + rows.at(-1)!.h, at).toBeLessThanOrEqual(name === 'credits' ? Infinity : h);
			}
		for (const [w] of PICTURES) expect(long(halted('both').heading, 30)).toBeLessThanOrEqual(w);
	});

	it('is one line as before, but for the question and what was cut off in Japanese', () => {
		const more: string[] = [];
		for (const { code } of languages) {
			speak(code);
			for (const [w, h] of PICTURES) for (const [name, screen] of Object.entries(others())) if (noted(screen, w, h).length > 1) more.push(`${code} ${name} ${w}`);
		}
		expect(more).toEqual(['ja outdated 480']);
	});
});
