import { describe, expect, it } from 'vitest';
import { ABOUT, follow, own, party, type Globe } from './globes';

const v = { health: 30, most: 120, mana: 0.5, energy: 1, blood: 0, rage: 0.6, wards: [{ of: 'barrier', left: 0.7 }] } as const;
const some = { allies: ['ally 0', 'ally 1', 'thrall'].map((id) => ({ id, name: id, left: 0.5, parts: {} })), horse: { name: 'Horse', health: 1, wind: 0.4 } };
const at = (width: number) => [...own({ ...v, wards: [...v.wards] }, width), ...party(some, width)];
const reach = ({ r, rings }: Globe) => Math.max(ABOUT(r), r + 4 + rings.length * 3);

describe('the globes', () => {
	it('are all in the picture and off one another, however wide it is', () => {
		for (const width of [270, 400, 507, 560, 640, 853, 1140]) {
			const all = at(width);
			for (const [i, a] of all.entries()) {
				expect(a.x - reach(a), `${a.id} at ${width}`).toBeGreaterThanOrEqual(0);
				expect(a.x + reach(a), `${a.id} at ${width}`).toBeLessThanOrEqual(width);
				expect(a.y - reach(a), `${a.id} at ${width}`).toBeGreaterThanOrEqual(0);
				for (const b of all.slice(i + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y), `${a.id} and ${b.id} at ${width}`).toBeGreaterThanOrEqual(a.r + b.r + 8);
			}
		}
	});

	it('are off one another with as many as there may be, each smaller', () => {
		for (const width of [507, 853]) {
			const all = party({ allies: Array.from({ length: 10 }, (_, i) => ({ id: `ally ${i}`, name: '', left: 1, parts: {} })), horse: some.horse }, width);
			for (const [i, a] of all.entries()) if (i) expect(a.y - all[i - 1].y).toBeGreaterThanOrEqual(a.r * 2 + 8);
			expect(all[0].r).toBeGreaterThan(5);
		}
	});

	it('have what is left of its time about one that stays for a while', () => {
		const [golem, ally] = party({ allies: [{ id: 'golem', name: 'Golem', left: 0.8, parts: {}, stays: 0.25 }, some.allies[0]], horse: null }, 853);
		expect([golem.share, golem.rings.map((r) => r.share), ally.rings]).toEqual([0.8, [0.25], []]);
	});

	it('have rage about the blood, in another colour once it is whole', () => {
		const ring = (rage: number) => own({ ...v, rage, wards: [] }, 853).find((g) => g.id === 'blood')!.rings;
		expect(ring(0)).toEqual([]);
		expect(ring(0.6)[0].share).toBe(0.6);
		expect(ring(1)[0].colour).not.toBe(ring(0.6)[0].colour);
	});

	it('are as full as what they stand for, with wards about the health and its wind about the horse', () => {
		const [health, mana] = at(853);
		expect([health.share, mana.share]).toEqual([0.25, 0.5]);
		expect(health.rings.map((r) => r.share)).toEqual([0.7]);
		const horse = at(853).at(-1)!;
		expect([horse.id, horse.rings.map((r) => r.share)]).toEqual(['horse', [0.4]]);
	});
});

describe('the level in a globe', () => {
	it('goes to where it should be, stirred up on the way, and then is still', () => {
		let level = follow(undefined, 1, 0);
		expect(level).toEqual({ share: 1, stirred: 0 });
		level = follow(level, 0.4, 1 / 60);
		expect(level.share).toBeLessThan(1);
		expect(level.share).toBeGreaterThan(0.4);
		expect(level.stirred).toBe(1);
		for (let i = 0; i < 600; i++) level = follow(level, 0.4, 1 / 60);
		expect(level.share).toBe(0.4);
		expect(level.stirred).toBeLessThan(0.01);
	});

	it('does not move while the game stands still', () => {
		expect(follow({ share: 1, stirred: 0 }, 0.4, 0).share).toBe(1);
	});
});
