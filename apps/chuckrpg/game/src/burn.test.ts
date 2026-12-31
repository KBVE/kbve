import { Group, Object3D, ShaderMaterial, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { Burning, TICK, type Sear } from './burn';

it('chars a body where the blade met it, wherever that has gone since', () => {
	const bone = new Object3D();
	const limb = { name: 'chest', bone, health: 1, follow: () => ({ a: new Vector3(), b: new Vector3(0, 1, 0), r: 0.1 }) };
	const valley = new Group();
	const of = { figure: valley.add(new Object3D()).children[0], limbs: [limb], fallen: null, middle: new Vector3(), cut: () => 'hurt' } as never;
	const burning = new Burning(new Group(), new ShaderMaterial());
	const all: (Sear | null)[] = [];
	burning.sears = (_, __, ___, sear) => void all.push(sear);
	burning.kindle(of, limb as never, 2, { a: new Vector3(-0.1, 1, 0.1), b: new Vector3(0.1, 1, 0.1), from: new Vector3(0, 0, -1) });
	bone.position.set(3, 0, 0);
	bone.rotation.y = Math.PI / 2;
	bone.updateMatrixWorld();
	burning.update(TICK, () => true);
	expect(valley.children).toHaveLength(2);
	expect(all.length).toBe(2);
	expect(all[0]!.a.x).toBeCloseTo(-0.1);
	expect(all[1]!.a.distanceTo(new Vector3(3.1, 1, 0.1))).toBeLessThan(1e-6);
	expect(all[1]!.from.distanceTo(new Vector3(-1, 0, 0))).toBeLessThan(1e-6);
	burning.quench(of);
	burning.update(1, () => true);
	expect([burning.all.size, valley.children.length]).toEqual([0, 1]);
});
