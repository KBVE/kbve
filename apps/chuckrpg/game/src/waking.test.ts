import { describe, expect, it } from 'vitest';
import { actions } from './skill';
import { SOCKET, Waking } from './waking';

const DT = 1 / 60;
const sets = actions('enchanting').filter((a) => a.ref.startsWith('set-'));

describe('waking a crystal', () => {
	/** Strikes each ring as it is so far from the socket. */
	const wakes = (a: (typeof sets)[number], by: number) => {
		const w = new Waking(a, a.required_level);
		let t = 0;
		for (; t < 60 && !w.finished && !w.spoiled; t += DT) {
			w.step(DT);
			if (w.ring <= SOCKET + by) w.strike();
		}
		return { w, t };
	};
	it('is done by striking each ring as it meets the socket, on every staff', () => {
		expect(sets).toHaveLength(4);
		for (const a of sets) {
			const { w, t } = wakes(a, 0.02);
			expect([w.spotless, w.caught, t > 3 && t < 15], a.ref).toEqual([true, w.wants, true]);
		}
	});
	it('fails for whoever strikes too soon, too late or never', () => {
		for (const by of [0.3, -0.2, -1]) expect(wakes(sets[0], by).w.spoiled).toBe(true);
	});
	it('asks more of whoever makes a better staff', () => {
		const wants = [...sets].sort((a, b) => a.required_level - b.required_level).map((a) => new Waking(a, a.required_level).wants);
		expect(wants).toEqual([...wants].sort((a, b) => a - b));
		expect(wants[3]).toBeGreaterThan(wants[0]);
	});
});
