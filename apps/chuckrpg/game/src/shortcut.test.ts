import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { before, out } from './fixture';
import { block, laid } from './layout';
import { APART } from './stairs';
import { Warren } from './warren';
import { Ways } from './ways';

const PLACES = Array.from({ length: 400 }, (_, i) => [i % 40, (Math.floor(i / 40) % 5) - 2, Math.floor(i / 200) - 1] as const);
const all = PLACES.flatMap(([seed, bx, bz]) => {
	const made = block(seed, bx, bz);
	return (made.fixtures ?? []).filter((f) => f.id.endsWith('shortcut')).map((of) => ({ seed, made, of }));
});

describe('a shortcut', () => {
	it('is in a fair share of the upper halls, and nowhere deeper', () => {
		expect(all.length / PLACES.length).toBeGreaterThan(0.15);
		expect(all.length / PLACES.length).toBeLessThan(0.5);
		for (let level = 1; level < 4; level++) for (let seed = 0; seed < 20; seed++) expect((block(seed, level * APART + 1, 0).fixtures ?? []).filter((f) => f.id.endsWith('shortcut'))).toEqual([]);
	});

	it('stands between rock, with nothing in the way on either side', () => {
		for (const { seed, made, of } of all) {
			const warren = new Warren(seed);
			const { x, z } = out(of);
			const open = (px: number, pz: number) => warren.open(Math.floor(px / CELL), Math.floor(pz / CELL));
			for (const d of [-CELL, 0, CELL]) expect(open(of.x + x * d, of.z + z * d)).toBe(true);
			for (const d of [-CELL, CELL]) expect(open(of.x + z * d, of.z + x * d)).toBe(false);
			for (const p of [...made.props, ...made.heaps, ...made.torches]) expect(Math.hypot(p.x - of.x, p.z - of.z), JSON.stringify(p)).toBeGreaterThan(2);
		}
	});

	it('only ever saves a walk: both its sides are walked to while it is shut, and it is far round', () => {
		let long = 0;
		const some = all.slice(0, 25);
		for (const { seed, of } of some) {
			const ways = new Ways(new Warren(seed));
			ways.update(1, of);
			const { x, z } = out(of);
			const at = (d: number) => ({ x: of.x + x * d, z: of.z + z * d });
			expect(before(of, at(1.5))).toBeGreaterThan(0);
			const path = ways.find(at(-1.5), at(1.5), true);
			// The way round may go further off than ways are known.
			if (path) long += path.length;
			expect(path === null || path.length > 40).toBe(true);
		}
		expect(long).toBeGreaterThan(0);
	});

	it('tells in the mark of how a seed is laid out', () => {
		expect(laid(3)).toBe(laid(3));
		expect(laid(3)).not.toBe(laid(4));
	});
});
