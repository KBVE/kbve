import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { belongings } from './belongings';
import { husk } from './crypt';
import { APART } from './stairs';
import { PROPS } from './props';
import { KEEPS, SPEARS, TOUGH, bodyOf, first, lain, lord, rises, rival, roused, theirs } from './rival';
import { block } from './layout';
import { SHARED } from './save';

const crypts = Array.from({ length: 169 }, (_, i) => [(i % 13) - 6, Math.floor(i / 13) - 6] as const);

describe('a necromancer', () => {
	it('lies in a coffin of some blocks of the crypt and of no other floor, never where stairs come down', () => {
		const made = crypts.map(([x, z]) => ({ at: [x, z], ...block(SHARED, APART + x, z) }));
		const tombs = made.filter((b) => b.tomb);
		expect(tombs.length).toBeGreaterThan(12);
		expect(tombs.length).toBeLessThan(70);
		for (const b of tombs) expect(b.props.find((p) => p.id === b.tomb)?.kind).toBe('coffin');
		expect(made.find((b) => !b.at[0] && !b.at[1])!.tomb).toBeUndefined();
		for (const level of [0, 2, 3]) for (const [x, z] of crypts.slice(0, 40)) expect(block(SHARED, level * APART + x, z).tomb).toBeUndefined();
	});

	it('is known by its id, as are those it raises, and none is raised for ever', () => {
		const id = lord(-3, 64);
		expect([rival(id), rises(id), theirs(id)]).toEqual([true, false, false]);
		for (const who of ['1,-2,3', '1,-2,h4', lain('1,-2,17')]) {
			const [once, twice] = [roused(who), roused(roused(who))];
			expect([bodyOf(once), bodyOf(twice), first(twice)]).toEqual([who, once, who]);
			expect([rises(who), rises(once), rises(twice)]).toEqual([true, true, false]);
			expect(theirs(once) && theirs(twice)).toBe(true);
		}
		expect([theirs('1,-2,3'), theirs(lain('1,-2,17')), bodyOf('1,-2,3')]).toEqual([false, true, null]);
	});

	it('always has one of its two pieces on it, and who is raised has what the body had', () => {
		for (let i = 0; i < 20; i++) {
			const pack = belongings('bandit', lord(i, 5));
			expect(KEEPS.filter((ref) => pack.count(ref)).length).toBe(1);
			expect(pack.count('coin')).toBeGreaterThanOrEqual(25);
			const had = (id: string) => belongings('skeleton', id).grid.placed.map(({ item }) => [item.item_ref, item.count]);
			expect(had(roused(`2,${i},1`))).toEqual(had(`2,${i},1`));
		}
	});

	it('is harder to bring down than who lives there, and its spears are no more than a player can take', () => {
		expect(TOUGH).toBeGreaterThan(2);
		expect(SPEARS).toBeGreaterThan(5);
		expect(SPEARS).toBeLessThan(35);
	});

	it('leaves an open coffin that fits in the whole one', () => {
		const g = husk().build();
		g.computeBoundingBox();
		const { min, max } = g.boundingBox!;
		expect(max.z).toBeLessThan(PROPS.coffin.w / 2 - 0.05);
		expect(min.z).toBeGreaterThan(-PROPS.coffin.w / 2);
		expect(min.y).toBeGreaterThan(0);
		expect(max.y).toBeLessThan(PROPS.coffin.h);
	});

	it('mends no more than the zone allows, and is named there as it is here', () => {
		const zone = readFileSync(new URL('../sim/src/foe.rs', import.meta.url), 'utf8');
		const own = readFileSync(new URL('./systems/rival.ts', import.meta.url), 'utf8');
		const is = (name: string, of = zone) => new RegExp(`const ${name}(?:: [^=]+)? = '?"?([^;'"]+)`).exec(of)![1];
		expect(Number(is('MENDS', own))).toBeLessThanOrEqual(Number(is('DRAINS')));
		expect(lord(1, 2).endsWith(is('RIVAL'))).toBe(true);
		expect(roused('1,2,3')).toBe(`1,2,3${is('RISES')}`);
	});
});
