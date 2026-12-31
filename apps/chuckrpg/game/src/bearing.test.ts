import { BoxGeometry, Mesh, Object3D, Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Bearing } from './bearing';
import { body } from './skeleton.fixture';

const turn = (o: Object3D, name: string) => o.getObjectByName(name)!.getWorldQuaternion(new Quaternion());

describe('the body that throws the shadow', () => {
	it('holds its arms and the sword as the player sees theirs, whichever way each is turned', () => {
		const [own, other] = [body(), body(3, -2)];
		const blade = new Mesh(new BoxGeometry(0.1, 1, 0.1));
		blade.position.set(0.05, 0.1, 0);
		blade.rotation.x = 0.4;
		own.getObjectByName('hand_r')!.add(blade);
		const b = new Bearing(own, other, blade);

		own.getObjectByName('upperarm_r')!.rotation.set(-1, 0.3, 0.2);
		own.getObjectByName('lowerarm_r')!.rotation.x = -0.7;
		own.getObjectByName('hand_l')!.rotation.z = 0.5;
		own.updateMatrixWorld(true);
		other.rotation.y = 2;
		other.getObjectByName('spine_03')!.rotation.x = 0.3;
		const view = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), 1.1);
		for (let i = 0; i < 2; i++) b.update(view);

		for (const name of ['upperarm_r', 'lowerarm_r', 'hand_r', 'upperarm_l', 'hand_l']) expect(turn(other, name).angleTo(view.clone().multiply(turn(own, name)))).toBeLessThan(1e-3);
		const tip = (m: Mesh, hand: Object3D) => new Vector3(0, 0.5, 0).applyMatrix4(m.matrixWorld).sub(hand.getWorldPosition(new Vector3()));
		blade.updateWorldMatrix(true, false);
		b.sword.updateMatrixWorld(true);
		const seen = tip(blade, own.getObjectByName('hand_r')!).applyQuaternion(view);
		expect(tip(b.sword, other.getObjectByName('hand_r')!).distanceTo(seen)).toBeLessThan(1e-3);
	});
});
