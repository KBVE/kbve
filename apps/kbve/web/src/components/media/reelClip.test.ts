import { afterEach, describe, expect, it, vi } from 'vitest';
import {
	NO_MARKS,
	clipFacts,
	clipGate,
	clipPath,
	clipRefusal,
	clock,
	mark,
} from './reelClip';

describe('reel clip marks', () => {
	it('keeps the span forward', () => {
		const a = mark(NO_MARKS, 'from', 12.34);
		expect(a).toEqual({ from: 12.3, to: null });
		const b = mark(a, 'to', 42);
		expect(b).toEqual({ from: 12.3, to: 42 });
		expect(mark(b, 'from', 50)).toEqual({ from: 50, to: null });
		expect(mark(b, 'to', 5)).toEqual({ from: null, to: 5 });
	});

	it('says what is marked and whether it can be cut', () => {
		expect(clipFacts(NO_MARKS).ready).toBe(false);
		expect(clipFacts({ from: 75, to: null }).note).toBe('In 1:15, out not set');
		expect(clipFacts({ from: 75, to: 125 })).toEqual({
			ready: true,
			note: 'In 1:15, out 2:05, 50 s',
		});
		expect(clipFacts({ from: 0, to: 181 }).note).toMatch(/over 3 minutes$/);
		expect(clipFacts({ from: 10, to: 10.2 }).ready).toBe(false);
		expect(clock(3725)).toBe('1:02:05');
	});

	it('asks for the span in the audio being heard', () => {
		expect(clipPath('ep 1', { from: 1.5, to: 9 }, 2)).toBe(
			'/play/ep%201/clip.mp4?from=1.5&to=9&audio=2',
		);
		expect(clipPath('e', { from: 1, to: 9 }, null)).toBe(
			'/play/e/clip.mp4?from=1&to=9',
		);
		expect(clipRefusal(503)).toMatch(/busy/);
		expect(clipRefusal(418)).toBe('Could not cut the clip (HTTP 418).');
	});
});

describe('reel clip saves', () => {
	afterEach(() => void vi.useRealTimers());

	it('go one at a time, with a rest after each that worked', async () => {
		vi.useFakeTimers();
		const changed = vi.fn();
		const gate = clipGate(changed);
		let finish = (_: boolean) => {};
		const save = vi.fn(() => new Promise<boolean>((r) => (finish = r)));
		const first = gate.pass(save);
		await gate.pass(save);
		expect(save).toHaveBeenCalledTimes(1);
		finish(true);
		await first;
		await gate.pass(save);
		expect(save).toHaveBeenCalledTimes(1);
		vi.runAllTimers();
		expect(gate.shut()).toBe(false);
		expect(changed).toHaveBeenCalledTimes(2);

		const refused = gate.pass(save);
		finish(false);
		await refused;
		expect(gate.shut()).toBe(false);
	});
});
