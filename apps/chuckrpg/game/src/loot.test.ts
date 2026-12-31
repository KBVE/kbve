import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { Drops, MOST, haul } from './loot';
import type { Ref, Some } from './pack';
import { type Prop, PROPS } from './props';
import { Warren } from './warren';

const props = (seeds: number) => Array.from({ length: seeds }, (_, s) => new Warren(s)).flatMap((w) => w.block(0, 0).props.map((p) => [w, p] as const));
const count = (what: Some[], ref: Ref) => what.reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0);
const away = { x: 1e6, y: 0, z: 1e6 };

describe('loot', () => {
	it('is always the same from the same prop, most from chests and none from doors', () => {
		const coins = (kind: Prop['kind']) => {
			const of = props(60).filter(([, p]) => p.kind === kind);
			return of.reduce((n, [, p]) => n + count(haul(p), 'coin'), 0) / of.length;
		};
		for (const [, p] of props(10)) expect(haul(p)).toEqual(haul({ ...p }));
		expect(coins('chest')).toBeGreaterThan(5);
		expect(coins('crate')).toBeGreaterThan(0.2);
		expect(coins('crate')).toBeLessThan(2);
		expect(coins('door')).toBe(0);
		expect(props(60).some(([, p]) => p.kind === 'chest' && count(haul(p), 'potion'))).toBe(true);
	});

	it('falls inside the level, lies still, and is all picked up by walking there', () => {
		let chests = 0;
		for (const [w, p] of props(40)) {
			if (p.kind !== 'chest') continue;
			chests++;
			while (!w.smash(p));
			const drops = new Drops(w.footing);
			const what = haul(p);
			drops.spill(p, PROPS.chest.h, what);
			for (let i = 0; i < 180; i++) expect(drops.update(1 / 60, away)).toEqual([]);
			expect(drops.items.every((i) => i.lying && i.at.y > 0 && i.at.y < 1.2 && w.open(Math.floor(i.at.x / CELL), Math.floor(i.at.z / CELL)))).toBe(true);
			const got: Ref[] = [];
			for (const { at } of [...drops.items]) for (let i = 0; i < 30; i++) got.push(...drops.update(1 / 60, { x: at.x, y: 0, z: at.z }));
			for (const { ref } of what) expect(got.filter((k) => k === ref).length).toBe(count(what, ref));
			expect(got.length).toBe(what.reduce((n, s) => n + s.count, 0));
			expect(drops.items).toEqual([]);
		}
		expect(chests).toBeGreaterThan(20);
	});

	it('is better from a hidden chest than from any other', () => {
		const of = (rich: boolean) => props(60).filter(([, p]) => p.kind === 'chest' && !!p.rich === rich).map(([, p]) => haul(p));
		expect(Math.min(...of(true).map((h) => count(h, 'coin')))).toBeGreaterThan(Math.max(...of(false).map((h) => count(h, 'coin'))));
		expect(of(true).every((h) => count(h, 'potion') && h.some((s) => /mail|gauntlets|crystal|shield|breastplate|greaves|sabatons|helm|barbute|cape/.test(s.ref)))).toBe(true);
	});

	it('leaves what was thrown down, or there was no room for, until whoever it was has gone and come back', () => {
		const drops = new Drops(new Warren(1).footing);
		const [here, there] = [{ x: 5, y: 0, z: 5 }, { x: 15, y: 0, z: 5 }];
		const stand = (at: typeof here, takes?: () => boolean) => Array.from({ length: 120 }, () => drops.update(1 / 60, at, takes)).flat();
		drops.spill(here, 1, [{ ref: 'potion', count: 1 }], { x: 0, z: 0 });
		expect(stand(here)).toEqual([]);
		stand(there);
		let asked = 0;
		expect(stand({ ...here, ...drops.items[0].at, y: 0 }, () => (asked++, false))).toEqual([]);
		expect(asked).toBe(1);
		stand(there);
		const { x, z } = drops.items[0].at;
		expect(stand({ x, y: 0, z })).toEqual(['potion']);
	});

	it('keeps no more than it has room for', () => {
		const drops = new Drops(new Warren(1).footing);
		for (let i = 0; i < 20; i++) drops.spill({ x: 5, z: 5 }, 1, [{ ref: 'coin', count: 9 }]);
		expect(drops.items.length).toBe(MOST);
	});
});
