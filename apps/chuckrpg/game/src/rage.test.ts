import { describe, expect, it } from 'vitest';
import { Life } from './health';
import { Rage } from './rage';

const runs = (rage: Rage, seconds: number) => {
	for (let i = 0; i < seconds * 60; i++) rage.update(1 / 60);
};

describe('rage', () => {
	it('comes of blows landed and taken, and says once that it is whole', () => {
		const rage = new Rage();
		rage.smarts(25, 100);
		expect(rage.now).toBeGreaterThan(0.3);
		let [told, blows] = [0, 0];
		for (; blows < 30; blows++) told += Number(rage.lands());
		expect([told, rage.now, rage.full]).toEqual([1, 1, true]);
	});

	it('stays through a lull and goes after it', () => {
		const rage = new Rage();
		rage.adds(0.5);
		runs(rage, 5);
		expect(rage.now).toBe(0.5);
		runs(rage, 30);
		expect(rage.now).toBe(0);
	});

	it('burns down over the time it was spent on, and takes nothing in meanwhile', () => {
		const rage = new Rage();
		rage.adds(1);
		rage.spends(9);
		runs(rage, 4.5);
		rage.lands();
		expect(rage.now).toBeCloseTo(0.5, 1);
		expect(rage.full).toBe(false);
		runs(rage, 5);
		expect(rage.now).toBe(0);
		expect(rage.lands()).toBe(false);
		expect(rage.now).toBeGreaterThan(0);
	});

	it('is told of only the harm that was done', () => {
		const life = new Life();
		life.hurt(10);
		life.slips = true;
		life.hurt(10);
		expect(life.taken).toBe(10);
	});
});
