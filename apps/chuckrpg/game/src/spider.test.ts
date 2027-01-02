import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { rig } from './rig.fixture';
import { npcdb } from './rows';
import { BITE, BITES, DROPS, LOSES, NOTICES, Spider, type Land } from './spider';

const model = await rig('spider');
/** A room 80 m a side with a ceiling at 3.4 m. */
const HALF = 40;
const goes: Land['reach'] = ({ x, z }, way, far) => {
	const keep = (v: number) => Math.min(HALF, Math.max(-HALF, v));
	return { x: keep(x + Math.sin(way) * far), y: 0, z: keep(z + Math.cos(way) * far) };
};
const land: Land = {
	ground: () => 0,
	reach: goes,
	step: goes,
	toward: (_, to) => to,
	clear: () => true,
	sees: () => true,
};
const spider = (roof: number | null = null, over: Partial<Land> = {}) => new Spider(model.body(), model.clips, { ...land, ...over }, roof, () => 0.5);
function run(s: Spider, seconds: number, prey: () => Vector3 | null, until = () => false): number {
	let bites = 0;
	for (let i = 0; i < seconds * 60 && !until(); i++) if (s.update(1 / 60, prey())) bites++;
	return bites;
}

describe('a cave spider', () => {
	it('minds its own business until someone is near, then rears, comes and bites', () => {
		const s = spider();
		run(s, 20, () => new Vector3(0, 0, NOTICES + 9));
		expect(s.hunting).toBe(false);
		const at = s.at.clone().add(new Vector3(0, 0, -NOTICES + 1));
		const did = new Set<string>();
		const bites = run(s, 8, () => at, () => (did.add(s.does), false));
		expect([...did].filter((d) => /rear|hunt|bite/.test(d))).toEqual(['rear', 'hunt', 'bite']);
		expect(bites).toBeGreaterThan(2);
		expect(bites * BITE).toBeLessThan(16);
	});

	it('hangs over whoever comes, and drops when they are under it', () => {
		const s = spider(3.4);
		run(s, 5, () => new Vector3(DROPS + 0.5, 0, 0));
		expect([s.does, s.at.y]).toEqual(['lurk', 3.4]);
		expect(s.middle.y).toBeLessThan(3.4);
		run(s, 2, () => new Vector3(1, 0, 0), () => s.at.y === 0);
		expect([s.at.y, s.does]).toEqual([0, 'hunt']);
	});

	it('comes all the way down when it is struck as it falls, whenever that is', () => {
		for (let when = 0; when < 1; when += 0.1) {
			const s = spider(3.4);
			const prey = new Vector3(1, 0, 0);
			run(s, 5, () => prey, () => s.does === 'drop');
			run(s, when, () => prey);
			s.cut(s.limbs[0], 0.1);
			s.hit(new Vector3(1, 0, 0));
			let was = s.at.y;
			run(s, 1.5, () => prey, () => (expect(was - s.at.y, `${when}`).toBeLessThan(0.3), (was = s.at.y), false));
			expect([s.at.y, s.does !== 'drop'], `struck after ${when.toFixed(1)} s`).toEqual([0, true]);
		}
	});

	it('bites as soon when it is struck before it saw anyone as when it saw them', () => {
		const s = new Spider(model.body(), model.clips, land, null, () => 0.9);
		s.hit(new Vector3(1, 0, 0));
		expect(run(s, 3, () => s.at.clone().add(new Vector3(0.5, 0, 0)))).toBeGreaterThan(0);
	});

	it('misses whoever steps back in time', () => {
		const s = spider();
		const at = new Vector3(0, 0, 0.7);
		const bites = run(s, 12, () => at.set(0, 0, 0).copy(s.at).add(new Vector3(0, 0, s.does === 'bite' && s.t > BITES.at / 2 ? BITES.far + 0.5 : 0.7)));
		expect(bites).toBe(0);
	});

	it('sees between bars and bites through none', () => {
		const s = spider(null, { clear: () => false });
		expect(run(s, 8, () => s.at.clone().add(new Vector3(0, 0, 0.7)))).toBe(0);
		expect(s.hunting).toBe(true);
	});

	it('lets go of whoever is far off or out of its sight', () => {
		const at = new Vector3(0, 0, 3);
		const s = spider();
		run(s, 5, () => at, () => s.does === 'hunt');
		run(s, 0.1, () => new Vector3(0, 0, LOSES + 20));
		expect(s.hunting).toBe(false);
		let sees = true;
		const blind = spider(null, { sees: () => sees, toward: () => null });
		run(blind, 5, () => at, () => blind.does === 'hunt');
		sees = false;
		run(blind, 6, () => at);
		expect(blind.hunting).toBe(false);
	});

	it('is dead after as much as its row has, once, and falls if it hung', () => {
		const s = spider(3.4);
		const chest = s.limbs.find((l) => l.name === 'chest')!;
		const blows = npcdb['cave-spider'].stats.hp / 4;
		for (let i = 0; i < Math.ceil(blows); i++) {
			expect(s.fallen).toBe(null);
			s.cut(chest, 1);
			s.hit(new Vector3(1, 0, 0));
		}
		expect([s.fallen, s.left]).toEqual([true, 0]);
		expect(run(s, 5, () => new Vector3(0.5, 0, 0))).toBe(0);
		expect(s.at.y).toBe(0);
		expect(s.does).toBe('die');
	});

	it('has limbs where its body is', () => {
		const s = spider();
		s.figure.updateMatrixWorld(true);
		for (const l of s.limbs) {
			l.follow();
			for (const p of [l.a, l.b]) expect(p.distanceTo(s.middle), l.name).toBeLessThan(s.size);
			expect(l.a.distanceTo(l.b), l.name).toBeGreaterThan(0.1);
		}
	});
});
