import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { CELL } from './dungeon';
import { before, blocks, CHAINS, type Fixture, route, WINCH } from './fixture';
import { fit, type Save } from './save';
import { Warren } from './warren';
import { Ways } from './ways';

/** A warren with a bolted gate across a hall that runs along z, and the gate. */
function gated(seed = 7): { warren: Warren; of: Fixture } {
	const warren = new Warren(seed);
	for (let z = 1; z < 15; z++)
		for (let x = 1; x < 15; x++) {
			const open = [-1, 0, 1].every((d) => warren.open(x, z + d)) && ![-1, 1].some((d) => warren.open(x + d, z));
			if (!open || warren.taken(x, z) || warren.taken(x, z - 1) || warren.taken(x, z + 1) || warren.stair(x, z)) continue;
			const of: Fixture = { id: '0,0,f:shortcut', kind: 'gate', x: (x + 0.5) * CELL, z: (z + 0.5) * CELL, faces: 2, w: CELL, h: 2.5, bolted: true };
			warren.block(0, 0).fixtures = [of];
			return { warren, of };
		}
	throw new Error('no hall');
}
const by = (of: Fixture, d: number, y = 1.3) => new Vector3(of.x, y, of.z + d);

describe('a gate', () => {
	it('keeps walkers out from both sides while it is shut, and lets them by once it is up', () => {
		const { warren, of } = gated();
		for (const d of [-0.2, 0.2]) {
			const at = by(of, d);
			warren.footing.collide(at, 0.3);
			expect(Math.sign(at.z - of.z)).toBe(Math.sign(d));
			expect(Math.abs(at.z - of.z)).toBeGreaterThan(0.3);
		}
		warren.worked.add(of.id);
		const at = by(of, 0.1);
		warren.footing.collide(at, 0.3);
		expect(at.z).toBeCloseTo(of.z + 0.1);
	});

	it('stops blows and arrows but not sight, and is nothing to hang a torch on', () => {
		const { warren, of } = gated();
		const [a, b] = [by(of, -1), by(of, 1)];
		expect(warren.footing.struck(a, b)?.iron).toBe(true);
		expect(warren.footing.struck(a, b, true)).toBeNull();
		expect(warren.bare(a, b)).toBeNull();
		warren.worked.add(of.id);
		expect(warren.footing.struck(a, b)).toBeNull();
	});

	it('has stone over it up to the ceiling, shut or open, that nobody sees through', () => {
		const { warren, of } = gated();
		const over = () => warren.footing.struck(by(of, -1, 3), by(of, 1, 3), true);
		expect(over()?.iron).toBe(false);
		warren.worked.add(of.id);
		expect(over()?.iron).toBe(false);
	});

	it('lets nobody under until it is over their heads', () => {
		const { of } = gated();
		expect([0, 0.3, 0.7, 0.85, 1].map((up) => blocks(of, up))).toEqual([true, true, true, false, false]);
	});

	it('is a wall to those who look for a way, even to allies, until it is open', () => {
		const { warren, of } = gated();
		const find = () => {
			const ways = new Ways(warren);
			ways.update(0, of);
			return ways.clear(by(of, -1), by(of, 1), 0, true);
		};
		expect(find()).toBe(false);
		warren.worked.add(of.id);
		expect(find()).toBe(true);
	});

	it('knows the side its bolt is on', () => {
		const { of } = gated();
		expect(before(of, by(of, 1))).toBe(1);
		expect(before({ ...of, faces: 0 }, by(of, 1))).toBe(-1);
	});

	it('is as it was left in a save, also one from before there were any, and shut again where the dungeon is laid out anew', () => {
		const { warren, of } = gated();
		expect(warren.moved(of)).toBe(0);
		warren.worked.add(of.id);
		warren.moving.set(of.id, 0.4);
		const kept = JSON.parse(JSON.stringify(warren.keep()));
		const then = new Warren(7);
		then.restore(kept, warren.start);
		expect([then.worked.has(of.id), then.moved(of)]).toEqual([true, 0.4]);
		const old = new Warren(7);
		old.restore({ ...kept, worked: undefined, moving: undefined }, warren.start);
		expect(old.moved(of)).toBe(0);
		const save = { seed: 7, laid: 'other', at: warren.start, warren: kept, allies: [] } as unknown as Save;
		const { worked = [], moving = [] } = fit(save, new Warren(7)).save.warren;
		expect([worked, moving]).toEqual([[], []]);
	});
});

describe('a winch', () => {
	it('stands in the way of feet, arrows and those who look for a way, and a lever does not', () => {
		const { warren, of } = gated();
		const wall = { x: of.x - CELL / 2, z: of.z + CELL };
		const put = (kind: 'winch' | 'lever') => (warren.block(0, 0).fixtures = [{ id: '0,0,f:winch', kind, ...wall, faces: 1, works: [of.id] }]);
		put('lever');
		const by = { x: wall.x + WINCH.d / 2, z: wall.z };
		expect(warren.footing.struck(new Vector3(by.x, 0.8, by.z - 1), new Vector3(by.x, 0.8, by.z + 1))).toBeNull();
		put('winch');
		expect(warren.footing.struck(new Vector3(by.x, 0.8, by.z - 1), new Vector3(by.x, 0.8, by.z + 1))).not.toBeNull();
		const at = { x: wall.x + WINCH.d + 0.1, z: wall.z };
		warren.footing.collide(at, 0.3);
		expect(at.x).toBeCloseTo(wall.x + WINCH.d + 0.3);
	});
});

describe('a chain', () => {
	const to: Fixture = { id: 'g', kind: 'gate', x: 10, z: 20, faces: 2 };
	const lever = (faces: 0 | 1 | 2 | 3): Fixture => ({ id: 'l', kind: 'lever', x: 8.8, z: 12, faces, works: ['g'] });

	it('goes along the wall of a hall into the stone over the gate across it', () => {
		expect(route(lever(1), to)).toEqual([{ x: 8.8 + CHAINS[0], z: 12 }, { x: 8.8 + CHAINS[0], z: 20 }]);
	});

	it('turns once on its way to a gate that does not stand across its wall, or wherever it is told to', () => {
		expect(route(lever(2), to)).toEqual([{ x: 8.8, z: 12 + CHAINS[0] }, { x: 10, z: 12 + CHAINS[0] }, { x: 10, z: 20 }]);
		expect(route({ ...lever(1), chain: [{ x: 1, z: 2 }] }, to)).toHaveLength(3);
	});
});
