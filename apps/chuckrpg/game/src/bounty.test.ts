import { describe, expect, it } from 'vitest';
import { ALIVE, Hunts, SLOTS, astray, brings, cellAt, least, many, pay, posts, trail, vague, yields, type Bounty } from './bounty';
import { SPAN } from './dungeon';
import { keeps } from './haunts';
import { professiondb } from './rows';
import { APART, levelOf } from './stairs';
import { Warren } from './warren';

const last = <T>(g: Generator<void, T>): T => {
	for (;;) {
		const { done, value } = g.next();
		if (done) return value;
	}
};
const warren = new Warren(4177);
const all = [0, 1, 2].flatMap((day) => SLOTS.map((_, slot) => last(posts(warren, day, slot)))).filter((b): b is Bounty => b !== null);

describe('the bounty board', () => {
	it('names bandits who live where it says, on the floors each place on it is for', () => {
		expect(all.length).toBeGreaterThan(9);
		for (const b of all) {
			const [bx, bz, i] = b.id.split(',').map(Number);
			const { foes } = warren.block(bx, bz);
			expect(foes[i]).toEqual(b.at);
			expect(keeps(foes[0])).toBe('bandit');
			expect(SLOTS[b.slot].floors).toContain(levelOf(Math.floor(b.at.x / SPAN)));
			expect(Math.floor(b.at.x / SPAN)).toBeLessThan(4 * APART);
		}
	});
	it('names the same ones for all on a day, and others on the next', () => {
		expect(last(posts(warren, 1, 0))).toEqual(all.find((b) => b.day === 1 && b.slot === 0));
		expect(new Set(all.map((b) => b.id)).size).toBeGreaterThan(all.length / 2);
		const [first] = all;
		expect(last(posts(warren, first.day, first.slot, (id) => id === first.id))?.id).not.toBe(first.id);
	});
	it('has easy ones for anyone and harder ones from level 20', () => {
		for (const b of all) expect(least(b) >= 20).toBe(b.slot > 1);
		expect(least({ ...all[0], asks: 0, want: 'alive' })).toBe(ALIVE.required_level);
	});
	it('lets one be followed, two from 30 and three from 60', () => {
		const { unlocks } = professiondb.shadowcraft;
		expect([0, 29, 30, 59, 60].map((l) => many(l, unlocks))).toEqual([1, 1, 2, 2, 3]);
	});
	it('pays more for the living', () => {
		expect(pay(all[0], 'bound')).toBeGreaterThan(pay(all[0], 'proven'));
		expect([brings('bound').ref, brings('proven').ref]).toEqual(['bring-in-alive', 'bring-in-dead']);
	});
});

describe('a hunt', () => {
	it('has only those give up who are wanted alive, to someone who can take them so', () => {
		const b = { ...all[0], want: 'either' as const };
		expect([yields(b, 0.7, 10), yields(b, 0.7, 9), yields(b, 0.3, 10), yields({ ...b, want: 'dead' }, 0.7, 10)]).toEqual([true, false, false, false]);
	});
	it('has a mark that narrows with the level, and the true way within it', () => {
		expect(vague(14)).toBeCloseTo(vague(0) / 2);
		for (const b of all) for (const level of [0, 20, 60]) expect(Math.abs(astray(b, level))).toBeLessThan(vague(level));
	});
	it('has a trail over the floor from one end to the other', () => {
		const wall = (x: number, z: number) => x === 3 && z !== 5;
		const way = trail((x, z) => !wall(x, z), [0, 0], [6, 0])!;
		expect([way[0], way[way.length - 1]]).toEqual([[0, 0], [6, 0]]);
		expect(way.length).toBe(17);
		for (let k = 1; k < way.length; k++) expect(Math.abs(way[k][0] - way[k - 1][0]) + Math.abs(way[k][1] - way[k - 1][1])).toBe(1);
		expect(trail((x) => x !== 3, [0, 0], [6, 0])).toBe(null);
		expect(cellAt({ x: -0.1, z: 2.5 })).toEqual([-1, 1]);
	});
	it('is kept in the save, and never taken twice', () => {
		const hunts = new Hunts();
		hunts.take(all[0]).state = 'proven';
		const again = new Hunts(JSON.parse(JSON.stringify(hunts.kept())));
		const got = again.of(all[0].seed, all[0].id)!;
		expect(got.state).toBe('proven');
		got.state = 'yields';
		expect(new Hunts(again.kept()).taken[0].state).toBe('bound');
		again.drop(got, true);
		expect([again.taken.length, again.done.size]).toEqual([0, 1]);
	});
});
