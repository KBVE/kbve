import { describe, expect, it } from 'vitest';
import { approach, FADE_SECONDS, HoverFade } from './hoverFade';

const neighbours = new Map([[0, new Set([1])]]);
const fade = () => new HoverFade(3, neighbours, 1.25, 0.18);
const settle = (f: HoverFade) => f.step(0, true);

describe('approach', () => {
	it('never overshoots in either direction', () => {
		expect(approach(0, 1, 5)).toBe(1);
		expect(approach(1, 0, 5)).toBe(0);
		expect(approach(0, 1, 0.25)).toBe(0.25);
	});
});

describe('HoverFade', () => {
	it('lights the node and its neighbours and dims the rest', () => {
		const f = fade();
		f.hover(0);
		settle(f);
		expect([...f.factors]).toEqual(
			[1.25, 1.25, 0.18].map((v) => Math.fround(v)),
		);
		expect(f.focus).toBe(1);
	});

	it('takes about FADE_SECONDS, not one frame', () => {
		const f = fade();
		f.hover(0);
		f.step(FADE_SECONDS / 2);
		expect(f.focus).toBeCloseTo(0.5);
		expect(f.factors[2]).toBeGreaterThan(0.18);
		expect(f.factors[2]).toBeLessThan(1);
		f.step(FADE_SECONDS / 2);
		expect(f.focus).toBeCloseTo(1);
	});

	it('does not finish a fade in one stalled frame', () => {
		const f = fade();
		f.hover(0);
		f.step(10);
		expect(f.focus).toBeLessThan(1);
	});

	it('barely moves across a one-frame gap between circles', () => {
		const f = fade();
		f.hover(0);
		settle(f);
		f.hover(null);
		f.step(1 / 60);
		f.hover(0);
		expect(f.focus).toBeGreaterThan(0.85);
		expect(f.factors[2]).toBeLessThan(0.35);
	});

	it('survives out and move landing on the same node', () => {
		const f = fade();
		f.hover(0);
		f.hover(null);
		expect(f.hover(0)).toBe(false);
		settle(f);
		expect(f.focus).toBe(1);
	});

	it('asks for edges only when the highlighted node changes', () => {
		const f = fade();
		expect(f.hover(0)).toBe(true);
		expect(f.hover(0)).toBe(false);
		f.hover(null);
		expect(f.hover(0)).toBe(false);
		expect(f.hover(2)).toBe(true);
	});

	it('restarts edge opacity for a new node so old edges do not pop', () => {
		const f = fade();
		f.hover(0);
		settle(f);
		f.hover(2);
		expect(f.edges).toBe(0);
	});

	it('reports nothing to paint once settled', () => {
		const f = fade();
		f.hover(0);
		expect(settle(f)).toBe(true);
		expect(settle(f)).toBe(false);
	});
});
