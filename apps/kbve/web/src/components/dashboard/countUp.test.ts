// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { countTo, setFigure } from './countUp';

const laidOut = (el: Element) =>
	vi.spyOn(el, 'getClientRects').mockReturnValue([{}] as unknown as DOMRectList);

describe('countTo', () => {
	afterEach(() => vi.restoreAllMocks());

	it('writes the value at once where nobody can watch it climb', () => {
		const el = document.createElement('span');
		el.textContent = '0';
		countTo(el, 12_345);
		expect(el.textContent).toBe('12,345');
	});

	it('climbs from what is shown and never past or below its ends', () => {
		const el = document.createElement('span');
		el.textContent = '0';
		laidOut(el);
		let clock = 1_000;
		vi.spyOn(performance, 'now').mockImplementation(() => clock);
		const frames: FrameRequestCallback[] = [];
		vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => frames.push(cb));
		vi.stubGlobal('cancelAnimationFrame', () => {});
		countTo(el, 7);
		const seen: number[] = [];
		for (const ms of [0, 150, 300, 450, 600, 700]) {
			clock = 1_000 + ms;
			// A frame stamped on another clock must not throw the count off.
			frames.shift()?.(5);
			seen.push(Number(el.textContent));
		}
		expect(seen.at(-1)).toBe(7);
		expect(Math.min(...seen)).toBeGreaterThanOrEqual(0);
		expect(Math.max(...seen)).toBeLessThanOrEqual(7);
		expect(seen).toEqual([...seen].sort((a, b) => a - b));
		vi.unstubAllGlobals();
	});

	it('lets a dash stand for a failure and stops a count in flight', () => {
		const el = document.createElement('span');
		el.textContent = '3';
		setFigure(el, '—');
		expect(el.textContent).toBe('—');
		countTo(el, 4);
		expect(el.textContent).toBe('4');
	});
});
