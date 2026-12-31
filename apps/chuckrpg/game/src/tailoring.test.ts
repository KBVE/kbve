import { describe, expect, it } from 'vitest';
import { recipes } from './craft';
import { Stitching } from './hide';
import { mendOf } from './mending';
import { salvages } from './salvage';
import { actions } from './skill';
import type { Ref } from './pack';
import { BOARDS, cut, seam } from './tannery';
import { HAMLET, ground, road, woods } from './valley';
import { POSTS } from './grindery';
import { GEMS } from './jewelry';

const all = recipes('tailoring', 'workbench');

describe('a tailor', () => {
	it('weaves cloth, and sews it into clothes', () => {
		expect(all[0].ref).toBe('weave-cloth');
		for (const a of all.filter((a) => a.ref.startsWith('sew-'))) expect(a.inputs!.map((i) => i.item_ref), a.ref).toContain('cloth');
		expect(new Set(salvages('tailoring').map((a) => a.inputs![0].item_ref))).toEqual(new Set(all.filter((a) => a.ref.startsWith('sew-')).map((a) => a.outputs![0].item_ref)));
	});

	it('begins at the first level, and has every kind of work offered somewhere', () => {
		expect(all[0].required_level).toBe(0);
		expect(actions('tailoring').filter((a) => a.outputs && !all.includes(a) && !salvages('tailoring').includes(a))).toEqual([]);
	});

	it('gets back less cloth than went into it', () => {
		for (const a of salvages('tailoring')) {
			const [{ item_ref }] = a.inputs!;
			const made = all.find((m) => m.outputs![0].item_ref === item_ref)!;
			const [{ quantity, chance = 1 }] = a.outputs!;
			expect(quantity * chance, a.ref).toBeLessThan(made.inputs![0].quantity);
		}
	});

	it('mends cloth with cloth, and leaves leather to the leatherworker', () => {
		expect((['red-jacket', 'blue-dress', 'long-cloak', 'knights-cape', 'bycocket', 'leather-vest', 'ranger-hood', 'pack'] as Ref[]).map(mendOf)).toEqual(['darn', 'darn', 'darn', 'darn', 'darn', 'sew', 'sew', 'sew']);
	});

	it('rolls bandages out of cloth and a potion', () => {
		const a = all.find((a) => a.ref === 'roll-bandage')!;
		expect([a.inputs, a.outputs]).toEqual([[{ item_ref: 'cloth', quantity: 2 }, { item_ref: 'potion', quantity: 1 }], [{ item_ref: 'bandage', quantity: 4 }]]);
	});

	it('has a seam on everything sewn, that can be sewn without a flaw', () => {
		for (const a of [...all, ...salvages('tailoring')]) {
			const ref = a.ref.startsWith('unpick-') ? 'darn-cloth' : a.ref;
			for (const [x, y] of seam(ref, [1, 1])) expect(Math.max(Math.abs(x), Math.abs(y)), a.ref).toBeLessThan(0.5);
			expect(cut(ref).getAttribute('position').count).toBeGreaterThan(3);
			const s = new Stitching(a, a.required_level);
			for (let n = 0; !s.finished && n < 20; n++) expect(s.pierce(s.last + s.gap, 0)).toBe('holds');
			expect(s.spotless, a.ref).toBe(true);
		}
	});

	it('has a table on level ground, clear of all that is near it', () => {
		const t = BOARDS.find((b) => b.skill === 'tailoring')!;
		for (const [x, z] of [[-0.4, -0.4], [0.4, 0.4], [1.2, 0]]) expect(Math.abs(ground({ x: t.x + x, z: t.z + z }) - ground(t))).toBeLessThan(0.12);
		for (const { walls } of HAMLET) for (const w of walls) expect(Math.abs(t.x - w.x) > w.w / 2 + 0.4 || Math.abs(t.z - w.z) > w.d / 2 + 0.4).toBe(true);
		for (const b of [...BOARDS.filter((b) => b !== t), ...POSTS, GEMS]) expect(Math.hypot(b.x - t.x, b.z - t.z)).toBeGreaterThan(1.7);
		expect(Math.abs(t.x - road(t.z))).toBeGreaterThan(1.5);
		expect(woods().every((w) => Math.hypot(w.x - t.x, w.z - t.z) > 1.6)).toBe(true);
	});
});
