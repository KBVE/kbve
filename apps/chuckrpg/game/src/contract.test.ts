import { describe, expect, it } from 'vitest';
import { Hunts } from './bounty';
import { Falls, asksOf, counts, filled, many, posted, signed, whom, type Contract, type Job } from './contract';
import { npcdb, questdb } from './rows';
import type { Target } from './target';

const all = Object.keys(questdb) as Job[];
const [job] = all;

describe('a hunting contract', () => {
	it('is for a kind the game has, pays coin and teaches the mercenary', () => {
		for (const ref of all) {
			expect(npcdb[whom(ref)].name).toBeTruthy();
			expect(questdb[ref].rewards.currency).toBeGreaterThan(0);
			expect(questdb[ref].rewards.xp_skill_ref).toBe('shadowcraft');
		}
	});
	it('hangs on the board as one for anyone and one of the harder ones, and every one of them comes up', () => {
		for (const day of [0, 1, 2, 3]) expect(posted(day).map((j) => asksOf(j) >= 20)).toEqual([false, true]);
		expect(new Set([0, 1].flatMap(posted))).toEqual(new Set(all));
	});
	it('counts its own kind and no other, up to what it asks', () => {
		const c: Contract = { ref: job, day: 0, had: 0 };
		expect(counts(c, 'bandit')).toBe(false);
		for (let n = 0; n < many(job); n++) expect(counts(c, whom(job))).toBe(true);
		expect([filled(c), counts(c, whom(job)), c.had]).toEqual([true, false, many(job)]);
	});
	it('is kept in the save as far as it got, and is paid for once a day', () => {
		const hunts = new Hunts();
		hunts.job = { ref: job, day: 3, had: 2 };
		const again = new Hunts(JSON.parse(JSON.stringify(hunts.kept())));
		expect(again.job).toEqual({ ref: job, day: 3, had: 2 });
		again.settle();
		expect([again.job, again.done.has(signed(job, 3)), again.done.has(signed(job, 4))]).toEqual([null, true, false]);
		expect(new Hunts({ taken: [], done: [], job: { ref: 'gone' as Job, day: 1, had: 1 } }).job).toBe(null);
	});
});

describe('those who fall', () => {
	const someone = (x: number, fallen: unknown = null) => ({ kind: 'timber-wolf', at: { x, y: 0, z: 0 }, fallen }) as unknown as Target & { fallen: unknown };
	const here = { x: 0, y: 0, z: 0 };
	it('count once, if they stood when they were first seen and fell near', () => {
		const falls = new Falls();
		const [near, far, dead] = [someone(3), someone(90), someone(1, true)];
		const wolves = [near, far, dead];
		expect(falls.update(wolves, here)).toEqual([]);
		near.fallen = far.fallen = true;
		expect(falls.update(wolves, here)).toEqual(['timber-wolf']);
		expect(falls.update(wolves, here)).toEqual([]);
	});
});
