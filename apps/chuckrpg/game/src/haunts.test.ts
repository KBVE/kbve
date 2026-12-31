import { expect, test } from 'vitest';
import { COMES, Haunts, MOST, quiverful, type Dweller } from './haunts';
import type { Spot } from './dungeon';
import { Warren } from './warren';

const all = (haunts: Haunts, at: Spot) => {
	const here = new Map<string, Dweller>();
	for (let who = haunts.next(at, new Set(here.keys())); who; who = haunts.next(at, new Set(here.keys()))) here.set(who.id, who);
	return [...here.values()];
};
const away = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);

test('those near come nearest first, each once, and no more than there is room for', () => {
	let met = 0;
	for (let seed = 0; seed < 20; seed++) {
		const warren = new Warren(seed);
		const found = all(new Haunts(warren), warren.start);
		const far = found.map((w) => away(w.at, warren.start));
		expect(far).toEqual([...far].sort((a, b) => a - b));
		expect(Math.max(0, ...far)).toBeLessThan(COMES);
		expect(new Set(found.map((w) => w.id)).size).toBe(found.length);
		expect(found.length).toBeLessThanOrEqual(MOST);
		met += found.length;
	}
	expect(met).toBeGreaterThan(20);
});

test('the dead stay dead, and the hurt come back as and where they were left', () => {
	const seed = Array.from({ length: 50 }, (_, i) => i).find((s) => all(new Haunts(new Warren(s)), new Warren(s).start).length >= 2)!;
	const warren = new Warren(seed);
	const haunts = new Haunts(warren);
	const [a, b] = all(haunts, warren.start);
	haunts.leave(a, true);
	const left = { ...b, at: { x: b.at.x + 0.4, z: b.at.z }, gone: 4, health: { chest: 1 } };
	haunts.leave(left, false);
	// Far enough that the blocks themselves are forgotten.
	warren.forget({ x: 1e4, z: 1e4 });
	const back = all(haunts, warren.start);
	expect(back.some((w) => w.id === a.id)).toBe(false);
	expect(back.find((w) => w.id === b.id)).toEqual(left);
});

test('a block is kept by one kind, and the dungeon by both', () => {
	const tally = { bandit: 0, skeleton: 0 };
	for (let seed = 0; seed < 40; seed++) {
		const kept = new Map<string, string>();
		const warren = new Warren(seed);
		for (const { id, kind } of all(new Haunts(warren), warren.start)) {
			const block = id.split(',').slice(0, 2).join();
			expect(kept.get(block) ?? kind).toBe(kind);
			kept.set(block, kind);
			tally[kind]++;
		}
	}
	expect(Math.min(tally.bandit, tally.skeleton)).toBeGreaterThan(12);
});

test('an archer leaves a few arrows, as many each time', () => {
	const all = Array.from({ length: 200 }, (_, i) => `${i},${-i},${i % 3}`);
	const counts = all.map(quiverful);
	expect(Math.min(...counts)).toBe(3);
	expect(Math.max(...counts)).toBe(7);
	expect(all.map(quiverful)).toEqual(counts);
});
