import { MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Flown, KITES, STRING, STRINGS, isKite, kite } from './kite';
import { Pack } from './pack';
import { buy, price, shopOf, stock } from './shop';

describe('a kite', () => {
	it('is sold at the inn, of each kind, for less than a new player has', () => {
		const table = stock(shopOf('innkeeper'));
		const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
		pack.add('coin', 100);
		for (const ref of KITES) {
			buy(pack, table.grid.placed.find((l) => l.item.item_ref === ref)!);
			expect(pack.count(ref)).toBe(1);
		}
		expect(pack.count('coin')).toBe(100 - KITES.reduce((n, ref) => n + price(ref), 0));
		expect(isKite('kite-shield')).toBe(false);
	});

	it('is a bellied sail with a hem, seen from both sides, for few triangles', () => {
		for (const ref of KITES) {
			const g = kite(ref);
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			expect(max.x - min.x).toBeGreaterThan(1.2);
			expect(max.x + min.x).toBeCloseTo(0, 1);
			expect(max.y - min.y).toBeGreaterThan(1.4);
			expect(g.getAttribute('position').count / 3).toBeLessThan(2000);
			const normal = g.getAttribute('normal');
			const sail = Array.from({ length: normal.count }, (_, i) => normal.getZ(i));
			expect(sail.every(Number.isFinite)).toBe(true);
			expect(sail.filter((z) => z > 0.7).length).toBeGreaterThan(500);
			expect(sail.filter((z) => z < -0.7).length).toBeGreaterThan(500);
		}
	});

	const fly = (strength: number, seconds: number, runs = 0) => {
		const flown = new Flown('red-kite', new MeshBasicMaterial());
		const hand = new Vector3(0, 1.4, 0);
		for (let i = 0; i < seconds * 30; i++) {
			hand.x -= runs / 30;
			flown.update(1 / 30, i / 30, hand, { x: strength, y: 0 }, 0, new Vector3(0, 1.6, 0));
		}
		return { flown, hand };
	};

	it('goes up downwind to the end of its string, higher in more wind or for one who runs against it', () => {
		const [calm, windy, ran] = [fly(0.8, 20), fly(5, 20), fly(0.8, 20, 3)];
		for (const { flown, hand } of [calm, windy, ran]) {
			expect(flown.at.distanceTo(hand)).toBeLessThanOrEqual(STRING + 1e-6);
			expect(flown.at.distanceTo(hand)).toBeGreaterThan(STRING * 0.8);
			expect(flown.at.x - hand.x).toBeGreaterThan(5);
		}
		expect(calm.flown.at.y).toBeGreaterThan(4);
		expect(windy.flown.at.y).toBeGreaterThan(calm.flown.at.y + 5);
		expect(ran.flown.at.y).toBeGreaterThan(calm.flown.at.y + 5);
	});

	it('comes nearer when string is taken in, and climbs for one who tugs', () => {
		const { flown, hand } = fly(0.8, 20);
		const on = (seconds: number) => {
			for (let i = 0; i < seconds * 30; i++) flown.update(1 / 30, 20 + i / 30, hand, { x: 0.8, y: 0 }, 0, hand);
			return flown.at.y;
		};
		const before = on(0.1);
		flown.tugs = true;
		expect(on(2)).toBeGreaterThan(before + 3);
		flown.tugs = false;
		flown.string = STRINGS[0];
		on(6);
		expect(flown.at.distanceTo(hand)).toBeLessThanOrEqual(STRINGS[0] + 0.1);
	});

	it('comes in along its string, and never into the ground', () => {
		const { flown, hand } = fly(3, 10);
		let t = 0;
		while (flown.update(1 / 30, 10 + t, hand, { x: 0, y: 0 }, 0, hand, true) && t < 10) {
			expect(flown.at.y).toBeGreaterThan(1);
			t += 1 / 30;
		}
		expect(t).toBeLessThan(4);
	});
});
