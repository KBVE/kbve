import { Bone, Object3D, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { HAULS, Haul, poseOf } from './haul';

/** Hips a metre up with a head over them and a foot under. */
function figure() {
	const root = new Object3D();
	const [hips, head, foot] = ['pelvis', 'head', 'foot_l'].map((name) => Object.assign(new Bone(), { name }));
	hips.position.y = 1;
	head.position.y = 0.6;
	foot.position.y = -1;
	root.add(hips.add(head, foot));
	return { root, hips, head, foot };
}
const at = (o: Object3D) => o.getWorldPosition(new Vector3());

describe('hauling a body up', () => {
	const lying = figure();
	lying.root.position.set(1, 0.1, 0);
	lying.root.rotation.x = -Math.PI / 2;
	lying.head.rotation.z = 0.7;
	const pose = poseOf(lying.root);

	it('starts as it lay and ends as it stands, never through the floor', () => {
		const up = figure();
		const haul = new Haul(up.root, pose);
		haul.bend(1e-4);
		expect(at(up.hips).distanceTo(at(lying.hips))).toBeLessThan(0.02);
		let high = 0;
		while (!haul.done) {
			haul.rest();
			expect(up.root.position.toArray()).toEqual([0, 0, 0]);
			haul.bend(1 / 60);
			up.root.updateMatrixWorld(true);
			for (const o of [up.head, up.foot]) expect(at(o).y).toBeGreaterThan(-1e-6);
			high = Math.max(high, at(up.hips).y);
		}
		haul.rest();
		expect(high).toBeGreaterThan(0.9);
		expect(high).toBeLessThan(1.2);
		expect(up.head.quaternion.w).toBeCloseTo(1);
		expect(at(up.hips).y).toBeCloseTo(1);
	});

	it('has the head come up after the hips', () => {
		const up = figure();
		const haul = new Haul(up.root, pose);
		haul.bend(HAULS * 0.45);
		up.root.updateMatrixWorld(true);
		expect(up.head.quaternion.angleTo(lying.head.quaternion)).toBeLessThan(0.01);
		expect(at(up.hips).y).toBeGreaterThan(0.4);
	});
});
