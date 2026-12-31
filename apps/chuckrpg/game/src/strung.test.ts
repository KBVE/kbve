import { Quaternion, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { Foe } from './foe';
import { rig } from './rig.fixture';

it('one who flies a kite holds its string up before their left shoulder, wherever the kite is and however they are turned', async () => {
	const people = await rig('character', 'fights');
	const foe = new Foe(people.body(), people.clip('idle'), undefined, people.clip('walk'));
	const shut = new Quaternion(0.5, 0.5, 0.5, 0.5);
	foe.clench(new Map([['index_01_l', shut]]));
	const spot = (name: string) => foe.figure.getObjectByName(name)!.getWorldPosition(new Vector3());
	for (const yaw of [0, 1.9, -2.6]) {
		foe.figure.rotation.y = yaw;
		const [ahead, left] = [new Vector3(Math.sin(yaw), 0, Math.cos(yaw)), new Vector3(Math.cos(yaw), 0, -Math.sin(yaw))];
		const sides: number[] = [];
		for (let k = 0; k < 8; k++)
			for (const tugs of [0, 1]) {
				const round = yaw + (k * Math.PI) / 4;
				for (let i = 0; i < 3; i++) {
					foe.flies(new Vector3(Math.sin(round) * 15, 14, Math.cos(round) * 15), tugs);
					foe.update(1 / 60, ahead.clone().multiplyScalar(5).setY(1.6));
				}
				foe.figure.updateMatrixWorld(true);
				expect(foe.figure.getObjectByName('index_01_l')!.quaternion.angleTo(shut), 'an open hand').toBeLessThan(1e-6);
				const [hand, elbow, shoulder] = [spot('hand_l'), spot('lowerarm_l'), spot('upperarm_l')];
				const from = hand.clone().sub(shoulder);
				const told = `${yaw} ${k} ${tugs}`;
				expect(from.dot(ahead), told).toBeGreaterThan(0.15);
				expect(Math.abs(from.y), told).toBeLessThan(0.25);
				expect(hand.y, told).toBeGreaterThan(elbow.y + 0.1);
				// Not over to the other side of their body.
				expect(hand.clone().sub(spot('spine_04')).dot(left), told).toBeGreaterThan(0.08);
				if (!tugs) sides[k] = from.dot(left);
				else expect(from.dot(ahead), told).toBeLessThan(0.35);
			}
		expect(sides[2], 'it leans after one on their left').toBeGreaterThan(sides[6] + 0.05);
	}
});
