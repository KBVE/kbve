import { expect, it } from 'vitest';
import { SEEKS, Seek, Turns } from './search';

const lasts = (steps: number) => new Seek((function* () { for (let k = 1; k < steps; k++) yield; })());

it('gives each frame its first step to whoever has waited longest, and the others to those it presses for', () => {
	const turns = new Turns();
	const calm = lasts(20);
	let frames = 0;
	for (let pressing = lasts(9); !calm.done && frames < 100; frames++) {
		if (pressing.done) pressing = lasts(9);
		turns.asks(calm);
		turns.asks(pressing, true);
		turns.frame();
	}
	expect(frames, 'a step a frame at the least, however many press').toBeLessThanOrEqual(20);
	expect(frames).toBeGreaterThan(14);

	const [a, b] = [lasts(6), lasts(6)];
	turns.asks(a, true);
	turns.frame();
	for (let k = 0; k < 2; k++) turns.asks(b, true), turns.asks(a, true), turns.frame();
	expect([a.done, b.done], 'whoever came first is done first').toEqual([true, false]);
});

it('does no more than its steps in a frame, and keeps none for the next', () => {
	const turns = new Turns();
	let n = 0;
	const all = Array.from({ length: 5 }, () => new Seek((function* () { for (;;) n++, yield; })()));
	for (let k = 0; k < 10; k++) turns.frame();
	for (let k = 1; k < 10; k++) {
		all.forEach((seek, i) => turns.asks(seek, i % 2 > 0));
		turns.frame();
		expect(n).toBe(k * SEEKS);
	}
});

it('leaves to what is worth doing before anybody asks only the steps that nobody took', () => {
	const turns = new Turns();
	let n = 0;
	turns.idle = (function* () { for (;;) n++, yield; })();
	turns.frame();
	expect(n).toBe(SEEKS);
	const all = Array.from({ length: SEEKS }, () => lasts(9));
	for (const seek of all) turns.asks(seek);
	turns.frame();
	expect(n).toBe(SEEKS);
	turns.asks(lasts(1));
	turns.frame();
	expect(n).toBe(2 * SEEKS - 1);
});

it('leaves to whoever is out of sight only the steps that nobody nearer took, and before the idle ones', () => {
	const turns = new Turns();
	let idle = 0;
	turns.idle = (function* () { for (;;) idle++, yield; })();
	const far = lasts(SEEKS);
	turns.asks(far, true, true);
	turns.frame(0);
	const near = lasts(SEEKS + 1);
	for (let k = 0; k < 2; k++) turns.asks(far, true, true), turns.asks(near), turns.frame();
	expect([near.done, far.done, idle], 'though they waited longer and it presses for them').toEqual([true, false, 0]);
	turns.asks(far, false, true);
	turns.frame();
	expect([far.done, idle]).toEqual([true, SEEKS - 1]);
});

it('gives whoever comes into sight again the first step, as they waited longest', () => {
	const turns = new Turns();
	const [far, near] = [lasts(1), lasts(99)];
	turns.asks(far, false, true);
	turns.frame(0);
	for (let k = 0; k < 3; k++) turns.asks(near, true), turns.asks(far, false, true), turns.frame();
	expect(far.done).toBe(false);
	turns.asks(near, true), turns.asks(far);
	turns.frame();
	expect(far.done).toBe(true);
});
