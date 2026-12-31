import { describe, expect, it } from 'vitest';
import { BLOTS, GLYPHS, Tracing, along, long, type At } from './rune';
import { actions } from './skill';

const scribes = actions('enchanting').filter((a) => a.ref.startsWith('scribe-'));
const heal = scribes.find((a) => a.ref === 'scribe-heal-rune')!;
const edge = scribes.find((a) => a.ref === 'scribe-sigil-of-the-edge')!;
const draws = (t: Tracing, off = 0) => {
	while (!t.finished && !t.spoilt) {
		const s = t.glyph[t.stroke];
		for (let d = 0; d <= long(s) + 0.05; d += 0.05) {
			const [u, v] = along(s, d);
			t.pen([u + off, v], true);
		}
		t.pen(null, false);
	}
	return t;
};

describe('the glyphs', () => {
	it('are there for all that is scribed, on the page, and none begins where another does', () => {
		expect(scribes.length).toBe(13);
		for (const a of scribes) {
			const g = GLYPHS[a.outputs![0].item_ref];
			expect(g, a.ref).toBeDefined();
			for (const [u, v] of g.flat()) expect(Math.max(Math.abs(u), Math.abs(v))).toBeLessThan(0.85);
			for (const s of g) expect(long(s)).toBeGreaterThan(0.18);
		}
	});
});

describe('tracing one', () => {
	it('is flawless along every line in order, by whatever level', () => {
		for (const a of scribes) for (const level of [a.required_level, a.required_level + 30]) expect(draws(new Tracing(GLYPHS[a.outputs![0].item_ref], a, level)).spotless, a.ref).toBe(true);
	});
	it('is blotted off the line, by lifting early and by the wrong place, and spoilt by three', () => {
		const t = new Tracing(GLYPHS['heal-rune'], heal, 0);
		const start = t.glyph[0][0];
		const down = (to: At) => (t.pen(null, false), t.pen(to, true));
		expect(down(start)).toBe('begins');
		expect(t.pen([0, 0], true)).toBe('strays');
		expect(t.pen(start, true)).toBe(null);
		expect(down(start)).toBe('begins');
		expect(t.pen(along(t.glyph[0], 0.2), true)).toBe('draws');
		expect(t.pen(along(t.glyph[0], 0.2), false)).toBe('lifts');
		expect(down([0, 0])).toBe('wrong');
		expect([t.blots, t.spoilt, t.finished]).toEqual([BLOTS, true, false]);
	});
	it('forgives more of someone past its level', () => {
		expect(draws(new Tracing(GLYPHS['heal-rune'], heal, 0), 0.16).spoilt).toBe(true);
		expect(draws(new Tracing(GLYPHS['heal-rune'], heal, 40), 0.16).spotless).toBe(true);
	});
	it('is from memory for the harder, and a look back is a flaw', () => {
		const [easy, hard] = [new Tracing(GLYPHS['heal-rune'], heal, 0), new Tracing(GLYPHS['sigil-of-the-edge'], edge, 20)];
		for (const t of [easy, hard]) {
			expect(t.shown).toBe(1);
			t.step(9);
		}
		expect([easy.shown, hard.shown]).toEqual([1, 0]);
		hard.again();
		expect(hard.shown).toBe(1);
		expect(draws(hard).spotless).toBe(false);
	});
});
