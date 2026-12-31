import { Object3D, Vector3 } from 'three';
import { expect, test } from 'vitest';
import { Kick } from './kick';

const at = (o: Object3D) => o.getWorldPosition(new Vector3());

/** A leg standing a little bent, under a body turned to face -z. */
function leg(): { root: Object3D; bone: (name: string) => Object3D } {
	const root = new Object3D();
	root.rotation.y = Math.PI;
	let last = root;
	for (const [name, ...p] of [['thigh', -0.1, 0.95, 0], ['calf', 0, -0.43, 0.04], ['foot', 0, -0.42, -0.05], ['ball', 0, -0.06, 0.14]] as [string, number, number, number][]) {
		const o = new Object3D();
		o.name = `${name}_r`;
		o.position.set(...p);
		last.add(o);
		last = o;
	}
	return { root, bone: (name) => root.getObjectByName(`${name}_r`)! };
}

test('a kick puts the ankle where it is sent, knee up and toes up, and leaves the leg as it was', () => {
	const { root, bone } = leg();
	const kick = new Kick(root, 'r');
	const before = ['thigh', 'calf', 'foot'].map((n) => bone(n).quaternion.clone());
	const long = at(bone('thigh')).distanceTo(at(bone('calf')));
	const to = new Vector3(0.1, 1.2, -0.6);
	kick.to(to, new Vector3(0, 0, -1), 1);
	root.updateMatrixWorld(true);
	expect(at(bone('foot')).distanceTo(to)).toBeLessThan(1e-4);
	expect(at(bone('thigh')).distanceTo(at(bone('calf')))).toBeCloseTo(long);
	expect(at(bone('calf')).y).toBeGreaterThan(at(bone('thigh')).y);
	expect(at(bone('ball')).y).toBeGreaterThan(to.y + 0.1);
	kick.rest();
	['thigh', 'calf', 'foot'].forEach((n, i) => expect(bone(n).quaternion.angleTo(before[i])).toBeLessThan(1e-6));
});

test('a kick out of reach goes as far as the leg does', () => {
	const { root, bone } = leg();
	new Kick(root, 'r').to(new Vector3(0.1, 1.2, -3), new Vector3(0, 0, -1), 1);
	root.updateMatrixWorld(true);
	expect(at(bone('foot')).distanceTo(at(bone('thigh')))).toBeLessThan(0.87);
	expect(at(bone('foot')).distanceTo(at(bone('thigh')))).toBeGreaterThan(0.8);
});
