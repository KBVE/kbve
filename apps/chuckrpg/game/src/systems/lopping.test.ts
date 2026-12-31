import { InstancedMesh, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import { boughs } from '../bough';
import type { Sun } from '../day';
import { felled, named } from '../felling';
import { Forest, stood } from '../forest';
import type { Game } from '../game';
import type { Shards } from '../shards';
import { DETAILS, KINDS, SHADE, shape } from '../tree';
import { ground, woods, type Tree } from '../valley';
import { lopping } from './lopping';

const t: Tree = woods().find((w) => KINDS[w.kind].build === 'spreading' && !KINDS[w.kind].dead)!;
const k = KINDS[t.kind];
const forest = new Forest({ uniforms: {} } as Sun);
forest.plant([t]);
[...DETAILS, SHADE].forEach((d, i) => forest.grown(t.kind, i, shape(k, d)));

function set(gone = new Map<string, number>()) {
	const [scene, camera] = [new Scene(), new PerspectiveCamera()];
	const spilt: { ref: string; count: number; from?: { id: string } }[] = [];
	const feet = new Vector3(t.x + 1, t.y, t.z);
	const game = { stage: { camera }, feet, skills: { level: () => 5, gain: () => null }, pack: { news: [] }, drops: { spill: (_: unknown, __: number, what: typeof spilt) => spilt.push(...what) } } as unknown as Game;
	const chips = { burst() {}, floor: 0 } as unknown as Shards;
	felled.gone = gone;
	const lop = lopping(game, scene, forest, gone, chips);
	const drawn = () => scene.children.filter((o): o is InstancedMesh => o instanceof InstancedMesh);
	/** Looks at the first bough where it is to be cut, or so far along from there. */
	const look = (along = 0) => {
		const b = boughAt(along);
		camera.position.copy(b).add(new Vector3(0.3, -1.1, 0.4));
		return lop.aim(t, b.clone().sub(camera.position).normalize(), 2.2, 0);
	};
	return { lop, gone, spilt, drawn, look, feet, byName: new Map([[named(t), t]]) };
}
function boughAt(along: number): Vector3 {
	const [b] = boughs(k);
	return b.from.clone().lerp(b.to, b.cut + along).applyMatrix4(stood(t));
}
afterEach(() => {
	felled.gone = new Map();
	felled.moves.clear();
	forest.stand(named(t));
});

describe('cutting a bough off', () => {
	it('takes a few strokes at one place, then it falls, lies, and leaves its branches', () => {
		const { lop, gone, spilt, drawn, look, byName } = set();
		lop.works(t);
		let how = '';
		let strokes = 0;
		while (how !== 'falls' && strokes < 9) {
			const at = look()!;
			expect(at.b.n).toBe(1);
			expect(at.good).toBe(true);
			how = lop.strike(t, at);
			strokes++;
		}
		expect(how).toBe('falls');
		expect(strokes).toBeGreaterThan(1);
		const key = `${named(t)}#1`;
		expect(gone.has(key)).toBe(true);
		expect(felled.moves.has(key)).toBe(true);
		// The one that falls, the tree without it, and that one's shadow.
		expect(drawn()).toHaveLength(3);
		expect(look()?.b.n).not.toBe(1);
		lop.works(null);
		for (let i = 0; i < 60 * 12; i++) lop.update(1 / 60, byName);
		expect(felled.moves.size).toBe(0);
		expect(drawn()).toHaveLength(2);
		expect(drawn().every((m) => m.visible)).toBe(true);
		expect(spilt.some(({ ref }) => ref === 'branches')).toBe(true);
		expect(spilt.every(({ from }) => from?.id === `tree ${named(t)}`)).toBe(true);
	});

	it('comes to lie on the ground', () => {
		const { lop, look, byName } = set();
		while (lop.strike(t, look()!) !== 'falls');
		const [by] = felled.moves.values();
		for (let i = 0; i < 60 * 6.2; i++) lop.update(1 / 60, byName);
		const at = boughAt(0.2).applyMatrix4(by);
		expect(at.y - ground(at)).toBeGreaterThan(-0.4);
		expect(at.y - ground(at)).toBeLessThan(1.6);
	});

	it('goes wide off its place, and is not cut', () => {
		const { lop, look, gone } = set();
		const at = look(-0.4);
		expect(at?.good).toBe(false);
		expect(lop.strike(t, at!)).toBe('wide');
		expect(gone.size).toBe(0);
	});

	it('is remembered, drawn when it comes near, and given back to the woods once grown or far off', () => {
		const key = `${named(t)}#2`;
		const { lop, gone, drawn, byName, feet } = set(new Map([[key, 100]]));
		lop.update(1 / 60, byName);
		expect(drawn()).toHaveLength(2);
		feet.x += 500;
		lop.update(1 / 60, byName);
		expect(drawn()).toHaveLength(0);
		feet.x -= 500;
		lop.update(1 / 60, byName);
		gone.delete(key);
		lop.grown(t);
		expect(drawn()).toHaveLength(0);
	});

	it('goes with its tree when that is felled', () => {
		const { lop, gone, drawn, byName } = set(new Map([[`${named(t)}#1`, 100], ['9.0,9.0#1', 5]]));
		lop.update(1 / 60, byName);
		gone.set(named(t), 1200);
		lop.clear(t);
		expect([...gone.keys()].sort()).toEqual([named(t), '9.0,9.0#1'].sort());
		expect(drawn()).toHaveLength(0);
	});
});
